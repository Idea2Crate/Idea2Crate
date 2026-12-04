const isolationUrl = import.meta.url;

/** Return true when navigation has been requested to enable shared memory. */
export async function reloadForIsolation() {
  const workers = navigator.serviceWorker;
  // A controlled page has already gone through the isolation response path.
  // If it still is not isolated, a reload would only repeat the failure.
  if (!workers || workers.controller?.scriptURL === isolationUrl) return false;

  const scope = new URL('./', isolationUrl).href;
  const existing = await workers.getRegistration(scope);
  const worker = existing?.installing ?? existing?.waiting ?? existing?.active;
  if (existing?.scope === scope && worker && worker.scriptURL !== isolationUrl) {
    throw Error('This site already has a Service Worker for the export directory');
  }

  await workers.register(isolationUrl, {type: 'module'});
  if (workers.controller?.scriptURL !== isolationUrl) {
    const listeners = new AbortController();
    let timer;
    try {
      await new Promise((resolve, reject) => {
        timer = setTimeout(() => reject(Error('Timed out waiting for the isolation Service Worker')), 5000);
        workers.addEventListener('controllerchange', () => {
          if (workers.controller?.scriptURL === isolationUrl) resolve();
        }, {signal: listeners.signal});
        if (workers.controller?.scriptURL === isolationUrl) resolve();
      });
    } finally {
      clearTimeout(timer);
      listeners.abort();
    }
  }
  location.reload();
  return true;
}

if (typeof ServiceWorkerGlobalScope !== 'undefined' && self instanceof ServiceWorkerGlobalScope) {
  self.addEventListener('install', event => event.waitUntil(self.skipWaiting()));
  self.addEventListener('activate', event => event.waitUntil(self.clients.claim()));
  self.addEventListener('fetch', event => {
    const {request} = event;
    if (!request.url.startsWith(self.registration.scope)
        || (request.method !== 'GET' && request.method !== 'HEAD')) return;

    event.respondWith((async () => {
      const response = await fetch(request);
      if (response.type !== 'basic' || response.redirected) return response;
      const headers = new Headers(response.headers);
      headers.set('Cross-Origin-Opener-Policy', 'same-origin');
      headers.set('Cross-Origin-Embedder-Policy', 'require-corp');
      return new Response(response.body, {
        status: response.status,
        statusText: response.statusText,
        headers,
      });
    })());
  });
}
