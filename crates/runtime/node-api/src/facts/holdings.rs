//! The node's template holdings as the fact streams state them: each template record the node
//! holds whose identity resolves, by its reference, with its identity digest and readiness. A
//! template the node assembled from a local root has no remote root, so every readiness flag is
//! false. The holdings revision starts at 0 and rises by one each time a read finds another set.
//!
//! The records are the start assembly's, one file per template under its directory; a read
//! lists the directory again only when its modification time moved or [`REREAD_AFTER`] passed.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use agentrun_node::subsystems::TemplateRecord;
use parking_lot::Mutex;

use crate::start::digest_of;

/// The longest a read keeps the records it listed while the directory's time stands.
pub const REREAD_AFTER: Duration = Duration::from_secs(30);

/// One holding: its identity digest and its readiness byte (head 1, encoded 2, realized 4, hot
/// 8, flat disk 16, flat memory 32).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Holding {
    /// `sha256:` and 64 hex digits of the template's identity.
    pub identity_digest: String,
    /// The readiness byte.
    pub readiness: u8,
}

/// The holdings at one revision.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Holdings {
    /// The holdings revision.
    pub revision: u64,
    /// Each template held, by reference.
    pub templates: BTreeMap<String, Holding>,
}

#[derive(Debug, Default)]
struct Cached {
    modified: Option<SystemTime>,
    read_at: Option<Instant>,
    holdings: Arc<Holdings>,
}

/// The holdings of the template records under one directory.
#[derive(Debug)]
pub struct TemplateHoldings {
    dir: PathBuf,
    cached: Mutex<Cached>,
}

impl TemplateHoldings {
    /// The holdings of the records under `dir`.
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        TemplateHoldings {
            dir: dir.into(),
            cached: Mutex::new(Cached::default()),
        }
    }

    /// The holdings now: read again where the directory changed. A record that does not read,
    /// or whose identity does not resolve, is left out with a warning.
    pub fn read(&self) -> Arc<Holdings> {
        let modified = std::fs::metadata(&self.dir)
            .and_then(|meta| meta.modified())
            .ok();
        let mut cached = self.cached.lock();
        let fresh = cached
            .read_at
            .is_some_and(|read_at| read_at.elapsed() < REREAD_AFTER);
        if fresh && modified.is_some() && cached.modified == modified {
            return Arc::clone(&cached.holdings);
        }
        let first = cached.read_at.is_none();
        let templates = read_records(&self.dir);
        if templates != cached.holdings.templates {
            let revision = cached.holdings.revision + u64::from(!first);
            cached.holdings = Arc::new(Holdings {
                revision,
                templates,
            });
        }
        cached.modified = modified;
        cached.read_at = Some(Instant::now());
        Arc::clone(&cached.holdings)
    }
}

fn read_records(dir: &Path) -> BTreeMap<String, Holding> {
    let mut templates = BTreeMap::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return templates;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || !name.ends_with(".json") {
            continue;
        }
        let record = std::fs::read(entry.path())
            .ok()
            .and_then(|bytes| serde_json::from_slice::<TemplateRecord>(&bytes).ok());
        let Some(record) = record else {
            tracing::warn!(record = %name, "a template record that does not read is not stated");
            continue;
        };
        let Some(identity) = &record.identity else {
            tracing::warn!(
                template = %record.reference,
                "a template whose identity does not resolve is not stated"
            );
            continue;
        };
        match digest_of("a template identity", identity) {
            Ok(digest) => {
                templates.insert(
                    record.reference.clone(),
                    Holding {
                        identity_digest: digest.to_string(),
                        readiness: 0,
                    },
                );
            }
            Err(error) => tracing::warn!(template = %record.reference, %error, "an identity"),
        }
    }
    templates
}

#[cfg(test)]
#[path = "holdings.test.rs"]
mod tests;
