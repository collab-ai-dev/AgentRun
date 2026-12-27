//! What the store is opened with: its directory, its incarnation, and its bounds.

use std::path::{Path, PathBuf};
use std::time::Duration;

use agentrun_identity::InstanceId;

use crate::error::{ConfigSnafu, Result};

/// The default count of sandbox shards.
pub const DEFAULT_LIVE_SHARDS: usize = 8;
/// The default count of reader connections of the node database.
pub const DEFAULT_NODE_READERS: usize = 8;
/// The default count of reader connections of each shard.
pub const DEFAULT_LIVE_READERS: usize = 2;
/// The default count of background step permits.
pub const DEFAULT_BACKGROUND_STEPS: usize = 4;
/// The default count of rows of each table one hold of history retention deletes.
pub const DEFAULT_HISTORY_BATCH: usize = 256;
/// The default retention of an ended row and a finished operation.
pub const DEFAULT_TERMINAL_RETENTION: Duration = Duration::from_secs(86_400);
/// The prepared statements each connection keeps.
pub const STATEMENT_CACHE: usize = 128;
/// The page cache of a writing connection, in KiB.
pub const WRITER_CACHE_KIB: i64 = 2_000;
/// The longest a reader waits for a busy database.
pub const READER_BUSY_TIMEOUT: Duration = Duration::from_secs(5);
/// The node database's journal size limit.
pub const NODE_JOURNAL_LIMIT_BYTES: i64 = 64 << 20;
/// The journal size limit shared by every shard.
pub const LIVE_JOURNAL_LIMIT_BYTES: i64 = 64 << 20;

/// The incarnation the store serves: the shards live for one boot of one instance.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoreIdentity {
    /// The host's boot incarnation.
    pub instance: InstanceId,
    /// The host's boot ID, as the kernel reports it.
    pub boot_id: String,
}

/// How the node store is opened.
#[derive(Clone, Debug)]
pub struct StoreConfig {
    /// The node's system directory (`node.system_dir`), which holds every database.
    pub system_dir: PathBuf,
    /// The count of sandbox shards (`live_shards`). A store whose shards survive a restart keeps
    /// the count its incarnation file names.
    pub live_shards: usize,
    /// Reader connections of the node database (`node_readers`).
    pub node_readers: usize,
    /// Reader connections of each shard (`live_readers`).
    pub live_readers: usize,
    /// Permits of the steps no start waits on (`background_steps`).
    pub background_steps: usize,
    /// Rows of each table one hold of history retention deletes (`history_batch`).
    pub history_batch: usize,
    /// How long an ended row and a finished operation stay (`terminal_retention_secs`).
    pub terminal_retention: Duration,
}

impl StoreConfig {
    /// The defaults for a system directory.
    pub fn new(system_dir: impl Into<PathBuf>) -> Self {
        StoreConfig {
            system_dir: system_dir.into(),
            live_shards: DEFAULT_LIVE_SHARDS,
            node_readers: DEFAULT_NODE_READERS,
            live_readers: DEFAULT_LIVE_READERS,
            background_steps: DEFAULT_BACKGROUND_STEPS,
            history_batch: DEFAULT_HISTORY_BATCH,
            terminal_retention: DEFAULT_TERMINAL_RETENTION,
        }
    }

    /// Refuses a configuration the store cannot run with.
    pub fn check(&self) -> Result<()> {
        let refuse = |what: &str| ConfigSnafu { what }.fail();
        if self.live_shards == 0 || self.live_shards > 256 {
            return refuse("live_shards is 1 to 256");
        }
        if self.node_readers == 0 || self.live_readers == 0 {
            return refuse("every database has at least one reader");
        }
        if self.background_steps == 0 {
            return refuse("background_steps is at least 1");
        }
        if self.history_batch == 0 {
            return refuse("history_batch is at least 1");
        }
        Ok(())
    }

    /// The node database's file.
    pub fn node_path(&self) -> PathBuf {
        node_path(&self.system_dir)
    }

    /// The directory of the shards.
    pub fn live_dir(&self) -> PathBuf {
        self.system_dir.join("live")
    }

    /// The incarnation file.
    pub fn incarnation_path(&self) -> PathBuf {
        self.live_dir().join("incarnation")
    }

    /// The file of shard `index`.
    pub fn shard_path(&self, index: usize) -> PathBuf {
        shard_path(&self.live_dir(), index)
    }
}

/// The node database of the store in `system_dir`.
pub(crate) fn node_path(system_dir: &Path) -> PathBuf {
    system_dir.join("node.sqlite")
}

pub(crate) fn shard_path(live_dir: &Path, index: usize) -> PathBuf {
    live_dir.join(format!("live-{index}.sqlite"))
}
