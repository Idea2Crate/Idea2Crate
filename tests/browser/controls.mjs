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
