import {t, translatePage} from './i18n.mjs';
import {WorkspaceFiles} from './workspace-files.mjs';
import {LocalPackages, pageToken} from './install.mjs';
import {startApp} from './app-host.mjs';
import {pickWallpaper} from './wallpaper.mjs';
import {DesktopClipboard} from './clipboard.mjs';
import {chooseFile, closeFileDialog} from './file-dialog.mjs';

translatePage();

const byId = id => document.getElementById(id);
const desktop = byId('desktop');
const startupApp = desktop.dataset.sandboxAutostart;
const observe = new URLSearchParams(location.search).has('observe');
const backdrop = byId('wallpaper');
const dock = byId('dock');
const icons = byId('icons');
const picker = byId('package');
const installer = byId('install');
const packageChooser = byId('choose-package');
const captureDialog = byId('capture-permission');
const activeMenu = byId('active-menu');
const contextMenu = byId('context-menu');
const localPackages = new LocalPackages(byId('about').dataset.packageFormat, byId('version').dataset.hostApi);
const sessionPath = `session/${pageToken()}/`;
const apps = new Map();
const workspaceFiles = new WorkspaceFiles();
const clipboard = new DesktopClipboard(!desktop.hasAttribute('data-no-system-clipboard'));
const clipboardButton = byId('system-clipboard');
const running = new Map();
const capturePermissions = new WeakMap();
const iconUrls = new Map();
const defaultWallpaper = 'tide';
const presets = new Map([
  [defaultWallpaper, ['#23345a', '#537d97']],
  ['dusk', ['#38284c', '#a26b80']],
  ['moss', ['#223b37', '#778663']],
]);
let active = null;
let nextLayer = 1;
let pending = false;
let wallpaper = defaultWallpaper;
let wallpaperImage = null;
let desktopPaint;
let appearance = 'system';
const systemAppearance = matchMedia('(prefers-color-scheme: dark)');
let menuWindows;
let captureSequence = 0;
let capture = null;
let captureRequester = null;

function notice(message) {
  byId('notice').textContent = message;
}

function updateClipboardButton() {
  clipboardButton.disabled = !clipboard.available;
  clipboardButton.setAttribute('aria-pressed', String(clipboard.connected));
  byId('clipboard-tip').textContent = !clipboard.available ? t('clipboardUnavailable') :
    clipboard.connected ? t('clipboardConnected') :
      t('clipboardLocal');
}

function setSystemClipboard(enabled) {
  clipboard.connected = enabled;
  updateClipboardButton();
  applicationsChanged();
}

clipboardButton.onclick = () => setSystemClipboard(!clipboard.connected);
updateClipboardButton();

function tile(app, source) {
  const block = document.createElement('span');
  block.className = 'tile';
  const initial = [...app.name][0].toUpperCase();
  block.textContent = initial;
  source ??= app.icon_url && sessionPath + app.icon_url;
  if (!source && app.icon_png) {
    if (!iconUrls.has(app.app_id)) {
      const bytes = Uint8Array.from(app.icon_png);
      iconUrls.set(app.app_id, URL.createObjectURL(new Blob([bytes], {type: 'image/png'})));
    }
    source = iconUrls.get(app.app_id);
  }
  if (source) {
    const image = document.createElement('img');
    image.alt = '';
    image.addEventListener('error', () => {
      block.classList.remove('tile-artwork');
      block.textContent = initial;
    }, {once: true});
    image.src = source;
    block.classList.add('tile-artwork');
    block.replaceChildren(image);
  }
  return block;
}

function forgetIcon(id) {
  if (iconUrls.has(id)) URL.revokeObjectURL(iconUrls.get(id));
  iconUrls.delete(id);
}

function shortcut(app, inDock) {
  const button = document.createElement('button');
  button.className = inDock ? 'dock-icon' : 'shortcut';
  button.type = 'button';
  button.title = app.name;
  button.setAttribute('aria-label', inDock ? t('inDock', app.name) : app.name);
  button.dataset.appId = app.app_id;
  button.append(tile(app, running.get(app.app_id)?.icon));
  if (!inDock) {
    const label = document.createElement('span');
    label.className = 'shortcut-label';
    label.textContent = app.name;
    button.append(label);
  }
  if (running.has(app.app_id)) button.dataset.running = '';
  if (app.app_id === active) button.dataset.active = '';
  button.addEventListener('click', () => open(app).catch(error => notice(error.message)));
  return button;
}

function renderShortcuts() {
  contextMenu.hidePopover();
  dock.replaceChildren(...[...apps.values()].map(app => shortcut(app, true)));
  icons.replaceChildren(...[...apps.values()].map(app => shortcut(app, false)));
  scheduleDesktopPaint();
}

function setGuestIcon(guest, {width, height, rgba}) {
  if (rgba === undefined) {
    guest.icon = undefined;
  } else {
    const validSide = number => Number.isInteger(number) && number > 0 && number <= 512;
    if (!validSide(width) || !validSide(height) ||
        !(rgba instanceof Uint8Array) || rgba.length !== width * height * 4) return;
    const canvas = document.createElement('canvas');
    canvas.width = width;
    canvas.height = height;
    const pixels = new Uint8ClampedArray(rgba.buffer, rgba.byteOffset, rgba.length);
    canvas.getContext('2d').putImageData(new ImageData(pixels, width, height), 0, 0);
    guest.icon = canvas.toDataURL('image/png');
  }
  for (const button of [...dock.children, ...icons.children]) {
    if (button.dataset.appId === guest.app.app_id) {
      button.firstElementChild.replaceWith(tile(guest.app, guest.icon));
    }
  }
  scheduleDesktopPaint();
}

function windowButtons(guest, windows) {
  return windows.map(layer => {
    const button = document.createElement('button');
    button.type = 'button';
    button.textContent = layer.title;
    button.dataset.windowId = layer.window;
    button.onclick = () => {
      activate(guest);
      send(guest, {type: 'focus', window: layer.window});
    };
    return button;
  });
}

function renderMenu() {
  const guest = running.get(active);
  for (const button of dock.children) button.toggleAttribute('data-active', button.dataset.appId === active);
  activeMenu.hidden = !guest;
  if (!guest) {
    activeMenu.open = false;
    menuWindows = undefined;
    return;
  }
  const windows = guest.layers.filter(layer => layer.window && layer.title);
  const signature = JSON.stringify([guest.id, windows.map(layer => [layer.window, layer.title])]);
  if (menuWindows === signature) return;
  menuWindows = signature;
  byId('active-name').textContent = guest.app.name;
  byId('uninstall').disabled = !canUninstall(guest.app);
  byId('active-windows').replaceChildren(...windowButtons(guest, windows));
}

function send(guest, message, transfer) {
  guest.controller.send(message, transfer);
}

function applicationsChanged() {
  for (const guest of running.values()) {
    if (guest.app.desktop_settings) send(guest, {type: 'applications-changed'});
  }
}

function activate(guest) {
  if (active !== guest.app.app_id || guest.surface.hidden) {
    const restored = guest.surface.hidden;
    guest.surface.style.zIndex = String(++nextLayer);
    guest.surface.hidden = false;
    active = guest.app.app_id;
    renderMenu();
    if (restored) applicationsChanged();
  }
}

function startupFailed(guest, message) {
  close(guest.app.app_id);
  if (guest.app.app_id === startupApp) desktop.dataset.startupError = message;
  notice(message);
}

async function open(app) {
  const existing = running.get(app.app_id);
  if (existing) {
    activate(existing);
    send(existing, {type: 'show'});
    return existing;
  }
  return start(app);
}

function start(app, generation = 0) {
  const autostart = app.app_id === startupApp;
  if (autostart) delete desktop.dataset.startupError;
  try {
    const id = pageToken();
    const address = new URL(app.local ? app.url : sessionPath + app.url, location.href);
    const surface = document.createElement('canvas');
    surface.title = app.name;
    surface.dataset.appId = app.app_id;
    surface.className = 'app-surface';
    if (autostart) surface.id = 'canvas';
    const guest = {app, id, surface, layers: [], filesToOpen: []};
    clip(guest);
    guest.timeout = setTimeout(() => {
      startupFailed(guest, t('appNoFrame', app.name));
    }, 15000);
    running.set(app.app_id, guest);
    desktop.append(surface);
    guest.controller = startApp(surface, address, app, data => receiveGuest(guest, data), {
      observe, generation, clipboard,
      reset: () => {
        if (running.get(app.app_id) !== guest) throw Error(t('appClosed'));
        close(app.app_id);
        start(app, generation + 1);
        return generation + 1;
      },
      workspace: (...args) => workspaceFiles.call(id, ...args),
    });
    activate(guest);
    renderShortcuts();
    applicationsChanged();
    notice('');
    return guest;
  } catch (error) {
    if (autostart) desktop.dataset.startupError = error.message;
    throw error;
  }
}

async function openFile(path) {
  if (typeof path !== 'string' || path.length > 4096 || !path.startsWith('/workspace/') ||
      path.slice(1).split('/').some(part => !part || part === '.' || part === '..' || part.includes('\0'))) {
    throw Error(t('chooseWorkspaceFile'));
  }
  const notes = apps.get('org.idea2crate.notes');
  if (!notes) throw Error(t('notesUnavailable'));
  const guest = await open(notes);
  if (!guest) throw Error(t('notesClosed'));
  if (guest.ready) send(guest, {type: 'open-file', path});
  else if (!guest.filesToOpen.includes(path)) guest.filesToOpen.push(path);
}

function close(id) {
  const guest = running.get(id);
  if (!guest) return;
  if (captureRequester === guest) captureDialog.close();
  closeFileDialog(id);
  capture?.frames.get(guest.id)?.reject(Error(t('captureWindowClosed')));
  workspaceFiles.closeGuest(guest.id);
  running.delete(id);
  clearTimeout(guest.timeout);
  guest.controller.close();
  guest.surface.remove();
  if (active === id) active = null;
  renderShortcuts();
  renderMenu();
  applicationsChanged();
}

function clip(guest) {
  const path = guest.layers.map(({rect: [left, top, right, bottom]}) =>
    `M${left} ${top}H${right}V${bottom}H${left}Z`).join(' ');
  guest.surface.style.clipPath = path ? `path("${path}")` : 'inset(50%)';
  guest.surface.style.pointerEvents = path ? 'auto' : 'none';
}

function validWallpaper(value) {
  return typeof value === 'string' && (
    presets.has(value) ||
    (value.length <= 2_800_000 && /^data:image\/(?:png|jpeg|webp);base64,[A-Za-z0-9+/]+=*$/.test(value))
  );
}

function scheduleDesktopPaint() {
  desktopPaint ??= requestAnimationFrame(() => {
    desktopPaint = undefined;
    paintDesktop();
  });
}

function paintDesktop() {
  const width = desktop.clientWidth;
  const height = desktop.clientHeight;
  if (!width || !height) return;
  const pixelWidth = Math.min(8192, Math.round(width * devicePixelRatio));
  const pixelHeight = Math.min(8192, Math.round(height * devicePixelRatio));
  if (backdrop.width !== pixelWidth) backdrop.width = pixelWidth;
  if (backdrop.height !== pixelHeight) backdrop.height = pixelHeight;
  const draw = backdrop.getContext('2d', {alpha: false});
  draw.setTransform(pixelWidth / width, 0, 0, pixelHeight / height, 0, 0);
  const [base, accent] = presets.get(wallpaper) ?? presets.get(defaultWallpaper);
  const x = width * 0.78;
  const y = height * 0.16;
  const gradient = draw.createRadialGradient(x, y, 0, x, y, Math.max(width, height) * 0.68);
  gradient.addColorStop(0, accent);
  gradient.addColorStop(1, base);
  draw.fillStyle = gradient;
  draw.fillRect(0, 0, width, height);
  if (!wallpaperImage) {
    const sweep = draw.createLinearGradient(width, height * 0.1, width * 0.16, height);
    sweep.addColorStop(0, '#cbe5ee45');
    sweep.addColorStop(1, '#e2e9f000');
    draw.fillStyle = sweep;
    draw.beginPath();
    draw.moveTo(0, height);
    draw.bezierCurveTo(width * 0.42, height * 0.96, width * 0.56, height * 0.14, width, height * 0.30);
    draw.lineTo(width, height * 0.53);
    draw.bezierCurveTo(width * 0.61, height * 0.26, width * 0.43, height * 1.03, width * 0.12, height);
    draw.closePath();
    draw.fill();
  }
  if (wallpaperImage) {
    const fit = Math.max(width / wallpaperImage.width, height / wallpaperImage.height);
    const w = wallpaperImage.width * fit;
    const h = wallpaperImage.height * fit;
    draw.drawImage(wallpaperImage, (width - w) / 2, (height - h) / 2, w, h);
  }
  paintShortcuts(draw);
}

// DOM buttons handle layout, focus and input. Their artwork is part of the
// same rendered desktop surface that is visible on screen and in captures.
function paintShortcuts(draw) {
  const origin = desktop.getBoundingClientRect();
  const range = new Range();
  draw.textBaseline = 'middle';
  for (const button of icons.children) {
    const tile = button.firstElementChild;
    const {left, top, width, height} = tile.getBoundingClientRect();
    const x = left - origin.left;
    const y = top - origin.top;
    const image = tile.firstElementChild;
    if (image?.naturalWidth) {
      const scale = Math.min(width / image.naturalWidth, height / image.naturalHeight);
      const w = image.naturalWidth * scale;
      const h = image.naturalHeight * scale;
      draw.drawImage(image, x + (width - w) / 2, y + (height - h) / 2, w, h);
    } else if (!image) {
      const style = getComputedStyle(tile);
      draw.fillStyle = style.backgroundColor;
      draw.beginPath();
      draw.roundRect(x, y, width, height, parseFloat(style.borderRadius));
      draw.fill();
      draw.fillStyle = style.color;
      draw.font = style.font;
      draw.textAlign = 'center';
      draw.fillText(tile.textContent, x + width / 2, y + height / 2);
    }

    const label = button.lastElementChild.firstChild;
    const style = getComputedStyle(button);
    const lines = new Map();
    let offset = 0;
    for (const character of label.textContent) {
      range.setStart(label, offset);
      offset += character.length;
      range.setEnd(label, offset);
      const box = range.getBoundingClientRect();
      const line = lines.get(box.top);
      if (line) line.text += character;
      else lines.set(box.top, {box, text: character});
    }
    draw.fillStyle = style.color;
    draw.font = style.font;
    draw.textAlign = 'left';
    for (const {box, text} of lines.values()) {
      draw.fillText(text, box.left - origin.left, box.top - origin.top + box.height / 2);
    }
  }
}

function displayWallpaper(value) {
  wallpaper = value;
  wallpaperImage = null;
  const custom = value.startsWith('data:');
  desktop.dataset.wallpaper = custom ? 'image' : value;
  scheduleDesktopPaint();
  if (custom) {
    const image = new Image();
    image.onload = () => {
      if (wallpaper !== value) return;
      wallpaperImage = image;
      scheduleDesktopPaint();
    };
    image.src = value;
  }
}

function canUninstall(app) {
  return Boolean(app && !app.preinstalled);
}

async function uninstall(app) {
  if (!canUninstall(app) || !confirm(t('uninstallConfirm', app.name))) return false;
  close(app.app_id);
  forgetIcon(app.app_id);
  localPackages.forget(app);
  apps.delete(app.app_id);
  renderShortcuts();
  applicationsChanged();
  notice(t('uninstalled', app.name));
  return true;
}

function applyAppearance(guest) {
  const theme = appearance === 'system' ? (systemAppearance.matches ? 'dark' : 'light') : appearance;
  send(guest, {type: 'system-appearance', theme});
}

function refreshAppearance() {
  document.documentElement.dataset.appearance = appearance;
  for (const guest of running.values()) applyAppearance(guest);
}

systemAppearance.addEventListener('change', refreshAppearance);

async function desktopSetting(guest, action, value) {
  if (!guest.app.desktop_settings) throw Error(t('noSettingsPermission'));
  switch (action) {
    case 'system-clipboard':
      if (value !== undefined) setSystemClipboard(value === 'true');
      return clipboard.available ? String(clipboard.connected) : '';
    case 'wallpaper':
      if (value !== undefined) {
        if (!validWallpaper(value)) throw Error(t('wallpaperPresetOrImage'));
        displayWallpaper(value);
      }
      return wallpaper;
    case 'pick-wallpaper': {
      const image = await pickWallpaper();
      if (!image) return '';
      if (!validWallpaper(image)) throw Error(t('wallpaperType'));
      if (running.get(guest.app.app_id) === guest) displayWallpaper(image);
      return image;
    }
    case 'appearance':
      if (value !== undefined) {
        if (!['system', 'light', 'dark'].includes(value)) throw Error(t('unknownAppearance'));
        appearance = value;
        refreshAppearance();
      }
      return appearance;
    case 'info':
      return JSON.stringify({
        version: byId('version').dataset.version,
        host_api: byId('version').dataset.hostApi,
        applications: [...apps.values()]
          .map(({app_id, name, app_version, preinstalled}) => ({
            app_id, name, app_version: app_version ?? '', preinstalled: Boolean(preinstalled),
          })),
      });
    case 'tasks':
      return JSON.stringify([...running.values()].map(guest => ({
        app_id: guest.app.app_id, name: guest.app.name,
        windows: guest.layers.filter(layer => layer.window).length, minimized: guest.surface.hidden,
      })));
    case 'screen-capture-permissions': {
      if (!guest.app.preinstalled || guest.app.app_id !== 'org.idea2crate.settings') {
        throw Error(t('captureSetInSettings'));
      }
      if (value !== undefined) {
        const {app_id, permission} = JSON.parse(value);
        const app = apps.get(app_id);
        if (!app || !['ask', 'allow', 'deny'].includes(permission)) {
          throw Error(t('captureInvalid'));
        }
        capturePermissions.set(app, permission);
        applicationsChanged();
      }
      return JSON.stringify([...apps.values()].map(app => ({
        app_id: app.app_id, name: app.name, permission: capturePermissions.get(app) ?? 'ask',
      })));
    }
    case 'open': {
      const app = apps.get(value);
      if (!app) throw Error(t('appUnavailable'));
      await open(app);
      return 'true';
    }
    case 'open-file':
      await openFile(value);
      return 'true';
    case 'stop':
      close(value);
      return 'true';
    case 'install':
      if (!packageChooser.open && !installer.open) packageChooser.showModal();
      return 'true';
    case 'uninstall':
      return String(await uninstall(apps.get(value)));
    default:
      throw Error(t('unknownSettings'));
  }
}

function captureFrame(guest, data) {
  const receiver = capture?.id === data.id && capture.frames.get(guest.id);
  if (!receiver) return;
  const {width, height, pixels} = data;
  if (!Number.isInteger(width) || !Number.isInteger(height) ||
      width < 1 || height < 1 || width > 8192 || height > 8192 ||
      !(pixels instanceof Uint8Array) || pixels.byteLength !== width * height * 4) {
    receiver.reject(Error('A window returned an invalid capture.'));
    return;
  }
  receiver.resolve({width, height, pixels});
}

const validRect = rect => Array.isArray(rect) && rect.length === 4 && rect.every(Number.isFinite);

async function requestCapturePermission(requester) {
  const previous = capturePermissions.get(requester.app);
  if (previous === 'allow') return;
  if (previous === 'deny') throw Error(t('captureBlocked'));
  if (document.querySelector('dialog[open]')) throw Error(t('captureDialogOpen'));
  captureRequester = requester;
  captureDialog.returnValue = '';
  captureDialog.dataset.appId = requester.app.app_id;
  byId('capture-permission-message').textContent = t('captureRequest', requester.app.name);
  captureDialog.showModal();
  const timer = setTimeout(() => captureDialog.close(), 60_000);
  try {
    await new Promise(resolve => captureDialog.addEventListener('close', resolve, {once: true}));
    const permission = captureDialog.returnValue;
    if (running.get(requester.app.app_id) !== requester || requester.app.app_id !== active) {
      throw Error(t('captureFocusLost'));
    }
    if (permission === 'allow' || permission === 'deny') {
      capturePermissions.set(requester.app, permission);
      applicationsChanged();
    }
    if (permission !== 'allow') throw Error(t('captureDeclined'));
  } finally {
    clearTimeout(timer);
    captureRequester = null;
  }
}

async function captureWorkspace(requester) {
  if (requester.app.app_id !== active) throw Error(t('captureFocus'));
  if (capture || captureRequester) throw Error(t('captureInProgress'));
  await requestCapturePermission(requester);
  if (capture || running.get(requester.app.app_id) !== requester || requester.app.app_id !== active) {
    throw Error(t('captureUnavailable'));
  }
  const id = String(++captureSequence);
  const frames = new Map();
  capture = {id, frames};
  const guests = [...running.values()].filter(guest =>
    !guest.surface.hidden && guest.layers.length)
    .sort((left, right) => Number(left.surface.style.zIndex) - Number(right.surface.style.zIndex));
  const visible = guests.map(guest => ({layers: guest.layers, guest}));
  const cssWidth = desktop.clientWidth;
  const cssHeight = desktop.clientHeight;
  const width = Math.round(cssWidth * devicePixelRatio);
  const height = Math.round(cssHeight * devicePixelRatio);
  if (!width || !height || width > 8192 || height > 8192) {
    capture = null;
    throw Error(t('captureSize'));
  }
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
    if (running.get(requester.app.app_id) !== requester || capturePermissions.get(requester.app) !== 'allow') {
      throw Error(t('captureChanged'));
    }
    for (const [index, image] of images.entries()) {
      const layer = new OffscreenCanvas(image.width, image.height);
      const rgba = new Uint8ClampedArray(image.pixels.buffer, image.pixels.byteOffset, image.pixels.byteLength);
      layer.getContext('2d').putImageData(new ImageData(rgba, image.width, image.height), 0, 0);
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

async function receiveGuest(guest, data) {
  if (!data || running.get(guest.app.app_id) !== guest) return;
  const {type} = data;
  if (type === 'layers' && Array.isArray(data.layers)) {
    clearTimeout(guest.timeout);
    guest.ready = true;
    for (const path of guest.filesToOpen.splice(0)) send(guest, {type: 'open-file', path});
    const windows = guest.layers.filter(layer => layer.window).length;
    guest.layers = data.layers.slice(0, 128).filter(layer => validRect(layer?.rect));
    clip(guest);
    if (active === guest.app.app_id) renderMenu();
    if (guest.layers.filter(layer => layer.window).length !== windows) applicationsChanged();
  } else if (type === 'appearance-ready') {
    applyAppearance(guest);
  } else if (type === 'activate') {
    activate(guest);
  } else if (type === 'app-icon') {
    setGuestIcon(guest, data);
  } else if (type === 'startup-error') {
    startupFailed(guest, `${guest.app.name}: ${String(data.message).slice(0, 350)}`);
  } else if (type === 'settings' || type === 'capture' || type === 'file-dialog') {
    const outcome = {type: `${type}-result`, id: data.id};
    try {
      if (type === 'settings') outcome.value = await desktopSetting(guest, data.action, data.value);
      else if (type === 'capture') outcome.value = await captureWorkspace(guest);
      else {
        if (guest.app.app_id !== active) throw Error(t('fileDialogUnavailable'));
        outcome.value = await chooseFile(guest.app.app_id, data);
      }
    } catch (error) {
      outcome.error = error.message;
    }
    send(guest, outcome, type === 'capture' && outcome.value ? [outcome.value.pixels.buffer] : undefined);
  } else if (type === 'capture-frame') {
    captureFrame(guest, data);
  }
}

async function install(blob) {
  if (!blob || pending || !('ready' in desktop.dataset)) return;
  pending = true;
  let preview;
  try {
    notice(t('checkingPackage'));
    const app = await localPackages.inspect(blob);
    const previous = apps.get(app.app_id);
    if (previous?.preinstalled) throw Error(t('bundledReplacement'));
    preview = app.app_id + '/preview';
    byId('install-icon').replaceChildren(tile({...app, app_id: preview}));
    byId('install-name').textContent = `${app.name} ${app.app_version}`;
    byId('install-requirements').textContent =
      `${app.app_id} · ${t('desktopCompatible', app.host_api)}` +
      (app.desktop_settings ? ` · ${t('manageDesktop')}` : '') +
      (previous ? ` · ${t('replaces', previous.app_version)}` : '');
    byId('install-confirm').textContent = previous ? t('replace') : t('install');
    installer.returnValue = '';
    const confirmed = new Promise(resolve =>
      installer.addEventListener('close', () => resolve(installer.returnValue === 'confirm'), {once: true}));
    installer.showModal();
    notice('');
    if (!await confirmed) return;
    await localPackages.install(app);
    close(app.app_id);
    forgetIcon(app.app_id);
    localPackages.forget(previous);
    apps.set(app.app_id, app);
    renderShortcuts();
    applicationsChanged();
    notice(t('installed', app.name));
  } catch (error) {
    notice(error.message);
  } finally {
    if (preview) forgetIcon(preview);
    pending = false;
  }
}

byId('pick').onclick = () => picker.click();
byId('choose-package-file').onclick = () => picker.click();
picker.onchange = () => {
  if (picker.files.length && packageChooser.open) packageChooser.close();
  install(picker.files[0]);
  picker.value = '';
};
document.addEventListener('dragover', event => {
  if (event.dataTransfer.types.includes('Files')) event.preventDefault();
});
document.addEventListener('drop', event => {
  if (!event.dataTransfer.files.length) return;
  event.preventDefault();
  install(event.dataTransfer.files[0]);
});
byId('version').onclick = () => byId('about').showModal();
function minimize(id) {
  const guest = running.get(id);
  if (!guest) return;
  guest.surface.hidden = true;
  if (active === id) active = null;
  renderMenu();
  applicationsChanged();
}
byId('minimize').onclick = () => minimize(active);
byId('close-app').onclick = () => close(active);
byId('uninstall').onclick = async () => {
  try {
    await uninstall(apps.get(active));
  } catch (error) {
    notice(error.message);
  }
};
document.querySelector('.menus').addEventListener('click', event => {
  if (event.target instanceof HTMLButtonElement) {
    const menu = event.target.closest('details');
    if (menu) menu.open = false;
  }
});

function showContextMenu(event) {
  if (event.defaultPrevented || event.target.closest('.app-surface')) return;
  event.preventDefault();
  for (const menu of document.querySelectorAll('.menus details[open]')) menu.open = false;
  const shortcut = event.target.closest('button[data-app-id]');
  const app = apps.get(shortcut?.dataset.appId);
  const inDock = Boolean(event.target.closest('header'));
  contextMenu.replaceChildren();
  contextMenu.setAttribute('aria-label', app?.name ?? t(inDock ? 'dock' : 'desktop'));

  function item(action, label, run, disabled = false) {
    const button = document.createElement('button');
    button.dataset.action = action;
    button.textContent = label;
    button.disabled = disabled;
    button.onclick = async () => {
      try { await run(); } catch (error) { notice(error.message); }
    };
    contextMenu.append(button);
  }
  const separator = () => contextMenu.append(document.createElement('hr'));
  if (app) {
    const id = app.app_id;
    const guest = running.get(id);
    item('open', t(!guest ? 'openApp' : guest.surface.hidden ? 'restore' : 'switchTo'), () => open(app));
    if (guest) {
      const windows = guest.layers.filter(layer => layer.window && layer.title);
      if (windows.length > 1) {
        separator();
        contextMenu.append(...windowButtons(guest, windows));
      }
      separator();
      if (!guest.surface.hidden) item('minimize', t('minimize'), () => minimize(id));
      item('close', t('closeApplication'), () => close(id));
    }
    separator();
    item('uninstall', t('uninstall'), () => uninstall(app), !canUninstall(app));
  } else {
    for (const id of inDock ? ['task-manager', 'app-manager', 'settings'] : ['files', 'settings']) {
      const tool = apps.get('org.idea2crate.' + id);
      if (tool?.preinstalled) item(id, tool.name, () => open(tool));
    }
    if (contextMenu.childElementCount) separator();
    item('install', t('installMenu'), () => picker.click());
    if (inDock) {
      item('clipboard', t(clipboard.connected ? 'disconnectClipboard' : 'connectClipboard'),
        () => setSystemClipboard(!clipboard.connected), !clipboard.available);
    } else {
      item('about', t('aboutDesktop'), () => byId('about').showModal());
    }
  }
  for (const button of contextMenu.querySelectorAll('button')) button.setAttribute('role', 'menuitem');
  contextMenu.showPopover();
  const {width, height} = contextMenu.getBoundingClientRect();
  const fit = (point, limit) => Math.max(6, Math.min(point, limit - 6));
  contextMenu.style.left = fit(event.clientX, innerWidth - width) + 'px';
  contextMenu.style.top = fit(event.clientY, innerHeight - height) + 'px';
  contextMenu.querySelector('button:enabled').focus({preventScroll: true});
}

desktop.addEventListener('contextmenu', showContextMenu);
document.querySelector('header').addEventListener('contextmenu', showContextMenu);
// The right button can still be down when contextmenu fires. Only a new
// press outside the menu should dismiss it, never the opening button's release.
document.addEventListener('pointerdown', event => {
  if (!contextMenu.contains(event.target)) contextMenu.hidePopover();
}, true);
contextMenu.addEventListener('toggle', () => {
  if (!contextMenu.matches(':popover-open')) contextMenu.replaceChildren();
});
contextMenu.addEventListener('click', event => {
  if (event.target.closest('button:enabled')) contextMenu.hidePopover();
}, true);
contextMenu.addEventListener('keydown', event => {
  if (event.key === 'Escape' || event.key === 'Tab') {
    contextMenu.hidePopover();
    return;
  }
  const buttons = [...contextMenu.querySelectorAll('button:enabled')];
  const index = buttons.indexOf(document.activeElement);
  const next = {ArrowDown: index + 1, ArrowUp: index - 1, Home: 0, End: -1}[event.key];
  if (next === undefined) return;
  event.preventDefault();
  buttons.at(next % buttons.length).focus();
});
window.addEventListener('resize', () => contextMenu.hidePopover());
window.addEventListener('pageshow', event => {
  if (event.persisted) location.reload();
});

const clock = byId('clock');
const timeFormat = new Intl.DateTimeFormat(undefined, {hour: 'numeric', minute: '2-digit'});
function tick() {
  const now = new Date();
  clock.dateTime = now.toISOString();
  clock.textContent = timeFormat.format(now);
  setTimeout(tick, 60_000 - (now.valueOf() % 60_000));
}
tick();
displayWallpaper(wallpaper);
new ResizeObserver(scheduleDesktopPaint).observe(desktop);
window.addEventListener('resize', scheduleDesktopPaint);
icons.addEventListener('load', scheduleDesktopPaint, true);
icons.addEventListener('error', scheduleDesktopPaint, true);

try {
  const {packages, development} = await (await fetch('./catalog.json')).json();
  for (const app of packages) {
    if (app.preinstalled) app.name = t(app.app_id);
    apps.set(app.app_id, app);
  }
  for (const app of development) apps.set(app.app_id, {...app, development: true});
  renderShortcuts();
  desktop.dataset.ready = '';
  if (startupApp) await open(apps.get(startupApp));
} catch (error) {
  renderShortcuts();
  if (startupApp) desktop.dataset.startupError = error.message;
  notice(error.message);
}
