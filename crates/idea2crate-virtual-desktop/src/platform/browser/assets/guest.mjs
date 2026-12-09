const origin = location.origin;
// The Web entry reads this marker when it starts, including prebuilt apps.
const host = document.createElement('meta');
host.name = 'sandbox-host';
host.content = origin;
document.head.append(host);

const post = data => parent.postMessage(data, origin);
const slowReadDelay = 750;
let readTimer;
let showingRead = false;
window.i2appMountReading = pending => {
  if (pending) {
    if (readTimer === undefined && !showingRead) {
      readTimer = setTimeout(() => {
        readTimer = undefined;
        showingRead = true;
        post({type: 'slow-mount-read', pending: true});
      }, slowReadDelay);
    }
  } else {
    clearTimeout(readTimer);
    readTimer = undefined;
    if (showingRead) {
      showingRead = false;
      post({type: 'slow-mount-read', pending: false});
    }
  }
};
const status = document.querySelector('#status');
new MutationObserver(() => {
  const message = status.dataset.startupError;
  if (message) post({type: 'startup-error', message});
}).observe(status, {attributes: true, attributeFilter: ['data-startup-error']});

document.addEventListener('pointerdown', event => {
  if (event.isTrusted) post({type: 'activate'});
}, true);
document.addEventListener('dragover', event => {
  if (event.dataTransfer.types.includes('Files')) event.preventDefault();
});
document.addEventListener('drop', event => {
  const [file] = event.dataTransfer.files;
  if (!event.isTrusted || !file?.name.toLowerCase().endsWith('.i2app')) return;
  event.preventDefault();
  post({type: 'install', file});
});

let requestId = 0;
function request(type, fields, timeoutMs = 5000) {
  return new Promise((resolve, reject) => {
    const id = ++requestId;
    function receive(event) {
      if (event.source !== parent || event.origin !== origin ||
          event.data?.type !== type + '-result' || event.data.id !== id) return;
      cleanup();
      if (event.data.error) reject(Error(event.data.error));
      else resolve(event.data.value);
    }
    const timer = setTimeout(() => {
      cleanup();
      reject(Error('No response from the desktop'));
    }, timeoutMs);
    function cleanup() {
      clearTimeout(timer);
      window.removeEventListener('message', receive);
    }
    window.addEventListener('message', receive);
    post({type, id, ...fields});
  });
}
window.sandboxDesktopSettings = (action, value) => request('settings', {action, value});
window.sandboxCaptureDesktop = () => request('capture', undefined, 70_000);
window.sandboxWorkspaceFiles = (operation, handle, value, data) =>
  request('workspace-files', {operation, handle, value, data});

window.addEventListener('message', event => {
  if (event.origin === origin && event.source === parent &&
      ['show', 'focus'].includes(event.data?.type)) document.querySelector('canvas')?.focus();
});
