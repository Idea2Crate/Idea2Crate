import assert from 'node:assert/strict';
import {execFileSync, spawn} from 'node:child_process';
import {once} from 'node:events';
import {mkdtemp, readFile, rm, writeFile} from 'node:fs/promises';
import {createServer} from 'node:http';
import {tmpdir} from 'node:os';
import {extname, join, resolve, sep} from 'node:path';
import {chromium} from 'playwright-core';
import {VirtualDesktopPage} from '../../crates/idea2crate-virtual-desktop/src/platform/browser/assets/client.mjs';

const [cli, wasm] = process.argv.slice(2).map(path => resolve(path));
assert.ok(cli && wasm, 'Provide i2app and Notes WASM built with i2app cargo-config');
const directory = await mkdtemp(join(tmpdir(), 'i2app-stdlib-'));
const servers = [];
let browser;
let staticServer;

async function run(input, ...args) {
  const server = spawn(cli, ['run', input, '-p', '0', ...args], {stdio: ['ignore', 'pipe', 'inherit']});
  servers.push([server, once(server, 'close')]);
  const url = await new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(Error('i2app startup timed out')), 20_000);
    let output = '';
    server.stdout.on('data', bytes => {
      output += bytes;
      const match = output.match(/\((http:\/\/127\.0\.0\.1:\d+\/)\)/);
      if (match) { clearTimeout(timer); resolve(match[1]); }
    });
    server.once('error', error => { clearTimeout(timer); reject(error); });
    server.once('close', code => { clearTimeout(timer); reject(Error(`i2app exited with ${code}`)); });
  });
  const {development: [app]} = await (await fetch(new URL('catalog.json', url))).json();
  return {desktopUrl: url, appUrl: new URL(app.url, url)};
}

async function checkDraft(page, url, original, {slowRead = false} = {}) {
  const reads = [];
  const stalled = Promise.withResolvers();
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
    const title = app.control('MultilineTextInput', 'Note text');
    const open = app.control('Button', 'Reopen saved');
    await waitForControl(app, 'Button', 'Reopen saved');
    assert.deepEqual(reads, [], 'startup and metadata checks only read the manifest');
    const notice = page.locator('#slow-reads');
    if (slowRead) {
      await page.route('**/files/notes/draft.txt', async route => {
        await stalled.promise;
        await route.continue();
      }, {times: 1});
    }
    await open.click();
    if (slowRead) {
      await notice.waitFor();
      const frame = await app.frame.frameElement();
      assert.ok((await notice.innerText()).includes(await frame.getAttribute('title')));
      stalled.resolve();
    }
    await waitForControl(app, 'MultilineTextInput', 'Note text', original);
    if (slowRead) await notice.waitFor({state: 'hidden'});
    assert.equal((await title.read()).value, original);
    assert.deepEqual(reads, [`bytes=0-${Buffer.byteLength(original) - 1}`]);
    await title.fill('Written by std::fs');
    await app.control('Button', 'Save').click();
    await waitForControl(app, 'Label', 'Saved');
    await title.fill('Discard this');
    await open.click();
    await waitForControl(app, 'MultilineTextInput', 'Note text', 'Written by std::fs');
    assert.equal((await title.read()).value, 'Written by std::fs');
    assert.equal(reads.length, 1, 'overwrite and reopen use the browser copy');
    return app;
  } finally {
    stalled.resolve();
    page.off('request', record);
  }
}

async function waitForControl(app, role, label, value) {
  await app.frame.waitForFunction(([role, label, value]) => window.idea2crateVirtualDesktop.snapshot()
    .controls.some(control => control.role === role && control.label === label && !control.disabled
      && (value === null || control.value === value)), [role, label, value ?? null]);
  await app.settle();
}

async function checkFileDialog(app) {
  const note = app.control('MultilineTextInput', 'Note text');
  await app.control('Button', 'Open…').click();
  await waitForControl(app, 'Button', 'draft.txt');
  await app.control('Button', 'draft.txt').click();
  await app.control('Button', 'Open file').click();
  await waitForControl(app, 'MultilineTextInput', 'Note text', 'Written by std::fs');
  assert.equal((await note.read()).value, 'Written by std::fs');

  await note.fill('New note');
  await app.page.keyboard.press('End');
  await app.page.keyboard.press('Enter');
  await app.page.keyboard.insertText('第二行');
  await app.settle();
  await app.control('Button', 'Save as…').click();
  await waitForControl(app, 'TextInput', 'File name');
  await app.control('TextInput', 'File name').fill('new.txt');
  await app.control('Button', 'Save file').click();
  await waitForControl(app, 'Label', 'Saved');
  await note.fill('Discard this');
  await app.control('Button', 'Open…').click();
  await waitForControl(app, 'Button', 'new.txt');
  await app.control('Button', 'new.txt').click();
  await app.control('Button', 'Open file').click();
  await waitForControl(app, 'MultilineTextInput', 'Note text', 'New note\n第二行');
  assert.equal((await note.read()).value, 'New note\n第二行');
}

async function serveSites(sites) {
  const types = {
    '.html': 'text/html', '.js': 'text/javascript', '.mjs': 'text/javascript',
    '.wasm': 'application/wasm', '.json': 'application/json',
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
      response.writeHead(200, {'Content-Type': types[extname(path)] ?? 'application/octet-stream'}).end(file);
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
  await writeFile(packaged, 'Packaged draft');
  await writeFile(live, 'Live draft 你好');
  execFileSync(cli, ['pack', wasm, '-c', `${packaged}:notes/draft.txt`, '-o', bundle]);
  execFileSync(cli, ['export-site', bundle, '-o', site]);
  execFileSync(cli, ['export-site', wasm, '--name', 'Notes', '-c',
    `${packaged}:notes/draft.txt`, '-o', publicSite]);
  browser = await chromium.launch({headless: true,
    ...(process.env.CHROMIUM_EXECUTABLE ? {executablePath: process.env.CHROMIUM_EXECUTABLE} : {})});
  const page = await browser.newPage({locale: 'en-US'});
  const {desktopUrl, appUrl} = await run(wasm, '-m', `${live}:notes/draft.txt`);
  const mountedFile = new URL('files/notes/draft.txt', appUrl);
  await checkFileDialog(await checkDraft(page, desktopUrl, 'Live draft 你好', {slowRead: true}));
  const write = await fetch(mountedFile, {method: 'PUT', body: 'Must stay in the browser'});
  assert.equal(write.status, 405);
  const original = await fetch(mountedFile);
  assert.equal(original.status, 200);
  assert.equal(await original.text(), 'Live draft 你好');
  await checkDraft(page, desktopUrl, 'Live draft 你好');
  const packagedApp = await run(bundle, '-m', `${live}:notes/draft.txt`);
  await checkDraft(page, packagedApp.desktopUrl, 'Live draft 你好');
  const staticOrigin = await serveSites(new Map([['demo', site], ['public', publicSite]]));
  for (const prefix of ['demo/', 'public/']) {
    const url = new URL(prefix, staticOrigin);
    const response = await fetch(url);
    assert.equal(response.headers.has('cross-origin-opener-policy'), false);
    assert.equal(response.headers.has('cross-origin-embedder-policy'), false);
    await checkDraft(page, url.href, 'Packaged draft');
    assert.ok(await page.evaluate(() => crossOriginIsolated));
    assert.equal(await page.evaluate(async () => (await navigator.serviceWorker.ready).scope), url.href);
  }
  assert.equal(await readFile(packaged, 'utf8'), 'Packaged draft');
  assert.equal(await readFile(live, 'utf8'), 'Live draft 你好');
  console.log('PASS: Notes writes mounted files in memory, reload restores the originals, and the server rejects writes');
} finally {
  await browser?.close();
  if (staticServer) await new Promise(resolve => staticServer.close(resolve));
  for (const [server] of servers) server.kill();
  await Promise.all(servers.map(([, closed]) => closed));
  await rm(directory, {recursive: true, force: true});
}
