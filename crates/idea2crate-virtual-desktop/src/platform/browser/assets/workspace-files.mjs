// The writable layer belongs to one desktop document. Guests only receive copies of replies.
const limit = 64 * 1024 * 1024;
const maxEntries = 1024;
const maxChunk = 64 * 1024;
const encoder = new TextEncoder();
const decoder = new TextDecoder('utf-8', {fatal: true});
const directory = () => ({directory: true});
const file = () => ({directory: false, bytes: new Uint8Array(), size: 0, readOnly: false});
const parent = path => path.slice(0, path.lastIndexOf('/'));
const inside = (path, folder) => path.startsWith(folder + '/');

// Keep these values aligned with the filesystem import in the threaded sysroot.
const error = {
  missing: -1, exists: -2, notDirectory: -3, isDirectory: -4, permission: -5,
  invalid: -6, notEmpty: -7, full: -8, transport: -9,
};

function pathFrom(text) {
  if (text === '') return '';
  if (!text.startsWith('/') || text.length > 4096 ||
      text.slice(1).split('/').some(part => !part || part === '.' || part === '..' || part.includes('\0'))) {
    throw error.invalid;
  }
  return text;
}

export class WorkspaceFiles {
  #entries = new Map([['', directory()]]);
  #handles = new Map();
  #next = 1;
  #bytes = 0;

  closeGuest(guest) {
    const handles = this.#handles.get(guest);
    this.#handles.delete(guest);
    for (const {node} of handles?.values() ?? []) this.#release(node);
  }

  #release(node) {
    if (--node.references === 0) this.#bytes -= node.bytes.byteLength;
  }

  #get(path) {
    const entry = this.#entries.get(path);
    if (!entry) throw error.missing;
    return entry;
  }

  #checkParent(path, creating = false) {
    if (!path) throw error.permission;
    if (!this.#get(parent(path)).directory) throw error.notDirectory;
    if (creating && this.#entries.size >= maxEntries) throw error.full;
  }

  #dropEntry(path) {
    const node = this.#entries.get(path);
    if (!node) return;
    this.#entries.delete(path);
    if (!node.directory) this.#release(node);
  }

  #resize(node, size) {
    const capacity = node.bytes.byteLength;
    const remaining = limit - this.#bytes + capacity;
    if (size < 0 || !Number.isSafeInteger(size) || size > remaining) throw error.full;
    if (size > capacity || size < capacity / 4) {
      const nextCapacity = size > capacity ? Math.min(remaining, Math.max(size, capacity * 2)) : size;
      const next = new Uint8Array(nextCapacity);
      next.set(node.bytes.subarray(0, Math.min(size, node.size)));
      node.bytes = next;
      this.#bytes += nextCapacity - capacity;
    } else if (size < node.size) {
      node.bytes.fill(0, size, node.size);
    }
    node.size = size;
  }

  #metadata(node) {
    const bytes = new Uint8Array(6);
    const metadata = new DataView(bytes.buffer);
    metadata.setUint32(0, node.directory ? 0 : node.size, true);
    bytes[4] = Number(node.directory);
    bytes[5] = Number(node.readOnly ?? false);
    return bytes;
  }

  call(guest, op, id, value, data) {
    if (!Number.isSafeInteger(id) || id < 0 || !Number.isSafeInteger(value) ||
        !(data instanceof Uint8Array) || data.byteLength > maxChunk) return error.invalid;
    try {
      if (op >= 10) {
        const handles = this.#handles.get(guest);
        const handle = handles?.get(id);
        if (!handle) throw error.missing;
        const {node, read, write, append} = handle;
        switch (op) {
          case 10: // Close.
            handles.delete(id);
            if (!handles.size) this.#handles.delete(guest);
            this.#release(node);
            return 0;
          case 11: // Metadata for an open file.
            return this.#metadata(node);
          case 12: // Read at the caller's file position.
            if (!read) throw error.permission;
            if (value < 0 || data.length) throw error.invalid;
            return node.bytes.slice(Math.min(value, node.size), Math.min(value + maxChunk, node.size));
          case 13: { // Append chooses the end here, atomically across guests.
            if (!write || node.readOnly) throw error.permission;
            const offset = append ? node.size : value;
            if (offset < 0) throw error.invalid;
            if (offset + data.length > node.size) this.#resize(node, offset + data.length);
            node.bytes.set(data, offset);
            return offset + data.length;
          }
          case 14:
            if (!write || node.readOnly) throw error.permission;
            this.#resize(node, value);
            return 0;
          case 15:
            node.readOnly = Boolean(value);
            return 0;
          default:
            throw error.invalid;
        }
      }
      const [path, other, ...extra] = decoder.decode(data).split('\0');
      if (extra.length || (other !== undefined) !== (op === 6)) throw error.invalid;
      pathFrom(path);
      switch (op) {
        case 0: { // Open, with the usual create and truncate flags.
          const read = Boolean(value & 1);
          const write = Boolean(value & 2);
          const append = Boolean(value & 4);
          const truncate = Boolean(value & 8);
          const create = Boolean(value & 16);
          const createNew = Boolean(value & 32);
          if ((!read && !write) || ((append || truncate || create || createNew) && !write)) throw error.invalid;
          let handles = this.#handles.get(guest);
          if ((handles?.size ?? 0) >= maxEntries) throw error.full;
          let node = this.#entries.get(path);
          if (node && createNew) throw error.exists;
          if (!node) {
            if (!create && !createNew) throw error.missing;
            this.#checkParent(path, true);
            node = {...file(), references: 1};
            this.#entries.set(path, node);
          }
          if (node.directory) throw error.isDirectory;
          if (write && node.readOnly) throw error.permission;
          if (truncate && !createNew) this.#resize(node, 0);
          if (!handles) {
            handles = new Map();
            this.#handles.set(guest, handles);
          }
          const handle = this.#next++;
          node.references++;
          handles.set(handle, {node, read, write, append});
          return handle;
        }
        case 1:
          return this.#metadata(this.#get(path));
        case 2: { // List immediate children.
          if (!this.#get(path).directory) throw error.notDirectory;
          const names = [];
          for (const key of this.#entries.keys()) {
            if (inside(key, path) && parent(key) === path) names.push(key.slice(path.length + 1));
          }
          const bytes = encoder.encode(names.join('\0'));
          if (bytes.length > maxChunk) throw error.full;
          return bytes;
        }
        case 3:
          if (this.#entries.has(path)) throw error.exists;
          this.#checkParent(path, true);
          this.#entries.set(path, directory());
          return 0;
        case 4:
          if (this.#get(path).directory) throw error.isDirectory;
          this.#dropEntry(path);
          return 0;
        case 5: { // Remove a directory, optionally recursively.
          if (!path) throw error.permission;
          if (!this.#get(path).directory) throw error.notDirectory;
          const children = [...this.#entries.keys()].filter(key => inside(key, path));
          if (children.length && !value) throw error.notEmpty;
          for (const child of children) this.#dropEntry(child);
          this.#dropEntry(path);
          return 0;
        }
        case 6: {
          pathFrom(other);
          const node = this.#get(path);
          if (path === other) return 0;
          if (!path || inside(other, path)) throw error.invalid;
          this.#checkParent(other);
          const target = this.#entries.get(other);
          if (target?.directory && !node.directory) throw error.isDirectory;
          if (target && !target.directory && node.directory) throw error.notDirectory;
          if (target?.directory && [...this.#entries.keys()].some(key => inside(key, other))) throw error.notEmpty;
          this.#dropEntry(other);
          for (const key of [...this.#entries.keys()]) {
            if (key !== path && !inside(key, path)) continue;
            const moved = this.#entries.get(key);
            this.#entries.delete(key);
            this.#entries.set(other + key.slice(path.length), moved);
          }
          return 0;
        }
        case 7: {
          const node = this.#get(path);
          if (node.directory) throw error.isDirectory;
          node.readOnly = Boolean(value);
          return 0;
        }
        default:
          return error.invalid;
      }
    } catch (failure) {
      return Number.isInteger(failure) ? failure : error.invalid;
    }
  }
}
