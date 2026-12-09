import assert from 'node:assert/strict';
import {chromium} from 'playwright-core';
import {VirtualDesktopPage} from '../../crates/idea2crate-virtual-desktop/src/platform/browser/assets/client.mjs';

const base = process.env.VIRTUAL_DESKTOP_URL;
assert.ok(base, 'Run npm test to start Notes');
const browser = await chromium.launch({headless: true,
  ...(process.env.CHROMIUM_EXECUTABLE ? {executablePath: process.env.CHROMIUM_EXECUTABLE} : {})});
const errors = [];

async function open(scale = 1, query = '') {
  const context = await browser.newContext({viewport: {width: 1280, height: 820}, deviceScaleFactor: scale,
    locale: 'en-US'});
  const page = await context.newPage();
  page.on('pageerror', error => errors.push(String(error)));
  await page.goto(new URL(query, base).href);
  const app = new VirtualDesktopPage(page);
  await app.ready();
  assert.equal(await app.page.evaluate(() => crossOriginIsolated), true,
    'the desktop can use shared memory');
  await app.settle();
  return app;
}

const noteText = app => app.control('MultilineTextInput', 'Note text');

try {
  const apps = await Promise.all([open(), open(), open(2)]);
  await Promise.all(apps.map(async (app, worker) => {
    const text = noteText(app);
    await text.fill(`worker-${worker}`);
    assert.equal((await text.read()).focused, true);
    await app.page.keyboard.press('ControlOrMeta+a');
    await app.page.keyboard.press('ControlOrMeta+x');
    await app.waitForSnapshot(state => state.clipboard_has_text && state.controls.some(
      control => control.label === 'Note text' && control.value === ''));
    assert.equal((await text.read()).value, '');
    assert.ok((await app.snapshot()).clipboard_has_text);
  }));

  await Promise.all(apps.map(async (app, worker) => {
    // A host may deliver a semantic paste alongside the real shortcut.
    await app.page.evaluate(() => {
      const pasteWithShortcut = event => {
        if (event.key.toLowerCase() !== 'v' || !(event.ctrlKey || event.metaKey)) return;
        document.removeEventListener('keydown', pasteWithShortcut, true);
        document.dispatchEvent(new ClipboardEvent('paste', {bubbles: true, cancelable: true}));
      };
      document.addEventListener('keydown', pasteWithShortcut, true);
    });
    await app.page.keyboard.press('ControlOrMeta+v');
    await app.waitForSnapshot(state => state.controls.some(
      control => control.label === 'Note text' && control.value === `worker-${worker}`));
    assert.equal((await noteText(app).read()).value, `worker-${worker}`);
  }));

  const resetting = apps[0];
  const previousGeneration = (await resetting.snapshot()).generation;
  const earlier = resetting.reset();
  await resetting.waitForSnapshot((state, previous) => state.ready && state.generation !== previous,
    previousGeneration);
  await Promise.all([earlier, resetting.reset()]);
  assert.equal((await resetting.snapshot()).generation, previousGeneration + 2);
  assert.equal((await noteText(resetting).read()).value, 'First note');
  assert.equal((await resetting.snapshot()).clipboard_has_text, true, 'reset leaves the page clipboard intact');
  assert.equal((await noteText(apps[1]).read()).value, 'worker-1');
  assert.equal((await noteText(apps[2]).read()).value, 'worker-2');

  const observed = await open(1, '?observe');
  assert.equal((await observed.snapshot()).clipboard_has_text, false);
  assert.equal((await observed.snapshot()).reset_supported, false);
  await assert.rejects(observed.reset(), /not enabled/);
  await noteText(observed).fill('observation-only');
  assert.equal((await noteText(observed).read()).value, 'observation-only');
  assert.deepEqual(errors, []);
  console.log('PASS: isolated text input and clipboard at 1x and 2x, concurrent reset, and observation mode');
} finally {
  await browser.close();
}
