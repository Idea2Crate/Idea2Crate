async function read(path) {
  const response = await fetch(new URL(path, import.meta.url));
  if (!response.ok) throw Error(`Could not load ${path}: HTTP ${response.status}`);
  return response;
}

export async function readMounts() {
  const paths = await (await read('./mounts.json')).json();
  return Promise.all(paths.map(async path => {
    const url = './files/' + path.split('/').map(encodeURIComponent).join('/');
    return [path, new Uint8Array(await (await read(url)).arrayBuffer())];
  }));
}
