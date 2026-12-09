let spawn;
let filesystemMemory;
let sharedWorkspace = false;
let mountRoot;
const workspaceError = -9;

// Synchronous Rust file reads run in the requesting Worker. The UI thread
// never waits for the network.
export function i2app_read_mount_v2(pathAddress, pathLength, offset, address, length) {
  if (typeof document !== 'undefined') return -10;
  try {
    const pathBytes = new Uint8Array(filesystemMemory.buffer, pathAddress >>> 0, pathLength);
    const path = new TextDecoder().decode(pathBytes.slice());
    const target = new URL(path.split('/').map(encodeURIComponent).join('/'), mountRoot);
    const start = Number(offset);
    const end = start + length - 1;
    const request = new XMLHttpRequest();
    request.open('GET', target, false);
    request.responseType = 'arraybuffer';
    request.timeout = 30_000;
    request.setRequestHeader('Range', `bytes=${start}-${end}`);
    request.send();
    if (request.status === 404) return -1;
    if (request.status === 416 && /^bytes \*\/\d+$/.test(request.getResponseHeader('Content-Range') ?? '')) return 0;
    if (![200, 206].includes(request.status)) return -2;
    const bytes = new Uint8Array(request.response);
    let chunk;
    if (request.status === 206) {
      const range = /^bytes (\d+)-(\d+)\/\d+$/.exec(request.getResponseHeader('Content-Range') ?? '');
      if (!range || Number(range[1]) !== start || Number(range[2]) !== start + bytes.length - 1
          || bytes.length > length) return -2;
      chunk = bytes;
    } else {
      // A static host can ignore Range and send the entire file.
      chunk = bytes.subarray(start, end + 1);
    }
    new Uint8Array(filesystemMemory.buffer, address >>> 0, chunk.length).set(chunk);
    return chunk.length;
  } catch {
    return -2;
  }
}

export function i2app_workspace_available_v1() {
  return Number(sharedWorkspace);
}

export function i2app_workspace_v1(operation, handle, position, address, length, result, capacity) {
  if (!sharedWorkspace || !filesystemMemory) return workspaceError;
  if (length > 65536 || capacity > 65536) return -6;
  const mailbox = new SharedArrayBuffer(8 + capacity);
  const status = new Int32Array(mailbox, 0, 2);
  const bytes = new Uint8Array(filesystemMemory.buffer, address >>> 0, length);
  postMessage({type: 'workspace', mailbox, operation, handle, position: Number(position), data: bytes.slice()});
  if (Atomics.wait(status, 0, 0, 6500) === 'timed-out') return workspaceError;
  const count = Atomics.load(status, 1);
  if (capacity && count > 0) {
    new Uint8Array(filesystemMemory.buffer, result >>> 0, count)
      .set(new Uint8Array(mailbox, 8, count));
  }
  return count;
}

export function answerWorkspace({mailbox, operation, handle, position, data}, exchange) {
  const status = new Int32Array(mailbox, 0, 2);
  let count = workspaceError;
  try {
    const reply = exchange(operation, handle, position, data);
    if (reply instanceof Uint8Array) {
      const output = new Uint8Array(mailbox, 8);
      if (operation !== 12 && reply.byteLength > output.byteLength) {
        count = -8;
      } else {
        count = Math.min(output.byteLength, reply.byteLength);
        output.set(reply.subarray(0, count));
      }
    } else if (Number.isSafeInteger(reply)) {
      count = reply;
    }
  } finally {
    Atomics.store(status, 1, count);
    Atomics.store(status, 0, 1);
    Atomics.notify(status, 0, 1);
  }
}

// These imports are called directly by the threaded Rust standard library.
export function i2app_spawn_thread_v1(task, stack) {
  try {
    if (!spawn) return 1;
    spawn(task, stack);
    return 0;
  } catch {
    return 1;
  }
}

export function i2app_thread_can_block_v1() {
  return typeof document === 'undefined' ? 1 : 0;
}

export function i2app_thread_parallelism_v1() {
  return navigator.hardwareConcurrency ?? 0;
}

export function configureThreads(bindingsUrl, module, wasm, filesUrl, desktop) {
  if (spawn) return;
  if (!(wasm.memory?.buffer instanceof SharedArrayBuffer)
      || typeof wasm.__wbindgen_thread_destroy !== 'function') {
    throw Error('Threaded i2app bindings must use wasm-bindgen shared memory');
  }
  filesystemMemory = wasm.memory;
  mountRoot = filesUrl;
  sharedWorkspace = desktop;
  const configuration = {bindingsUrl, module, memory: wasm.memory, filesUrl, sharedWorkspace};
  if (desktop) {
    postMessage({type: 'threads', configuration});
    spawn = (task, stack) => postMessage({type: 'spawn', task, stack});
  } else {
    spawn = startThreads(configuration, data => {
      if (data.type !== 'failed') return;
      // Discard an instance with a failed Rust thread and show its error on reload.
      const url = new URL(location.href);
      url.searchParams.set('i2app-thread-error', String(data.error).slice(0, 512));
      location.replace(url);
    }).spawn;
  }
}

export function startThreads(configuration, receive) {
  const workers = new Set();
  const url = new URL('i2app-threads.mjs', configuration.bindingsUrl);
  const fail = error => receive({type: 'failed', error});
  function start(task, stack) {
    const worker = new Worker(url, {type: 'module'});
    workers.add(worker);
    worker.addEventListener('error', event => {
      event.preventDefault();
      fail(event.message || 'Could not start a Rust Web Worker');
    });
    worker.addEventListener('messageerror', () => fail('Could not read a Rust Web Worker message'));
    worker.addEventListener('message', ({data}) => {
      if (data.type === 'spawn') start(data.task, data.stack);
      else if (data.type === 'finished') workers.delete(worker);
      else receive(data);
    });
    try {
      worker.postMessage({...configuration, task, stack});
    } catch (error) {
      workers.delete(worker);
      worker.terminate();
      fail(error.message);
    }
  }
  return {spawn: start, close() {
    for (const worker of workers) worker.terminate();
    workers.clear();
  }};
}

if (typeof DedicatedWorkerGlobalScope !== 'undefined'
    && self instanceof DedicatedWorkerGlobalScope
    && self.location.href === import.meta.url) {
  // Nested spawns go through the browser UI. The spawning Worker can join
  // immediately because the UI handles the request independently.
  spawn = (task, stack) => postMessage({type: 'spawn', task, stack});
  self.i2appRequestRepaint = delay => postMessage({type: 'repaint', delay});
  self.addEventListener('message', async ({data}) => {
    try {
      const {bindingsUrl, module, memory, task, stack, filesUrl} = data;
      const {default: init} = await import(bindingsUrl);
      const wasm = await init({module_or_path: module, memory, thread_stack_size: stack});
      filesystemMemory = wasm.memory;
      mountRoot = filesUrl;
      sharedWorkspace = data.sharedWorkspace;
      wasm.i2app_run_thread_v1(task);
      wasm.__wbindgen_thread_destroy(0, 0, 0);
    } catch (error) {
      postMessage({type: 'failed', error: String(error)});
    } finally {
      postMessage({type: 'finished'});
      self.close();
    }
  }, {once: true});
}
