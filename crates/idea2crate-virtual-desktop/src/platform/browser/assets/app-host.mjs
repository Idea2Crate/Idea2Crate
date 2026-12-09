// Own an application's canvas, input and Worker in the desktop document.
import {bindInput} from './app-input.mjs';
import {answerWorkspace, startThreads} from './i2app-threads.mjs';

const waitCursorDelay = 1000;
const probeInterval = 150;
const cursors = {
  None: 'none', PointingHand: 'pointer', Crosshair: 'crosshair', Text: 'text',
  VerticalText: 'vertical-text', Wait: 'wait', Progress: 'progress', Move: 'move',
  Grab: 'grab', Grabbing: 'grabbing', NotAllowed: 'not-allowed', ContextMenu: 'context-menu',
  ResizeHorizontal: 'ew-resize', ResizeVertical: 'ns-resize', ResizeNeSw: 'nesw-resize',
  ResizeNwSe: 'nwse-resize', ResizeColumn: 'col-resize', ResizeRow: 'row-resize',
  ZoomIn: 'zoom-in', ZoomOut: 'zoom-out', Copy: 'copy', Alias: 'alias', Help: 'help',
};

export function startApp(canvas, address, receive, {observe, generation, reset, workspace, clipboard}) {
  const lifetime = new AbortController();
  const {signal} = lifetime;
  canvas.tabIndex = 0;
  canvas.setAttribute('aria-label', canvas.title);
  const size = () => [
    Math.max(1, Math.round(canvas.clientWidth * devicePixelRatio)),
    Math.max(1, Math.round(canvas.clientHeight * devicePixelRatio)),
    devicePixelRatio,
  ];
  let worker;
  const send = (data, transfer = []) => worker?.postMessage(data, transfer);
  async function paste(data, viewport) {
    const value = await clipboard.read(data);
    if (value !== null) send({type: 'paste', value, viewport});
  }
  const input = bindInput(canvas, send, () => receive({type: 'activate'}), {
    connected: () => clipboard.connected,
    paste,
  }, signal);
  let threads;
  let snapshot;
  let appCursor = '';
  let unresponsive = false;
  let probeId = 0;
  let probeTimer;
  function updateCursor() {
    const cursor = unresponsive ? 'wait' : appCursor;
    if (canvas.style.cursor !== cursor) canvas.style.cursor = cursor;
  }
  function resetProbe() {
    clearTimeout(probeTimer);
    probeId++;
    unresponsive = false;
    updateCursor();
  }
  function probeWorker() {
    // Keep one outstanding probe. A reply uses the Worker event loop even
    // when the application has no frames to draw.
    send({type: 'probe', id: ++probeId});
    probeTimer = setTimeout(() => {
      unresponsive = true;
      updateCursor();
    }, waitCursorDelay);
  }
  function updateMonitoring() {
    resetProbe();
    if (document.visibilityState === 'visible') probeWorker();
  }
  function stopMonitoring() {
    document.removeEventListener('visibilitychange', updateMonitoring);
    resetProbe();
  }
  canvas.idea2crateVirtualDesktop = {
    address: address.href,
    snapshot: () => snapshot && {...snapshot, ...clipboard.observation},
    reset: observe ? undefined : reset,
  };
  function received({data}) {
    if (signal.aborted) return;
    if (data.type === 'snapshot') {
      const firstFrame = snapshot === undefined;
      snapshot = data.snapshot;
      appCursor = cursors[data.cursor] ?? '';
      updateCursor();
      input.update(data.ime);
      if (firstFrame) {
        document.addEventListener('visibilitychange', updateMonitoring, {signal});
        updateMonitoring();
      }
    } else if (data.type === 'layers') {
      receive({...data, api: '1.0'});
    } else if (data.type === 'probe-reply' && data.id === probeId) {
      resetProbe();
      probeTimer = setTimeout(probeWorker, probeInterval);
    } else if (data.type === 'threads') {
      threads = startThreads(data.configuration, data => received({data}));
    } else if (data.type === 'spawn') {
      threads?.spawn(data.task, data.stack);
    } else if (data.type === 'workspace') {
      answerWorkspace(data, workspace);
    } else if (data.type === 'clipboard-write') {
      clipboard.write(data.value);
    } else if (data.type === 'clipboard-read') {
      paste(undefined, data.viewport);
    } else if (data.type === 'repaint') {
      send(data);
    } else if (data.type === 'open-url') {
      const url = URL.parse(data.url, location.href);
      if (url && ['http:', 'https:', 'mailto:'].includes(url.protocol)) {
        window.open(url.href, '_blank', 'noopener,noreferrer');
      }
    } else if (data.type === 'failed') {
      fail(data.error);
    } else {
      receive(data);
    }
  }
  function fail(message) {
    if (!signal.aborted) receive({type: 'startup-error', message});
  }
  const resize = new ResizeObserver(() => send({type: 'resize', size: size()}));
  async function boot() {
    const response = await fetch(new URL('version.json', address), {signal});
    if (!response.ok) throw Error(`Could not load application metadata (HTTP ${response.status})`);
    const {entry, runtime = 'web'} = await response.json();
    if (runtime !== 'web' || typeof entry !== 'string' || !entry.endsWith('.js')) {
      throw Error('The virtual desktop requires a WebAssembly app with a JavaScript entry');
    }
    signal.throwIfAborted();
    const bindingsUrl = new URL(encodeURIComponent(entry), address).href;
    const wasmUrl = bindingsUrl.replace(/\.js$/, '_bg.wasm');
    const offscreen = canvas.transferControlToOffscreen();
    worker = new Worker(new URL('app-worker.mjs', address), {type: 'module'});
    worker.addEventListener('message', received, {signal});
    worker.addEventListener('error', event => fail(event.message), {signal});
    worker.addEventListener('messageerror', () => fail('Could not receive a Worker message'), {signal});
    send({type: 'start', canvas: offscreen, bindingsUrl, wasmUrl, title: canvas.title,
      size: size(), generation, observe}, [offscreen]);
    resize.observe(canvas);
  }
  boot().catch(error => fail(error.message));
  return {
    send(data, transfer) {
      if (data.type === 'show' || data.type === 'focus') input.focus();
      send(data, transfer);
    },
    close() {
      lifetime.abort();
      stopMonitoring();
      resize.disconnect();
      worker?.terminate();
      threads?.close();
      worker = undefined;
      delete canvas.idea2crateVirtualDesktop;
    },
  };
}
