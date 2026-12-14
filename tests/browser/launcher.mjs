import assert from 'node:assert/strict';
import {resolve, sep} from 'node:path';
import {chromium} from 'playwright-core';
import {VirtualDesktopPage} from '../../crates/idea2crate-virtual-desktop/src/platform/browser/assets/client.mjs';

const cliFailure = process.env.CLI_FAILURE_URL;
assert.ok(cliFailure, 'Run npm test to start the Virtual Desktop CLI with the JS module fixture');
const rawWasm = process.env.RAW_WASM_URL;
assert.ok(rawWasm, 'Run npm test to start the Notes app directly from WASM');
const staticRoot = process.env.STATIC_SITE_ROOT;
assert.ok(staticRoot, 'Run npm test to export the .i2app bundles');
const browser = await chromium.launch({headless: true,
  ...(process.env.CHROMIUM_EXECUTABLE ? {executablePath: process.env.CHROMIUM_EXECUTABLE} : {})});
const context = await browser.newContext({locale: 'en-US', viewport: {width: 1000, height: 720}});
const page = await context.newPage();
const errors = [];
page.on('pageerror', error => errors.push(String(error)));

try {
  const staticOrigin = 'https://virtual-desktop.test';
  const prefix = '/demos/';
  await context.route(`${staticOrigin}/**`, route => {
    const {pathname} = new URL(route.request().url());
    if (!pathname.startsWith(prefix)) return route.fulfill({status: 404});
    const path = decodeURIComponent(pathname.slice(prefix.length));
    const file = resolve(staticRoot, pathname.endsWith('/') ? `${path}index.html` : path);
    if (!file.startsWith(staticRoot + sep)) return route.fulfill({status: 404});
    return route.fulfill({path: file});
  });
  await page.goto(`${staticOrigin}${prefix}notes/`);
  const app = new VirtualDesktopPage(page);
  await app.ready();
  const entry = await page.evaluate(async () => {
    const metadata = await (await fetch('version.json')).json();
    return new URL(metadata.entry, document.baseURI).href;
  });
  assert.equal((await app.byKey('NoteText').read()).value, '');
  assert.ok(!(await app.snapshot()).controls.some(control => control.key === 'Save'));
  await app.byKey('NoteText').fill('A reusable app');
  assert.equal((await app.byKey('NoteText').read()).value, 'A reusable app');

  // A duplicate startup must preserve the currently running app.
  const duplicate = await page.evaluate(async entry => {
    try { await (await import(entry)).start(); }
    catch (error) { return String(error); }
  }, entry);
  assert.match(duplicate, /already has a Virtual Desktop bridge/);
  assert.equal((await app.byKey('NoteText').read()).value, 'A reusable app');

  // Browser history may retain a page; only a final pagehide unmounts it.
  await page.evaluate(() => window.dispatchEvent(new PageTransitionEvent('pagehide', {persisted: true})));
  assert.equal((await app.byKey('NoteText').read()).value, 'A reusable app');
  await page.evaluate(() => window.dispatchEvent(new PageTransitionEvent('pagehide')));
  assert.equal(await page.evaluate(() => typeof window.idea2crateVirtualDesktop), 'undefined');

  await page.evaluate(async entry => {
    const module = await import(entry);
    const previous = await module.start();
    previous.destroy();
    previous.destroy();
    const current = await module.start();
    previous.destroy();
    previous.free();
    current.free();
    const {mount} = await import('./launch.mjs');
    const stop = await mount(module.start);
    stop();
    stop();
    const bridgeReady = Promise.withResolvers();
    const finishStart = Promise.withResolvers();
    const started = mount(async options => {
      const instance = await module.start(options);
      bridgeReady.resolve();
      await finishStart.promise;
      return instance;
    });
    await bridgeReady.promise;
    const reset = window.idea2crateVirtualDesktop.reset();
    finishStart.resolve();
    await started;
    await reset;
  }, entry);
  await app.ready();
  await app.waitForSnapshot(state => state.controls.some(
    control => control.role === 'MultilineTextInput' && control.key === 'NoteText' && control.value === ''));
  await app.byKey('NoteText').fill('Restarted');
  await app.reset();
  assert.equal((await app.byKey('NoteText').read()).value, '');

  assert.deepEqual(errors, []);

  await page.goto(new URL('?demo=notes', process.env.VIRTUAL_DESKTOP_URL).href);
  const desktopApp = new VirtualDesktopPage(page);
  await desktopApp.ready();
  assert.equal(new URL(page.url()).searchParams.get('demo'), 'notes');
  const firstWindow = await desktopApp.waitForSnapshot(state => state.windows.length > 0);
  const {id: windowId, bounds: initial} = firstWindow.windows[0];
  const windowBounds = async () => (await desktopApp.snapshot()).windows.find(window => window.id === windowId)?.bounds;
  assert.ok(initial, 'a normal AppCreator opens a real window on the desktop');
  assert.equal(await page.locator('section[aria-label="App window"]').count(), 0);
  await desktopApp.byKey('NoteText', {windowId}).fill('In a desktop window');

  const box = await desktopApp.surface().boundingBox();
  const [x, y] = [box.x + initial[0] + 75, box.y + initial[1] + 14];
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(x + 55, y + 25, {steps: 6});
  await page.mouse.up();
  await desktopApp.settle();
  const moved = await windowBounds();
  assert.ok(moved[0] > initial[0] && moved[1] > initial[1], JSON.stringify({initial, moved}));

  assert.equal((await desktopApp.byKey('NoteText', {windowId}).read()).value, 'In a desktop window');
  assert.deepEqual(errors, []);
  console.log('PASS: the app opens in a movable desktop window and preserves state when moved');

  await page.route('**/*_bg.wasm', async route => {
    await page.setViewportSize({width: 1060, height: 760});
    await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
    await route.continue();
  }, {times: 1});
  await page.goto(rawWasm);
  const directApp = new VirtualDesktopPage(page);
  await directApp.ready();
  const surface = await directApp.surface().boundingBox();
  assert.deepEqual((await directApp.snapshot()).bounds.slice(2), [surface.width, surface.height],
    'the first frame uses the latest viewport size');
  await page.locator('#dock button[data-app-id="@0"]').waitFor();
  assert.equal((await directApp.byKey('NoteText').read()).value, '');
  await directApp.byKey('NoteText').fill('Browser-only draft');
  const isolatedPage = await browser.newPage();
  try {
    await isolatedPage.goto(rawWasm);
    const isolated = new VirtualDesktopPage(isolatedPage);
    await isolated.ready();
    await isolated.waitForSnapshot(state => state.controls.some(control =>
      control.role === 'MultilineTextInput' && control.value === ''));
  } finally {
    await isolatedPage.close();
  }
  assert.deepEqual(errors, []);

  const notStarted = await context.newPage();
  await notStarted.setContent('<canvas id="canvas"></canvas>');
  notStarted.setDefaultTimeout(250);
  const unavailable = new VirtualDesktopPage(notStarted);
  await assert.rejects(unavailable.ready(), /did not produce its first frame/);
  await assert.rejects(unavailable.snapshot(), /Call ready\(\) before reading controls/);
  await notStarted.evaluate(() => { window.requestAnimationFrame = () => 0; });
  await assert.rejects(unavailable.settle(), /animation frames did not advance/);
  await notStarted.close();

  // The Rust constructor combines results from an inline and a nested file-based JS module.
  const modulePage = await context.newPage();
  modulePage.setDefaultTimeout(5000);
  await modulePage.goto(cliFailure);
  const failedApp = new VirtualDesktopPage(modulePage);
  await assert.rejects(failedApp.ready(), /Virtual Desktop startup failed:.*fixture constructor failed/);
  assert.match(await modulePage.locator('#notice').textContent(), /fixture constructor failed/);
  console.log('PASS: CLI serves inline and nested JS modules at their generated paths without a temp directory');

  const published = new VirtualDesktopPage(page);
  await page.goto(`${staticOrigin}${prefix}raw/`);
  await published.ready();
  assert.equal((await published.byKey('NoteText').read()).value, '');
  const notice = page.locator('#app-links a[href="./links/draft.txt"]');
  assert.equal(await notice.getAttribute('href'), './links/draft.txt');
  assert.equal(await notice.evaluate(async link => (await fetch(link.href)).text()), 'Edited live draft');
  await published.byKey('NoteText').fill('Temporary');
  await published.reset();
  assert.equal((await published.byKey('NoteText').read()).value, '');
  await modulePage.goto(`${staticOrigin}${prefix}modules/`);
  await assert.rejects(failedApp.ready(), /Virtual Desktop startup failed:.*fixture constructor failed/);
  // Retrying a failed constructor must not see a stale bridge or runner.
  const failure = await modulePage.evaluate(async () => {
    try { await (await import('./virtual_desktop_startup_failure.js')).start(); }
    catch (error) { return {error: String(error), bridge: typeof window.idea2crateVirtualDesktop}; }
  });
  assert.match(failure.error, /fixture constructor failed/);
  assert.equal(failure.bridge, 'undefined');
  console.log('PASS: raw WASM and bundle exports launch under a URL prefix and load nested JS dependencies');

  console.log('PASS: packaged and raw WASM launchers, App logic, duplicate startup, page lifecycle, constructor failure, error display and restart');
} finally {
  await context.close();
  await browser.close();
}
