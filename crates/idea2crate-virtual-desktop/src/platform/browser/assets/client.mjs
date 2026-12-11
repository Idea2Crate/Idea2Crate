// A small Playwright-compatible client. Reads observations; actions use real browser input.
export class VirtualDesktopPage {
  constructor(page, {canvas = '#canvas'} = {}) {
    this.page = page;
    this.canvas = canvas;
  }

  surface() {
    return this.page.locator(this.canvas);
  }

  address() {
    return this.surface().evaluate(canvas => canvas.idea2crateVirtualDesktop?.address ?? location.href);
  }

  async ready() {
    const outcome = await this.page.waitForFunction(selector => {
      const status = document.querySelector('#status');
      const failure = document.querySelector('#desktop')?.dataset.startupError || status?.dataset.startupError;
      if (failure) return {failure};
      const bridge = document.querySelector(selector)?.idea2crateVirtualDesktop ?? window.idea2crateVirtualDesktop;
      const state = bridge?.snapshot();
      return state?.ready === true && {schema: state.schema_version};
    }, this.canvas).catch(error => {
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

  snapshot(required = true) {
    return this.page.evaluate(({selector, required}) => {
      const bridge = document.querySelector(selector)?.idea2crateVirtualDesktop ?? window.idea2crateVirtualDesktop;
      if (!bridge && required) throw new Error('Virtual Desktop observation is unavailable. Call ready() before reading controls.');
      return bridge?.snapshot();
    }, {selector: this.canvas, required});
  }

  async waitForSnapshot(condition, argument, {timeout = 10000} = {}) {
    const deadline = Date.now() + timeout;
    for (;;) {
      const state = await this.snapshot(false);
      if (state && condition(state, argument)) return state;
      if (Date.now() >= deadline) throw new Error('Virtual Desktop snapshot did not reach the expected state.');
      await new Promise(resolve => setTimeout(resolve, 25));
    }
  }

  byKey(key, {windowId} = {}) {
    return this.control(undefined, undefined, {key, windowId});
  }

  control(role, name, {window: windowName, key, windowId: targetWindow} = {}) {
    const selector = key ?? name;
    const read = async () => {
      const state = await this.snapshot();
      let windowId = targetWindow;
      if (windowName !== undefined) {
        const windows = state.windows.filter(window => window.title === windowName);
        if (windows.length !== 1) throw new Error(`Expected one window named ${windowName}; found ${windows.length}`);
        windowId = windows[0].id;
      }
      const matches = state.controls.filter(control =>
        (key === undefined ? control.role === role && control.label === name : control.key === key)
        && (windowId === undefined || control.window === windowId));
      if (matches.length === 0) {
        const scope = windowName === undefined ? 'the current view' : `window ${JSON.stringify(windowName)}`;
        throw new Error(`No control matching ${JSON.stringify(selector)} in ${scope}.`);
      }
      if (matches.length > 1) throw new Error(`Found ${matches.length} controls matching ${JSON.stringify(selector)}. Scope repeated controls to a window.`);
      return {state, control: matches[0]};
    };
    const point = async () => {
      if (!await this.surface().isVisible()) throw new Error('Virtual Desktop application surface is hidden.');
      const {state, control} = await read();
      if (control.disabled) throw new Error(`${selector} is disabled`);
      const [left, top, right, bottom] = control.bounds;
      const [x0, y0, x1, y1] = state.bounds;
      const clipped = [Math.max(left, x0), Math.max(top, y0), Math.min(right, x1), Math.min(bottom, y1)];
      if (clipped[0] >= clipped[2] || clipped[1] >= clipped[3]) throw new Error(`${name} is outside the viewport`);
      const surface = this.surface();
      const canvas = await surface.boundingBox();
      if (!canvas) throw new Error('Canvas is not visible');
      const at = [canvas.x + (clipped[0] + clipped[2]) / 2 * state.zoom_factor,
        canvas.y + (clipped[1] + clipped[3]) / 2 * state.zoom_factor];
      await this.page.mouse.move(...at);
      if (Object.hasOwn(state, 'pointer')) {
        await this.waitForSnapshot(({pointer, zoom_factor: zoom}) =>
          pointer?.hovered.includes(control.id)
          && Math.abs(canvas.x + pointer.position[0] * zoom - at[0]) <= 1
          && Math.abs(canvas.y + pointer.position[1] * zoom - at[1]) <= 1,
        undefined, {timeout: 1500}).catch(error => {
          throw new Error(`Pointer could not reach ${selector}. Make the control visible before interacting with it.`, {cause: error});
        });
      }
      return at;
    };
    const click = async () => {
      const at = await point();
      const {frame} = await this.snapshot();
      await this.page.mouse.click(...at);
      await this.waitForSnapshot(state => state.frame > frame);
      await this.settle();
    };
    return {
      read: async () => (await read()).control,
      click,
      fill: async text => {
        await click();
        const {control} = await read();
        await this.waitForSnapshot(state => state.controls.some(item => item.id === control.id && item.focused));
        await this.page.keyboard.press('ControlOrMeta+a');
        await this.page.keyboard.press('Backspace');
        if (text) await this.page.keyboard.insertText(text);
        await this.waitForSnapshot(state => state.controls.some(item => item.id === control.id && item.value === text));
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
    const requested = await this.page.evaluate(async selector => {
      const bridge = document.querySelector(selector)?.idea2crateVirtualDesktop ?? window.idea2crateVirtualDesktop;
      if (typeof bridge?.reset !== 'function') throw new Error('Application reset is not enabled');
      const documentStarted = performance.timeOrigin;
      return {documentStarted, generation: await bridge.reset(), selector};
    }, this.canvas);
    const result = await this.page.waitForFunction(({documentStarted, generation, selector}) => {
      const bridge = document.querySelector(selector)?.idea2crateVirtualDesktop ?? window.idea2crateVirtualDesktop;
      const state = bridge?.snapshot();
      // Threaded builds reset by loading a new document. Other builds use a local u32 counter.
      return state?.ready && (performance.timeOrigin !== documentStarted
        || ((state.generation - generation) >>> 0) < 0x8000_0000);
    }, requested);
    await result.dispose();
    await this.settle();
  }

  async settle() {
    const result = await this.page.waitForFunction(() => new Promise(resolve => {
      requestAnimationFrame(() => requestAnimationFrame(() => resolve(true)));
    })).catch(error => {
      if (error.name !== 'TimeoutError') throw error;
      throw new Error('Virtual Desktop animation frames did not advance before the timeout.', {cause: error});
    });
    await result.dispose();
  }
}
