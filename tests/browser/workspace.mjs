import assert from 'node:assert/strict';
import {chromium} from 'playwright-core';
import {VirtualDesktopPage} from '../../crates/idea2crate-virtual-desktop/src/platform/browser/assets/client.mjs';
import {openSecondNote, waitForControl} from './controls.mjs';

const appIds = {
  notes: 'org.idea2crate.notes',
  settings: 'org.idea2crate.settings',
  manager: 'org.idea2crate.app-manager',
  other: 'dev.example.notes',
  devNotes: '@0'
};

const [url, notes, settings, mixed, defaults] = process.argv.slice(2);
assert.ok(url && notes && settings && mixed && defaults, 'Provide the desktop URLs and installable bundle paths');
const browser = await chromium.launch({headless: true,
  ...(process.env.CHROMIUM_EXECUTABLE ? {executablePath: process.env.CHROMIUM_EXECUTABLE} : {})});

try {
  const context = await browser.newContext({locale: 'zh-CN', viewport: {width: 1280, height: 820}});
  await context.addInitScript(() => {
    // Polling the client can miss the first visible frame.
    window.Worker = class extends Worker {
      constructor(...args) {
        super(...args);
        this.addEventListener('message', ({data}) => {
          if (data.type !== 'snapshot') return;
          window.firstEditorBounds ??= data.snapshot.controls.find(c => c.key === 'NoteText')?.bounds;
        });
      }
    };
    window.systemClipboardWrites = [];
    Object.defineProperty(navigator, 'clipboard', {value: {
      writeText: async text => { window.systemClipboardWrites.push(text); },
    }});
  });
  const page = await context.newPage();
  page.setDefaultTimeout(15000);
  const errors = [];
  const failedRequests = [];
  const writes = [];
  page.on('pageerror', error => errors.push(String(error)));
  page.on('response', response => {
    if (!response.ok()) failedRequests.push([response.status(), response.url()]);
  });
  page.on('request', request => {
    if (!['GET', 'HEAD'].includes(request.method())) writes.push(request.url());
  });
  await page.goto(url);
  await page.locator('#desktop[data-ready]').waitFor();
  const dock = page.locator('#dock');
  const install = page.locator('#install');
  async function iconFingerprint(container) {
    const image = container.locator('.tile img');
    await image.waitFor();
    return image.evaluate(async element => {
      await element.decode();
      const bytes = await (await fetch(element.src)).arrayBuffer();
      return Array.from(new Uint8Array(await crypto.subtle.digest('SHA-256', bytes))).join(',');
    });
  }

  const previewIcons = new Map();
  await page.route('**/test-notes.i2app', route => route.fulfill({path: notes}));
  await page.evaluate(async () => {
    const bundle = await (await fetch('./test-notes.i2app')).blob();
    const dataTransfer = new DataTransfer();
    dataTransfer.items.add(new File([bundle], 'notes.i2app'));
    document.querySelector('#desktop').dispatchEvent(new DragEvent('drop', {bubbles: true, dataTransfer}));
  });
  previewIcons.set(appIds.notes, await iconFingerprint(install));
  await install.locator('#install-confirm').click();
  await dock.locator(`button[data-app-id="${appIds.notes}"]`).waitFor();
  assert.equal(await page.locator('.app-surface').count(), 0, 'installing a package does not execute it');

  await page.locator('#package').setInputFiles(settings);
  previewIcons.set(appIds.settings, await iconFingerprint(install));
  await install.locator('#install-confirm').click();
  await dock.locator(`button[data-app-id="${appIds.settings}"]`).waitFor();
  assert.equal(new Set(previewIcons.values()).size, previewIcons.size, 'each bundled app has distinct icon artwork');
  for (const [id, fingerprint] of previewIcons) {
    const dockEntry = dock.locator(`button[data-app-id="${id}"]`);
    const desktopEntry = page.locator(`#icons button[data-app-id="${id}"]`);
    assert.equal(await iconFingerprint(dockEntry), fingerprint);
    assert.equal(await iconFingerprint(desktopEntry), fingerprint);
  }
  assert.equal(await page.locator('#desktop').getAttribute('data-wallpaper'), 'tide');

  async function select(app, key) {
    await (await waitForControl(app, key)).click();
    await app.waitForSnapshot(state => state.controls.some(control =>
      control.key === key && control.checked));
  }

  async function running(id) {
    const app = new VirtualDesktopPage(page, {canvas: `canvas.app-surface[data-app-id="${id}"]`});
    try {
      await app.ready();
      await app.waitForSnapshot(state => state.windows.length > 0);
    } catch (error) {
      console.error(id, page.url(), await page.locator('#notice').textContent(), errors, failedRequests);
      throw error;
    }
    assert.equal(await page.locator('iframe').count(), 0);
    return app;
  }
  async function open(id) {
    await dock.locator(`button[data-app-id="${id}"]`).click();
    return running(id);
  }
  const notesApp = await open(appIds.notes);
  const canvas = await notesApp.surface().boundingBox();
  const notesWindow = (await notesApp.snapshot()).windows[0];
  const [left, top, right, bottom] = notesWindow.bounds;
  assert.ok(right - left > 600 && bottom - top > 440,
    'the Notes title and frame must fit outside the requested 600 × 440 content area');
  await notesApp.settle();
  assert.deepEqual(await page.evaluate(() => window.firstEditorBounds),
    (await notesApp.byKey('NoteText').read()).bounds, 'the editor must not jump after the first frame');
  const sampleY = Math.floor(canvas.y + top + 96);
  async function assertWallpaperAt(x, y, reason) {
    const png = await page.screenshot({clip: {x, y, width: 1, height: 1}});
    const {visible, wallpaper} = await page.evaluate(async ({bytes, x, y}) => {
      const image = await createImageBitmap(new Blob([new Uint8Array(bytes)]));
      const pixel = new OffscreenCanvas(1, 1).getContext('2d');
      pixel.drawImage(image, 0, 0);
      image.close();
      const background = document.querySelector('#wallpaper');
      const rect = background.getBoundingClientRect();
      return {
        visible: Array.from(pixel.getImageData(0, 0, 1, 1).data),
        wallpaper: Array.from(background.getContext('2d')
          .getImageData(x - rect.left, y - rect.top, 1, 1).data),
      };
    }, {bytes: Array.from(png), x, y});
    assert.deepEqual(visible, wallpaper, reason);
  }
  await assertWallpaperAt(Math.floor(canvas.x + left) - 3, sampleY, 'window decoration stays within the edge');
  await assertWallpaperAt(Math.floor(canvas.x + left) - 1, Math.floor(canvas.y + top) - 1,
    'the transparent corner shows the wallpaper');
  const startX = canvas.x + left + 82;
  const startY = canvas.y + top + 13;
  await page.mouse.move(startX, startY);
  await page.mouse.down();
  try {
    let previousLeft = left;
    for (const distance of [64, 130]) {
      await page.mouse.move(startX + distance, startY, {steps: 4});
      await notesApp.waitForSnapshot((state, [left, distance, windowId]) =>
        state.windows.some(window =>
          window.id === windowId && window.bounds[0] > left + distance - 32), [left, distance, notesWindow.id]);
      await assertWallpaperAt(Math.floor(canvas.x + previousLeft) + 12, sampleY,
        'dragging reveals the wallpaper immediately');
      const moved = (await notesApp.snapshot()).windows.find(window => window.id === notesWindow.id);
      previousLeft = moved.bounds[0];
    }
  } finally {
    await page.mouse.up();
  }
  // Enter in Find selects text. It must never insert a newline into the note.
  const editor = notesApp.byKey('NoteText');
  const original = '🐼 春天和夏天\n春天的花';
  await editor.fill(original);
  await page.keyboard.press('ControlOrMeta+f');
  await (await waitForControl(notesApp, 'Search')).fill('春天');
  await page.keyboard.press('Enter');
  await notesApp.waitForSnapshot(state => state.controls.some(c => c.key === 'NoteText' && c.focused));
  assert.equal((await editor.read()).value, original);
  await page.keyboard.insertText('秋天');
  await waitForControl(notesApp, 'NoteText', '🐼 秋天和夏天\n春天的花');
  await page.keyboard.press('Escape');
  await notesApp.waitForSnapshot(state => !state.controls.some(c => c.key === 'Search'));
  await editor.fill('Still running');
  const settingsApp = await open(appIds.settings);
  assert.equal(new URL(await notesApp.address()).origin, new URL(url).origin);
  assert.equal(new URL(await settingsApp.address()).origin, new URL(url).origin);
  await waitForControl(settingsApp, 'Tide');
  await (await waitForControl(settingsApp, 'Moss')).click();
  await page.waitForFunction(() => document.querySelector('#desktop').dataset.wallpaper === 'moss');
  await (await waitForControl(settingsApp, 'Dark')).click();
  await page.waitForFunction(() => document.documentElement.dataset.appearance === 'dark');
  assert.equal((await notesApp.byKey('NoteText').read()).value, 'Still running');

  const color = [210, 135, 83, 255];
  const image = await page.evaluate(([red, green, blue]) => {
    const canvas = document.createElement('canvas');
    canvas.width = canvas.height = 1;
    const draw = canvas.getContext('2d');
    draw.fillStyle = `rgb(${red}, ${green}, ${blue})`;
    draw.fillRect(0, 0, 1, 1);
    return canvas.toDataURL('image/png').split(',')[1];
  }, color);
  const waitForImage = () => page.waitForFunction(color => {
    const pixels = document.querySelector('#wallpaper').getContext('2d').getImageData(0, 0, 1, 1).data;
    return pixels.every((channel, index) => channel === color[index]);
  }, color);
  const chooseButton = await waitForControl(settingsApp, 'ChooseImage');
  const chooseImage = page.waitForEvent('filechooser');
  await chooseButton.click();
  const picker = page.locator('#wallpaper-picker');
  await Promise.race([chooseImage, picker.waitFor().then(() =>
    picker.locator('#wallpaper-picker-file').click())]);
  await (await chooseImage).setFiles({
    name: 'wallpaper.png',
    mimeType: 'image/png',
    buffer: Buffer.from(image, 'base64'),
  });
  await waitForImage();

  await dock.locator(`button[data-app-id="${appIds.notes}"]`).click();
  assert.equal(await dock.locator('[data-active]').getAttribute('data-app-id'), appIds.notes);
  async function appWorker(app) {
    const url = new URL('app-worker.mjs', await app.address()).href;
    const worker = page.workers().find(worker => worker.url() === url);
    assert.ok(worker);
    return worker;
  }
  const blockedWorker = await appWorker(notesApp);
  const waitCursor = notesApp.canvas;
  const blocked = blockedWorker.evaluate(() => Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 2200));
  try {
    await page.waitForFunction(selector => document.querySelector(selector)?.style.cursor === 'wait', waitCursor);
    const menu = page.locator('#active-name');
    await menu.click();
    assert.equal(await menu.evaluate(button => button.parentElement.open), true);
    await menu.click();
    assert.notEqual(await settingsApp.surface().evaluate(canvas => canvas.style.cursor), 'wait');
  } finally {
    await blocked;
  }
  await page.waitForFunction(selector => document.querySelector(selector)?.style.cursor !== 'wait', waitCursor);
  const capture = async app => (await appWorker(app)).evaluate(async () => {
    const {windows, pixels} = await self.sandboxCaptureDesktop();
    return {
      windowCount: windows.length,
      cornerAlpha: pixels[3],
      opaque: pixels.some((value, index) => index % 4 === 3 && value === 255),
    };
  });
  const pendingCapture = capture(notesApp);
  const consent = page.locator('#capture-permission');
  await page.locator(`#capture-permission[open][data-app-id="${appIds.notes}"]`).waitFor();
  await consent.locator('button[value="allow"]').click();
  const captured = await pendingCapture;
  assert.ok(captured.windowCount >= 2);
  assert.equal(captured.cornerAlpha, 255);
  await page.reload();
  await page.locator('#desktop[data-ready]').waitFor();
  assert.equal(await dock.getByRole('button').count(), 0, 'reload clears manually installed applications');
  assert.equal(await page.locator('#desktop').getAttribute('data-wallpaper'), 'tide');
  assert.notEqual(await page.locator('html').getAttribute('data-appearance'), 'dark');
  await page.goto(mixed);
  await page.locator('#desktop[data-ready]').waitFor();
  const first = await running(appIds.devNotes);
  const second = await running(appIds.settings);
  assert.equal(await dock.locator('[data-active]').getAttribute('data-app-id'), appIds.devNotes);
  assert.equal(await page.locator('.app-surface').count(), 2);
  for (const id of ['@1', appIds.notes]) {
    assert.ok(await dock.locator(`button[data-app-id="${id}"]`).isVisible(), '--no-open adds a shortcut');
  }
  assert.notEqual(new URL(await first.address()).pathname, new URL(await second.address()).pathname);
  const firstText = await waitForControl(first, 'NoteText');
  assert.equal((await firstText.read()).value, '');
  const manager = await open(appIds.manager);
  await select(manager, appIds.manager);
  assert.ok((await manager.byKey('Uninstall').read()).disabled);
  for (const id of [appIds.settings, appIds.devNotes]) {
    await select(manager, id);
    page.once('dialog', dialog => dialog.accept());
    await manager.byKey('Uninstall').click();
    await dock.locator(`button[data-app-id="${id}"]`).waitFor({state: 'detached'});
    await page.locator(`canvas.app-surface[data-app-id="${id}"]`).waitFor({state: 'detached'});
    await manager.waitForSnapshot((state, id) => !state.controls.some(control => control.key === id), id);
  }
  await page.goto(defaults);
  await page.locator('#desktop[data-ready]').waitFor();
  assert.equal(await page.locator('.app-surface').count(), 0, 'the bare desktop waits for the user');
  const menu = page.locator('#context-menu');
  const action = name => menu.locator(`[data-action="${name}"]`);
  const rightClick = {button: 'right'};
  await page.mouse.click(1270, 770, rightClick);
  await action('about').click();
  await page.locator('#about[open]').waitFor();
  await page.keyboard.press('Escape');
  const requestingApp = await open(appIds.notes);
  const declined = assert.rejects(capture(requestingApp));
  await consent.locator('button[value="deny"]').click();
  await declined;
  const trustedSettings = await open(appIds.settings);
  const noteBounds = (await requestingApp.snapshot()).windows[0].bounds;
  await dock.locator(`button[data-app-id="${appIds.notes}"]`).click(rightClick);
  assert.ok(await action('uninstall').isDisabled());
  await action('minimize').click();
  await requestingApp.surface().waitFor({state: 'hidden'});
  assert.equal(await dock.locator('[data-active]').getAttribute('data-app-id'), appIds.settings);
  await page.locator(`#icons button[data-app-id="${appIds.notes}"]`).click(rightClick);
  await action('open').click();
  await requestingApp.surface().waitFor();
  assert.deepEqual((await requestingApp.snapshot()).windows[0].bounds, noteBounds);
  await open(appIds.settings);
  await select(trustedSettings, 'Security');
  const clipboardMode = page.locator('#system-clipboard');
  const settingsClipboard = trustedSettings.byKey('SystemClipboard');
  const waitClipboard = checked => trustedSettings.waitForSnapshot(state => state.controls.some(control =>
    control.key === 'SystemClipboard' && !control.disabled && control.checked === checked));
  assert.equal(await clipboardMode.getAttribute('aria-pressed'), 'false');
  await waitClipboard(false);
  await clipboardMode.hover();
  await page.locator('#clipboard-tip').waitFor();
  await dock.click({...rightClick, position: {x: 2, y: 2}});
  await page.locator('#clipboard-tip').waitFor({state: 'hidden'});
  await action('clipboard').click();
  await waitClipboard(true);
  await settingsClipboard.click();
  await page.waitForFunction(() => document.querySelector('#system-clipboard').getAttribute('aria-pressed') === 'false');

  const source = await open(appIds.notes);
  const sourceText = await waitForControl(source, 'NoteText');
  await sourceText.fill('Copied between APPs');
  await page.keyboard.press('ControlOrMeta+a');
  await page.keyboard.press('ControlOrMeta+c');
  await source.waitForSnapshot(state => state.clipboard_has_text);
  const target = await open(appIds.other);
  const targetText = await waitForControl(target, 'NoteText');
  await targetText.fill('');
  await page.keyboard.press('ControlOrMeta+v');
  await target.waitForSnapshot(state => state.controls.some(control => control.value === 'Copied between APPs'));
  assert.deepEqual(await page.evaluate(() => window.systemClipboardWrites), []);

  const separate = await context.newPage();
  try {
    await separate.goto(defaults);
    await separate.locator(`#dock [data-app-id="${appIds.notes}"]`).click();
    const app = new VirtualDesktopPage(separate, {canvas: `canvas.app-surface[data-app-id="${appIds.notes}"]`});
    await app.ready();
    assert.equal((await app.snapshot()).clipboard_has_text, false);
  } finally {
    await separate.close();
  }

  await clipboardMode.click();
  await targetText.fill('Copy to system');
  await page.keyboard.press('ControlOrMeta+a');
  await page.keyboard.press('ControlOrMeta+c');
  await page.waitForFunction(() => window.systemClipboardWrites.includes('Copy to system'));
  await targetText.fill('');
  await page.evaluate(() => {
    const data = new DataTransfer();
    data.setData('text/plain', 'Paste from system');
    document.activeElement.dispatchEvent(new ClipboardEvent('paste', {clipboardData: data, cancelable: true}));
  });
  await target.waitForSnapshot(state => state.controls.some(control => control.value === 'Paste from system'));
  await clipboardMode.click();
  await open(appIds.settings);
  await select(trustedSettings, `Allow:${appIds.notes}`);
  await dock.locator(`button[data-app-id="${appIds.notes}"]`).click();
  assert.ok((await capture(requestingApp)).windowCount >= 2);
  assert.equal(await consent.evaluate(dialog => dialog.open), false);
  await dock.locator(`button[data-app-id="${appIds.settings}"]`).click();
  await select(trustedSettings, `Deny:${appIds.notes}`);
  await dock.locator(`button[data-app-id="${appIds.notes}"]`).click();
  await assert.rejects(capture(requestingApp));
  const originalUrl = await requestingApp.address();
  const binding = await page.request.head(new URL('virtual-desktop-notes.js', originalUrl).href);
  assert.ok(binding.ok());
  assert.match(binding.headers()['cache-control'], /private, max-age=\d+, immutable/);
  const mounts = await page.request.head(new URL('mounts.json', originalUrl).href);
  assert.match(mounts.headers()['cache-control'], /private, max-age=\d+, immutable/);
  await page.reload();
  await page.locator('#desktop[data-ready]').waitFor();
  const downloaded = page.waitForResponse(response =>
    response.url().endsWith('/virtual-desktop-notes.js') && response.ok());
  const reopened = await open(appIds.notes);
  await downloaded;
  assert.notEqual(await reopened.address(), originalUrl, 'reload uses fresh application resource URLs');
  await openSecondNote(page, reopened, (await reopened.snapshot()).windows[0].id, '在新窗口中新建笔记');
  assert.deepEqual(errors, []);
  assert.deepEqual(writes, []);
  console.log('PASS: local package drop, single-port desktop, window edges, drag frames, fresh sessions and child tooltips');
} finally {
  await browser.close();
}
