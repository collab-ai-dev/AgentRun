//! File data of a staged tree: every stored file's bytes, appended to one spill file.

use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use snafu::ResultExt;

use crate::error::{IoSnafu, Result, TarSnafu, refuse};

/// The bytes the store buffers before it writes them to its file.
const PENDING_BYTES: usize = 1 << 20;

/// One stored file's bytes: where they are in the store, how many, and their SHA-256.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Content {
    offset: u64,
    size: u64,
    digest: [u8; 32],
}

impl Content {
    /// The number of bytes.
    pub fn size(&self) -> u64 {
        self.size
    }

    /// The SHA-256 of the bytes.
    pub fn digest(&self) -> &[u8; 32] {
        &self.digest
    }
}

/// An append-only store of file data in one spill file. Data is never removed: what a later
/// layer replaces stays until the store is dropped with its directory. Small files cost no
/// file of their own and no system call each.
#[derive(Debug)]
pub struct ContentStore {
    path: PathBuf,
    file: File,
    flushed: u64,
    pending: Vec<u8>,
}

impl ContentStore {
    /// Creates the store's spill file at `path`, which must not exist.
    pub fn create(path: &Path) -> Result<Self> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(path)
            .context(IoSnafu {
                action: "create the content spill file",
                path,
            })?;
        Ok(ContentStore {
            path: path.to_path_buf(),
            file,
            flushed: 0,
            pending: Vec::with_capacity(PENDING_BYTES),
        })
    }

    fn end(&self) -> u64 {
        self.flushed + self.pending.len() as u64
    }

    fn flush_pending(&mut self) -> Result<()> {
        if self.pending.is_empty() {
            return Ok(());
        }
        self.file
            .write_all_at(&self.pending, self.flushed)
            .context(IoSnafu {
                action: "write the content spill file",
                path: &self.path,
            })?;
        self.flushed += self.pending.len() as u64;
        self.pending.clear();
        Ok(())
    }

    fn append(&mut self, bytes: &[u8]) -> Result<()> {
        self.pending.extend_from_slice(bytes);
        if self.pending.len() >= PENDING_BYTES {
            self.flush_pending()?;
        }
        Ok(())
    }

    /// Stores exactly `size` bytes read from `reader`; a shorter stream refuses the layer.
    pub fn store(&mut self, reader: &mut dyn Read, size: u64) -> Result<Content> {
        let offset = self.end();
        let mut hasher = Sha256::new();
        let mut left = size;
        let mut buf = vec![0u8; 64 << 10];
        while left > 0 {
            let want = buf.len().min(usize::try_from(left).unwrap_or(usize::MAX));
            let n = reader.read(&mut buf[..want]).context(TarSnafu)?;
            if n == 0 {
                return refuse(
                    "a layer entry",
                    format!("its data ends {left} bytes before its size"),
                );
            }
            hasher.update(&buf[..n]);
            self.append(&buf[..n])?;
            left -= n as u64;
        }
        Ok(Content {
            offset,
            size,
            digest: hasher.finalize().into(),
        })
    }

    /// Stores `bytes`.
    pub fn store_bytes(&mut self, bytes: &[u8]) -> Result<Content> {
        let offset = self.end();
        self.append(bytes)?;
        Ok(Content {
            offset,
            size: bytes.len() as u64,
            digest: Sha256::digest(bytes).into(),
        })
    }

    /// Reads `buf.len()` bytes of `content` at `offset` within it.
    pub fn read_at(&self, content: &Content, offset: u64, buf: &mut [u8]) -> Result<()> {
        let end = offset.checked_add(buf.len() as u64);
        if end.is_none_or(|end| end > content.size) {
            return refuse("stored content", "a read past its end");
        }
        let mut at = content.offset + offset;
        let mut done = 0;
        if at < self.flushed {
            let from_file = (self.flushed - at).min(buf.len() as u64) as usize;
            self.file
                .read_exact_at(&mut buf[..from_file], at)
                .context(IoSnafu {
                    action: "read the content spill file",
                    path: &self.path,
                })?;
            done = from_file;
            at += from_file as u64;
        }
        if done < buf.len() {
            let start = (at - self.flushed) as usize;
            let Some(bytes) = self.pending.get(start..start + (buf.len() - done)) else {
                return refuse("stored content", "a read past the store's end");
            };
            buf[done..].copy_from_slice(bytes);
        }
        Ok(())
    }

    /// Reads all of `content`; for small files (hosts files, symlink checks).
    pub fn read_all(&self, content: &Content, limit: u64) -> Result<Vec<u8>> {
        if content.size > limit {
            return refuse("stored content", format!("larger than {limit} bytes"));
        }
        let mut out = vec![0u8; content.size as usize];
        self.read_at(content, 0, &mut out)?;
        Ok(out)
    }

    /// Copies all of `content` into `sink`.
    pub fn copy_to(&self, content: &Content, sink: &mut dyn Write, path: &Path) -> Result<()> {
        let mut buf = vec![0u8; 1 << 20];
        let mut offset = 0;
        while offset < content.size {
            let n = (content.size - offset).min(buf.len() as u64) as usize;
            self.read_at(content, offset, &mut buf[..n])?;
            sink.write_all(&buf[..n]).context(IoSnafu {
                action: "write file data to",
                path,
            })?;
            offset += n as u64;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "content.test.rs"]
mod tests;
