// A small Playwright-compatible client. Reads observations; actions use real browser input.
export class VirtualDesktopPage {
  #autoFrame;

  constructor(page, {canvas = '#canvas', frame} = {}) {
    this.page = page;
    this.frame = frame ?? page;
    this.canvas = canvas;
    this.#autoFrame = frame === undefined;
  }

  async #applicationFrame() {
    await this.page.waitForLoadState('domcontentloaded');
    const autostart = '#desktop[data-sandbox-autostart]';
    const started = 'iframe[data-sandbox-startup][data-ready]';
    const staticEntry = await this.page.locator('body').getAttribute('data-app-entry');
    let frameLocator = this.page.locator('body[data-app-entry] > iframe');
    if (staticEntry === null && await this.page.locator(autostart).count()) {
      const outcome = await this.page.waitForFunction(({autostart, started}) => {
        const desktop = document.querySelector(autostart);
        const failure = desktop?.dataset.startupError;
        return failure ? {failure} : desktop?.querySelector(started) ? {} : false;
      }, {autostart, started});
      try {
        const {failure} = await outcome.jsonValue();
        if (failure) throw new Error(`Virtual Desktop startup failed: ${failure}`);
      } finally {
        await outcome.dispose();
      }
      frameLocator = this.page.locator(`${autostart} ${started}`);
    } else if (staticEntry === null) {
      return this.page;
    }
    const handle = await frameLocator.elementHandle();
    try {
      const frame = await handle.contentFrame();
      if (!frame) throw new Error('Virtual Desktop frame was detached. Run ready() after reloading the page.');
      return frame;
    } finally {
      await handle.dispose();
    }
  }

  async ready() {
    if (this.#autoFrame) this.frame = await this.#applicationFrame();
    const outcome = await this.frame.waitForFunction(() => {
      const status = document.querySelector('#status');
      const failure = status?.getAttribute('data-startup-error');
      if (failure) return {failure};
      const prefix = 'Loading failed:';
      const message = status?.textContent;
      if (message?.startsWith(prefix)) return {failure: message.slice(prefix.length).trim() || 'Unknown error'};
      const state = window.idea2crateVirtualDesktop?.snapshot();
      return state?.ready === true && {schema: state.schema_version};
    }).catch(error => {
      if (error.name !== 'TimeoutError') throw error;
      throw new Error('Virtual Desktop app did not produce its first frame before the timeout.', {cause: error});
    });
    try {
      const {failure, schema} = await outcome.jsonValue();
      if (failure) throw new Error(`Virtual Desktop startup failed: ${failure}`);
      if (schema !== 2) throw new Error(`Unsupported Virtual Desktop observation protocol: ${schema}`);
    } finally {
      await outcome.dispose();
    }
  }

  snapshot() {
    return this.frame.evaluate(() => {
      const bridge = window.idea2crateVirtualDesktop;
      if (!bridge) throw new Error('Virtual Desktop observation is unavailable. Call ready() before reading controls.');
      return bridge.snapshot();
    });
  }

  control(role, name, {window: windowName} = {}) {
    const read = async () => {
      const state = await this.snapshot();
      let windowId;
      if (windowName !== undefined) {
        const windows = state.windows.filter(window => window.title === windowName);
        if (windows.length !== 1) throw new Error(`Expected one window named ${windowName}; found ${windows.length}`);
        windowId = windows[0].id;
      }
      const matches = state.controls.filter(control => control.role === role && control.label === name
        && (windowId === undefined || control.window === windowId));
      if (matches.length === 0) {
        const scope = windowName === undefined ? 'the current view' : `window ${JSON.stringify(windowName)}`;
        throw new Error(`No ${role} named ${JSON.stringify(name)} in ${scope}.`);
      }
      if (matches.length > 1) throw new Error(`Found ${matches.length} ${role} controls named ${JSON.stringify(name)}. Scope repeated names to a window.`);
      return {state, control: matches[0]};
    };
    const point = async () => {
      if (this.frame.parentFrame?.()) {
        const element = await this.frame.frameElement();
        try {
          if (!await element.isVisible()) throw new Error('Virtual Desktop application frame is hidden.');
        } finally {
          await element.dispose();
        }
      }
      const {state, control} = await read();
      if (control.disabled) throw new Error(`${name} is disabled`);
      const [left, top, right, bottom] = control.bounds;
      const [x0, y0, x1, y1] = state.bounds;
      const clipped = [Math.max(left, x0), Math.max(top, y0), Math.min(right, x1), Math.min(bottom, y1)];
      if (clipped[0] >= clipped[2] || clipped[1] >= clipped[3]) throw new Error(`${name} is outside the viewport`);
      const surface = this.frame.locator(this.canvas);
      const canvas = await surface.boundingBox();
      if (!canvas) throw new Error('Canvas is not visible');
      const at = [canvas.x + (clipped[0] + clipped[2]) / 2 * state.zoom_factor,
        canvas.y + (clipped[1] + clipped[3]) / 2 * state.zoom_factor];
      await this.page.mouse.move(...at);
      if (Object.hasOwn(state, 'pointer')) {
        await this.settle();
        const {pointer, zoom_factor: zoom} = await this.snapshot();
        const latestCanvas = await surface.boundingBox();
        if (!latestCanvas || !pointer?.hovered.includes(control.id)
          || Math.abs(latestCanvas.x + pointer.position[0] * zoom - at[0]) > 1
          || Math.abs(latestCanvas.y + pointer.position[1] * zoom - at[1]) > 1) {
          throw new Error(`Pointer could not reach ${name}. Make the control visible before interacting with it.`);
        }
      }
      return at;
    };
    const click = async () => {
      await this.page.mouse.click(...await point());
      await this.settle();
    };
    return {
      read: async () => (await read()).control,
      click,
      fill: async text => {
        await click();
        const {control} = await read();
        if (!control.focused) throw new Error(`${name} did not receive focus. Make the control visible before filling it.`);
        await this.page.keyboard.press('ControlOrMeta+a');
        await this.page.keyboard.press('Backspace');
        if (text) await this.page.keyboard.insertText(text);
        await this.settle();
      },
      dragBy: async (x, y) => {
        const from = await point();
        await this.page.mouse.down();
        try {
          await this.page.mouse.move(from[0] + x, from[1] + y, {steps: 12});
        } finally {
          await this.page.mouse.up();
        }
        await this.settle();
      },
    };
  }

  async reset() {
    const requested = await this.frame.evaluate(async () => {
      const bridge = window.idea2crateVirtualDesktop;
      if (typeof bridge?.reset !== 'function') throw new Error('Application reset is not enabled');
      const documentStarted = performance.timeOrigin;
      return {documentStarted, generation: await bridge.reset()};
    });
    const result = await this.frame.waitForFunction(({documentStarted, generation}) => {
      const state = window.idea2crateVirtualDesktop?.snapshot();
      // Threaded builds reset by loading a new document. Other builds use a local u32 counter.
      return state?.ready && (performance.timeOrigin !== documentStarted
        || ((state.generation - generation) >>> 0) < 0x8000_0000);
    }, requested);
    await result.dispose();
    await this.settle();
  }

  async settle() {
    const result = await this.frame.waitForFunction(() => new Promise(resolve => {
      requestAnimationFrame(() => requestAnimationFrame(() => resolve(true)));
    })).catch(error => {
      if (error.name !== 'TimeoutError') throw error;
      throw new Error('Virtual Desktop animation frames did not advance before the timeout.', {cause: error});
    });
    await result.dispose();
  }
}
