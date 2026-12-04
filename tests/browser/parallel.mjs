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
  assert.equal(await app.frame.evaluate(() => crossOriginIsolated), true,
    'the application frame can use shared memory');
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
    await app.settle();
    assert.equal((await text.read()).value, '');
    assert.ok((await app.snapshot()).clipboard_has_text);
  }));

  await Promise.all(apps.map(async (app, worker) => {
    // A host may deliver a semantic paste alongside the real shortcut.
    await app.frame.evaluate(() => {
      const pasteWithShortcut = event => {
        if (event.key.toLowerCase() !== 'v' || !(event.ctrlKey || event.metaKey)) return;
        document.removeEventListener('keydown', pasteWithShortcut, true);
        document.dispatchEvent(new ClipboardEvent('paste', {bubbles: true, cancelable: true}));
      };
      document.addEventListener('keydown', pasteWithShortcut, true);
    });
    await app.page.keyboard.press('ControlOrMeta+v');
    await app.settle();
    assert.equal((await noteText(app).read()).value, `worker-${worker}`);
  }));

  const resetting = apps[0];
  const previousGeneration = (await resetting.snapshot()).generation;
  const waiting = Promise.withResolvers();
  const resume = Promise.withResolvers();
  const delayed = new VirtualDesktopPage(resetting.page, {frame: {
    evaluate: (...args) => resetting.frame.evaluate(...args),
    waitForFunction: async (condition, generation) => {
      waiting.resolve();
      await resume.promise;
      return resetting.frame.waitForFunction(condition, generation, {timeout: 2500});
    },
  }});
  const earlier = delayed.reset();
  await waiting.promise;
  await resetting.frame.waitForFunction(previous => {
    const state = window.idea2crateVirtualDesktop.snapshot();
    return state.ready && state.generation !== previous;
  }, previousGeneration);
  await resetting.reset();
  assert.equal((await resetting.snapshot()).generation, previousGeneration + 2);
  resume.resolve();
  await earlier;
  assert.equal((await noteText(resetting).read()).value, 'First note');
  assert.equal((await resetting.snapshot()).clipboard_has_text, false);
  assert.equal((await noteText(apps[1]).read()).value, 'worker-1');
  assert.equal((await noteText(apps[2]).read()).value, 'worker-2');

  const observed = await open(1, '?observe');
  assert.equal((await observed.snapshot()).reset_supported, false);
  await assert.rejects(observed.reset(), /not enabled/);
  await noteText(observed).fill('observation-only');
  assert.equal((await noteText(observed).read()).value, 'observation-only');
  assert.deepEqual(errors, []);
  console.log('PASS: isolated text input and clipboard at 1x and 2x, concurrent reset, and observation mode');
} finally {
  await browser.close();
}
