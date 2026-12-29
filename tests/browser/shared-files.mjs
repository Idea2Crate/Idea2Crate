import assert from 'node:assert/strict';
import {chromium} from 'playwright-core';
import {VirtualDesktopPage} from '../../crates/idea2crate-virtual-desktop/src/platform/browser/assets/client.mjs';
import {openSecondNote, waitForControl} from './controls.mjs';

const appIds = {
  notes: 'org.idea2crate.notes',
  files: 'org.idea2crate.files',
  tasks: 'org.idea2crate.task-manager'
};

const [url, site] = process.argv.slice(2);
assert.ok(url, 'Provide the URL of the threaded desktop with --open notes');
const browser = await chromium.launch({headless: true,
  ...(process.env.CHROMIUM_EXECUTABLE ? {executablePath: process.env.CHROMIUM_EXECUTABLE} : {})});
const filename = 'shared-example.txt';
const contents = 'Only this desktop page can see this file.';

async function open(page, id) {
  await page.locator(`#dock button[data-app-id="${id}"]`).click();
  const app = new VirtualDesktopPage(page, {canvas: `canvas.app-surface[data-app-id="${id}"]`});
  await app.ready();
  await app.waitForSnapshot(state => state.windows.length > 0);
  return app;
}

async function stretch(page, app, points) {
  await app.settle();
  const {id, bounds} = (await app.snapshot()).windows[0];
  const canvas = await app.surface().boundingBox();
  const x = Math.floor(canvas.x + (bounds[0] + bounds[2]) / 2);
  const y = Math.floor(canvas.y + bounds[3]) - 2;
  await page.mouse.move(x, y);
  await page.waitForFunction(selector => getComputedStyle(document.querySelector(selector)).cursor === 'ns-resize',
    app.canvas, {timeout: 5000});
  await page.mouse.down();
  try {
    await app.settle();
    await page.mouse.move(x, y + points, {steps: 8});
    await app.waitForSnapshot((state, [id, height, change]) =>
      state.windows.some(window =>
        window.id === id && (window.bounds[3] - window.bounds[1] - height) * Math.sign(change)
        >= Math.abs(change) - 12),
    [id, bounds[3] - bounds[1], points], {timeout: 5000});
  } finally {
    await page.mouse.up();
  }
}

try {
  const context = await browser.newContext({locale: 'en-US', viewport: {width: 1240, height: 800}});
  const page = await context.newPage();
  const requests = [];
  page.on('request', request => requests.push(request.url()));
  await page.goto(site ?? url);
  if (site) {
    await page.locator('main img').evaluate(image => image.decode());
    const repo = 'https://github.com/Idea2Crate/Idea2Crate';
    const links = await page.locator('a').evaluateAll(anchors => anchors.map(a => a.href));
    assert.ok(links.includes(`${repo}/releases`), 'the download includes prereleases');
    await page.getByRole('link', {name: 'Rust 版本'}).click();
    const compatibility = page.locator('#rust table');
    await compatibility.waitFor();
    const sources = await compatibility.locator('a').evaluateAll(anchors => anchors.map(a => a.href));
    await page.getByRole('link', {name: /打开虚拟桌面/}).click();
    await page.waitForURL(url);
    const source = await page.locator(`#app-links a[href^="${repo}/tree/"]`).getAttribute('href');
    const revision = source.split('/').at(-1);
    assert.match(revision, /^[a-f0-9]{40}$/);
    if (process.env.GITHUB_SHA) assert.equal(revision, process.env.GITHUB_SHA);
    const version = await page.locator('#version').getAttribute('data-version');
    const notes = `${repo}/blob/${revision}/docs/releases/${version}`;
    assert.ok(sources.includes(`${repo}/blob/${revision}/rust-toolchain.toml`) &&
      sources.includes(`${notes}.md`), 'source builds and release kits have distinct Rust entries');
    assert.ok(links.includes(`${notes}.md`) && links.includes(`${notes}-security.md`),
      'both reports match the running desktop, even before the tag exists');
  }
  await page.locator(`canvas[data-app-id="${appIds.notes}"]`).waitFor();
  const startup = new VirtualDesktopPage(page, {canvas: '#canvas'});
  await startup.ready();
  await waitForControl(startup, 'NoteText');
  assert.equal(requests.filter(address => new URL(address).pathname.endsWith('.wasm')).length, 1,
    'only Notes loads before the user opens another application');
  await stretch(page, await open(page, appIds.tasks), 110);
  const notes = await open(page, appIds.notes);
  const {id: rootId} = (await notes.snapshot()).windows[0];
  const text = notes.byKey('NoteText', {windowId: rootId});
  const height = async () => {
    const {bounds} = await text.read();
    return bounds[3] - bounds[1];
  };
  const short = await height();
  await stretch(page, notes, 110);
  const tall = await height();
  assert.ok(tall > short + 85, 'the editor grows with its window');
  await stretch(page, notes, -60);
  assert.ok(await height() < tall - 40, 'the editor shrinks with its window');
  await text.fill(contents);
  assert.ok(!(await notes.snapshot()).controls.some(control => control.key === 'Save'));
  const picker = page.locator('#file-dialog');
  await notes.byKey('OpenMore').click();
  await picker.waitFor();
  // The DOM dialog can appear before the worker reports the disabled toolbar.
  await notes.waitForSnapshot(({controls}) => controls.some(c => c.key === 'SaveAs' && c.disabled));
  await page.keyboard.press('Escape');
  await picker.waitFor({state: 'hidden'});
  await (await waitForControl(notes, 'SaveAs')).click();
  await picker.locator('#file-name').fill(filename);
  await picker.locator('#file-submit').click();
  await waitForControl(notes, 'Saved');
  await notes.waitForSnapshot((state, [rootId, filename]) =>
    state.windows.some(window => window.id === rootId && window.title.startsWith(filename)), [rootId, filename]);
  const {second, secondId} = await openSecondNote(page, notes, rootId, 'Create a note in a new window');
  await second.fill('Separate document');
  const closeSecond = async () => {
    const {bounds: [, top, right]} = (await notes.snapshot()).windows.find(window => window.id === secondId);
    const canvas = await notes.surface().boundingBox();
    await page.mouse.click(canvas.x + right - 13, canvas.y + top + 13);
  };
  await closeSecond();
  await (await waitForControl(notes, 'Cancel')).click();
  await notes.waitForSnapshot(state => !state.controls.some(control => control.key === 'Discard'));
  assert.equal((await second.read()).value, 'Separate document');
  await closeSecond();
  await (await waitForControl(notes, 'Discard')).click();
  await notes.waitForSnapshot((state, id) => !state.windows.some(window => window.id === id), secondId);
  assert.equal((await text.read()).value, contents);
  await page.locator('#active-name').click();
  await page.locator('#close-app').click();
  await notes.surface().waitFor({state: 'detached'});

  const files = await open(page, appIds.files);
  assert.equal(new URL(await files.address()).origin, new URL(url).origin);
  await waitForControl(files, `entry:/workspace/${filename}`);
  await page.keyboard.press('ControlOrMeta+Shift+n');
  await files.waitForSnapshot(state => state.controls.some(c => c.key === 'FolderName' && c.focused));
  await page.keyboard.insertText('草稿');
  await waitForControl(files, 'FolderName', '草稿');
  await page.keyboard.press('Enter');
  await waitForControl(files, 'entry:/workspace/草稿');
  await (await waitForControl(files, 'Search')).fill('SHARED-');
  await files.waitForSnapshot(state => !state.controls.some(c => c.key === 'entry:/workspace/example.txt'));
  await page.keyboard.press('ArrowDown');
  await files.waitForSnapshot((state, path) => state.controls.some(c => c.key === path && c.checked),
    `entry:/workspace/${filename}`);
  await page.keyboard.press('Escape');
  await waitForControl(files, 'entry:/workspace/example.txt');
  await (await waitForControl(files, 'Open')).click();
  const editor = notes;
  await editor.ready();
  await editor.waitForSnapshot((state, contents) => state.controls.some(control => control.role === 'MultilineTextInput' && control.value === contents), contents);
  await editor.waitForSnapshot((state, filename) =>
    state.windows.some(window => window.title.startsWith(filename)), filename);
  assert.ok((await files.snapshot()).windows.length > 0);
  await open(page, appIds.files);
  const sample = await (await waitForControl(files, `entry:/workspace/${'example.txt'}`)).read();
  const {x, y} = await files.surface().boundingBox();
  const zoom = (await files.snapshot()).zoom_factor;
  const filePoint = [x + (sample.bounds[0] + sample.bounds[2]) / 2 * zoom,
    y + (sample.bounds[1] + sample.bounds[3]) / 2 * zoom];
  await page.mouse.move(...filePoint);
  await files.settle();
  await page.mouse.dblclick(...filePoint, {delay: 30});
  await editor.waitForSnapshot(state => state.controls.filter(control => control.key === 'NoteText').length === 2);
  assert.ok((await editor.snapshot()).controls.some(control => control.key === 'NoteText' && control.value === contents));
  assert.ok(requests.every(address => !address.includes(filename)), 'shared writes never go through HTTP');
  assert.ok(requests.every(address => !new URL(address).pathname.endsWith('.i2app')), 'catalog startup fetches metadata and icons only');

  async function expectEmpty(page) {
    const files = await open(page, appIds.files);
    await waitForControl(files, 'Refresh');
    assert.ok((await files.snapshot()).controls.every(control => control.key !== `entry:/workspace/${filename}`));
  }
  const otherPage = await context.newPage();
  await otherPage.goto(url);
  await expectEmpty(otherPage);
  await page.reload();
  await expectEmpty(page);
  console.log('PASS: desktop window resizing, independent Notes documents, and Files opening a shared file in Notes.');
} finally {
  await browser.close();
}
