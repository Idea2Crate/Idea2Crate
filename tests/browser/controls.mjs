import assert from 'node:assert/strict';

// The first ready frame can still be measuring a new window, including after reset.
export async function waitForControl(app, key, value) {
  await app.waitForSnapshot(({controls}) => controls.some(control =>
    control.key === key && !control.disabled && (value === undefined || control.value === value)));
  return app.byKey(key);
}

export async function assertEmptyNote(app) {
  const editor = await waitForControl(app, 'NoteText');
  const note = await editor.read();
  assert.equal(note.role, 'MultilineTextInput');
  assert.equal(note.value, '');
}

export async function openSecondNote(page, notes, rootId, hint) {
  await notes.byKey('New', {windowId: rootId}).click();
  const secondOpen = await notes.waitForSnapshot((state, rootId) =>
    state.controls.some(control => control.key === 'NoteText' && control.window !== rootId), rootId);
  const {window: secondId} = secondOpen.controls.find(control => control.key === 'NoteText' && control.window !== rootId);
  const second = notes.byKey('NoteText', {windowId: secondId});
  assert.equal((await second.read()).value, '');
  const {bounds: [left, top, right, bottom]} = await notes.byKey('New', {windowId: secondId}).read();
  const surface = await notes.surface().boundingBox();
  const scale = secondOpen.zoom_factor;
  await page.mouse.move(surface.x + (left + right) / 2 * scale, surface.y + (top + bottom) / 2 * scale);
  const hovered = await notes.waitForSnapshot((state, label) =>
    state.controls.some(c => c.label === label && c.window === null), hint);
  assert.deepEqual(hovered.windows.map(w => w.id), secondOpen.windows.map(w => w.id));
  await page.mouse.move(surface.x + 1, surface.y + 1);
  await notes.waitForSnapshot((state, label) => !state.controls.some(c => c.label === label), hint);
  return {second, secondId};
}
