import {WorkspaceFiles} from './workspace-files.mjs';

const byId = id => document.getElementById(id);
const desktop = byId('desktop');
const startupApp = desktop.dataset.sandboxAutostart;
const backdrop = byId('wallpaper');
const dock = byId('dock');
const icons = byId('icons');
const picker = byId('package');
const installer = byId('install');
const packageChooser = byId('choose-package');
const captureDialog = byId('capture-permission');
const activeMenu = byId('active-menu');
const limit = 96 * 1024 * 1024;
const apps = new Map();
const workspaceFiles = new WorkspaceFiles();
const running = new Map();
const capturePermissions = new WeakMap();
const iconUrls = new Map();
const launching = new Map();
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
let pageEnded = false;

function notice(message) {
  byId('notice').textContent = message;
}

async function api(action, body, keepalive = false) {
  const response = await fetch('./api/' + action, {method: 'POST', body, keepalive});
  if (response.status === 204) return;
  if (response.status === 413) throw Error('The package exceeds the 96 MiB install limit.');
  const data = await response.json();
  if (!response.ok) throw Error(data.error || `Desktop request failed (${response.status}).`);
  return data;
}

async function inspect(blob) {
  if (blob.size > limit) throw Error('The package exceeds the 96 MiB install limit.');
  const info = await api('inspect', blob);
  return {...info, blob};
}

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

function send(guest, message) {
  guest.frame.contentWindow?.postMessage(message, guest.origin);
}

function applicationsChanged() {
  for (const guest of running.values()) {
    if (guest.app.desktop_settings) send(guest, {type: 'applications-changed'});
  }
}

function activate(guest) {
  if (active !== guest.app.app_id || guest.frame.hidden) {
    const restored = guest.frame.hidden;
    guest.frame.style.zIndex = String(++nextLayer);
    guest.frame.hidden = false;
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
  if (launching.has(app.app_id)) return launching.get(app.app_id);
  const launch = start(app);
  launching.set(app.app_id, launch);
  try {
    return await launch;
  } finally {
    launching.delete(app.app_id);
  }
}

async function start(app) {
  const autostart = app.app_id === startupApp;
  if (autostart) delete desktop.dataset.startupError;
  try {
    const action = app.development
      ? `start-development/${app.app_id}`
      : app.blob ? 'start' : `start-catalog/${app.app_id}`;
    const {id, url} = await api(action, app.blob);
    if (pageEnded || apps.get(app.app_id) !== app) {
      api(`stop/${id}`, undefined, true).catch(() => {});
      return;
    }
    const address = new URL(url);
    if (app.development) address.search = location.search;
    else if (new URLSearchParams(location.search).has('observe')) address.searchParams.set('observe', '');
    const frame = document.createElement('iframe');
    frame.title = app.name;
    if (autostart) frame.dataset.sandboxStartup = '';
    frame.setAttribute('sandbox', 'allow-scripts allow-same-origin');
    // Chromium needs an explicit allowlist wildcard to delegate isolation to IPv6 app origins.
    frame.setAttribute('allow', "cross-origin-isolated *; clipboard-read 'none'; clipboard-write 'none'; camera 'none'; microphone 'none'; geolocation 'none'; display-capture 'none'");
    clip({frame, layers: []});
    const guest = {app, id, frame, origin: address.origin, layers: [], filesToOpen: []};
    guest.timeout = setTimeout(() => {
      startupFailed(guest, `${app.name} did not connect to Desktop API ${app.host_api}. Rebuild the Web entry with Virtual Desktop.`);
    }, 15000);
    running.set(app.app_id, guest);
    frame.src = address.href;
    desktop.append(frame);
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
  guest.frame.remove();
  api(`stop/${guest.id}`, undefined, true).catch(() => {});
  if (active === id) active = null;
  renderShortcuts();
  renderMenu();
  applicationsChanged();
}

function clip(guest) {
  const path = guest.layers.map(({rect: [left, top, right, bottom]}) =>
    `M${left} ${top}H${right}V${bottom}H${left}Z`).join(' ');
  // A zero-area cross-origin frame is paint-throttled by the browser.
  guest.frame.style.clipPath = path ? `path("${path}")` : 'inset(49%)';
  guest.frame.style.pointerEvents = path ? 'auto' : 'none';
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
    case 'wallpaper':
      if (value !== undefined) {
        if (!validWallpaper(value)) throw Error('Choose a preset or a PNG, JPEG or WebP image up to 2 MiB.');
        displayWallpaper(value);
      }
      return wallpaper;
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
        windows: guest.layers.filter(layer => layer.window).length, minimized: guest.frame.hidden,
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
    !guest.frame.hidden && guest.layers.length)
    .sort((left, right) => Number(left.frame.style.zIndex) - Number(right.frame.style.zIndex));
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
    requester.frame.contentWindow?.postMessage(
      {type: 'capture-result', id: requestId, value: {width, height, pixels, windows}},
      requester.origin, [pixels.buffer]);
  } finally {
    clearTimeout(timer);
    capture = null;
  }
}

window.addEventListener('message', async event => {
  const guest = [...running.values()].find(candidate =>
    event.source === candidate.frame.contentWindow && event.origin === candidate.origin);
  if (!guest || !event.data) return;
  const {type} = event.data;
  if (type === 'layers' && compatible(guest.app.host_api, event.data.api) && Array.isArray(event.data.layers)) {
    clearTimeout(guest.timeout);
    guest.ready = true;
    for (const path of guest.filesToOpen.splice(0)) send(guest, {type: 'open-file', path});
    const windows = guest.layers.filter(layer => layer.window).length;
    guest.layers = event.data.layers.slice(0, 128).filter(layer => validRect(layer?.rect));
    clip(guest);
    if (guest.app.app_id === startupApp) guest.frame.dataset.ready = '';
    if (active === guest.app.app_id) renderMenu();
    if (guest.layers.filter(layer => layer.window).length !== windows) applicationsChanged();
  } else if (type === 'appearance-ready') {
    if (captureRequester === guest) captureDialog.close();
    workspaceFiles.closeGuest(guest.id);
    applyAppearance(guest);
  } else if (type === 'activate') {
    activate(guest);
  } else if (type === 'app-icon') {
    setGuestIcon(guest, event.data);
  } else if (type === 'startup-error') {
    startupFailed(guest, `${guest.app.name}: ${String(event.data.message).slice(0, 350)}`);
  } else if (type === 'settings') {
    const {id, action, value} = event.data;
    const outcome = {type: 'settings-result', id};
    try {
      outcome.value = await desktopSetting(guest, action, value);
    } catch (error) {
      outcome.error = error.message;
    }
    send(guest, outcome);
  } else if (type === 'workspace-files') {
    const {id, operation, handle, value, data} = event.data;
    send(guest, {type: 'workspace-files-result', id,
      value: workspaceFiles.call(guest.id, operation, handle, value, data)});
  } else if (type === 'capture') {
    try {
      await captureWorkspace(guest, event.data.id);
    } catch (error) {
      send(guest, {type: 'capture-result', id: event.data.id, error: error.message});
    }
  } else if (type === 'capture-frame') {
    captureFrame(guest, event.data);
  } else if (type === 'install' && event.data.file instanceof File) {
    install(event.data.file);
  }
});

async function install(blob) {
  if (!blob || pending || !('ready' in desktop.dataset)) return;
  pending = true;
  let preview;
  try {
    notice('Checking package…');
    const app = await inspect(blob);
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
    close(app.app_id);
    forgetIcon(app.app_id);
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
  if (guest) guest.frame.hidden = true;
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
window.addEventListener('pagehide', () => {
  pageEnded = true;
  for (const guest of running.values()) api(`stop/${guest.id}`, undefined, true).catch(() => {});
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
