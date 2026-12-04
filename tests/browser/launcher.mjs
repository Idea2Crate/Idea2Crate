import assert from 'node:assert/strict';
import {resolve, sep} from 'node:path';
import {chromium} from 'playwright-core';
import {VirtualDesktopPage} from '../../crates/idea2crate-virtual-desktop/src/platform/browser/assets/client.mjs';

const launcher = process.env.LAUNCHER_URL;
assert.ok(launcher, 'Run npm test to start the Notes app');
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
  await page.goto(launcher);
  const app = new VirtualDesktopPage(page);
  await app.ready();
  const notesFrame = app.frame;
  const entry = await notesFrame.evaluate(async () => {
    const metadata = await (await fetch('version.json')).json();
    return new URL(metadata.entry, document.baseURI).href;
  });
  assert.equal((await app.control('MultilineTextInput', 'Note text').read()).value, 'First note');
  await app.control('MultilineTextInput', 'Note text').fill('A reusable app');
  await app.control('Button', 'Save').click();
  await notesFrame.waitForFunction(() => window.idea2crateVirtualDesktop.snapshot().controls.some(c => c.label === 'Saved'));
  await app.control('MultilineTextInput', 'Note text').fill('Temporary');
  await app.control('Button', 'Reopen saved').click();
  assert.equal((await app.control('MultilineTextInput', 'Note text').read()).value, 'A reusable app');

  // A duplicate startup must preserve the currently running app.
  const duplicate = await notesFrame.evaluate(async entry => {
    try { await (await import(entry)).start(); }
    catch (error) { return String(error); }
  }, entry);
  assert.match(duplicate, /already has a Virtual Desktop bridge/);
  assert.equal((await app.control('MultilineTextInput', 'Note text').read()).value, 'A reusable app');

  // Browser history may retain a page; only a final pagehide unmounts it.
  await notesFrame.evaluate(() => window.dispatchEvent(new PageTransitionEvent('pagehide', {persisted: true})));
  assert.equal((await app.control('MultilineTextInput', 'Note text').read()).value, 'A reusable app');
  await notesFrame.evaluate(() => window.dispatchEvent(new PageTransitionEvent('pagehide')));
  assert.equal(await notesFrame.evaluate(() => typeof window.idea2crateVirtualDesktop), 'undefined');

  await notesFrame.evaluate(async entry => {
    const module = await import(entry);
    const previous = await module.start();
    previous.destroy();
    previous.destroy();
    const current = await module.start();
    previous.destroy();
    previous.free();
    current.free();
    const {mount} = await import('/launch.mjs');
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
  await notesFrame.waitForFunction(() => window.idea2crateVirtualDesktop.snapshot().controls.some(
    control => control.role === 'MultilineTextInput' && control.label === 'Note text' && control.value === 'First note'));
  await app.control('MultilineTextInput', 'Note text').fill('Restarted');
  await app.control('Button', 'Save').click();
  await notesFrame.waitForFunction(() => window.idea2crateVirtualDesktop.snapshot().controls.some(c => c.label === 'Saved'));
  await app.reset();
  assert.equal((await app.control('MultilineTextInput', 'Note text').read()).value, 'First note');

  assert.deepEqual(errors, []);

  await page.goto(new URL('?demo=notes', process.env.SITE_URL ?? launcher).href);
  const desktopApp = new VirtualDesktopPage(page);
  await desktopApp.ready();
  assert.equal(new URL(desktopApp.frame.url()).searchParams.get('demo'), 'notes');
  const title = await desktopApp.frame.evaluate(() =>
    document.querySelector('meta[name="application-name"]')?.content ?? document.title);
  const windowBounds = async name => (await desktopApp.snapshot()).windows.find(window => window.title === name)?.bounds;
  const initial = await windowBounds(title);
  assert.ok(initial, 'a normal AppCreator opens a real window on the desktop');
  assert.equal(await page.locator('section[aria-label="App window"]').count(), 0);
  await desktopApp.control('MultilineTextInput', 'Note text', {window: title}).fill('In a desktop window');

  const box = await desktopApp.frame.locator('#canvas').boundingBox();
  const [x, y] = [box.x + initial[0] + 75, box.y + initial[1] + 14];
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(x + 55, y + 25, {steps: 6});
  await page.mouse.up();
  await desktopApp.settle();
  const moved = await windowBounds(title);
  assert.ok(moved[0] > initial[0] && moved[1] > initial[1], JSON.stringify({initial, moved}));

  assert.equal((await desktopApp.control('MultilineTextInput', 'Note text', {window: title}).read()).value, 'In a desktop window');
  assert.deepEqual(errors, []);
  console.log('PASS: the static app opens in a movable window and preserves state when moved');

  await page.goto(rawWasm);
  const directApp = new VirtualDesktopPage(page);
  await directApp.ready();
  await page.getByRole('navigation', {name: 'Dock'}).getByRole('button', {name: 'notes.v1 in Dock'}).waitFor();
  assert.equal((await directApp.control('MultilineTextInput', 'Note text').read()).value, 'First note');
  await directApp.control('MultilineTextInput', 'Note text').fill('Browser-only draft');
  await directApp.control('Button', 'Save').click();
  const isolatedPage = await browser.newPage();
  try {
    await isolatedPage.goto(rawWasm);
    const isolated = new VirtualDesktopPage(isolatedPage);
    await isolated.ready();
    assert.equal((await isolated.control('MultilineTextInput', 'Note text').read()).value, 'First note');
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

  // Serve only files written by export-site, under a project URL prefix.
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
  const published = new VirtualDesktopPage(page);
  await published.ready();
  await published.control('MultilineTextInput', 'Note text').fill('Published without a server');
  await published.control('Button', 'Save').click();
  await published.frame.waitForFunction(() => window.idea2crateVirtualDesktop.snapshot().controls.some(
    c => c.label === 'Saved',
  ));
  await page.goto(`${staticOrigin}${prefix}raw/`);
  await published.ready();
  assert.equal((await published.control('MultilineTextInput', 'Note text').read()).value, 'First note');
  assert.equal(await published.frame.locator('meta[name="application-name"]').getAttribute('content'),
    'Notes & tools');
  const notice = published.frame.getByRole('link', {name: 'Demo notice'});
  assert.equal(await notice.getAttribute('href'), './draft.txt');
  assert.equal(await notice.evaluate(async link => (await fetch(link.href)).text()), 'Edited live draft');
  await published.control('MultilineTextInput', 'Note text').fill('Temporary');
  await published.reset();
  assert.equal((await published.control('MultilineTextInput', 'Note text').read()).value, 'First note');
  await modulePage.goto(`${staticOrigin}${prefix}modules/`);
  await assert.rejects(failedApp.ready(), /Virtual Desktop startup failed:.*fixture constructor failed/);
  await failedApp.frame.locator('#status').evaluate(status => status.removeAttribute('data-startup-error'));
  await assert.rejects(failedApp.ready(), /Virtual Desktop startup failed:.*fixture constructor failed/);
  // Retrying a failed constructor must not see a stale bridge or runner.
  const failure = await failedApp.frame.evaluate(async () => {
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
