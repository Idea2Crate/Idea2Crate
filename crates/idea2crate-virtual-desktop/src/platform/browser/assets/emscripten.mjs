import {readMounts} from './mounts.mjs';

export async function startEmscripten(init, options) {
  const files = await readMounts();
  const {wasmModule} = options;
  const runtime = await new Promise((resolve, reject) => init({
    instantiateWasm(imports, receive) {
      WebAssembly.instantiate(wasmModule, imports)
        .then(instance => receive(instance, wasmModule))
        .catch(reject);
      return {};
    },
    preRun: [({FS}) => {
      FS.mkdirTree('/workspace');
      for (const [path, bytes] of files) {
        const destination = `/workspace/${path}`;
        FS.mkdirTree(destination.slice(0, destination.lastIndexOf('/')));
        FS.writeFile(destination, bytes);
      }
      FS.chdir('/workspace');
    }],
  }).then(resolve, reject));
  return runtime.start(options);
}
