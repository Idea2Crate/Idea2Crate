import assert from 'node:assert/strict';
import {chromium} from 'playwright-core';
import {VirtualDesktopPage} from '../../crates/idea2crate-virtual-desktop/src/platform/browser/assets/client.mjs';

const [url, notes, settings, mixed, defaults] = process.argv.slice(2);
assert.ok(url && notes && settings && mixed && defaults, 'Provide the desktop URLs and installable bundle paths');
const browser = await chromium.launch({headless: true,
  ...(process.env.CHROMIUM_EXECUTABLE ? {executablePath: process.env.CHROMIUM_EXECUTABLE} : {})});

try {
  const page = await browser.newPage({locale: 'en-US', viewport: {width: 1280, height: 820}});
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
  const dock = page.getByRole('navigation', {name: 'Dock'});
  const install = page.getByRole('dialog', {name: 'Install application'});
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
  previewIcons.set('Notes', await iconFingerprint(install));
  await install.getByRole('button', {name: 'Install', exact: true}).click();
  await dock.getByRole('button', {name: 'Notes in Dock'}).waitFor();
  assert.equal(await page.locator('iframe').count(), 0, 'installing a package does not execute it');

  await page.locator('#package').setInputFiles(settings);
  previewIcons.set('System Settings', await iconFingerprint(install));
  await install.getByRole('button', {name: 'Install', exact: true}).click();
  await dock.getByRole('button', {name: 'System Settings in Dock'}).waitFor();
  assert.equal(new Set(previewIcons.values()).size, previewIcons.size, 'each bundled app has distinct icon artwork');
  for (const [name, fingerprint] of previewIcons) {
    const dockEntry = dock.getByRole('button', {name: `${name} in Dock`});
    const desktopEntry = page.locator('#icons').getByRole('button', {name, exact: true});
    assert.equal(await iconFingerprint(dockEntry), fingerprint);
    assert.equal(await iconFingerprint(desktopEntry), fingerprint);
  }
  assert.equal(await page.locator('#desktop').getAttribute('data-wallpaper'), 'tide');

  async function open(name) {
    await dock.getByRole('button', {name: `${name} in Dock`, exact: true}).click();
    const element = await page.locator(`iframe[title="${name}"]`).elementHandle();
    const frame = await element.contentFrame();
    const app = new VirtualDesktopPage(page, {frame});
    try {
      await app.ready();
    } catch (error) {
      console.error(name, frame.url(), await frame.locator('body').innerText(), errors, failedRequests);
      throw error;
    }
    await page.waitForFunction(name => document.querySelector(`iframe[title="${name}"]`).style.clipPath.startsWith('path'), name);
    return app;
  }
  const notesApp = await open('Notes');
  const canvas = await notesApp.frame.locator('canvas').boundingBox();
  const notesWindow = (await notesApp.snapshot()).windows.find(window => window.title === 'Notes');
  assert.ok(notesWindow);
  const [left, top] = notesWindow.bounds;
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
    'the transparent corner shows the wallpaper instead of the iframe background');
  const startX = canvas.x + left + 82;
  const startY = canvas.y + top + 13;
  await page.mouse.move(startX, startY);
  await page.mouse.down();
  try {
    let previousLeft = left;
    for (const distance of [64, 130]) {
      await page.mouse.move(startX + distance, startY, {steps: 4});
      await notesApp.frame.waitForFunction(([left, distance]) =>
        window.idea2crateVirtualDesktop.snapshot().windows.some(window =>
          window.title === 'Notes' && window.bounds[0] > left + distance - 32), [left, distance]);
      await assertWallpaperAt(Math.floor(canvas.x + previousLeft) + 12, sampleY,
        'dragging reveals the wallpaper immediately');
      const moved = (await notesApp.snapshot()).windows.find(window => window.title === 'Notes');
      previousLeft = moved.bounds[0];
    }
  } finally {
    await page.mouse.up();
  }
  await notesApp.control('MultilineTextInput', 'Note text').fill('Still running');
  const settingsApp = await open('System Settings');
  assert.equal(new URL(notesApp.frame.url()).origin, new URL(url).origin);
  assert.equal(new URL(settingsApp.frame.url()).origin, new URL(url).origin);
  await settingsApp.control('Button', 'Tide').read();
  await settingsApp.frame.waitForFunction(() => window.idea2crateVirtualDesktop.snapshot().controls.some(control =>
    control.label === 'Moss' && !control.disabled));
  await settingsApp.control('Button', 'Moss').click();
  await page.waitForFunction(() => document.querySelector('#desktop').dataset.wallpaper === 'moss');
  await settingsApp.frame.waitForFunction(() => window.idea2crateVirtualDesktop.snapshot().controls.some(control =>
    control.label === 'Dark' && !control.disabled));
  await settingsApp.control('Button', 'Dark').click();
  await page.waitForFunction(() => document.documentElement.dataset.appearance === 'dark');
  assert.equal((await notesApp.control('MultilineTextInput', 'Note text').read()).value, 'Still running');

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
  await settingsApp.frame.waitForFunction(() => window.idea2crateVirtualDesktop.snapshot().controls.some(control =>
    control.label === 'Choose image…' && !control.disabled));
  const chooseImage = page.waitForEvent('filechooser');
  await settingsApp.control('Button', 'Choose image…').click();
  await (await chooseImage).setFiles({
    name: 'wallpaper.png',
    mimeType: 'image/png',
    buffer: Buffer.from(image, 'base64'),
  });
  await waitForImage();

  await dock.getByRole('button', {name: 'Notes in Dock', exact: true}).click();
  assert.equal(await page.locator('#active-name').textContent(), 'Notes');
  const capture = app => app.frame.evaluate(async () => {
    const {windows, pixels} = await window.sandboxCaptureDesktop();
    return {
      windowCount: windows.length,
      cornerAlpha: pixels[3],
      opaque: pixels.some((value, index) => index % 4 === 3 && value === 255),
    };
  });
  const pendingCapture = capture(notesApp);
  const consent = page.getByRole('dialog', {name: 'Allow screen capture?'});
  await consent.getByText('“Notes” wants to capture this virtual desktop.').waitFor();
  await consent.getByRole('button', {name: 'Allow', exact: true}).click();
  const captured = await pendingCapture;
  assert.ok(captured.windowCount >= 2);
  assert.equal(captured.cornerAlpha, 255);
  await page.reload();
  await page.locator('#desktop[data-ready]').waitFor();
  assert.equal(await dock.getByRole('button').count(), 0, 'reload clears manually installed applications');
  assert.equal(await page.locator('#desktop').getAttribute('data-wallpaper'), 'tide');
  assert.notEqual(await page.locator('html').getAttribute('data-appearance'), 'dark');
  await page.goto(mixed);
  await dock.getByRole('button', {name: 'System Settings in Dock'}).waitFor();
  assert.equal(await page.locator('iframe').count(), 0, 'multiple CLI inputs wait for the user to open an app');
  const first = await open('notes');
  const second = await open('System Settings');
  assert.notEqual(new URL(first.frame.url()).pathname, new URL(second.frame.url()).pathname);
  assert.equal((await first.control('MultilineTextInput', 'Note text').read()).value, 'First note');
  const manager = await open('App Manager');
  await manager.frame.waitForFunction(() => window.idea2crateVirtualDesktop.snapshot().controls
    .some(control => control.role === 'Button' && control.label === 'System Settings'));
  await manager.control('Button', 'App Manager').click();
  assert.ok((await manager.control('Button', 'Uninstall').read()).disabled);
  for (const name of ['System Settings', 'notes']) {
    await manager.control('Button', name).click();
    page.once('dialog', dialog => dialog.accept());
    await manager.control('Button', 'Uninstall').click();
    await dock.getByRole('button', {name: `${name} in Dock`, exact: true}).waitFor({state: 'detached'});
    await page.locator(`iframe[title="${name}"]`).waitFor({state: 'detached'});
    await manager.frame.waitForFunction(name => !window.idea2crateVirtualDesktop.snapshot().controls
      .some(control => control.role === 'Button' && control.label === name), name);
  }
  await page.goto(defaults);
  const requestingApp = await open('Notes');
  const declined = assert.rejects(capture(requestingApp), /Screen capture was declined/);
  await consent.getByRole('button', {name: "Don't Allow", exact: true}).click();
  await declined;
  const trustedSettings = await open('System Settings');
  await trustedSettings.control('Button', 'Security').click();
  async function changePermission(label, permission) {
    await trustedSettings.frame.waitForFunction(label =>
      window.idea2crateVirtualDesktop.snapshot().controls.some(control =>
        control.label === label && !control.disabled), label);
    await trustedSettings.settle();
    await trustedSettings.control('Button', label).click();
    await trustedSettings.frame.waitForFunction(async permission => {
      const apps = JSON.parse(await window.sandboxDesktopSettings('screen-capture-permissions'));
      return apps.find(app => app.app_id === 'org.idea2crate.notes').permission === permission;
    }, permission);
  }
  await changePermission('Allow screen capture for Notes', 'allow');
  await dock.getByRole('button', {name: 'Notes in Dock', exact: true}).click();
  assert.ok((await capture(requestingApp)).windowCount >= 2);
  assert.equal(await consent.count(), 0);
  await dock.getByRole('button', {name: 'System Settings in Dock'}).click();
  await changePermission("Don't Allow screen capture for Notes", 'deny');
  await dock.getByRole('button', {name: 'Notes in Dock', exact: true}).click();
  await assert.rejects(capture(requestingApp), /Screen capture is blocked/);
  const originalUrl = requestingApp.frame.url();
  const binding = await page.request.head(new URL('virtual-desktop-notes.js', originalUrl).href);
  assert.ok(binding.ok());
  assert.match(binding.headers()['cache-control'], /private, max-age=\d+, immutable/);
  const mounts = await page.request.head(new URL('mounts.json', originalUrl).href);
  assert.equal(mounts.headers()['cache-control'], 'no-store');
  await page.reload();
  await page.locator('#desktop[data-ready]').waitFor();
  const downloaded = page.waitForResponse(response =>
    response.url().endsWith('/virtual-desktop-notes.js') && response.ok());
  const reopened = await open('Notes');
  await downloaded;
  assert.notEqual(reopened.frame.url(), originalUrl, 'reload uses fresh application resource URLs');
  assert.deepEqual(errors, []);
  assert.deepEqual(writes, []);
  console.log('PASS: local package drop, single-port desktop, window edges, drag frames, and fresh sessions');
} finally {
  await browser.close();
}
