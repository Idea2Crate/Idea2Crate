import assert from 'node:assert/strict';
import {execFileSync} from 'node:child_process';
import {once} from 'node:events';
import {mkdtemp, readFile, rm, writeFile} from 'node:fs/promises';
import {createServer} from 'node:http';
import {tmpdir} from 'node:os';
import {extname, join, resolve, sep} from 'node:path';
import {chromium} from 'playwright-core';
import {VirtualDesktopPage} from '../../crates/idea2crate-virtual-desktop/src/platform/browser/assets/client.mjs';
import {waitForControl} from './controls.mjs';
import {testServers} from './servers.mjs';

const [cli, wasm] = process.argv.slice(2).map(path => resolve(path));
assert.ok(cli && wasm, 'Provide i2app and Notes WASM built with i2app cargo-config');
const directory = await mkdtemp(join(tmpdir(), 'i2app-stdlib-'));
const servers = testServers();
let browser;
let staticServer;
let holdDraftRead;

async function run(input, ...args) {
  const url = await servers.start(cli, [input, '-p', '0', ...args]);
  const {development: [app]} = await (await fetch(new URL('catalog.json', url))).json();
  return {desktopUrl: url, appUrl: new URL(app.url, url)};
}

async function checkDraft(page, url, original, releaseRead) {
  const reads = [];
  function record(request) {
    if (new URL(request.url()).pathname.endsWith('/files/notes/draft.txt')) {
      reads.push(request.headers().range);
    }
  }
  page.on('request', record);
  try {
    await page.goto(url);
    const app = new VirtualDesktopPage(page);
    await app.ready();
    const title = app.byKey('NoteText');
    const open = app.byKey('Reopen');
    assert.deepEqual(reads, [], 'startup and metadata checks only read the manifest');
    await chooseDraft(app, 'draft.txt', true);
    if (releaseRead) {
      await app.waitForSnapshot(state => state.controls.some(control =>
        control.role === 'MultilineTextInput' && control.disabled));
      // The window corner animates its resize highlight on hover.
      await app.surface().hover();
      await app.settle();
      const {frame} = await app.snapshot();
      for (let sample = 0; sample < 5; sample++) await app.settle();
      assert.ok((await app.snapshot()).frame - frame <= 2,
        'an idle note does not keep repainting while the file read is pending');
      releaseRead();
    }
    await waitForControl(app, 'NoteText', original);
    assert.equal((await title.read()).value, original);
    assert.deepEqual(reads, [`bytes=0-${Buffer.byteLength(original) - 1}`]);
    await title.fill('Written by std::fs');
    await app.byKey('Save').click();
    await waitForControl(app, 'Saved');
    await title.fill('Discard this');
    await open.click();
    await waitForControl(app, 'NoteText', 'Written by std::fs');
    assert.equal((await title.read()).value, 'Written by std::fs');
    assert.equal(reads.length, 1, 'overwrite and reopen use the browser copy');
    return app;
  } finally {
    releaseRead?.();
    page.off('request', record);
  }
}

async function chooseDraft(app, file, fromRoot = false) {
  await (await waitForControl(app, 'OpenMore')).click();
  const folder = '/workspace/notes';
  const dialog = app.page.locator('#file-dialog');
  if (await dialog.count()) {
    const entries = dialog.locator('#file-entries');
    const submit = dialog.locator('#file-submit');
    if (fromRoot) {
      await entries.selectOption(folder);
      await submit.click();
    }
    await entries.selectOption(`${folder}/${file}`);
    await submit.click();
  } else {
    if (fromRoot) {
      await waitForControl(app, `entry:${folder}`);
      await app.byKey(`entry:${folder}`).click();
      await waitForControl(app, 'OpenFile');
      await app.byKey('OpenFile').click();
    }
    await waitForControl(app, `entry:${folder}/${file}`);
    await app.byKey(`entry:${folder}/${file}`).click();
    await waitForControl(app, 'OpenFile');
    await app.byKey('OpenFile').click();
  }
}

async function checkFileDialog(app) {
  const note = app.byKey('NoteText');
  // A reopen must replace an edit. The previous value can still be visible while the picker closes.
  await note.fill('Unsaved change');
  await chooseDraft(app, 'draft.txt');
  await waitForControl(app, 'NoteText', 'Written by std::fs');
  assert.equal((await note.read()).value, 'Written by std::fs');

  await note.fill('New note');
  await app.page.keyboard.press('End');
  await app.page.keyboard.press('Enter');
  await app.page.keyboard.insertText('第二行');
  await app.settle();
  await app.byKey('SaveAs').click();
  const picker = app.page.locator('#file-dialog');
  await picker.locator('#file-name').fill('new.txt');
  await picker.locator('#file-submit').click();
  await waitForControl(app, 'Saved');
  await note.fill('Discard this');
  await chooseDraft(app, 'new.txt');
  await waitForControl(app, 'NoteText', 'New note\n第二行');
  assert.equal((await note.read()).value, 'New note\n第二行');
}

async function serveSites(sites) {
  const types = {
    '.html': 'text/html', '.js': 'text/javascript', '.mjs': 'text/javascript',
    '.wasm': 'application/wasm', '.json': 'application/json', '.css': 'text/css', '.png': 'image/png',
  };
  staticServer = createServer(async (request, response) => {
    try {
      const [, prefix, ...parts] = decodeURIComponent(new URL(request.url, 'http://localhost').pathname).split('/');
      const root = sites.get(prefix);
      const path = root && resolve(root, parts.join('/') || 'index.html');
      if (!path?.startsWith(root + sep)) {
        response.writeHead(404).end();
        return;
      }
      const file = await readFile(path);
      if (prefix === 'demo' && parts.join('/') === 'files/notes/draft.txt') {
        await holdDraftRead;
      }
      response.writeHead(200, {
        'Content-Type': types[extname(path)] ?? 'application/octet-stream',
        'Cache-Control': 'max-age=600',
      }).end(file);
    } catch {
      response.writeHead(404).end();
    }
  });
  staticServer.listen(0, '127.0.0.1');
  await once(staticServer, 'listening');
  return new URL(`http://127.0.0.1:${staticServer.address().port}/`);
}

try {
  const packaged = join(directory, 'packaged.txt');
  const live = join(directory, 'live.txt');
  const bundle = join(directory, 'notes.i2app');
  const site = join(directory, 'site');
  const publicSite = join(directory, 'public');
  const desktop = join(directory, 'desktop');
  const extra = join(directory, 'extra.i2app');
  await writeFile(packaged, 'Packaged draft');
  await writeFile(live, 'Live draft 你好');
  execFileSync(cli, ['pack', wasm, '-c', `${packaged}:notes/draft.txt`, '-o', bundle]);
  execFileSync(cli, ['export-site', bundle, '-o', site]);
  execFileSync(cli, ['export-site', wasm, '--name', 'Notes', '-c',
    `${packaged}:notes/draft.txt`, '-o', publicSite]);
  execFileSync(cli, ['export-site', '--desktop', '--no-system-clipboard', bundle, '-o', desktop]);
  execFileSync(cli, ['pack', wasm, '--app-id', 'test.extra', '--name', 'Extra', '--app-version', '0.1.0', '-o', extra]);
  browser = await chromium.launch({headless: true,
    ...(process.env.CHROMIUM_EXECUTABLE ? {executablePath: process.env.CHROMIUM_EXECUTABLE} : {})});
  const page = await browser.newPage({locale: 'en-US'});
  const {desktopUrl, appUrl} = await run(wasm, '-m', `${live}:notes/draft.txt`);
  const mountedFile = new URL('files/notes/draft.txt', appUrl);
  await checkFileDialog(await checkDraft(page, desktopUrl, 'Live draft 你好'));
  const write = await fetch(mountedFile, {method: 'PUT', body: 'Must stay in the browser'});
  assert.equal(write.status, 405);
  const original = await fetch(mountedFile);
  assert.equal(original.status, 200);
  assert.equal(await original.text(), 'Live draft 你好');
  await checkDraft(page, desktopUrl, 'Live draft 你好');
  const packagedApp = await run(bundle, '-m', `${live}:notes/draft.txt`);
  await checkDraft(page, packagedApp.desktopUrl, 'Live draft 你好');
  const sites = new Map([['demo', site], ['public', publicSite], ['desktop', desktop]]);
  const staticOrigin = await serveSites(sites);
  for (const prefix of ['demo/', 'public/', 'desktop/']) {
    const url = new URL(prefix, staticOrigin);
    const response = await fetch(url);
    assert.equal(response.headers.has('cross-origin-opener-policy'), false);
    assert.equal(response.headers.has('cross-origin-embedder-policy'), false);
    if (prefix === 'demo/') {
      const {promise, resolve: releaseRead} = Promise.withResolvers();
      holdDraftRead = promise;
      await checkDraft(page, url.href, 'Packaged draft', releaseRead);
    } else {
      await checkDraft(page, url.href, 'Packaged draft');
    }
    assert.ok(await page.evaluate(() => crossOriginIsolated));
    assert.equal(await page.evaluate(async () => (await navigator.serviceWorker.ready).scope), url.href);
  }
  // Installing a package must not replace the worker that isolates this desktop.
  await page.locator('#package').setInputFiles(extra);
  await page.locator('#install-confirm').click();
  const icon = page.locator('#dock button[data-app-id="test.extra"]');
  await icon.click();
  const installed = new VirtualDesktopPage(page, {canvas: 'canvas[data-app-id="test.extra"]'});
  await installed.ready();
  await (await waitForControl(installed, 'NoteText')).fill('Temporary note');
  await page.reload();
  await page.locator('#desktop[data-ready]').waitFor();
  assert.equal(await icon.count(), 0);
  assert.ok(await page.evaluate(() => crossOriginIsolated));
  // Revisit a cached standalone demo after a desktop was deployed at the same URL.
  sites.set('demo', desktop);
  await page.goto(new URL('demo/', staticOrigin).href);
  await new VirtualDesktopPage(page).ready();
  assert.equal(await page.locator('#desktop canvas.app-surface').count(), 1);
  assert.equal(await readFile(packaged, 'utf8'), 'Packaged draft');
  assert.equal(await readFile(live, 'utf8'), 'Live draft 你好');
  console.log('PASS: Notes writes mounted files in memory, reload restores the originals, and the server rejects writes');
} finally {
  await browser?.close();
  if (staticServer) await new Promise(resolve => staticServer.close(resolve));
  await servers.close();
  await rm(directory, {recursive: true, force: true});
}
