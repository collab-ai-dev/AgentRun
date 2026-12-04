//! Where the ownership record lives: one JSON file in the desktop folder, replaced whole, and a
//! lock file whose exclusive lock serializes the helpers.

use std::fs::{File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

use snafu::ResultExt;

use crate::error::{Error, RecordSnafu, system};
use crate::record::OwnershipRecord;

/// The desktop folder on a Windows guest.
pub const DESKTOP_FOLDER: &str = r"C:\Program Files\AgentRun\desktop";

/// The record's file name.
pub const RECORD_FILE: &str = "ownership.json";

/// The lock file's name.
pub const LOCK_FILE: &str = "ownership.lock";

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

    /// Takes the exclusive lock, waiting for another helper to finish.
    pub fn lock(&self) -> Result<RecordLock, Error> {
        std::fs::create_dir_all(&self.folder).map_err(system("create the desktop folder"))?;
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.folder.join(LOCK_FILE))
            .map_err(system("open the desktop lock"))?;
        file.lock().map_err(system("lock the desktop"))?;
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
    pub fn write(&self, record: &OwnershipRecord) -> Result<(), Error> {
        let bytes = serde_json::to_vec_pretty(record).context(RecordSnafu)?;
        let staging = self.folder.join(format!("{RECORD_FILE}.new"));
        std::fs::write(&staging, bytes).map_err(system("write the ownership record"))?;
        std::fs::rename(&staging, self.path()).map_err(system("publish the ownership record"))
    }
}

/// Whether `folder` holds a published record.
pub fn has_record(folder: &Path) -> bool {
    folder.join(RECORD_FILE).exists()
}

#[cfg(test)]
#[path = "store.test.rs"]
mod tests;
