import {WorkspaceFiles} from './workspace-files.mjs';
import {LocalPackages, pageToken} from './install.mjs';
import {startApp} from './app-host.mjs';
import {pickWallpaper} from './wallpaper.mjs';
import {DesktopClipboard} from './clipboard.mjs';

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
  clipboardButton.title = !clipboard.available ? 'System clipboard unavailable' :
    clipboard.connected ? 'System clipboard enabled · click to disconnect' :
      'Desktop clipboard only · click to connect system clipboard';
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
  source ??= app.icon_url;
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
  button.setAttribute('aria-label', inDock ? `${app.name} in Dock` : app.name);
  button.dataset.appId = app.app_id;
  button.append(tile(app, running.get(app.app_id)?.icon));
  if (!inDock) button.append(document.createTextNode(app.name));
  if (running.has(app.app_id)) button.dataset.running = '';
  if (app.app_id === active) button.dataset.active = '';
  button.addEventListener('click', () => open(app).catch(error => notice(error.message)));
  return button;
}

function renderShortcuts() {
  dock.replaceChildren(...[...apps.values()].map(app => shortcut(app, true)));
  icons.replaceChildren(...[...apps.values()].map(app => shortcut(app, false)));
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
  byId('active-windows').replaceChildren(...windows.map(layer => {
    const button = document.createElement('button');
    button.type = 'button';
    button.textContent = layer.title;
    button.addEventListener('click', () => {
      activate(guest);
      send(guest, {type: 'focus', window: layer.window});
      activeMenu.open = false;
    });
    return button;
  }));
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
    surface.className = 'app-surface';
    if (autostart) surface.id = 'canvas';
    const guest = {app, id, surface, layers: [], filesToOpen: []};
    clip(guest);
    guest.timeout = setTimeout(() => {
      startupFailed(guest, `${app.name} did not connect to Desktop API ${app.host_api}. Rebuild the Web entry with Virtual Desktop.`);
    }, 15000);
    running.set(app.app_id, guest);
    desktop.append(surface);
    guest.controller = startApp(surface, address, data => receiveGuest(guest, data), {
      observe, generation, clipboard,
      reset: () => {
        if (running.get(app.app_id) !== guest) throw Error('Application is closed');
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
    throw Error('Choose a file in the desktop workspace.');
  }
  const notes = apps.get('org.idea2crate.notes');
  if (!notes) throw Error('Notes is unavailable on this desktop.');
  const guest = await open(notes);
  if (!guest) throw Error('Notes was closed before opening the file.');
  if (guest.ready) send(guest, {type: 'open-file', path});
  else if (!guest.filesToOpen.includes(path)) guest.filesToOpen.push(path);
}

function close(id) {
  const guest = running.get(id);
  if (!guest) return;
  if (captureRequester === guest) captureDialog.close();
  capture?.frames.get(guest.id)?.reject(Error('A window closed during desktop capture.'));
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

function paintWallpaper() {
  const width = Math.min(desktop.clientWidth, 8192);
  const height = Math.min(desktop.clientHeight, 8192);
  if (!width || !height) return;
  if (backdrop.width !== width) backdrop.width = width;
  if (backdrop.height !== height) backdrop.height = height;
  const draw = backdrop.getContext('2d', {alpha: false});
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
}

function displayWallpaper(value) {
  wallpaper = value;
  wallpaperImage = null;
  const custom = value.startsWith('data:');
  desktop.dataset.wallpaper = custom ? 'image' : value;
  paintWallpaper();
  if (custom) {
    const image = new Image();
    image.onload = () => {
      if (wallpaper !== value) return;
      wallpaperImage = image;
      paintWallpaper();
    };
    image.src = value;
  }
}

function canUninstall(app) {
  return Boolean(app && !app.preinstalled);
}

async function uninstall(app) {
  if (!canUninstall(app) || !confirm(`Uninstall ${app.name} from this desktop?`)) return false;
  close(app.app_id);
  forgetIcon(app.app_id);
  localPackages.forget(app);
  apps.delete(app.app_id);
  renderShortcuts();
  applicationsChanged();
  notice(`${app.name} uninstalled.`);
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
  if (!guest.app.desktop_settings) throw Error('This application has no desktop settings permission.');
  switch (action) {
    case 'system-clipboard':
      if (value !== undefined) setSystemClipboard(value === 'true');
      return clipboard.available ? String(clipboard.connected) : '';
    case 'wallpaper':
      if (value !== undefined) {
        if (!validWallpaper(value)) throw Error('Choose a preset or a PNG, JPEG or WebP image up to 2 MiB.');
        displayWallpaper(value);
      }
      return wallpaper;
    case 'pick-wallpaper': {
      const image = await pickWallpaper();
      if (!image) return '';
      if (!validWallpaper(image)) throw Error('Choose a PNG, JPEG or WebP image up to 2 MiB.');
      if (running.get(guest.app.app_id) === guest) displayWallpaper(image);
      return image;
    }
    case 'appearance':
      if (value !== undefined) {
        if (!['system', 'light', 'dark'].includes(value)) throw Error('Unknown appearance.');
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
        throw Error('Open System Settings to manage screen capture permissions.');
      }
      if (value !== undefined) {
        const {app_id, permission} = JSON.parse(value);
        const app = apps.get(app_id);
        if (!app || !['ask', 'allow', 'deny'].includes(permission)) {
          throw Error('Invalid screen capture permission.');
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
      if (!app) throw Error('This application is unavailable.');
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
      throw Error('Unknown desktop settings operation.');
  }
}

function compatible(required, available) {
  if (typeof available !== 'string') return false;
  const [major, minor] = required.split('.').map(Number);
  const [actualMajor, actualMinor] = available.split('.').map(Number);
  return major === actualMajor && actualMinor >= minor;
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
  if (previous === 'deny') throw Error('Screen capture is blocked in System Settings.');
  if (document.querySelector('dialog[open]')) throw Error('Finish the open desktop dialog before capturing.');
  captureRequester = requester;
  captureDialog.returnValue = '';
  byId('capture-permission-message').textContent = `“${requester.app.name}” wants to capture this virtual desktop.`;
  captureDialog.showModal();
  const timer = setTimeout(() => captureDialog.close(), 60_000);
  try {
    await new Promise(resolve => captureDialog.addEventListener('close', resolve, {once: true}));
    const permission = captureDialog.returnValue;
    if (running.get(requester.app.app_id) !== requester || requester.app.app_id !== active) {
      throw Error('The requesting application no longer has focus.');
    }
    if (permission === 'allow' || permission === 'deny') {
      capturePermissions.set(requester.app, permission);
      applicationsChanged();
    }
    if (permission !== 'allow') throw Error('Screen capture was declined.');
  } finally {
    clearTimeout(timer);
    captureRequester = null;
  }
}

async function captureWorkspace(requester, requestId) {
  if (requester.app.app_id !== active) throw Error('Focus the application before capturing the desktop.');
  if (capture || captureRequester) throw Error('A desktop capture is already in progress.');
  await requestCapturePermission(requester);
  if (capture || running.get(requester.app.app_id) !== requester || requester.app.app_id !== active) {
    throw Error('The requesting application can no longer capture the desktop.');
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
    throw Error('The desktop is too large to capture.');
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
      timer = setTimeout(() => reject(Error('A window did not return a capture.')), 3200);
    });
    const images = await Promise.race([Promise.all(snapshots), timeout]);
    if (running.get(requester.app.app_id) !== requester || capturePermissions.get(requester.app) !== 'allow') {
      throw Error('Screen capture permission changed.');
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
    send(requester, {type: 'capture-result', id: requestId, value: {width, height, pixels, windows}},
      [pixels.buffer]);
  } finally {
    clearTimeout(timer);
    capture = null;
  }
}

async function receiveGuest(guest, data) {
  if (!data || running.get(guest.app.app_id) !== guest) return;
  const {type} = data;
  if (type === 'layers' && compatible(guest.app.host_api, data.api) && Array.isArray(data.layers)) {
    clearTimeout(guest.timeout);
    guest.ready = true;
    for (const path of guest.filesToOpen.splice(0)) send(guest, {type: 'open-file', path});
    const windows = guest.layers.filter(layer => layer.window).length;
    guest.layers = data.layers.slice(0, 128).filter(layer => validRect(layer?.rect));
    clip(guest);
    if (guest.app.app_id === startupApp) guest.surface.dataset.ready = '';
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
  } else if (type === 'settings') {
    const {id, action, value} = data;
    const outcome = {type: 'settings-result', id};
    try {
      outcome.value = await desktopSetting(guest, action, value);
    } catch (error) {
      outcome.error = error.message;
    }
    send(guest, outcome);
  } else if (type === 'capture') {
    try {
      await captureWorkspace(guest, data.id);
    } catch (error) {
      send(guest, {type: 'capture-result', id: data.id, error: error.message});
    }
  } else if (type === 'capture-frame') {
    captureFrame(guest, data);
  } else if (type === 'install' && data.file instanceof File) {
    install(data.file);
  }
}

async function install(blob) {
  if (!blob || pending || !('ready' in desktop.dataset)) return;
  pending = true;
  let preview;
  try {
    notice('Checking package…');
    const app = await localPackages.inspect(blob);
    const previous = apps.get(app.app_id);
    if (previous?.preinstalled) throw Error('A bundled application can only be replaced by the server operator.');
    if (previous?.hash === app.hash) {
      notice(`${app.name} is already installed.`);
      return;
    }
    preview = app.app_id + '/preview';
    byId('install-icon').replaceChildren(tile({...app, app_id: preview}));
    byId('install-name').textContent = `${app.name} ${app.app_version}`;
    byId('install-requirements').textContent =
      `${app.app_id} · Compatible with Desktop API ${app.host_api}` +
      (app.desktop_settings ? ' · Can manage desktop settings and applications' : '') +
      (previous?.app_version === app.app_version ? ' · Same version, different package' :
        previous ? ` · Replaces ${previous.app_version}` : '');
    byId('install-confirm').textContent = previous ? 'Replace' : 'Install';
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
    notice(`${app.name} installed.`);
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
byId('minimize').onclick = () => {
  const guest = running.get(active);
  if (guest) guest.surface.hidden = true;
  active = null;
  renderMenu();
  applicationsChanged();
};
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
new ResizeObserver(paintWallpaper).observe(desktop);

try {
  const {packages, development} = await (await fetch('./catalog.json')).json();
  for (const app of packages) {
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
