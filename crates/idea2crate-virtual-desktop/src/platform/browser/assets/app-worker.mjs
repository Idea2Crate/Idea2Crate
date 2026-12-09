// Run one egui app on a canvas transferred from the desktop document.
import {compileWasm, initializeWeb} from './launch.mjs';

let app;
let size;
let lastLayers;
let animation;
let timer;
let deadline = Infinity;
let stopped = false;
let nextRequest = 0;
const requests = new Map();
function request(type, fields) {
  const id = ++nextRequest;
  const result = Promise.withResolvers();
  requests.set(id, result);
  postMessage({type, id, ...fields});
  return result.promise;
}
self.sandboxCaptureDesktop = () => request('capture');
self.sandboxDesktopSettings = (action, value) => request('settings', {action, value});

function repaint(delay = 0) {
  if (stopped || animation !== undefined) return;
  const target = performance.now() + delay;
  if (target >= deadline) return;
  clearTimeout(timer);
  deadline = Infinity;
  if (delay > 0) {
    deadline = target;
    timer = setTimeout(() => {
      deadline = Infinity;
      repaint();
    }, delay);
  } else {
    animation = requestAnimationFrame(time => {
      animation = undefined;
      render(time);
    });
  }
}
self.i2appRequestRepaint = repaint;

function fail(error) {
  stopped = true;
  clearTimeout(timer);
  if (animation !== undefined) cancelAnimationFrame(animation);
  postMessage({type: 'failed', error: String(error)});
}

function render(time) {
  try {
    const frame = app.frame(time / 1000);
    const layers = JSON.stringify(frame.layers);
    if (layers !== lastLayers) {
      lastLayers = layers;
      postMessage({type: 'layers', layers: frame.layers});
    }
    for (const url of frame.links) postMessage({type: 'open-url', url});
    postMessage({type: 'snapshot', snapshot: frame.snapshot, cursor: frame.cursor, ime: frame.ime});
  } catch (error) {
    fail(error);
  }
}

self.onmessage = async ({data}) => {
  try {
    switch (data.type) {
      case 'start': {
        const {canvas, bindingsUrl, wasmUrl, title, generation, observe} = data;
        size = data.size;
        const [{default: init, start_worker}, module] = await Promise.all([
          import(bindingsUrl), compileWasm(wasmUrl),
        ]);
        if (!start_worker) throw Error('Rebuild this app with the Virtual Desktop Worker entry.');
        if (!await initializeWeb(init, module, bindingsUrl, true)) return;
        app = start_worker(canvas, title, generation, observe);
        app.resize(...size);
        postMessage({type: 'appearance-ready'});
        break;
      }
      case 'resize':
        size = data.size;
        app?.resize(...size);
        break;
      case 'pointer': app?.pointer(data.kind, data.x, data.y, data.button, data.modifiers); break;
      case 'wheel': app?.wheel(data.x, data.y, data.mode, data.modifiers); break;
      case 'keyboard': app?.keyboard(data.key, data.pressed, data.repeat, data.modifiers); break;
      case 'text': app?.text(data.text); break;
      case 'ime': app?.ime(data.phase, data.text); break;
      case 'focused': app?.focused(data.focused); break;
      case 'clipboard': app?.clipboard(data.operation); break;
      case 'paste': app?.paste(data.value, data.viewport); break;
      case 'probe': postMessage({type: 'probe-reply', id: data.id}); return;
      case 'repaint': repaint(data.delay); return;
      case 'capture-result':
      case 'settings-result': {
        const result = requests.get(data.id);
        requests.delete(data.id);
        if (data.error) result?.reject(Error(data.error));
        else result?.resolve(data.value);
        break;
      }
      default: app?.command(data);
    }
    if (app) repaint();
  } catch (error) {
    fail(error);
  }
};
