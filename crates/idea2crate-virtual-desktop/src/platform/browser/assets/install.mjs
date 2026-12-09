const limit = 96 * 1024 * 1024;
const decoder = new TextDecoder('utf-8', {fatal: true});
const runtimeFiles = new Set(['guest.mjs', 'launch.mjs', 'mounts.mjs',
  'i2app-threads.mjs', 'emscripten.mjs']);

export function pageToken() {
  return Array.from(crypto.getRandomValues(new Uint8Array(16)),
    byte => byte.toString(16).padStart(2, '0')).join('');
}

async function zipIndex(blob) {
  const tailStart = Math.max(0, blob.size - 65557);
  const tail = new DataView(await blob.slice(tailStart).arrayBuffer());
  let end = tail.byteLength - 22;
  while (end >= 0 && (tail.getUint32(end, true) !== 0x06054b50 ||
    end + 22 + tail.getUint16(end + 20, true) !== tail.byteLength)) end--;
  if (end < 0) throw Error('This file is not an i2app ZIP package.');
  const count = tail.getUint16(end + 10, true);
  const size = tail.getUint32(end + 12, true);
  const offset = tail.getUint32(end + 16, true);
  if (tail.getUint32(end + 4, true) !== 0 || tail.getUint16(end + 8, true) !== count ||
    offset + size !== tailStart + end) throw Error('Invalid package directory.');
  const directory = new DataView(await blob.slice(offset, offset + size).arrayBuffer());
  const files = new Map();
  let at = 0;
  for (let index = 0; index < count; index++) {
    if (at + 46 > size || directory.getUint32(at, true) !== 0x02014b50) {
      throw Error('Invalid package entry.');
    }
    const flags = directory.getUint16(at + 8, true);
    const length = directory.getUint32(at + 24, true);
    const nameLength = directory.getUint16(at + 28, true);
    const next = at + 46 + nameLength + directory.getUint16(at + 30, true) +
      directory.getUint16(at + 32, true);
    const start = directory.getUint32(at + 42, true);
    if (next > size || start + 30 > offset || (flags & 1) ||
      directory.getUint16(at + 10, true) !== 0 || directory.getUint32(at + 20, true) !== length) {
      throw Error('i2app entries must be stored without compression or encryption.');
    }
    const name = decoder.decode(new Uint8Array(directory.buffer, at + 46, nameLength));
    if (/[\\:\u0000-\u001f\u007f]/.test(name) ||
      name.split('/').some(part => part === '' || part === '.' || part === '..') || files.has(name)) {
      throw Error('Invalid package filename.');
    }
    files.set(name, {start, length});
    at = next;
  }
  if (at !== size) throw Error('Invalid package directory length.');
  const read = async name => {
    const entry = files.get(name);
    if (!entry) return null;
    const header = new DataView(await blob.slice(entry.start, entry.start + 30).arrayBuffer());
    if (header.getUint32(0, true) !== 0x04034b50 || header.getUint16(8, true) !== 0 ||
      (header.getUint16(6, true) & 1)) throw Error('Invalid local package entry.');
    const offsetInPackage = entry.start + 30 + header.getUint16(26, true) + header.getUint16(28, true);
    if (offsetInPackage + entry.length > offset) throw Error('Invalid package file length.');
    return blob.slice(offsetInPackage, offsetInPackage + entry.length);
  };
  return {files, read};
}

export class LocalPackages {
  #packages = new Map();
  #runtime = new Map();
  #connection;

  constructor(format, supportedApi) {
    this.format = Number(format);
    this.supportedApi = supportedApi.split('.').map(Number);
  }

  async inspect(blob) {
    if (!navigator.serviceWorker) throw Error('Installing local packages requires HTTPS or a loopback address.');
    if (blob.size > limit) throw Error('The package exceeds the 96 MiB install limit.');
    const {files, read} = await zipIndex(blob);
    const manifest = await read('version.json');
    const app = manifest && JSON.parse(await manifest.text());
    if (app?.format_version !== this.format) throw Error('Unsupported i2app package format.');
    const {app_id, name, app_version, host_api, entry, runtime = 'web', icon} = app;
    if (typeof app_id !== 'string' || !/^[a-z0-9](?:[a-z0-9.-]{0,118}[a-z0-9])?$/.test(app_id) ||
      typeof name !== 'string' || !name.trim() || [...name].length > 80 ||
      typeof app_version !== 'string' || !app_version.trim() || app_version.length > 80 ||
      /[\u0000-\u001f\u007f-\u009f]/.test(name + app_version)) throw Error('Invalid application metadata.');
    const api = typeof host_api === 'string' && /^\d+\.\d+$/.test(host_api) && host_api.split('.').map(Number);
    if (!api || api[0] !== this.supportedApi[0] || api[1] > this.supportedApi[1]) {
      throw Error(`Requires Desktop API ${host_api}.`);
    }
    if (typeof entry !== 'string' || !/^[^/\\]+\.js$/.test(entry) || !files.has(entry) ||
      !['web', 'emscripten'].includes(runtime)) throw Error('Invalid application entry.');
    const stem = entry.slice(0, -3);
    const wasmFile = stem + (runtime === 'web' ? '_bg.wasm' : '.wasm');
    const wasm = await read(wasmFile);
    if (!wasm || (await wasm.slice(0, 8).text()) !== '\0asm\x01\0\0\0') {
      throw Error('The package is missing its WebAssembly module.');
    }
    const iconFile = icon === 'icon.png' ? await read(icon) : null;
    if (icon !== undefined && (!iconFile || iconFile.size > 512 * 1024 ||
      String(new Uint8Array(await iconFile.slice(0, 8).arrayBuffer())) !== '137,80,78,71,13,10,26,10')) {
      throw Error('The application icon must be a PNG of at most 512 KiB.');
    }
    const allowed = new Set(['version.json', entry, wasmFile, stem + '_bg.js']);
    if (iconFile) allowed.add(icon);
    if (runtime === 'web') allowed.add('i2app-threads.mjs');
    else allowed.add(stem + '.data');
    const mounts = Object.create(null);
    for (const [file, {length}] of files) {
      if (file.startsWith('files/')) mounts[file.slice(6)] = length;
      else if (!allowed.has(file) && !/^snippets\/.+\.m?js$/.test(file)) {
        throw Error(`Unexpected i2app file: ${file}`);
      }
    }
    const hash = Array.from(new Uint8Array(await crypto.subtle.digest('SHA-256', await blob.arrayBuffer())),
      byte => byte.toString(16).padStart(2, '0')).join('');
    const icon_png = iconFile && new Uint8Array(await iconFile.arrayBuffer());
    return {app_id, name, app_version, host_api, desktop_settings: app.desktop_settings === true,
      local: {name, entry, runtime, mounts, read}, hash, icon_png};
  }

  async install(app) {
    this.#connection ??= this.#connect().catch(error => {
      this.#connection = undefined;
      throw error;
    });
    const owner = await this.#connection;
    const key = pageToken();
    this.#packages.set(key, app.local);
    app.packageKey = key;
    app.url = `local-apps/${owner}/${key}/application.html`;
  }

  forget(app) {
    this.#packages.delete(app?.packageKey);
  }

  async #connect() {
    const service = navigator.serviceWorker;
    await service.register('./local-app-worker.mjs', {updateViaCache: 'none'});
    const registration = await service.ready;
    if (!registration.active.scriptURL.endsWith('/local-app-worker.mjs')) {
      throw Error('The local package worker is not active.');
    }
    service.addEventListener('message', event => this.#reply(event));
    const channel = new MessageChannel();
    try {
      return await new Promise((resolve, reject) => {
        const timer = setTimeout(() => reject(Error('The package worker did not respond.')), 5000);
        channel.port1.onmessage = ({data}) => {
          clearTimeout(timer);
          resolve(data);
        };
        registration.active.postMessage('client-id', [channel.port2]);
      });
    } finally {
      channel.port1.close();
    }
  }

  async #reply(event) {
    const {key, name} = event.data ?? {};
    const app = this.#packages.get(key);
    const port = event.ports[0];
    if (!port) return;
    try {
      let file = null;
      if (app) {
        if (name === 'application.html') {
          const template = await this.#asset('local-app-template.txt');
          const entry = encodeURIComponent(app.entry).replaceAll("'", '%27');
          const metadata = document.createElement('meta');
          metadata.name = 'application-name';
          metadata.content = app.name;
          file = new Blob([(await template.text())
            .replace('{{APPLICATION_MODULE}}', entry)
            .replace('{{APPLICATION_RUNTIME}}', app.runtime)
            .replace('{{APPLICATION_METADATA}}', () => metadata.outerHTML)], {type: 'text/html'});
        } else if (name === 'mounts.json') {
          file = new Blob([JSON.stringify(app.mounts)], {type: 'application/json'});
        } else if (runtimeFiles.has(name)) {
          file = await this.#asset(name);
        } else {
          file = await app.read(name);
        }
      }
      port.postMessage(file);
    } catch {
      port.postMessage(null);
    } finally {
      port.close();
    }
  }

  async #asset(name) {
    if (!this.#runtime.has(name)) {
      this.#runtime.set(name, fetch('./' + name).then(response => {
        if (!response.ok) throw Error(`Could not read ${name}.`);
        return response.blob();
      }).catch(error => {
        this.#runtime.delete(name);
        throw error;
      }));
    }
    return this.#runtime.get(name);
  }
}
