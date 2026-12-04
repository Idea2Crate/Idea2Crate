export function pickWallpaper() {
  return new Promise((resolve, reject) => {
    const input = document.createElement('input');
    input.type = 'file';
    input.accept = 'image/png,image/jpeg,image/webp';
    input.hidden = true;
    input.addEventListener('cancel', () => {
      input.remove();
      resolve(undefined);
    }, {once: true});
    input.addEventListener('change', () => {
      const [file] = input.files;
      input.remove();
      if (!file) return resolve(undefined);
      if (file.size > 2 * 1024 * 1024) return reject('Choose an image smaller than 2 MiB.');
      const reader = new FileReader();
      reader.onerror = () => reject('Could not read the image.');
      reader.onload = () => resolve(reader.result);
      reader.readAsDataURL(file);
    }, {once: true});
    document.body.append(input);
    input.click();
  });
}
