// Resolve local package assets through the page that owns the File. Keeping
// the bytes in that page also lets this worker restart without losing installs.
self.addEventListener('install', event => event.waitUntil(self.skipWaiting()));
self.addEventListener('activate', event => event.waitUntil(self.clients.claim()));
self.addEventListener('message', ({data, source, ports}) => {
  if (data === 'client-id' && source?.id) ports[0]?.postMessage(source.id);
});

self.addEventListener('fetch', event => {
  const scope = new URL('local-apps/', self.registration.scope);
  const url = new URL(event.request.url);
  if (url.origin === scope.origin && url.pathname.startsWith(scope.pathname)) {
    event.respondWith(serve(event.request, url.pathname.slice(scope.pathname.length)));
  }
});

async function serve(request, path) {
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
