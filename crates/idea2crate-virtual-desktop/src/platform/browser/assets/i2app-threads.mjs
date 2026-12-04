let spawn;
let filesystemMemory;
let sharedWorkspace = false;
const workspaceError = -9;

export function i2app_workspace_available_v1() {
  return Number(sharedWorkspace);
}

export function i2app_workspace_v1(operation, handle, position, address, length, result, capacity) {
  if (!sharedWorkspace || !filesystemMemory) return workspaceError;
  if (typeof document !== 'undefined') {
    if (operation !== 10) return -10; // A Window cannot block on a Worker reply.
    window.sandboxWorkspaceFiles(operation, handle, 0, new Uint8Array()).catch(() => {});
    return 0;
  }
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

async function answerWorkspace({mailbox, operation, handle, position, data}) {
  const status = new Int32Array(mailbox, 0, 2);
  let count = workspaceError;
  try {
    const reply = await window.sandboxWorkspaceFiles(operation, handle, position, data);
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

export function configureThreads(bindingsUrl, module, wasm) {
  if (spawn) return;
  if (!(wasm.memory?.buffer instanceof SharedArrayBuffer)
      || typeof wasm.__wbindgen_thread_destroy !== 'function') {
    throw Error('Threaded i2app bindings must use wasm-bindgen shared memory');
  }
  filesystemMemory = wasm.memory;
  sharedWorkspace = window.parent !== window && typeof window.sandboxWorkspaceFiles === 'function';
  let failed = false;
  function fail(message) {
    if (failed) return;
    failed = true;
    // A panic or failed Worker startup can leave tasks waiting on shared state.
    // Discard the Wasm instance rather than running app code against that state.
    const url = new URL(location.href);
    url.searchParams.set('i2app-thread-error', String(message).slice(0, 512));
    location.replace(url);
  }
  function startWorker(task, stack) {
    if (failed) throw Error('Worker runtime has failed');
    const worker = new Worker(import.meta.url, {type: 'module'});
    worker.addEventListener('error', event => {
      event.preventDefault();
      fail(event.message || 'Could not start a Rust Web Worker');
    });
    worker.addEventListener('messageerror', () => fail('Could not read a Rust Web Worker message'));
    worker.addEventListener('message', ({data}) => {
      switch (data.type) {
        case 'spawn':
          try {
            startWorker(data.task, data.stack);
          } catch (error) {
            fail(error);
          }
          break;
        case 'failed':
          fail(data.error);
          break;
        case 'workspace':
          answerWorkspace(data).catch(() => {});
          break;
      }
    });
    try {
      worker.postMessage({bindingsUrl, module, memory: wasm.memory, task, stack, sharedWorkspace});
    } catch (error) {
      worker.terminate();
      throw error;
    }
  }
  spawn = startWorker;
}

if (typeof DedicatedWorkerGlobalScope !== 'undefined'
    && self instanceof DedicatedWorkerGlobalScope
    && self.location.href === import.meta.url) {
  // Nested spawns go through the browser UI. The spawning Worker can join
  // immediately because the UI handles the request independently.
  spawn = (task, stack) => postMessage({type: 'spawn', task, stack});
  self.addEventListener('message', async ({data}) => {
    try {
      const {bindingsUrl, module, memory, task, stack} = data;
      const {default: init} = await import(bindingsUrl);
      const wasm = await init({module_or_path: module, memory, thread_stack_size: stack});
      filesystemMemory = wasm.memory;
      sharedWorkspace = data.sharedWorkspace;
      wasm.i2app_run_thread_v1(task);
      wasm.__wbindgen_thread_destroy(0, 0, 0);
    } catch (error) {
      postMessage({type: 'failed', error: String(error)});
    } finally {
      self.close();
    }
  }, {once: true});
}
