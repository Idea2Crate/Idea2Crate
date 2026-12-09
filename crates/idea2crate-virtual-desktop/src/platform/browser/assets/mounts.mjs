async function read(path) {
  const response = await fetch(new URL(path, import.meta.url));
  if (!response.ok) throw Error(`Could not load ${path}: HTTP ${response.status}`);
  return response;
}

export const mountRoot = new URL('./files/', import.meta.url).href;

export async function mountManifest() {
  return (await read('./mounts.json')).json();
}

export async function readMounts() {
  const manifest = await mountManifest();
  const paths = Array.isArray(manifest) ? manifest : Object.keys(manifest);
  return Promise.all(paths.map(async path => {
    const url = new URL(path.split('/').map(encodeURIComponent).join('/'), mountRoot);
    return [path, new Uint8Array(await (await read(url)).arrayBuffer())];
  }));
}
