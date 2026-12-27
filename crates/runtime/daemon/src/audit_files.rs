//! The egress audit's files on the node. A worker writes its own two and leaves them as its group
//! ends: they are removed here, by their age and by what they take together. A file of a group
//! that is there is never touched, and neither is one whose name is no worker's.

use std::collections::BTreeSet;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use agentrun_identity::Uuid;
use agentrun_node::egress::EgressSupervisor;
use agentrun_node_config::AuditSettings;
use tokio_util::sync::CancellationToken;

/// How often the files are looked at.
pub const SWEEP_EVERY: Duration = Duration::from_secs(3_600);

/// How long, and in what amount, the files of ended workers are kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuditFiles {
    file: PathBuf,
    keep_bytes: u64,
    keep_for: Duration,
}

/// What a sweep did to the files of ended workers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Swept {
    /// Files removed.
    pub removed: usize,
    /// The bytes they held.
    pub removed_bytes: u64,
    /// The bytes of those that stay.
    pub kept_bytes: u64,
}

/// A file of an ended worker.
struct Left {
    path: PathBuf,
    written: SystemTime,
    bytes: u64,
}

impl AuditFiles {
    /// The files of `settings`; none where the node audits nothing.
    pub fn of(settings: &AuditSettings) -> Option<Self> {
        Some(AuditFiles {
            file: settings.file.clone()?,
            keep_bytes: settings.keep_mib.saturating_mul(1 << 20),
            keep_for: Duration::from_secs(settings.keep_days.saturating_mul(86_400)),
        })
    }

    /// The group whose worker wrote the file `name`.
    fn group_of(&self, name: &str) -> Option<Uuid> {
        let own = self.file.file_name()?.to_str()?;
        let worker = name.strip_prefix(own)?.strip_prefix('.')?;
        let worker = worker.strip_suffix(".1").unwrap_or(worker);
        Uuid::parse(worker).ok()
    }

    /// Removes what is too old and then the oldest of what is too much, at `now`. `standing`
    /// answers the groups that are there.
    pub fn sweep(
        &self,
        standing: impl FnOnce() -> io::Result<BTreeSet<Uuid>>,
        now: SystemTime,
    ) -> io::Result<Swept> {
        let directory = self.file.parent().unwrap_or(Path::new("/"));
        let entries = match std::fs::read_dir(directory) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Swept::default()),
            Err(error) => return Err(error),
        };
        let mut left = Vec::new();
        for entry in entries.flatten() {
            let Some(group) = entry
                .file_name()
                .to_str()
                .and_then(|name| self.group_of(name))
            else {
                continue;
            };
            // Of the entry itself, never of what a link names.
            let Ok(metadata) = entry.metadata() else {
                continue;
            };
            if metadata.is_file() {
                let file = Left {
                    path: entry.path(),
                    written: metadata.modified()?,
                    bytes: metadata.len(),
                };
                left.push((group, file));
            }
        }
        if left.is_empty() {
            return Ok(Swept::default());
        }
        // A group is recorded before its worker is there to write a file: none that began since
        // the files were read is among them without its record.
        let standing = standing()?;
        left.retain(|(group, _)| !standing.contains(group));
        left.sort_by_key(|(_, file)| file.written);
        let mut swept = Swept {
            kept_bytes: left.iter().map(|(_, file)| file.bytes).sum(),
            ..Swept::default()
        };
        for (_, file) in left {
            let age = now.duration_since(file.written).unwrap_or_default();
            if age <= self.keep_for && swept.kept_bytes <= self.keep_bytes {
                break;
            }
            match std::fs::remove_file(&file.path) {
                Ok(()) => {
                    swept.removed += 1;
                    swept.removed_bytes += file.bytes;
                    swept.kept_bytes -= file.bytes;
                }
                Err(error) => {
                    tracing::warn!(path = %file.path.display(), %error, "an ended worker's audit file was not removed");
                }
            }
        }
        Ok(swept)
    }

    /// Sweeps now and every [`SWEEP_EVERY`] until `stop`.
    pub async fn keep(self, supervisor: Arc<EgressSupervisor>, stop: CancellationToken) {
        let files = Arc::new(self);
        let mut tick = tokio::time::interval(SWEEP_EVERY);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                _ = tick.tick() => {}
                () = stop.cancelled() => return,
            }
            let (files, supervisor) = (Arc::clone(&files), Arc::clone(&supervisor));
            let swept = tokio::task::spawn_blocking(move || {
                files.sweep(|| supervisor.recorded(), SystemTime::now())
            });
            match swept.await {
                Ok(Ok(swept)) if swept.removed > 0 => tracing::info!(
                    removed = swept.removed,
                    removed_bytes = swept.removed_bytes,
                    kept_bytes = swept.kept_bytes,
                    "audit files of ended egress workers were removed"
                ),
                Ok(Ok(_)) | Err(_) => {}
                Ok(Err(error)) => {
                    tracing::warn!(%error, "the audit files of ended egress workers were not looked at");
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "audit_files.test.rs"]
mod tests;
