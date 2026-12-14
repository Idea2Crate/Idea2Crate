// Each desktop document owns one clipboard. Access to the browser's clipboard is optional.
export class DesktopClipboard {
  #value = null;
  #connected = false;

  constructor(connected) {
    this.connected = connected;
  }

  get available() { return typeof navigator.clipboard?.writeText === 'function'; }
  get connected() { return this.#connected; }
  set connected(value) { this.#connected = value && this.available; }

  get observation() {
    return {
      clipboard_has_text: typeof this.#value === 'string',
      clipboard_image_size: this.#value?.pixels ? [this.#value.width, this.#value.height] : null,
    };
  }

  async write(value) {
    this.#value = value;
    if (!this.connected || value === null) return;
    try {
      if (typeof value === 'string') {
        await navigator.clipboard.writeText(value);
      } else {
        const {width, height, pixels} = value;
        const canvas = new OffscreenCanvas(width, height);
        const image = new ImageData(new Uint8ClampedArray(pixels.buffer, pixels.byteOffset, pixels.byteLength), width, height);
        canvas.getContext('2d').putImageData(image, 0, 0);
        await navigator.clipboard.write([new ClipboardItem({'image/png': canvas.convertToBlob({type: 'image/png'})})]);
      }
    } catch {
      // Browser access may be denied. The desktop still retains the copy.
    }
  }

  async read(data) {
    if (!this.connected) return this.#value;
    try {
      let value;
      if (data) {
        const image = Array.from(data.files).find(file => file.type.startsWith('image/'));
        const text = data.getData('text/plain');
        value = image ? await readImage(image) : text;
      } else if (navigator.clipboard.read) {
        const items = await navigator.clipboard.read();
        const image = items.find(item => item.types.includes('image/png'));
        const text = items.find(item => item.types.includes('text/plain'));
        if (image) value = await readImage(await image.getType('image/png'));
        else if (text) value = await (await text.getType('text/plain')).text();
      } else {
        value = await navigator.clipboard.readText();
      }
      if (this.connected && value) return value;
    } catch {
      // Retain the current desktop clipboard when system access fails.
    }
    return this.#value;
  }
}

async function readImage(blob) {
  const bitmap = await createImageBitmap(blob);
  try {
    const {width, height} = bitmap;
    const canvas = new OffscreenCanvas(width, height);
    const draw = canvas.getContext('2d', {willReadFrequently: true});
    draw.drawImage(bitmap, 0, 0);
    const pixels = new Uint8Array(draw.getImageData(0, 0, width, height).data.buffer);
    return {width, height, pixels};
  } finally {
    bitmap.close();
  }
}
