//! Filesystem backend for the i2app WebAssembly standard library.
use crate::collections::BTreeMap;
use crate::ffi::OsString;
use crate::fs::TryLockError;
use crate::io::{self, BorrowedCursor, ErrorKind, IoSlice, IoSliceMut, SeekFrom};
use crate::path::{Component, Path, PathBuf};
use crate::sync::{Arc, LazyLock, Mutex, MutexGuard};
pub use crate::sys::fs::common::{Dir, ExtraHomeDirs, ExtraMediaDirs};
use crate::sys::time::SystemTime;
use crate::sys::unsupported;

#[cfg(i2app_workspace)]
#[path = "virtual_mount.rs"]
mod mount;
#[cfg(i2app_workspace)]
#[path = "virtual_workspace.rs"]
mod workspace;

const WORKSPACE: &str = "/workspace";
type FileData = Arc<Mutex<Contents>>;

#[derive(Debug, Default)]
struct Contents {
    bytes: FileBytes,
    readonly: bool,
}

#[derive(Debug)]
enum FileBytes {
    #[cfg(i2app_workspace)]
    Mounted(mount::File),
    Local(Vec<u8>),
}

impl Default for FileBytes {
    fn default() -> Self {
        Self::Local(Vec::new())
    }
}

impl FileBytes {
    fn len(&self) -> u64 {
        match self {
            #[cfg(i2app_workspace)]
            Self::Mounted(file) => file.size,
            Self::Local(bytes) => bytes.len() as u64,
        }
    }

    fn local(&mut self) -> &mut Vec<u8> {
        match self {
            Self::Local(bytes) => bytes,
            #[cfg(i2app_workspace)]
            Self::Mounted(_) => unreachable!("materialize the mount before editing"),
        }
    }
}

fn resize(bytes: &mut Vec<u8>, len: usize) -> io::Result<()> {
    bytes
        .try_reserve(len.saturating_sub(bytes.len()))
        .map_err(|_| ErrorKind::OutOfMemory)?;
    bytes.resize(len, 0);
    Ok(())
}

fn for_write(data: &FileData, _keep: u64) -> io::Result<MutexGuard<'_, Contents>> {
    let contents = data.lock().unwrap();
    #[cfg(i2app_workspace)]
    if let FileBytes::Mounted(file) = &contents.bytes {
        let file = file.clone();
        drop(contents);
        // Metadata and concurrent reads remain available while loading the copy.
        let bytes = file.copy_prefix(_keep)?;
        let mut contents = data.lock().unwrap();
        if matches!(contents.bytes, FileBytes::Mounted(_)) {
            contents.bytes = FileBytes::Local(bytes);
        }
        return Ok(contents);
    }
    Ok(contents)
}

#[derive(Clone)]
enum Node {
    Directory,
    File(FileData),
}

static TREE: LazyLock<Mutex<BTreeMap<PathBuf, Node>>> = LazyLock::new(|| {
    Mutex::new(BTreeMap::from([
        (PathBuf::from("/"), Node::Directory),
        (PathBuf::from(WORKSPACE), Node::Directory),
    ]))
});
static MOUNT_BUFFER: Mutex<Vec<u8>> = Mutex::new(Vec::new());

// The host fills this temporary buffer, then commits it before creating the App.
#[unsafe(no_mangle)]
extern "C" fn i2app_mount_buffer_v1(len: usize) -> *mut u8 {
    let mut buffer = MOUNT_BUFFER.lock().unwrap();
    buffer.clear();
    if buffer.try_reserve_exact(len).is_err() {
        return crate::ptr::null_mut();
    }
    buffer.resize(len, 0);
    buffer.as_mut_ptr()
}

#[cfg(not(i2app_workspace))]
#[unsafe(no_mangle)]
extern "C" fn i2app_mount_file_v1(path_len: usize) -> i32 {
    let mut buffer = crate::mem::take(&mut *MOUNT_BUFFER.lock().unwrap());
    let Some(path) = buffer
        .get(..path_len)
        .and_then(|bytes| crate::str::from_utf8(bytes).ok())
    else {
        return 1;
    };
    let path = PathBuf::from(path);
    buffer.drain(..path_len);
    register_mount(&path, FileBytes::Local(buffer))
}

#[cfg(i2app_workspace)]
#[unsafe(no_mangle)]
extern "C" fn i2app_mount_file_v2(size: u64) -> i32 {
    let buffer = crate::mem::take(&mut *MOUNT_BUFFER.lock().unwrap());
    let Ok(name) = crate::str::from_utf8(&buffer) else {
        return 1;
    };
    register_mount(
        Path::new(name),
        FileBytes::Mounted(mount::File {
            path: Arc::from(name),
            size,
        }),
    )
}

fn register_mount(path: &Path, bytes: FileBytes) -> i32 {
    if path.as_os_str().is_empty()
        || !path
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
    {
        return 1;
    }
    let path = Path::new(WORKSPACE).join(path);
    let mut tree = TREE.lock().unwrap();
    if matches!(tree.get(&path), Some(Node::Directory))
        || path
            .ancestors()
            .skip(1)
            .any(|parent| matches!(tree.get(parent), Some(Node::File(_))))
    {
        return 1;
    }
    for parent in path.ancestors().skip(1) {
        tree.entry(parent.into()).or_insert(Node::Directory);
    }
    tree.insert(
        path,
        Node::File(Arc::new(Mutex::new(Contents {
            bytes,
            readonly: false,
        }))),
    );
    0
}

// Paths are resolved within the application's virtual root.
fn absolute(path: &Path) -> io::Result<PathBuf> {
    if path.as_os_str().is_empty() {
        return Err(ErrorKind::NotFound.into());
    }
    if path.to_str().is_none_or(|path| path.contains('\0')) {
        return Err(ErrorKind::InvalidInput.into());
    }
    let mut result = PathBuf::from(WORKSPACE);
    for component in path.components() {
        match component {
            Component::RootDir => result = PathBuf::from("/"),
            Component::Normal(name) => result.push(name),
            Component::ParentDir => {
                result.pop();
            }
            Component::CurDir => {}
            Component::Prefix(_) => return Err(ErrorKind::InvalidInput.into()),
        }
    }
    Ok(result)
}

fn require_directory(tree: &BTreeMap<PathBuf, Node>, path: &Path) -> io::Result<()> {
    match tree.get(path) {
        Some(Node::Directory) => Ok(()),
        Some(Node::File(_)) => Err(ErrorKind::NotADirectory.into()),
        None => Err(ErrorKind::NotFound.into()),
    }
}

#[cfg(i2app_workspace)]
fn shared_path(path: &Path) -> Option<&Path> {
    if !workspace::available() {
        return None;
    }
    let relative = path.strip_prefix(WORKSPACE).ok()?;
    let first = relative.components().next()?;
    // Private mounts own their top-level names. Unmounted names resolve to the
    // writable layer shared by the desktop's guests.
    let private = Path::new(WORKSPACE).join(first.as_os_str());
    (!TREE.lock().unwrap().contains_key(&private)).then_some(relative)
}

#[derive(Clone, Debug, Default)]
pub struct OpenOptions {
    read: bool,
    write: bool,
    append: bool,
    truncate: bool,
    create: bool,
    create_new: bool,
}

impl OpenOptions {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn read(&mut self, value: bool) {
        self.read = value;
    }
    pub fn write(&mut self, value: bool) {
        self.write = value;
    }
    pub fn append(&mut self, value: bool) {
        self.append = value;
    }
    pub fn truncate(&mut self, value: bool) {
        self.truncate = value;
    }
    pub fn create(&mut self, value: bool) {
        self.create = value;
    }
    pub fn create_new(&mut self, value: bool) {
        self.create_new = value;
    }
}

#[derive(Clone, Debug)]
enum FileStorage {
    Private(FileData),
    #[cfg(i2app_workspace)]
    Shared(Arc<workspace::File>),
}

#[derive(Clone, Debug)]
pub struct File {
    data: FileStorage,
    position: Arc<Mutex<u64>>,
    read: bool,
    write: bool,
    append: bool,
}

impl File {
    pub fn open(path: &Path, options: &OpenOptions) -> io::Result<Self> {
        let write = options.write || options.append;
        if (!options.read && !write)
            || (!write && (options.truncate || options.create || options.create_new))
            || (options.append && options.truncate && !options.create_new)
        {
            return Err(ErrorKind::InvalidInput.into());
        }
        let path = absolute(path)?;
        #[cfg(i2app_workspace)]
        if let Some(relative) = shared_path(&path) {
            return Ok(Self {
                data: FileStorage::Shared(Arc::new(workspace::File::open(relative, options)?)),
                position: Arc::default(),
                read: options.read,
                write,
                append: options.append,
            });
        }
        let mut tree = TREE.lock().unwrap();
        let data = match tree.get(&path) {
            Some(_) if options.create_new => return Err(ErrorKind::AlreadyExists.into()),
            Some(Node::Directory) => return Err(ErrorKind::IsADirectory.into()),
            Some(Node::File(data)) => Arc::clone(data),
            None if options.create || options.create_new => {
                require_directory(&tree, path.parent().unwrap_or(&path))?;
                let data = FileData::default();
                tree.insert(path, Node::File(Arc::clone(&data)));
                data
            }
            None => return Err(ErrorKind::NotFound.into()),
        };
        {
            let mut contents = data.lock().unwrap();
            if write && contents.readonly {
                return Err(ErrorKind::PermissionDenied.into());
            }
            if options.truncate {
                contents.bytes = FileBytes::default();
            }
        }
        Ok(Self {
            data: FileStorage::Private(data),
            position: Arc::default(),
            read: options.read,
            write,
            append: options.append,
        })
    }

    pub fn file_attr(&self) -> io::Result<FileAttr> {
        match &self.data {
            FileStorage::Private(data) => Ok(Node::File(Arc::clone(data)).attributes()),
            #[cfg(i2app_workspace)]
            FileStorage::Shared(file) => file.attr(),
        }
    }
    pub fn fsync(&self) -> io::Result<()> {
        Ok(())
    }
    pub fn datasync(&self) -> io::Result<()> {
        Ok(())
    }
    pub fn flush(&self) -> io::Result<()> {
        Ok(())
    }
    pub fn lock(&self) -> io::Result<()> {
        unsupported()
    }
    pub fn lock_shared(&self) -> io::Result<()> {
        unsupported()
    }
    pub fn try_lock(&self) -> Result<(), TryLockError> {
        Err(TryLockError::Error(ErrorKind::Unsupported.into()))
    }
    pub fn try_lock_shared(&self) -> Result<(), TryLockError> {
        self.try_lock()
    }
    pub fn unlock(&self) -> io::Result<()> {
        unsupported()
    }
    pub fn set_times(&self, _times: FileTimes) -> io::Result<()> {
        unsupported()
    }

    pub fn set_permissions(&self, perm: FilePermissions) -> io::Result<()> {
        match &self.data {
            FileStorage::Private(data) => {
                data.lock().unwrap().readonly = perm.readonly();
                Ok(())
            }
            #[cfg(i2app_workspace)]
            FileStorage::Shared(file) => file.set_permissions(perm),
        }
    }

    pub fn truncate(&self, size: u64) -> io::Result<()> {
        if !self.write {
            return Err(ErrorKind::PermissionDenied.into());
        }
        match &self.data {
            FileStorage::Private(data) => {
                let size = usize::try_from(size).map_err(|_| ErrorKind::FileTooLarge)?;
                if size as u64 != data.lock().unwrap().bytes.len() {
                    resize(for_write(data, size as u64)?.bytes.local(), size)?;
                }
                Ok(())
            }
            #[cfg(i2app_workspace)]
            FileStorage::Shared(file) => file.truncate(size),
        }
    }

    fn read_into(&self, len: usize, consume: impl FnOnce(&[u8])) -> io::Result<usize> {
        if !self.read {
            return Err(ErrorKind::PermissionDenied.into());
        }
        let mut position = self.position.lock().unwrap();
        let len = match &self.data {
            FileStorage::Private(data) => {
                let data = data.lock().unwrap();
                match &data.bytes {
                    FileBytes::Local(bytes) => {
                        let start = usize::try_from(*position)
                            .unwrap_or(usize::MAX)
                            .min(bytes.len());
                        let len = len.min(bytes.len() - start);
                        consume(&bytes[start..start + len]);
                        len
                    }
                    #[cfg(i2app_workspace)]
                    FileBytes::Mounted(file) => {
                        let file = file.clone();
                        drop(data);
                        let mut buffer = vec![0; file.read_size(*position, len)];
                        let read = file.read(*position, &mut buffer)?;
                        consume(&buffer[..read]);
                        read
                    }
                }
            }
            #[cfg(i2app_workspace)]
            FileStorage::Shared(file) => {
                let mut buffer = vec![0; len.min(64 * 1024)];
                let len = file.read(*position, &mut buffer)?;
                consume(&buffer[..len]);
                len
            }
        };
        *position += len as u64;
        Ok(len)
    }

    pub fn read(&self, buf: &mut [u8]) -> io::Result<usize> {
        self.read_into(buf.len(), |bytes| buf[..bytes.len()].copy_from_slice(bytes))
    }
    pub fn read_buf(&self, mut cursor: BorrowedCursor<'_, u8>) -> io::Result<()> {
        self.read_into(cursor.capacity(), |bytes| cursor.append(bytes))
            .map(|_| ())
    }
    pub fn read_vectored(&self, buffers: &mut [IoSliceMut<'_>]) -> io::Result<usize> {
        self.read(
            buffers
                .iter_mut()
                .find(|buf| !buf.is_empty())
                .map_or(&mut [], |buf| &mut **buf),
        )
    }
    pub fn is_read_vectored(&self) -> bool {
        false
    }

    pub fn write(&self, buf: &[u8]) -> io::Result<usize> {
        if !self.write {
            return Err(ErrorKind::PermissionDenied.into());
        }
        if buf.is_empty() {
            return Ok(0);
        }
        let mut position = self.position.lock().unwrap();
        let data = match &self.data {
            FileStorage::Private(data) => data,
            #[cfg(i2app_workspace)]
            FileStorage::Shared(file) => {
                let (written, offset) = file.write(*position, buf)?;
                *position = offset;
                return Ok(written);
            }
        };
        let mut data = for_write(data, u64::MAX)?;
        let bytes = data.bytes.local();
        let len = bytes.len();
        let start = if self.append {
            len
        } else {
            usize::try_from(*position).map_err(|_| ErrorKind::FileTooLarge)?
        };
        let end = start
            .checked_add(buf.len())
            .ok_or(ErrorKind::FileTooLarge)?;
        resize(bytes, len.max(end))?;
        bytes[start..end].copy_from_slice(buf);
        *position = end as u64;
        Ok(buf.len())
    }
    pub fn write_vectored(&self, buffers: &[IoSlice<'_>]) -> io::Result<usize> {
        self.write(
            buffers
                .iter()
                .find(|buf| !buf.is_empty())
                .map_or(&[], |buf| &**buf),
        )
    }
    pub fn is_write_vectored(&self) -> bool {
        false
    }

    pub fn seek(&self, from: SeekFrom) -> io::Result<u64> {
        let mut position = self.position.lock().unwrap();
        *position = match from {
            SeekFrom::Start(offset) => Some(offset),
            SeekFrom::Current(offset) => position.checked_add_signed(offset),
            SeekFrom::End(offset) => self.file_attr()?.size().checked_add_signed(offset),
        }
        .ok_or(ErrorKind::InvalidInput)?;
        Ok(*position)
    }
    pub fn tell(&self) -> io::Result<u64> {
        Ok(*self.position.lock().unwrap())
    }
    pub fn size(&self) -> Option<io::Result<u64>> {
        Some(self.file_attr().map(|attr| attr.size()))
    }
    pub fn duplicate(&self) -> io::Result<Self> {
        Ok(self.clone())
    }
}

#[derive(Clone)]
pub struct FileAttr {
    size: u64,
    mode: FilePermissions,
    kind: FileType,
}

impl Node {
    fn attributes(&self) -> FileAttr {
        let (size, readonly, kind) = match self {
            Node::Directory => (0, false, FileType::Directory),
            Node::File(data) => {
                let data = data.lock().unwrap();
                (data.bytes.len(), data.readonly, FileType::File)
            }
        };
        FileAttr {
            size,
            mode: FilePermissions(readonly),
            kind,
        }
    }
}

impl FileAttr {
    pub fn size(&self) -> u64 {
        self.size
    }
    pub fn perm(&self) -> FilePermissions {
        self.mode.clone()
    }
    pub fn file_type(&self) -> FileType {
        self.kind
    }
    pub fn modified(&self) -> io::Result<SystemTime> {
        unsupported()
    }
    pub fn accessed(&self) -> io::Result<SystemTime> {
        unsupported()
    }
    pub fn created(&self) -> io::Result<SystemTime> {
        unsupported()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FilePermissions(bool);

impl FilePermissions {
    pub fn readonly(&self) -> bool {
        self.0
    }
    pub fn set_readonly(&mut self, value: bool) {
        self.0 = value;
    }
}

#[derive(Copy, Clone, Debug, Default)]
pub struct FileTimes {}

impl FileTimes {
    pub fn set_accessed(&mut self, _time: SystemTime) {}
    pub fn set_modified(&mut self, _time: SystemTime) {}
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum FileType {
    Directory,
    File,
}

impl FileType {
    pub fn is_dir(&self) -> bool {
        matches!(self, Self::Directory)
    }
    pub fn is_file(&self) -> bool {
        matches!(self, Self::File)
    }
    pub fn is_symlink(&self) -> bool {
        false
    }
}

#[derive(Debug)]
pub struct DirBuilder {}

impl DirBuilder {
    pub fn new() -> Self {
        Self {}
    }
    pub fn mkdir(&self, path: &Path) -> io::Result<()> {
        let path = absolute(path)?;
        #[cfg(i2app_workspace)]
        if let Some(relative) = shared_path(&path) {
            return workspace::mkdir(relative);
        }
        let mut tree = TREE.lock().unwrap();
        if tree.contains_key(&path) {
            return Err(ErrorKind::AlreadyExists.into());
        }
        require_directory(&tree, path.parent().unwrap_or(&path))?;
        tree.insert(path, Node::Directory);
        Ok(())
    }
}

#[derive(Debug)]
pub struct ReadDir {
    path: PathBuf,
    entries: crate::vec::IntoIter<DirEntry>,
}

impl ReadDir {
    pub fn dir(&self) -> io::Result<Dir> {
        Dir::open_for_traversal(&self.path)
    }
}

impl Iterator for ReadDir {
    type Item = io::Result<DirEntry>;
    fn next(&mut self) -> Option<Self::Item> {
        self.entries.next().map(Ok)
    }
}

#[derive(Debug)]
pub struct DirEntry(PathBuf);

impl DirEntry {
    pub fn path(&self) -> PathBuf {
        self.0.clone()
    }
    pub fn file_name(&self) -> OsString {
        self.0.file_name().unwrap().into()
    }
    pub fn metadata(&self) -> io::Result<FileAttr> {
        stat(&self.0)
    }
    pub fn file_type(&self) -> io::Result<FileType> {
        self.metadata().map(|attr| attr.file_type())
    }
}

pub fn readdir(path: &Path) -> io::Result<ReadDir> {
    let path = absolute(path)?;
    #[cfg(i2app_workspace)]
    if let Some(relative) = shared_path(&path) {
        let entries = workspace::list(relative)?
            .into_iter()
            .map(|name| DirEntry(path.join(name)))
            .collect::<Vec<_>>()
            .into_iter();
        return Ok(ReadDir { path, entries });
    }
    let tree = TREE.lock().unwrap();
    require_directory(&tree, &path)?;
    #[allow(unused_mut)]
    let mut children = tree
        .keys()
        .filter(|key| key.parent() == Some(path.as_path()))
        .map(|key| DirEntry(key.clone()))
        .collect::<Vec<_>>();
    #[cfg(i2app_workspace)]
    if path == Path::new(WORKSPACE) && workspace::available() {
        drop(tree);
        for name in workspace::list(Path::new(""))? {
            let entry = path.join(name);
            if !children.iter().any(|child| child.0 == entry) {
                children.push(DirEntry(entry));
            }
        }
    }
    Ok(ReadDir {
        path,
        entries: children.into_iter(),
    })
}

pub fn stat(path: &Path) -> io::Result<FileAttr> {
    let path = absolute(path)?;
    #[cfg(i2app_workspace)]
    if let Some(relative) = shared_path(&path) {
        return workspace::stat(relative);
    }
    TREE.lock()
        .unwrap()
        .get(&path)
        .map(Node::attributes)
        .ok_or_else(|| ErrorKind::NotFound.into())
}
pub fn lstat(path: &Path) -> io::Result<FileAttr> {
    stat(path)
}
pub fn exists(path: &Path) -> io::Result<bool> {
    match stat(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

pub fn canonicalize(path: &Path) -> io::Result<PathBuf> {
    let path = absolute(path)?;
    stat(&path)?;
    Ok(path)
}

pub fn unlink(path: &Path) -> io::Result<()> {
    let path = absolute(path)?;
    #[cfg(i2app_workspace)]
    if let Some(relative) = shared_path(&path) {
        return workspace::unlink(relative);
    }
    let mut tree = TREE.lock().unwrap();
    match tree.get(&path) {
        Some(Node::File(_)) => {
            tree.remove(&path);
            Ok(())
        }
        Some(Node::Directory) => Err(ErrorKind::IsADirectory.into()),
        None => Err(ErrorKind::NotFound.into()),
    }
}

fn remove_directory(path: &Path, recursive: bool) -> io::Result<()> {
    let path = absolute(path)?;
    #[cfg(i2app_workspace)]
    if let Some(relative) = shared_path(&path) {
        return workspace::remove_dir(relative, recursive);
    }
    let mut tree = TREE.lock().unwrap();
    require_directory(&tree, &path)?;
    if path == Path::new("/") || path == Path::new(WORKSPACE) {
        return Err(ErrorKind::PermissionDenied.into());
    }
    if recursive {
        tree.retain(|key, _| !key.starts_with(&path));
    } else if tree.keys().any(|key| key.parent() == Some(path.as_path())) {
        return Err(ErrorKind::DirectoryNotEmpty.into());
    } else {
        tree.remove(&path);
    }
    Ok(())
}

pub fn rmdir(path: &Path) -> io::Result<()> {
    remove_directory(path, false)
}
pub fn remove_dir_all(path: &Path) -> io::Result<()> {
    remove_directory(path, true)
}

pub fn set_perm(path: &Path, permissions: FilePermissions) -> io::Result<()> {
    let path = absolute(path)?;
    #[cfg(i2app_workspace)]
    if let Some(relative) = shared_path(&path) {
        return workspace::set_permissions(relative, permissions);
    }
    match TREE.lock().unwrap().get(&path) {
        Some(Node::File(data)) => {
            data.lock().unwrap().readonly = permissions.readonly();
            Ok(())
        }
        Some(Node::Directory) => unsupported(),
        None => Err(ErrorKind::NotFound.into()),
    }
}

pub fn set_perm_nofollow(path: &Path, permissions: FilePermissions) -> io::Result<()> {
    set_perm(path, permissions)
}

pub fn copy(from: &Path, to: &Path) -> io::Result<u64> {
    let mut source = crate::fs::File::open(from)?;
    if absolute(from)? == absolute(to)? {
        return Err(ErrorKind::InvalidInput.into());
    }
    let mut destination = crate::fs::File::create(to)?;
    let copied = io::copy(&mut source, &mut destination)?;
    destination.set_permissions(source.metadata()?.permissions())?;
    Ok(copied)
}

pub fn rename(old: &Path, new: &Path) -> io::Result<()> {
    let old = absolute(old)?;
    let new = absolute(new)?;
    #[cfg(i2app_workspace)]
    match (shared_path(&old), shared_path(&new)) {
        (Some(old), Some(new)) => return workspace::rename(old, new),
        (None, None) => {}
        _ => return Err(ErrorKind::CrossesDevices.into()),
    }
    let mut tree = TREE.lock().unwrap();
    let node = tree.get(&old).ok_or(ErrorKind::NotFound)?;
    if old == new {
        return Ok(());
    }
    if old == Path::new("/")
        || old == Path::new(WORKSPACE)
        || new == Path::new("/")
        || new == Path::new(WORKSPACE)
    {
        return Err(ErrorKind::PermissionDenied.into());
    }
    if new.starts_with(&old) {
        return Err(ErrorKind::InvalidInput.into());
    }
    require_directory(&tree, new.parent().unwrap_or(&new))?;
    match (node, tree.get(&new)) {
        (Node::File(_), Some(Node::Directory)) => return Err(ErrorKind::IsADirectory.into()),
        (Node::Directory, Some(Node::File(_))) => return Err(ErrorKind::NotADirectory.into()),
        (Node::Directory, Some(Node::Directory))
            if tree.keys().any(|key| key.parent() == Some(new.as_path())) =>
        {
            return Err(ErrorKind::DirectoryNotEmpty.into());
        }
        _ => {}
    }
    let keys: Vec<_> = tree
        .keys()
        .filter(|key| key.starts_with(&old))
        .cloned()
        .collect();
    for key in keys {
        let target = new.join(key.strip_prefix(&old).unwrap());
        let value = tree.remove(&key).unwrap();
        tree.insert(target, value);
    }
    Ok(())
}

pub fn rename_noreplace(_old: &Path, _new: &Path) -> io::Result<()> {
    // The workspace ABI has no atomic rename-if-absent operation.
    unsupported()
}

pub fn set_times(_p: &Path, _times: FileTimes) -> io::Result<()> {
    unsupported()
}
pub fn set_times_nofollow(_p: &Path, _times: FileTimes) -> io::Result<()> {
    unsupported()
}
pub fn readlink(_p: &Path) -> io::Result<PathBuf> {
    unsupported()
}
pub fn symlink(_from: &Path, _to: &Path) -> io::Result<()> {
    unsupported()
}
pub fn link(_from: &Path, _to: &Path) -> io::Result<()> {
    unsupported()
}
