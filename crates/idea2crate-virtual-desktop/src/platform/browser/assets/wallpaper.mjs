import {t} from './i18n.mjs';
export function pickWallpaper() {
  return new Promise((resolve, reject) => {
    const input = document.createElement('input');
    input.type = 'file';
    input.accept = 'image/png,image/jpeg,image/webp';
    input.hidden = true;
    const dialog = document.createElement('dialog');
    dialog.id = 'wallpaper-picker';
    dialog.setAttribute('aria-label', t('chooseWallpaper'));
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
      if (file.size > 2 * 1024 * 1024) return reject(Error(t('wallpaperSize')));
      const reader = new FileReader();
      reader.onerror = () => reject(Error(t('wallpaperRead')));
      reader.onload = () => resolve(reader.result);
      reader.readAsDataURL(file);
    }, {once: true});
    document.body.append(input);
    try {
      input.showPicker();
    } catch {
      // File pickers need a current user gesture in the desktop document.
      const choose = document.createElement('button');
      choose.id = 'wallpaper-picker-file';
      choose.textContent = t('chooseImage');
      choose.onclick = () => input.click();
      const cancel = document.createElement('button');
      cancel.textContent = t('cancel');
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
