import {mountManifest, mountRoot, readMounts} from './mounts.mjs';
import {t} from './i18n.mjs';

const mounted = new WeakSet();
let threaded = false;

/** Initialize the app runtime. Return false if a Service Worker reload is pending. */
export async function initializeWeb(init, wasmModule, bindingsUrl, desktop = false) {
  const exports = WebAssembly.Module.exports(wasmModule);
  threaded = exports.some(({name}) => name === 'i2app_run_thread_v1');
  if (threaded && !globalThis.crossOriginIsolated) {
    if (!globalThis.isSecureContext) {
      throw Error('This app uses Rust threads. Open the desktop over HTTPS from another device, or use its loopback address on this computer.');
    }
    // Direct links can reach the app page before the desktop bootstrap runs.
    const isolation = await import('./site-isolation.mjs').catch(() => null);
    if (await isolation?.reloadForIsolation()) return false;
    throw Error('Rust threads require cross-origin isolation (COOP and COEP headers)');
  }
  const wasm = await init({module_or_path: wasmModule});
  if (threaded && WebAssembly.Module.imports(wasmModule).some(({module, name}) =>
    module === './i2app-threads.mjs' && (name === 'i2app_spawn_thread_v1' || name === 'i2app_workspace_v1'))) {
    const {configureThreads} = await import(new URL('i2app-threads.mjs', bindingsUrl));
    configureThreads(bindingsUrl, wasmModule, wasm, mountRoot, desktop);
  }
  const filesystem = exports.find(({name}) => /^i2app_mount_file_v\d+$/.test(name));
  if (!filesystem || mounted.has(wasm)) return true;
  const lazy = filesystem.name === 'i2app_mount_file_v2';
  if ((!lazy && filesystem.name !== 'i2app_mount_file_v1')
      || typeof wasm.i2app_mount_buffer_v1 !== 'function'
      || typeof wasm[filesystem.name] !== 'function'
      || !(wasm.memory instanceof WebAssembly.Memory)) {
    throw Error('Unsupported i2app filesystem ABI');
  }
  const encoder = new TextEncoder();
  const files = lazy ? Object.entries(await mountManifest()) : await readMounts();
  for (const [path, contents] of files) {
    const name = encoder.encode(path);
    if (lazy && (!Number.isSafeInteger(contents) || contents < 0)) {
      throw Error(`Invalid mounted file size: ${path}`);
    }
    const length = lazy ? name.length : name.length + contents.length;
    if (length > 0x7fffffff) throw Error(`Mounted file too large: ${path}`);
    const offset = wasm.i2app_mount_buffer_v1(length);
    if (!offset) throw Error(`Could not allocate mounted file: ${path}`);
    const buffer = new Uint8Array(wasm.memory.buffer, offset >>> 0, length);
    buffer.set(name);
    if (!lazy) buffer.set(contents, name.length);
    const status = lazy ? wasm.i2app_mount_file_v2(BigInt(contents)) : wasm.i2app_mount_file_v1(name.length);
    if (status !== 0) {
      throw Error(`Could not mount file: ${path}`);
    }
  }
  mounted.add(wasm);
  return true;
}

export async function compileWasm(url, download = fetch(url)) {
  const response = await download;
  if (!response.ok) throw Error(`Could not load ${url}: HTTP ${response.status}`);
  if (typeof WebAssembly.compileStreaming === 'function' && response.headers.get('Content-Type') === 'application/wasm') {
    return WebAssembly.compileStreaming(response);
  }
  return WebAssembly.compile(await response.arrayBuffer());
}

/** Own the app lifetime, including restarting it with the same factory. */
export async function mount(start, {status = document.querySelector('#status')} = {}) {
  const url = new URL(location.href);
  const threadError = url.searchParams.get('i2app-thread-error');
  if (threadError) {
    url.searchParams.delete('i2app-thread-error');
    history.replaceState(null, '', url);
    const failure = status ?? document.querySelector('#status');
    if (failure) {
      failure.setAttribute('data-startup-error', threadError);
      failure.textContent = t('threadFailed', threadError);
    }
    return;
  }
  const canvas = document.getElementById('canvas');
  const focusCanvas = event => {
    // eframe processes pointerdown before the browser's default focus handling.
    if (event.isTrusted && document.activeElement !== canvas) canvas.focus({preventScroll: true});
  };
  canvas?.addEventListener('pointerdown', focusCanvas, true);
  let handle;
  let stopped = false;
  let pending;
  let generation = 0;
  const reset = new URLSearchParams(location.search).has('observe') ? undefined : () => {
    pending ??= initial.then(async () => {
      if (stopped) throw Error('Application has stopped');
      generation = (generation + 1) >>> 0;
      if (threaded) {
        location.reload();
        return generation;
      }
      release();
      await launch();
      return generation;
    }).finally(() => { pending = undefined; });
    return pending;
  };
  function release() {
    const app = handle;
    handle = null;
    app?.free();
  }
  async function launch() {
    if (status?.hasAttribute('data-startup-error')) {
      status.removeAttribute('data-startup-error');
      status.textContent = t('runtimeLoading');
    }
    try {
      handle = await start({generation, reset});
      if (stopped) release();
      else status?.remove();
    } catch (error) {
      if (status && !stopped) {
        const failure = String(error) || 'Unknown error';
        status.setAttribute('data-startup-error', failure);
        status.textContent = t('runtimeFailed', failure);
        if (!status.isConnected) document.body.append(status);
      }
      throw error;
    }
  }
  const onPageHide = event => {
    if (!event.persisted) stop();
  };
  const onPageShow = event => {
    if (event.persisted && window.parent === window) location.reload();
  };
  const stop = () => {
    stopped = true;
    window.removeEventListener('pagehide', onPageHide);
    window.removeEventListener('pageshow', onPageShow);
    canvas?.removeEventListener('pointerdown', focusCanvas, true);
    // Navigation destroys the document's Workers and shared memory together.
    // Avoid freeing a running threaded App during that teardown.
    if (!threaded) release();
  };
  window.addEventListener('pagehide', onPageHide);
  window.addEventListener('pageshow', onPageShow);
  const initial = Promise.resolve().then(launch);
  try {
    await initial;
    return stop;
  } catch (error) {
    stop();
    throw error;
  }
}
