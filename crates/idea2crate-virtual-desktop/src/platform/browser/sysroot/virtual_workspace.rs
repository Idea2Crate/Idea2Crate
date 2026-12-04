//! The desktop page's writable layer, reached through the Rust Worker runtime.
use super::{FileAttr, FilePermissions, FileType, OpenOptions};
use crate::io::{self, ErrorKind};
use crate::path::{Path, PathBuf};

const CHUNK: usize = 64 * 1024;

#[link(wasm_import_module = "./i2app-threads.mjs")]
unsafe extern "C" {
    fn i2app_workspace_available_v1() -> i32;
    fn i2app_workspace_v1(
        operation: u32,
        handle: u32,
        value: u64,
        data: *const u8,
        length: usize,
        output: *mut u8,
        capacity: usize,
    ) -> i32;
}

pub(super) fn available() -> bool {
    unsafe { i2app_workspace_available_v1() != 0 }
}

fn call(
    operation: u32,
    handle: u32,
    value: u64,
    data: &[u8],
    output: &mut [u8],
) -> io::Result<usize> {
    let result = unsafe {
        i2app_workspace_v1(
            operation,
            handle,
            value,
            data.as_ptr(),
            data.len(),
            output.as_mut_ptr(),
            output.len(),
        )
    };
    if result >= 0 {
        return Ok(result as usize);
    }
    let kind = match result {
        -1 => ErrorKind::NotFound,
        -2 => ErrorKind::AlreadyExists,
        -3 => ErrorKind::NotADirectory,
        -4 => ErrorKind::IsADirectory,
        -5 => ErrorKind::PermissionDenied,
        -6 => ErrorKind::InvalidInput,
        -7 => ErrorKind::DirectoryNotEmpty,
        -8 => ErrorKind::StorageFull,
        -9 => ErrorKind::TimedOut,
        -10 => {
            return Err(io::Error::new(
                ErrorKind::WouldBlock,
                "use a Rust worker thread for shared workspace I/O",
            ));
        }
        _ => ErrorKind::Other,
    };
    Err(kind.into())
}

fn encode_path(path: &Path) -> io::Result<Vec<u8>> {
    let name = path.to_str().ok_or(ErrorKind::InvalidInput)?;
    if name.is_empty() {
        return Ok(Vec::new());
    }
    let mut bytes = Vec::with_capacity(name.len() + 1);
    bytes.push(b'/');
    bytes.extend_from_slice(name.as_bytes());
    Ok(bytes)
}

fn metadata(operation: u32, handle: u32, path: &[u8]) -> io::Result<FileAttr> {
    let mut result = [0; 6];
    if call(operation, handle, 0, path, &mut result)? != result.len() {
        return Err(ErrorKind::InvalidData.into());
    }
    let size = u32::from_le_bytes(result[..4].try_into().unwrap()).into();
    let kind = if result[4] == 1 {
        FileType::Directory
    } else {
        FileType::File
    };
    Ok(FileAttr {
        size,
        kind,
        mode: FilePermissions(result[5] == 1),
    })
}

#[derive(Debug)]
pub(super) struct File(u32);

impl File {
    pub(super) fn open(path: &Path, options: &OpenOptions) -> io::Result<Self> {
        let flags = u64::from(options.read)
            | (u64::from(options.write || options.append) << 1)
            | (u64::from(options.append) << 2)
            | (u64::from(options.truncate) << 3)
            | (u64::from(options.create) << 4)
            | (u64::from(options.create_new) << 5);
        let id = call(0, 0, flags, &encode_path(path)?, &mut [])?;
        Ok(Self(id as u32))
    }

    pub(super) fn attr(&self) -> io::Result<FileAttr> {
        metadata(11, self.0, &[])
    }

    pub(super) fn read(&self, position: u64, buffer: &mut [u8]) -> io::Result<usize> {
        let len = buffer.len().min(CHUNK);
        let read = call(
            12,
            self.0,
            position.min(u32::MAX.into()),
            &[],
            &mut buffer[..len],
        )?;
        if read > len {
            return Err(ErrorKind::InvalidData.into());
        }
        Ok(read)
    }

    pub(super) fn write(&self, position: u64, bytes: &[u8]) -> io::Result<(usize, u64)> {
        let len = bytes.len().min(CHUNK);
        let offset = call(13, self.0, position, &bytes[..len], &mut [])?;
        Ok((len, offset as u64))
    }

    pub(super) fn truncate(&self, size: u64) -> io::Result<()> {
        call(14, self.0, size, &[], &mut []).map(|_| ())
    }

    pub(super) fn set_permissions(&self, permissions: FilePermissions) -> io::Result<()> {
        call(15, self.0, permissions.readonly().into(), &[], &mut []).map(|_| ())
    }
}

impl Drop for File {
    fn drop(&mut self) {
        let _ = call(10, self.0, 0, &[], &mut []);
    }
}

pub(super) fn stat(path: &Path) -> io::Result<FileAttr> {
    metadata(1, 0, &encode_path(path)?)
}

pub(super) fn list(path: &Path) -> io::Result<Vec<PathBuf>> {
    let mut buffer = vec![0; CHUNK];
    let len = call(2, 0, 0, &encode_path(path)?, &mut buffer)?;
    let entries = buffer.get(..len).ok_or(ErrorKind::InvalidData)?;
    let text = crate::str::from_utf8(entries).map_err(|_| ErrorKind::InvalidData)?;
    Ok(text
        .split('\0')
        .filter(|name| !name.is_empty())
        .map(PathBuf::from)
        .collect())
}

pub(super) fn mkdir(path: &Path) -> io::Result<()> {
    call(3, 0, 0, &encode_path(path)?, &mut []).map(|_| ())
}

pub(super) fn unlink(path: &Path) -> io::Result<()> {
    call(4, 0, 0, &encode_path(path)?, &mut []).map(|_| ())
}

pub(super) fn remove_dir(path: &Path, recursive: bool) -> io::Result<()> {
    call(5, 0, recursive.into(), &encode_path(path)?, &mut []).map(|_| ())
}

pub(super) fn rename(old: &Path, new: &Path) -> io::Result<()> {
    let mut bytes = encode_path(old)?;
    bytes.push(0);
    bytes.extend_from_slice(&encode_path(new)?);
    call(6, 0, 0, &bytes, &mut []).map(|_| ())
}

pub(super) fn set_permissions(path: &Path, permissions: FilePermissions) -> io::Result<()> {
    call(
        7,
        0,
        permissions.readonly().into(),
        &encode_path(path)?,
        &mut [],
    )
    .map(|_| ())
}
