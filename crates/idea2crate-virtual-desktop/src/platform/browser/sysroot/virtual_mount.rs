//! Read-only HTTP mounts, fetched by the Rust Worker that needs the bytes.
use crate::io::{self, ErrorKind};
use crate::sync::Arc;

const CHUNK: usize = 4 * 1024 * 1024;

#[link(wasm_import_module = "./i2app-threads.mjs")]
unsafe extern "C" {
    fn i2app_read_mount_v2(
        path: *const u8,
        path_len: usize,
        offset: u64,
        output: *mut u8,
        length: usize,
    ) -> i32;
}

#[derive(Clone, Debug)]
pub(super) struct File {
    pub(super) path: Arc<str>,
    pub(super) size: u64,
}

impl File {
    pub(super) fn read_size(&self, offset: u64, capacity: usize) -> usize {
        self.size
            .saturating_sub(offset)
            .min(capacity.min(CHUNK) as u64) as usize
    }

    pub(super) fn read(&self, offset: u64, buffer: &mut [u8]) -> io::Result<usize> {
        let length = self.read_size(offset, buffer.len());
        if length == 0 {
            return Ok(0);
        }
        let result = unsafe {
            i2app_read_mount_v2(
                self.path.as_ptr(),
                self.path.len(),
                offset,
                buffer.as_mut_ptr(),
                length,
            )
        };
        match result {
            -1 => Err(ErrorKind::NotFound.into()),
            -10 => Err(io::Error::new(
                ErrorKind::WouldBlock,
                "use a Rust worker thread to read server-mounted files",
            )),
            read if read >= 0 && read as usize <= length => Ok(read as usize),
            _ => Err(io::Error::new(
                ErrorKind::Other,
                "could not read mounted file",
            )),
        }
    }

    pub(super) fn copy_prefix(&self, keep: u64) -> io::Result<Vec<u8>> {
        let length = usize::try_from(self.size.min(keep)).map_err(|_| ErrorKind::FileTooLarge)?;
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(length)
            .map_err(|_| ErrorKind::OutOfMemory)?;
        bytes.resize(length, 0);
        let mut offset = 0;
        while offset < length {
            let read = self.read(offset as u64, &mut bytes[offset..])?;
            if read == 0 {
                return Err(ErrorKind::UnexpectedEof.into());
            }
            offset += read;
        }
        Ok(bytes)
    }
}
