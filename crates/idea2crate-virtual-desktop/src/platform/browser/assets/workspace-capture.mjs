import {t} from './i18n.mjs';

export const validRect = rect => Array.isArray(rect) && rect.length === 4 && rect.every(Number.isFinite);

// Icons and window snapshots use the same RGBA wire format, with different limits.
export function readRgba(width, height, pixels, limit) {
  const validSide = side => Number.isInteger(side) && side > 0 && side <= limit;
  if (!validSide(width) || !validSide(height) ||
      !(pixels instanceof Uint8Array) || pixels.byteLength !== width * height * 4) return null;
  const bytes = new Uint8ClampedArray(pixels.buffer, pixels.byteOffset, pixels.byteLength);
  return new ImageData(bytes, width, height);
}

function drawWindows(draw, visible, images, width, height, cssWidth, cssHeight) {
  for (const [index, image] of images.entries()) {
    const layer = new OffscreenCanvas(image.width, image.height);
    layer.getContext('2d').putImageData(image, 0, 0);
    draw.save();
    draw.beginPath();
    for (const {rect: [left, top, right, bottom]} of visible[index].layers) {
      draw.rect(left * width / cssWidth, top * height / cssHeight,
        (right - left) * width / cssWidth, (bottom - top) * height / cssHeight);
    }
    draw.clip();
    draw.drawImage(layer, 0, 0, width, height);
    draw.restore();
  }
}

export function createWorkspaceCapture({desktop, backdrop, running, activeId, send, applicationsChanged}) {
  const captureDialog = document.getElementById('capture-permission');
  const permissions = new WeakMap();
  let captureSequence = 0;
  let capture = null;
  let captureRequester = null;

  const current = guest => running.get(guest.app.app_id) === guest;
  const focused = guest => current(guest) && guest.app.app_id === activeId();
  const permission = app => permissions.get(app) ?? 'ask';

  function setPermission(app, value) {
    if (!app || !['ask', 'allow', 'deny'].includes(value)) throw Error(t('captureInvalid'));
    permissions.set(app, value);
    applicationsChanged();
  }

  function closeGuest(guest) {
    if (captureRequester === guest) captureDialog.close();
    capture?.frames.get(guest.id)?.reject(Error(t('captureWindowClosed')));
  }

  function receiveFrame(guest, data) {
    const receiver = capture?.id === data.id && capture.frames.get(guest.id);
    if (!receiver) return;
    const image = readRgba(data.width, data.height, data.pixels, 8192);
    if (image) receiver.resolve(image);
    else receiver.reject(Error('A window returned an invalid capture.'));
  }

  async function requestCapturePermission(requester) {
    const previous = permissions.get(requester.app);
    if (previous === 'allow') return;
    if (previous === 'deny') throw Error(t('captureBlocked'));
    if (document.querySelector('dialog[open]')) throw Error(t('captureDialogOpen'));
    captureRequester = requester;
    captureDialog.returnValue = '';
    captureDialog.dataset.appId = requester.app.app_id;
    document.getElementById('capture-permission-message').textContent = t('captureRequest', requester.app.name);
    let timer;
    try {
      captureDialog.showModal();
      timer = setTimeout(() => captureDialog.close(), 60_000);
      await new Promise(resolve => captureDialog.addEventListener('close', resolve, {once: true}));
      const permission = captureDialog.returnValue;
      if (!focused(requester)) {
        throw Error(t('captureFocusLost'));
      }
      if (permission === 'allow' || permission === 'deny') {
        setPermission(requester.app, permission);
      }
      if (permission !== 'allow') throw Error(t('captureDeclined'));
    } finally {
      clearTimeout(timer);
      captureRequester = null;
    }
  }

  async function captureWorkspace(requester) {
    if (!focused(requester)) throw Error(t('captureFocus'));
    if (capture || captureRequester) throw Error(t('captureInProgress'));
    await requestCapturePermission(requester);
    if (capture || !focused(requester)) {
      throw Error(t('captureUnavailable'));
    }
    const id = String(++captureSequence);
    const frames = new Map();
    const guests = [...running.values()].filter(guest =>
      !guest.surface.hidden && guest.layers.length)
      .sort((left, right) => Number(left.surface.style.zIndex) - Number(right.surface.style.zIndex));
    const visible = guests.map(guest => ({layers: guest.layers, guest}));
    const cssWidth = desktop.clientWidth;
    const cssHeight = desktop.clientHeight;
    const width = Math.round(cssWidth * devicePixelRatio);
    const height = Math.round(cssHeight * devicePixelRatio);
    if (!width || !height || width > 8192 || height > 8192) {
      throw Error(t('captureSize'));
    }
    capture = {id, frames};
    let timer;
    try {
      const surface = new OffscreenCanvas(width, height);
      const draw = surface.getContext('2d', {willReadFrequently: true});
      draw.drawImage(backdrop, 0, 0, width, height);
      const snapshots = visible.map(({guest}) => new Promise((resolve, reject) => {
        frames.set(guest.id, {resolve, reject});
        send(guest, {type: 'render-capture', id});
      }));
      const timeout = new Promise((_, reject) => {
        timer = setTimeout(() => reject(Error(t('captureNoFrame'))), 3200);
      });
      const images = await Promise.race([Promise.all(snapshots), timeout]);
      if (!current(requester) || permission(requester.app) !== 'allow') {
        throw Error(t('captureChanged'));
      }
      drawWindows(draw, visible, images, width, height, cssWidth, cssHeight);
      const windows = visible.flatMap(({layers}) => layers.flatMap(layer => {
        const rect = layer.window_rect ?? layer.rect;
        return layer.window && validRect(rect) ? [rect] : [];
      }));
      const pixels = new Uint8Array(draw.getImageData(0, 0, width, height).data.buffer);
      return {width, height, pixels, windows};
    } finally {
      clearTimeout(timer);
      capture = null;
    }
  }

  return {captureWorkspace, receiveFrame, closeGuest, permission, setPermission};
}
