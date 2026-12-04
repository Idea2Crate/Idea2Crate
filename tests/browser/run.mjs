import assert from 'node:assert/strict';
import {execFileSync, spawn, spawnSync} from 'node:child_process';
import {once} from 'node:events';
import {copyFile, cp, link, mkdir, mkdtemp, readFile, readdir, rename, rm, symlink, writeFile} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {basename, join} from 'node:path';
import {fileURLToPath} from 'node:url';

const target = fileURLToPath(new URL('../../target/', import.meta.url));
const empty = await mkdtemp(join(tmpdir(), 'virtual-desktop-test-'));
const servers = [];

function startServer(executable, args, options) {
  const app = spawn(executable, ['run', ...args], {...options, stdio: ['ignore', 'pipe', 'pipe']});
  const closed = new Promise(resolve => app.once('close', resolve));
  servers.push({app, closed});
  let diagnostics = '';
  app.stderr.on('data', data => { diagnostics += data; });
  return new Promise((resolve, reject) => {
    let output = '';
    const timeout = setTimeout(() => reject(Error(`Server failed to start: ${diagnostics}`)), 60000);
    app.once('error', error => { clearTimeout(timeout); reject(error); });
    app.once('close', code => { clearTimeout(timeout); reject(Error(`Server exited (${code}): ${diagnostics}`)); });
    app.stdout.on('data', data => {
      output += data;
      const url = output.match(/^Serving HTTP on (?:127\.0\.0\.1|::1?) port \d+ \((http:\/\/(?:127\.0\.0\.1|\[::1\]):\d+\/)\) \.\.\.$/m)?.[1];
      if (url) { clearTimeout(timeout); resolve(url); }
    });
  });
}

async function startApp(url) {
  const {development: [appInfo]} = await (await fetch(new URL('catalog.json', url))).json();
  return startGuest(url, `api/start-development/${appInfo.app_id}`);
}

async function startGuest(url, entry, body) {
  const origin = new URL(url).origin;
  const post = (path, body) => fetch(new URL(path, url), {method: 'POST', headers: {origin}, body});
  const response = await post(entry, body);
  assert.ok(response.ok);
  const app = await response.json();
  return {
    url: app.url,
    stop: async () => assert.equal((await post(`api/stop/${app.id}`)).status, 204),
  };
}

try {
  const command = join(target, 'release/i2app');
  const compiled = join(target, 'wasm32-unknown-unknown/release');
  // Only the bundles are copied. Runtime has no build tools or writable temp directory.
  const noTemp = join(empty, 'no-temp-directory');
  const options = {cwd: empty, env: {...process.env, PATH: '', TMPDIR: noTemp, TEMP: noTemp, TMP: noTemp}};
  const rawWasm = join(empty, 'notes.v1.wasm');
  const notesStem = 'virtual-desktop-notes';
  const notesWasm = join(compiled, `${notesStem}.wasm`);
  const notesBundle = join(empty, 'notes.i2app');
  const failureBundle = join(empty, 'failure.i2app');
  await copyFile(notesWasm, rawWasm);
  const seeds = join(empty, process.platform === 'win32' ? 'notes fixture' : 'notes: fixture');
  await mkdir(seeds);
  const draftFile = join(seeds, 'draft.txt');
  await writeFile(draftFile, 'Bundled draft');
  await writeFile(join(seeds, 'keep.txt'), 'Bundled sibling');
  await writeFile(join(seeds, 'replaced.txt'), 'Bundled file');
  await mkdir(join(seeds, 'replaced'));
  await writeFile(join(seeds, 'replaced', 'nested.txt'), 'Bundled child');
  await writeFile(join(seeds, '.hidden'), 'Hidden file');
  execFileSync(command, ['pack', notesWasm, '--copy', `${seeds}:notes`, '-o', notesBundle]);
  execFileSync(command, ['pack', join(compiled, 'virtual_desktop_startup_failure.wasm'), '-o', failureBundle]);
  const originalNotes = await readFile(notesBundle);
  const overlay = [
    `${draftFile}:notes/draft.txt`,
    `${draftFile}:notes/replaced`,
    `${draftFile}:notes/replaced.txt/new.txt`,
  ];
  const mounts = overlay.flatMap(source => ['-m', source]);
  const [notesUrl, failureUrl, rawWasmUrl, overlayUrl] = await Promise.all([
    startServer(command, [notesBundle, '--port=0', '--bind', '::1'], options),
    startServer(command, [failureBundle], options),
    startServer(command, ['-p', '0', rawWasm, '--bind=localhost',
      '-m', `${draftFile}:notes/draft.txt`, '--mount', `${seeds}:copied notes`], {cwd: empty}),
    startServer(command, [notesBundle, '-p', '0', ...mounts], options),
  ]);
  const [notes, rawApp, overlaid] = await Promise.all([notesUrl, rawWasmUrl, overlayUrl].map(startApp));
  await writeFile(draftFile, 'Edited live draft');
  assert.equal(await (await fetch(new URL('files/notes/draft.txt', notes.url))).text(), 'Bundled draft');
  assert.equal(await (await fetch(new URL('files/notes/draft.txt', rawApp.url))).text(), 'Edited live draft');
  const slice = await fetch(new URL('files/notes/draft.txt', rawApp.url), {headers: {Range: 'bytes=7-10'}});
  assert.equal(slice.status, 206);
  assert.equal(slice.headers.get('content-range'), 'bytes 7-10/17');
  assert.equal(await slice.text(), 'live');
  const suffix = await fetch(new URL('files/notes/draft.txt', notes.url), {headers: {Range: 'bytes=-5'}});
  assert.equal(suffix.status, 206);
  assert.equal(await suffix.text(), 'draft');
  const outside = await fetch(new URL('files/notes/draft.txt', notes.url), {headers: {Range: 'bytes=99-'}});
  assert.equal(outside.status, 416);
  assert.equal(outside.headers.get('content-range'), 'bytes */13');
  assert.equal(await (await fetch(new URL('files/copied%20notes/draft.txt', rawApp.url))).text(), 'Edited live draft');
  assert.equal((await fetch(new URL('files/notes/.hidden', notes.url))).status, 404);
  assert.equal((await fetch(new URL('files/copied%20notes/.hidden', rawApp.url))).status, 404);
  for (const path of ['draft.txt', 'replaced', 'replaced.txt/new.txt']) {
    assert.equal(await (await fetch(new URL(`files/notes/${path}`, overlaid.url))).text(), 'Edited live draft');
  }
  assert.equal(await (await fetch(new URL('files/notes/keep.txt', overlaid.url))).text(), 'Bundled sibling');
  for (const path of ['replaced/nested.txt', 'replaced.txt']) {
    assert.equal((await fetch(new URL(`files/notes/${path}`, overlaid.url))).status, 404);
  }
  const outsideMount = join(empty, 'unmounted.txt');
  await writeFile(outsideMount, 'Outside the mounted directory');
  assert.equal((await fetch(new URL('files/copied%20notes/%2e%2e%2fversion.json', rawApp.url))).status, 404);
  const replacedSource = join(seeds, 'replaced.txt');
  const savedSource = join(seeds, 'saved-source.txt');
  await rename(replacedSource, savedSource);
  await link(outsideMount, replacedSource);
  const replacedUrl = new URL('files/copied%20notes/replaced.txt', rawApp.url);
  assert.equal((await fetch(replacedUrl)).status, 404);
  if (process.platform !== 'win32') {
    await rm(replacedSource);
    await symlink(outsideMount, replacedSource);
    assert.equal((await fetch(replacedUrl)).status, 404);
  }
  await rm(replacedSource);
  await rename(savedSource, replacedSource);
  assert.equal(await (await fetch(replacedUrl)).text(), 'Bundled file');
  // Slow downloads must not take up all capacity for independent clients.
  const paused = await Promise.all(Array.from({length: 6}, () =>
    fetch(new URL(`${notesStem}_bg.wasm`, notes.url), {signal: AbortSignal.timeout(5000)})));
  try {
    for (const download of paused) assert.equal(download.status, 200);
    const metadata = await fetch(new URL('version.json', notes.url), {signal: AbortSignal.timeout(2500)});
    assert.equal(metadata.status, 200);
    assert.equal((await metadata.json()).entry, `${notesStem}.js`);
  } finally {
    await Promise.all(paused.map(download => download.body.cancel()));
  }
  const staticRoot = join(empty, 'static');
  const rawSite = join(staticRoot, 'raw');
  execFileSync(command, ['export-site', rawWasm, '--name', 'Notes & tools',
    '--link', 'Demo notice|说明', draftFile, '-c', `${draftFile}:notes/draft.txt`,
    '-o', rawSite], {cwd: empty});
  const site = join(empty, 'built-site');
  await cp(join(rawSite, 'site'), site, {recursive: true});
  const binaryAsset = Uint8Array.of(0, 128, 255);
  await writeFile(join(site, 'data.bin'), binaryAsset);
  const siteBundle = join(empty, 'site.i2app');
  execFileSync(command, ['pack', '--site', site, '-o', siteBundle]);
  for (const [app, bundle] of [['notes', notesBundle], ['modules', failureBundle], ['site', siteBundle]]) {
    execFileSync(command, ['export-site', bundle, '-o', join(staticRoot, app)], options);
  }
  assert.equal(await readFile(join(staticRoot, 'notes/files/notes/draft.txt'), 'utf8'), 'Bundled draft');
  assert.equal(await readFile(join(staticRoot, 'raw/files/notes/draft.txt'), 'utf8'), 'Edited live draft');
  const overlaidSite = join(staticRoot, 'overlaid');
  execFileSync(command, ['export-site', notesBundle, ...overlay.flatMap(source => ['-c', source]),
    '-o', overlaidSite], options);
  for (const path of ['draft.txt', 'replaced', 'replaced.txt/new.txt']) {
    assert.equal(await readFile(join(overlaidSite, 'files/notes', path), 'utf8'), 'Edited live draft');
  }
  assert.equal(await readFile(join(overlaidSite, 'files/notes/keep.txt'), 'utf8'), 'Bundled sibling');
  assert.deepEqual(await readFile(notesBundle), originalNotes);
  for (const app of ['notes', 'raw', 'site']) {
    assert.equal((await readFile(join(staticRoot, app, '.nojekyll'))).length, 0);
  }
  const exported = join(empty, 'exported-site');
  await mkdir(exported);
  execFileSync(command, ['export-site', site, '--no-service-worker', '-o', exported]);
  assert.deepEqual(new Uint8Array(await readFile(join(exported, 'site/data.bin'))), binaryAsset);
  const occupied = spawnSync(command, ['export-site', site, '-o', exported], {encoding: 'utf8'});
  assert.equal(occupied.status, 1, 'static export must preserve an existing site');
  assert.match(occupied.stderr, /output directory must be empty/);
  assert.deepEqual(new Uint8Array(await readFile(join(exported, 'site/data.bin'))), binaryAsset);
  if (process.platform !== 'win32') {
    const unrelated = join(empty, 'unrelated-directory');
    const alias = join(empty, 'linked-output');
    await mkdir(unrelated);
    await symlink(unrelated, alias, 'dir');
    const linked = spawnSync(command, ['export-site', site, '-o', alias], {encoding: 'utf8'});
    assert.equal(linked.status, 1, 'static export must reject a linked output directory');
    assert.deepEqual(await readdir(unrelated), []);
  }
  const original = await readFile(siteBundle);
  const incompatibleWasm = join(empty, 'incompatible.wasm');
  await writeFile(incompatibleWasm, Buffer.of(0, 97, 115, 109, 1, 0, 0, 0));
  const incompatible = spawnSync(command, ['pack', incompatibleWasm, '-o', siteBundle], {encoding: 'utf8'});
  assert.equal(incompatible.status, 1, 'a WASM module without a web app entry must be rejected');
  assert.match(incompatible.stderr, /wasm32-unknown-unknown/);
  assert.deepEqual(await readFile(siteBundle), original);
  const entry = join(site, 'index.html');
  const savedEntry = join(site, 'index.saved.html');
  await rename(entry, savedEntry);
  const missing = spawnSync(command, ['pack', '--site', site, '-o', siteBundle], {encoding: 'utf8'});
  assert.equal(missing.status, 1);
  assert.match(missing.stderr, /site directory must contain index\.html/);
  assert.deepEqual(await readFile(siteBundle), original);
  await rename(savedEntry, entry);
  const appDir = (await readdir(site)).find(name => name.startsWith('app-'));
  assert.ok(appDir, 'named export contains a versioned app directory');
  const pkg = join(site, appDir, 'pkg');
  await writeFile(join(pkg, 'notes_v1_bg.wasm'), '');
  for (const input of [[join(pkg, 'notes_v1.js')], ['--site', site]]) {
    const incomplete = spawnSync(command, ['pack', ...input, '-o', siteBundle], {encoding: 'utf8'});
    assert.equal(incomplete.status, 1, `pack ${input.join(' ')} must reject a broken WASM file`);
    assert.match(incomplete.stderr, /notes_v1_bg\.wasm has an invalid WebAssembly header/);
    assert.ok((await readFile(siteBundle)).equals(original), 'a failed repack preserves the previous bundle');
  }
  await rm(site, {recursive: true});
  const siteUrl = await startServer(command, [siteBundle], options);
  const client = new URL('../../crates/idea2crate-virtual-desktop/src/platform/browser/assets/client.mjs', import.meta.url);
  assert.deepEqual(await readFile(join(exported, 'client.mjs')), await readFile(client));
  assert.deepEqual(Buffer.from(await (await fetch(new URL('client.mjs', notesUrl))).arrayBuffer()),
    await readFile(client));
  for (const path of ['index.html', 'client.mjs', 'site/index.html']) {
    const response = await fetch(new URL(path, siteUrl));
    assert.equal(response.status, 200, path);
    const hostAsset = await readFile(join(exported, path));
    assert.deepEqual(Buffer.from(await response.arrayBuffer()), hostAsset, path);
    if (path !== 'index.html') {
      assert.deepEqual(await readFile(join(staticRoot, 'site', path)), hostAsset, path);
    }
  }
  const binary = await fetch(new URL('site/data.bin', siteUrl));
  assert.equal(binary.status, 200);
  assert.equal(binary.headers.get('content-type'), 'application/octet-stream');
  assert.deepEqual(new Uint8Array(await binary.arrayBuffer()), binaryAsset);
  assert.equal(new URL(rawWasmUrl).hostname, '127.0.0.1');
  assert.equal(new URL(notesUrl).hostname, '[::1]');
  for (const [origin, stem] of [[notes.url, notesStem], [rawApp.url, 'notes_v1']]) {
    for (const name of ['Cargo.toml', '../Cargo.toml', '.env', 'src/lib.rs']) {
      assert.equal((await fetch(new URL(name, origin))).status, 404);
    }
    const wasm = await fetch(new URL(`${stem}_bg.wasm`, origin), {method: 'HEAD'});
    assert.equal(wasm.headers.get('content-type'), 'application/wasm');
    const header = await fetch(new URL(`${stem}_bg.wasm`, origin), {headers: {Range: 'bytes=0-7'}});
    assert.equal(header.status, 206);
    assert.deepEqual(new Uint8Array(await header.arrayBuffer()), Uint8Array.of(0, 97, 115, 109, 1, 0, 0, 0));
    const metadata = await (await fetch(new URL('version.json', origin))).json();
    assert.equal(metadata.format_version, 1);
    assert.equal(metadata.entry, `${stem}.js`);
    assert.match(metadata.wasm_bindgen_version, /^\d+\.\d+\.\d+/);
    assert.equal((await fetch(origin, {method: 'POST'})).status, 405);
  }
  await Promise.all([notes, rawApp, overlaid].map(app => app.stop()));
  const env = {
    ...process.env,
    VIRTUAL_DESKTOP_URL: notesUrl,
    LAUNCHER_URL: notesUrl,
    CLI_FAILURE_URL: failureUrl,
    RAW_WASM_URL: rawWasmUrl,
    SITE_URL: siteUrl,
    STATIC_SITE_ROOT: staticRoot,
  };
  for (const script of ['parallel.mjs', 'launcher.mjs']) {
    const child = spawn(process.execPath, [fileURLToPath(new URL(script, import.meta.url))], {env, stdio: 'inherit'});
    const [code] = await once(child, 'exit');
    assert.equal(code, 0, `${script} failed`);
  }
  console.log('PASS: standalone bundles, version metadata, IPv4 and IPv6, and HTTP boundaries');

  const installable = [
    ['notes', 'Notes', notesWasm, 'examples/notes', []],
    ['settings', 'System Settings', join(compiled, 'virtual_desktop_system_settings.wasm'),
      'apps/system-settings', ['--desktop-settings']],
    ['app-manager', 'App Manager', join(compiled, 'app-manager.wasm'),
      'apps/desktop-tools', ['--desktop-settings']],
  ].map(([id, name, path, source, permissions]) => {
    const bundle = join(empty, `install-${id}.i2app`);
    const packagedFiles = id === 'notes' ? ['-c', `${seeds}:notes`] : [];
    const icon = id === 'app-manager' ? 'app-manager.png' : 'icon.png';
    execFileSync(command, ['pack', path, '--app-id', `org.idea2crate.${id}`, '--name', name,
      '--app-version', '0.1.0', '--icon', fileURLToPath(new URL(`../../${source}/${icon}`, import.meta.url)),
      ...permissions, ...packagedFiles, '-o', bundle]);
    return bundle;
  });
  const isolated = join(empty, 'i2app');
  await copyFile(command, isolated);
  const desktopUrl = await startServer(isolated, ['--port', '0'], options);
  const workspaceTest = fileURLToPath(new URL('workspace.mjs', import.meta.url));
  const defaultApps = join(empty, 'apps');
  await mkdir(defaultApps);
  const managerBundle = installable[2];
  await copyFile(managerBundle, join(defaultApps, basename(managerBundle)));
  const mixedUrl = await startServer(isolated, ['-p', '0', notesBundle, installable[1]], options);
  const catalog = async url => (await (await fetch(new URL('catalog.json', url))).json()).packages;
  const installedWithMount = await startServer(isolated, ['-p', '0', installable[0], ...mounts], options);
  assert.deepEqual((await catalog(installedWithMount)).map(app => app.name).sort(), ['App Manager', 'Notes']);
  const notesGuest = await startGuest(installedWithMount, 'api/start', await readFile(installable[0]));
  const unrelatedGuest = await startGuest(installedWithMount, 'api/start', await readFile(installable[1]));
  await writeFile(draftFile, 'Edited after starting the installable app');
  assert.equal(await (await fetch(new URL('files/notes/draft.txt', notesGuest.url))).text(),
    'Edited after starting the installable app');
  assert.equal(await (await fetch(new URL('files/notes/keep.txt', notesGuest.url))).text(), 'Bundled sibling');
  assert.equal((await fetch(new URL('files/notes/draft.txt', unrelatedGuest.url))).status, 404);
  assert.equal(await readFile(join(overlaidSite, 'files/notes/draft.txt'), 'utf8'), 'Edited live draft');
  await Promise.all([notesGuest.stop(), unrelatedGuest.stop()]);
  await assert.rejects(
    fetch(new URL('version.json', notesGuest.url), {signal: AbortSignal.timeout(2500)}),
    {name: 'TypeError'},
  );

  const explicit = await startServer(isolated, ['-p', '0', ...installable.slice(0, 2)], options);
  assert.deepEqual((await catalog(explicit)).map(app => [app.name, app.preinstalled]),
    [['App Manager', true], ['Notes', false], ['System Settings', false]]);

  for (const path of installable.slice(0, 2)) {
    await copyFile(path, join(defaultApps, basename(path)));
  }
  execFileSync(command, ['pack', notesWasm, '--app-id', 'dev.example.notes', '--name', 'Other Notes',
    '--app-version', '0.1.0', '-o', join(defaultApps, 'other-notes.i2app')]);
  const defaults = await startServer(isolated, ['--port=0', '--bind', '::'], options);
  assert.deepEqual((await catalog(defaults)).map(app => [app.name, app.preinstalled]),
    [['Other Notes', false], ['App Manager', true], ['Notes', true], ['System Settings', true]]);
  const installed = spawn(process.execPath,
    [workspaceTest, desktopUrl, ...installable.slice(0, 2), mixedUrl, defaults], {stdio: 'inherit'});
  const [desktopCode] = await once(installed, 'exit');
  assert.equal(desktopCode, 0, 'installable desktop browser test failed');
} finally {
  for (const {app} of servers) app.kill();
  await Promise.all(servers.map(({closed}) => closed));
  await rm(empty, {recursive: true, force: true});
}
