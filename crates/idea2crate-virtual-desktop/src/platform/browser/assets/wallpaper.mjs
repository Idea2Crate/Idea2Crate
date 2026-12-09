export function pickWallpaper() {
  return new Promise((resolve, reject) => {
    const input = document.createElement('input');
    input.type = 'file';
    input.accept = 'image/png,image/jpeg,image/webp';
    input.hidden = true;
    const dialog = document.createElement('dialog');
    dialog.setAttribute('aria-label', 'Choose wallpaper image');
    function finish() {
      input.remove();
      dialog.remove();
    }
    dialog.addEventListener('close', () => {
      finish();
      resolve(undefined);
    }, {once: true});
    input.addEventListener('cancel', () => {
      finish();
      resolve(undefined);
    }, {once: true});
    input.addEventListener('change', () => {
      const [file] = input.files;
      finish();
      if (!file) return resolve(undefined);
      if (file.size > 2 * 1024 * 1024) return reject(Error('Choose an image smaller than 2 MiB.'));
      const reader = new FileReader();
      reader.onerror = () => reject(Error('Could not read the image.'));
      reader.onload = () => resolve(reader.result);
      reader.readAsDataURL(file);
    }, {once: true});
    document.body.append(input);
    try {
      input.showPicker();
    } catch {
      // File pickers need a current user gesture in the desktop document.
      const choose = document.createElement('button');
      choose.textContent = 'Choose image';
      choose.onclick = () => input.click();
      const cancel = document.createElement('button');
      cancel.textContent = 'Cancel';
      cancel.onclick = () => dialog.close();
      const actions = document.createElement('div');
      actions.className = 'actions';
      actions.append(choose, cancel);
      dialog.append(actions);
      document.body.append(dialog);
      dialog.showModal();
    }
  });
}
