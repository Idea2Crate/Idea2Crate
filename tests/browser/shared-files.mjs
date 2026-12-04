import assert from 'node:assert/strict';
import {chromium} from 'playwright-core';
import {VirtualDesktopPage} from '../../crates/idea2crate-virtual-desktop/src/platform/browser/assets/client.mjs';

const url = process.argv[2];
assert.ok(url, 'Provide the URL of i2app run with the threaded Notes and Files packages');
const browser = await chromium.launch({headless: true,
  ...(process.env.CHROMIUM_EXECUTABLE ? {executablePath: process.env.CHROMIUM_EXECUTABLE} : {})});
const filename = 'shared-example.txt';
const contents = 'Only this desktop page can see this file.';

async function open(page, name) {
  await page.getByRole('button', {name: name + ' in Dock', exact: true}).click();
  const guest = await page.locator(`iframe[title="${name}"]`).elementHandle();
  const app = new VirtualDesktopPage(page, {frame: await guest.contentFrame()});
  await app.ready();
  await page.waitForFunction(name => document.querySelector(`iframe[title="${name}"]`).style.clipPath.startsWith('path'), name);
  return app;
}

async function waitControl(app, role, label) {
  await app.frame.waitForFunction(([role, label]) => window.idea2crateVirtualDesktop.snapshot()
    .controls.some(control => control.role === role && control.label === label && !control.disabled), [role, label]);
  return app.control(role, label);
}

async function stretch(page, app, title, points) {
  await app.settle();
  const {bounds} = (await app.snapshot()).windows.find(window => window.title === title);
  const canvas = await app.frame.locator('canvas').boundingBox();
  const x = Math.floor(canvas.x + (bounds[0] + bounds[2]) / 2);
  const y = Math.floor(canvas.y + bounds[3]) - 2;
  await page.mouse.move(x, y);
  await app.frame.waitForFunction(() => getComputedStyle(document.querySelector('canvas')).cursor === 'ns-resize',
    null, {timeout: 5000});
  await page.mouse.down();
  try {
    await app.settle();
    await page.mouse.move(x, y + points, {steps: 8});
    await app.frame.waitForFunction(([title, height, change]) =>
      window.idea2crateVirtualDesktop.snapshot().windows.some(window =>
        window.title === title && (window.bounds[3] - window.bounds[1] - height) * Math.sign(change)
        >= Math.abs(change) - 12),
    [title, bounds[3] - bounds[1], points], {timeout: 5000});
  } finally {
    await page.mouse.up();
  }
}

try {
  const context = await browser.newContext({locale: 'en-US', viewport: {width: 1240, height: 800}});
  const page = await context.newPage();
  const requests = [];
  page.on('request', request => requests.push(request.url()));
  await page.goto(url);
  await stretch(page, await open(page, 'Task Manager'), 'Task Manager', 110);
  const notes = await open(page, 'Notes');
  const text = notes.control('MultilineTextInput', 'Note text', {window: 'Notes'});
  const height = async () => {
    const {bounds} = await text.read();
    return bounds[3] - bounds[1];
  };
  const short = await height();
  await stretch(page, notes, 'Notes', 110);
  const tall = await height();
  assert.ok(tall > short + 85, 'the editor grows with its window');
  await stretch(page, notes, 'Notes', -60);
  assert.ok(await height() < tall - 40, 'the editor shrinks with its window');
  await text.fill(contents);
  await notes.control('Button', 'Save as…').click();
  await (await waitControl(notes, 'TextInput', 'File name')).fill(filename);
  await (await waitControl(notes, 'Button', 'Save file')).click();
  await waitControl(notes, 'Label', 'Saved');
  await notes.control('Button', 'New', {window: 'Notes'}).click();
  const secondTitle = 'Untitled — Notes';
  await notes.frame.waitForFunction(title => window.idea2crateVirtualDesktop.snapshot().windows
    .some(window => window.title === title), secondTitle);
  const second = notes.control('MultilineTextInput', 'Note text', {window: secondTitle});
  assert.equal((await second.read()).value, '');
  await second.fill('Separate document');
  const closeSecond = notes.control('Button', 'Close window', {window: secondTitle});
  await closeSecond.click();
  await (await waitControl(notes, 'Button', 'Cancel')).click();
  assert.equal((await second.read()).value, 'Separate document');
  await closeSecond.click();
  await (await waitControl(notes, 'Button', 'Discard')).click();
  await notes.frame.waitForFunction(title => !window.idea2crateVirtualDesktop.snapshot().windows
    .some(window => window.title === title), secondTitle);
  assert.equal((await text.read()).value, contents);
  await page.locator('#active-name').click();
  await page.getByRole('button', {name: 'Close application', exact: true}).click();
  await page.locator('iframe[title="Notes"]').waitFor({state: 'detached'});

  const files = await open(page, 'Files');
  assert.notEqual(new URL(notes.frame.url()).origin, new URL(files.frame.url()).origin);
  await (await waitControl(files, 'Button', filename)).click();
  await (await waitControl(files, 'Button', 'Open')).click();
  const reopened = await page.locator('iframe[title="Notes"]').elementHandle();
  const editor = new VirtualDesktopPage(page, {frame: await reopened.contentFrame()});
  await editor.ready();
  await editor.frame.waitForFunction(contents => window.idea2crateVirtualDesktop.snapshot()
    .controls.some(control => control.role === 'MultilineTextInput' && control.value === contents), contents);
  assert.ok((await files.snapshot()).windows.some(window => window.title === 'Files'));
  await open(page, 'Files');
  const sample = await (await waitControl(files, 'Button', 'example.txt')).read();
  const {x, y} = await files.frame.locator('canvas').boundingBox();
  const zoom = (await files.snapshot()).zoom_factor;
  const filePoint = [x + (sample.bounds[0] + sample.bounds[2]) / 2 * zoom,
    y + (sample.bounds[1] + sample.bounds[3]) / 2 * zoom];
  await page.mouse.move(...filePoint);
  await files.settle();
  await page.mouse.dblclick(...filePoint, {delay: 30});
  const sampleTitle = 'example.txt — Notes';
  await editor.frame.waitForFunction(title => window.idea2crateVirtualDesktop.snapshot().windows
    .some(window => window.title === title), sampleTitle, {timeout: 5000});
  assert.equal((await editor.control('MultilineTextInput', 'Note text', {window: 'Notes'}).read()).value, contents);
  assert.ok(requests.every(address => !address.includes(filename)), 'shared writes never go through HTTP');
  assert.ok(requests.every(address => !new URL(address).pathname.endsWith('.i2app')), 'catalog startup fetches metadata and icons only');

  async function expectEmpty(page) {
    const files = await open(page, 'Files');
    await waitControl(files, 'Button', 'Refresh');
    assert.ok((await files.snapshot()).controls.every(control => control.label !== filename));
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
