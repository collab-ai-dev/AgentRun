//! Where the ownership record lives: one JSON file in the desktop folder, replaced whole, and a
//! lock file whose exclusive lock serializes the helpers.

use std::fs::{File, OpenOptions, TryLockError};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use snafu::ResultExt;

use crate::error::{Error, RecordSnafu, refused, system};
use crate::record::OwnershipRecord;
#[cfg(windows)]
use crate::win32::replace_file;

/// The desktop folder on a Windows guest.
pub const DESKTOP_FOLDER: &str = r"C:\Program Files\AgentRun\desktop";

/// The record's file name.
pub const RECORD_FILE: &str = "ownership.json";

/// The lock file's name.
pub const LOCK_FILE: &str = "ownership.lock";

/// How long a helper waits for the one before it. Its caller waits for both.
pub const LOCK_WAIT: Duration = Duration::from_secs(5);

/// How often a held lock is tried.
const LOCK_POLL: Duration = Duration::from_millis(50);

/// Whether a record has to outlive a power loss.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Durability {
    /// It is on disk before the account or the listener changes, so that no account is left that
    /// nothing says the owner of.
    Synced,
    /// It is not waited for: a clone's, which starts again from its checkpoint, and whose start
    /// would pay for the wait.
    Unsynced,
}

/// The record's folder.
#[derive(Clone, Debug)]
pub struct RecordStore {
    folder: PathBuf,
}

/// The exclusive lock of the record, held while a helper works.
#[derive(Debug)]
pub struct RecordLock {
    _file: File,
    folder: PathBuf,
}

impl RecordStore {
    /// The store in `folder`.
    pub fn new(folder: impl Into<PathBuf>) -> RecordStore {
        RecordStore {
            folder: folder.into(),
        }
    }

    /// Takes the exclusive lock, waiting at most `wait` for another helper to finish.
    pub fn lock(&self, wait: Duration) -> Result<RecordLock, Error> {
        std::fs::create_dir_all(&self.folder).map_err(system("create the desktop folder"))?;
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.folder.join(LOCK_FILE))
            .map_err(system("open the desktop lock"))?;
        let asked = Instant::now();
        loop {
            match file.try_lock() {
                Ok(()) => break,
                Err(TryLockError::WouldBlock) if asked.elapsed() < wait => {
                    std::thread::sleep(LOCK_POLL);
                }
                Err(TryLockError::WouldBlock) => {
                    return Err(refused("another desktop request is under way"));
                }
                Err(TryLockError::Error(error)) => return Err(system("lock the desktop")(error)),
            }
        }
        Ok(RecordLock {
            _file: file,
            folder: self.folder.clone(),
        })
    }
}

impl RecordLock {
    fn path(&self) -> PathBuf {
        self.folder.join(RECORD_FILE)
    }

    /// The record, if one was published.
    pub fn read(&self) -> Result<Option<OwnershipRecord>, Error> {
        match std::fs::read(self.path()) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map(Some)
                .context(RecordSnafu),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(system("read the ownership record")(error)),
        }
    }

    /// Publishes `record`, replacing the one before whole.
    pub fn write(&self, record: &OwnershipRecord, durability: Durability) -> Result<(), Error> {
        let bytes = serde_json::to_vec_pretty(record).context(RecordSnafu)?;
        let staging = self.folder.join(format!("{RECORD_FILE}.new"));
        write_file(&staging, &bytes, durability).map_err(system("write the ownership record"))?;
        replace_file(&staging, &self.path(), durability == Durability::Synced)
            .map_err(system("publish the ownership record"))
    }
}

fn write_file(path: &Path, bytes: &[u8], durability: Durability) -> io::Result<()> {
    let mut file = File::create(path)?;
    file.write_all(bytes)?;
    if durability == Durability::Synced {
        // The guest's own disk, once for each step of a grant.
        #[allow(clippy::disallowed_methods)]
        file.sync_all()?;
    }
    Ok(())
}

/// Moves `from` over `to`. Only the guest's own system can wait for the move to be on disk.
#[cfg(not(windows))]
fn replace_file(from: &Path, to: &Path, _is_durable: bool) -> io::Result<()> {
    std::fs::rename(from, to)
}

/// Whether `folder` holds a published record.
pub fn has_record(folder: &Path) -> bool {
    folder.join(RECORD_FILE).exists()
}

#[cfg(test)]
#[path = "store.test.rs"]
mod tests;
