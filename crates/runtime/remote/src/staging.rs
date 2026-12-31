//! The file that an object is written to before it has its name in a store.
//!
//! Every reader of a store trusts a file by its name and its size, so one writer at a time has an
//! object's staged file, whichever way the object comes: a fill reads it from the sparse cache and
//! the sources, a named peer's fetch from that peer. The file has one fixed name for each object, and
//! its writer holds an exclusive lock on it. What an interrupted writer left whole the next one
//! resumes from.

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom};
use std::os::unix::fs::{FileExt, MetadataExt};
use std::path::{Path, PathBuf};
use std::time::Duration;

use agentrun_identity::ObjectDigest;
use agentrun_remote_reads::CHUNK;
use sha2::{Digest, Sha256};

use crate::metrics::METRICS;

/// The staging directory inside a store directory.
pub const STAGING_DIR: &str = ".staging";
/// Times a publish is tried.
pub const PUBLISH_ATTEMPTS: u32 = 4;
/// Times a claim opens the file again whose last writer published it in between.
const CLAIM_ATTEMPTS: u32 = 8;

/// A staged object: its file, under an exclusive lock, and how much of it is whole.
#[derive(Debug)]
pub(crate) struct Staging {
    pub(crate) file: File,
    path: PathBuf,
    size: u64,
    pub(crate) whole: u64,
    pub(crate) hasher: Option<Sha256>,
}

#[derive(Debug)]
pub(crate) enum PublishError {
    Digest,
    Io(io::Error),
}

/// The mark beside a staged file that a whole copy into it began and was not checked.
fn copying_mark(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".copying");
    PathBuf::from(name)
}

/// Opens and locks the file at `path`; `None` where another writer holds it.
fn lock(path: &Path) -> io::Result<Option<File>> {
    for _ in 0..CLAIM_ATTEMPTS {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)?;
        match rustix::fs::flock(&file, rustix::fs::FlockOperation::NonBlockingLockExclusive) {
            Ok(()) => {}
            Err(rustix::io::Errno::WOULDBLOCK) => return Ok(None),
            Err(error) => return Err(error.into()),
        }
        // Between the open and the lock the last writer may have given the file its name in the
        // store: it is no staged file any more, and nobody writes to it.
        let held = file.metadata()?;
        match std::fs::metadata(path) {
            Ok(named) if (named.dev(), named.ino()) == (held.dev(), held.ino()) => {
                return Ok(Some(file));
            }
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    Ok(None)
}

impl Staging {
    /// Claims `path` for an object of `size` bytes; `None` where another writer holds it. An
    /// interrupted writer's file is resumed from its whole chunks; a whole copy that was not
    /// checked leaves nothing to resume, its file cut to nothing. The object may have got its name
    /// in the store before the claim: whoever claims looks for it again.
    pub(crate) fn claim(path: &Path, size: u64, verify: bool) -> io::Result<Option<Staging>> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let Some(file) = lock(path)? else {
            return Ok(None);
        };
        let copying = copying_mark(path);
        let unchecked = copying.exists();
        let held = file.metadata()?.len();
        let whole = if unchecked {
            0
        } else if held == size {
            size
        } else {
            (held.min(size) / CHUNK) * CHUNK
        };
        if held != whole {
            file.set_len(whole)?;
        }
        if unchecked {
            std::fs::remove_file(&copying)?;
        }
        let mut staging = Staging {
            file,
            path: path.to_path_buf(),
            size,
            whole,
            hasher: verify.then(Sha256::new),
        };
        if verify && whole > 0 {
            staging.rehash()?;
        }
        METRICS.fill_resumed_bytes_total.add(whole);
        Ok(Some(staging))
    }

    /// Gives the claim up and removes the file: the object is in the store.
    pub(crate) fn discard(self) {
        let _ = std::fs::remove_file(&self.path);
    }

    /// Writes the object's next bytes.
    pub(crate) fn append(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.file.write_all_at(bytes, self.whole)?;
        if let Some(hasher) = self.hasher.as_mut() {
            hasher.update(bytes);
        }
        self.whole += bytes.len() as u64;
        Ok(())
    }

    /// Marks the staged file as one a whole copy writes into, before the copy.
    pub(crate) fn mark_copying(&self) -> io::Result<()> {
        File::create(copying_mark(&self.path)).map(drop)
    }

    /// Removes the mark once the copy is checked, cut or never made.
    pub(crate) fn unmark_copying(&self) -> io::Result<()> {
        match std::fs::remove_file(copying_mark(&self.path)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }

    /// Cuts the staged file to nothing: what a copy that failed its check wrote is trusted by no
    /// pass, this one's assembly or a later one's.
    pub(crate) fn cut(&mut self) -> io::Result<()> {
        self.file.set_len(0)?;
        self.whole = 0;
        Ok(())
    }

    fn rehash(&mut self) -> io::Result<()> {
        let Some(hasher) = self.hasher.as_mut() else {
            return Ok(());
        };
        let mut file = &self.file;
        file.seek(SeekFrom::Start(0))?;
        let mut left = self.whole;
        let mut buf = vec![0u8; 1 << 20];
        while left > 0 {
            let want = left.min(buf.len() as u64) as usize;
            file.read_exact(&mut buf[..want])?;
            hasher.update(&buf[..want]);
            left -= want as u64;
        }
        Ok(())
    }

    pub(crate) fn publish(self, target: &Path, digest: ObjectDigest) -> Result<(), PublishError> {
        if self.whole != self.size {
            return Err(PublishError::Io(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "the staged object is not whole",
            )));
        }
        if let Some(hasher) = self.hasher {
            let hashed: [u8; 32] = hasher.finalize().into();
            if hashed != *digest.as_bytes() {
                let _ = std::fs::remove_file(&self.path);
                return Err(PublishError::Digest);
            }
        }
        let mut attempt = 0;
        loop {
            attempt += 1;
            match std::fs::rename(&self.path, target) {
                Ok(()) => return Ok(()),
                Err(error) if attempt < PUBLISH_ATTEMPTS => {
                    tracing::debug!(%error, attempt, "a fill's publish is tried again");
                    std::thread::sleep(Duration::from_millis(10 * u64::from(attempt)));
                }
                Err(error) => return Err(PublishError::Io(error)),
            }
        }
    }
}

#[cfg(test)]
#[path = "staging.test.rs"]
mod tests;
