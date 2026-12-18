const isolationUrl = import.meta.url;

/** Return true when navigation has been requested to enable shared memory. */
export async function reloadForIsolation() {
  const workers = navigator.serviceWorker;
  // A controlled page has already gone through the isolation response path.
  // If it still is not isolated, a reload would only repeat the failure.
  if (!workers || workers.controller?.scriptURL === isolationUrl) return false;

  await pageWorker();
  location.reload();
  return true;
}

/** Isolation and local installs must share the registration for this directory. */
export async function pageWorker() {
  const workers = navigator.serviceWorker;
  const scope = new URL('./', isolationUrl).href;
  const registration = await workers.getRegistration(scope);
  const existing = registration?.scope === scope ? registration : null;
  const worker = existing?.installing ?? existing?.waiting ?? existing?.active;
  const legacy = new URL('local-app-worker.mjs', scope).href;
  if (worker && ![isolationUrl, legacy].includes(worker.scriptURL)) {
    throw Error('This site already has a Service Worker for the export directory');
  }

  // A previous export may still control this page at the same URL, without install support.
  const current = worker?.scriptURL === isolationUrl && existing.active
    ? await existing.update()
    : await workers.register(isolationUrl, {type: 'module', updateViaCache: 'none'});
  const next = current.installing ?? current.waiting ?? current.active;
  if (!next) throw Error('Could not register the desktop Service Worker');
  if (workers.controller !== next) {
    const listeners = new AbortController();
    let timer;
    try {
      await new Promise((resolve, reject) => {
        timer = setTimeout(() => reject(Error('Timed out waiting for the site Service Worker')), 5000);
        workers.addEventListener('controllerchange', () => {
          if (workers.controller === next) resolve();
        }, {signal: listeners.signal});
        if (workers.controller === next) resolve();
      });
    } finally {
      clearTimeout(timer);
      listeners.abort();
    }
  }
  return workers.controller;
}

if (typeof ServiceWorkerGlobalScope !== 'undefined' && self instanceof ServiceWorkerGlobalScope) {
  self.addEventListener('install', event => event.waitUntil(self.skipWaiting()));
  self.addEventListener('activate', event => event.waitUntil(self.clients.claim()));
  self.addEventListener('message', ({data, source, ports}) => {
    if (data === 'client-id' && source?.id) ports[0]?.postMessage(source.id);
  });

  const root = self.registration.scope;
  const local = new URL('local-apps/', root);
  self.addEventListener('fetch', event => {
    const {request} = event;
    if (!request.url.startsWith(root)) return;
    if (request.url.startsWith(local.href)) {
      event.respondWith(serveLocal(request, new URL(request.url).pathname.slice(local.pathname.length)));
      return;
    }
    if (request.method !== 'GET' && request.method !== 'HEAD') return;

    event.respondWith((async () => {
      // Revalidate the entry page, catalog and runtime together. App files live in versioned subdirectories.
      const revalidate = request.cache === 'default' && new URL('.', request.url).href === root;
      const response = await fetch(request, revalidate ? {cache: 'no-cache'} : undefined);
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

// Resolve local package assets through the page that owns the File. Keeping
// the bytes in that page also lets this worker restart without losing installs.
async function serveLocal(request, path) {
  if (!['GET', 'HEAD'].includes(request.method)) return new Response(null, {status: 405});
  const [owner, key, ...parts] = path.split('/');
  const client = await self.clients.get(owner);
  if (!client) return new Response(null, {status: 404});
  const channel = new MessageChannel();
  let timer;
  try {
    const file = await new Promise(resolve => {
      timer = setTimeout(() => resolve(null), 5000);
      channel.port1.onmessage = ({data}) => resolve(data);
      client.postMessage({key, name: decodeURIComponent(parts.join('/'))}, [channel.port2]);
    });
    if (!(file instanceof Blob)) return new Response(null, {status: 404});
    const name = parts.at(-1);
    const type = file.type || ({
      html: 'text/html',
      js: 'text/javascript',
      mjs: 'text/javascript',
      wasm: 'application/wasm',
      png: 'image/png',
      json: 'application/json',
    }[name.split('.').at(-1)] ?? 'application/octet-stream');
    const headers = new Headers({
      'Content-Type': type,
      'Cache-Control': 'no-store',
      'Cross-Origin-Opener-Policy': 'same-origin',
      'Cross-Origin-Embedder-Policy': 'require-corp',
      'Accept-Ranges': 'bytes',
    });
    let body = file;
    let status = 200;
    const range = /^bytes=(\d*)-(\d*)$/.exec(request.headers.get('Range') ?? '');
    if (request.method === 'GET' && range && (range[1] || range[2])) {
      const start = range[1] ? Number(range[1]) : Math.max(0, file.size - Number(range[2]));
      const end = range[1] && range[2] ? Math.min(file.size, Number(range[2]) + 1) : file.size;
      if (start >= end) {
        headers.set('Content-Range', `bytes */${file.size}`);
        return new Response(null, {status: 416, headers});
      }
      headers.set('Content-Range', `bytes ${start}-${end - 1}/${file.size}`);
      body = file.slice(start, end);
      status = 206;
    }
    headers.set('Content-Length', body.size);
    return new Response(request.method === 'HEAD' ? null : body, {status, headers});
  } catch {
    return new Response(null, {status: 404});
  } finally {
    clearTimeout(timer);
    channel.port1.close();
  }
}
