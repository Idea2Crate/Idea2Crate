use hyper::body::Bytes;
use std::{
    borrow::Cow,
    collections::BTreeMap,
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    ops::Range,
    sync::{Arc, Mutex},
};

pub type Assets = BTreeMap<String, Asset>;

#[derive(Clone)]
enum Backing {
    Memory(Bytes),
    File(Arc<Mutex<File>>),
}

#[derive(Clone)]
pub struct Asset {
    backing: Backing,
    offset: u64,
    size: u64,
}

impl From<&'static [u8]> for Asset {
    fn from(bytes: &'static [u8]) -> Self {
        Bytes::from_static(bytes).into()
    }
}

impl From<Vec<u8>> for Asset {
    fn from(bytes: Vec<u8>) -> Self {
        Bytes::from(bytes).into()
    }
}

impl From<Bytes> for Asset {
    fn from(bytes: Bytes) -> Self {
        let size = bytes.len() as u64;
        Self {
            backing: Backing::Memory(bytes),
            offset: 0,
            size,
        }
    }
}

impl Asset {
    pub fn file(file: File) -> io::Result<Self> {
        let size = file.metadata()?.len();
        Ok(Self {
            backing: Backing::File(Arc::new(Mutex::new(file))),
            offset: 0,
            size,
        })
    }

    pub fn len(&self) -> u64 {
        self.size
    }

    pub fn slice(&self, offset: u64, size: u64) -> io::Result<Self> {
        if offset > self.size || size > self.size - offset {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(Self {
            backing: self.backing.clone(),
            offset: self.offset + offset,
            size,
        })
    }

    pub fn reader(&self) -> Reader<'_> {
        Reader {
            asset: self,
            position: 0,
        }
    }

    pub fn memory(&self, range: Range<u64>) -> Option<Bytes> {
        if let Backing::Memory(bytes) = &self.backing {
            return Some(
                bytes.slice(
                    (self.offset + range.start) as usize..(self.offset + range.end) as usize,
                ),
            );
        }
        None
    }

    pub fn contents(&self) -> io::Result<Cow<'_, [u8]>> {
        if let Backing::Memory(bytes) = &self.backing {
            let offset = self.offset as usize;
            return Ok(Cow::Borrowed(&bytes[offset..offset + self.size as usize]));
        }
        let mut bytes = Vec::new();
        self.reader().read_to_end(&mut bytes)?;
        Ok(Cow::Owned(bytes))
    }
}

pub struct Reader<'a> {
    asset: &'a Asset,
    position: u64,
}

impl Read for Reader<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let remaining = self.asset.size.saturating_sub(self.position);
        let count = remaining.min(buffer.len() as u64) as usize;
        let buffer = &mut buffer[..count];
        if buffer.is_empty() {
            return Ok(0);
        }
        let offset = self.asset.offset + self.position;
        let read = match &self.asset.backing {
            Backing::Memory(bytes) => {
                let offset = offset as usize;
                buffer.copy_from_slice(&bytes[offset..offset + count]);
                count
            }
            Backing::File(file) => {
                // File clones share a cursor on some hosts. Keep the seek and read
                // together, then release the lock before sending bytes over HTTP.
                let mut file = file.lock().unwrap();
                file.seek(SeekFrom::Start(offset))?;
                file.read(buffer)?
            }
        };
        if read == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        self.position += read as u64;
        Ok(read)
    }
}

impl Seek for Reader<'_> {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        self.position = match from {
            SeekFrom::Start(position) => Some(position),
            SeekFrom::Current(delta) => self.position.checked_add_signed(delta),
            SeekFrom::End(delta) => self.asset.size.checked_add_signed(delta),
        }
        .ok_or(io::ErrorKind::InvalidInput)?;
        Ok(self.position)
    }
}
