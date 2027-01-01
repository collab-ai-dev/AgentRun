//! The remote process's journal of publication steps, under `<state>/publications/`.
//!
//! - `<artifact>`: the last step's outcome `{kind, fence, outcome}`, written whole before the
//!   step answers, so an outcome reached while the control process was down is not lost and a
//!   repeated request is answered the same outcome.
//! - `<artifact>.plan.json`: a send's plan: the copy each object goes to, minted once, and the
//!   root's copy. A send that is tried again or resumed keeps it, so a failure, a lost reply or a
//!   crash never makes a second copy.
//! - `<artifact>.sent`: one line per copy stored, appended as each upload ends.
//!
//! Records are written to a staged name and renamed; nothing is synced: a crash costs a step
//! done again, never a second copy.

use std::collections::BTreeSet;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use agentrun_artifact_format::ObjectName;
use agentrun_identity::{ArtifactId, ContentDigest, CopyId};
use serde::{Deserialize, Serialize};
use snafu::ResultExt;

use crate::error::{FailureClass, FencedSnafu, IoSnafu, Result};
use crate::record::{PublicationOutcome, SentCopy, StepRecord};
use crate::store::{PublicationStore, remove_if_present};

/// The directory of the journal under the state directory.
pub const PUBLICATIONS_DIR: &str = "publications";

/// A send's plan: the copy each object goes to, and the root's copy.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SendPlan {
    /// The manifest the plan publishes.
    pub manifest_digest: ContentDigest,
    /// The root's copy.
    pub root_copy: CopyId,
    /// Every object's copy, new or reused.
    pub copies: Vec<SentCopy>,
}

/// The journal of one remote process.
#[derive(Clone, Debug)]
pub struct StepJournal {
    dir: PathBuf,
}

impl StepJournal {
    /// Opens the journal under `state_dir`, making its directory.
    pub fn open(state_dir: &Path) -> Result<Self> {
        let journal = StepJournal::at(state_dir);
        journal.make_dir()?;
        Ok(journal)
    }

    /// The journal under `state_dir`, whose directory its user makes ([`Self::make_dir`]).
    pub fn at(state_dir: &Path) -> Self {
        StepJournal {
            dir: state_dir.join(PUBLICATIONS_DIR),
        }
    }

    /// Makes the journal's directory where it is not there.
    pub fn make_dir(&self) -> Result<()> {
        fs::create_dir_all(&self.dir).context(IoSnafu {
            op: "make the directory",
            path: &self.dir,
        })
    }

    /// The journal's directory.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn record_path(&self, artifact: &ArtifactId) -> PathBuf {
        self.dir.join(artifact.to_string())
    }

    fn plan_path(&self, artifact: &ArtifactId) -> PathBuf {
        self.dir.join(format!("{artifact}.plan.json"))
    }

    fn sent_path(&self, artifact: &ArtifactId) -> PathBuf {
        self.dir.join(format!("{artifact}.sent"))
    }

    /// The last outcome recorded for `artifact`.
    pub fn read(&self, artifact: &ArtifactId) -> Result<Option<StepRecord>> {
        PublicationStore::read_record(&self.record_path(artifact))
    }

    /// Records `record` for `artifact`, unless a record of a higher fence stands.
    pub fn write(&self, artifact: &ArtifactId, record: &StepRecord) -> Result<()> {
        if let Some(current) = self.read(artifact)?
            && current.fence > record.fence
        {
            return FencedSnafu {
                fence: record.fence,
                current: current.fence,
            }
            .fail();
        }
        PublicationStore::write_record(&self.record_path(artifact), record)
    }

    /// Forgets `artifact`'s outcome, once the control process recorded it under `fence`, and its
    /// send's plan where no send follows; a record of a higher fence stays and refuses.
    ///
    /// A send that failed is tried again, and one that did not answer may still run: the plan
    /// names the copies that are stored and the keys of the uploads left open, so the next send
    /// begins where this one ended.
    pub fn forget(&self, artifact: &ArtifactId, fence: u64) -> Result<()> {
        let current = self.read(artifact)?;
        if let Some(current) = &current
            && current.fence > fence
        {
            return FencedSnafu {
                fence,
                current: current.fence,
            }
            .fail();
        }
        let ended = current.is_some_and(|record| {
            !matches!(
                record.outcome,
                PublicationOutcome::Failed {
                    class: FailureClass::Retryable | FailureClass::Blocked,
                    ..
                }
            )
        });
        if ended {
            self.forget_plan(artifact)?;
        }
        remove_if_present(&self.record_path(artifact))
    }

    /// Forgets the send's plan of `artifact` and what it stored.
    pub fn forget_plan(&self, artifact: &ArtifactId) -> Result<()> {
        remove_if_present(&self.plan_path(artifact))?;
        remove_if_present(&self.sent_path(artifact))
    }

    /// Every artifact with a recorded outcome.
    pub fn artifacts(&self) -> Result<Vec<ArtifactId>> {
        let mut out = Vec::new();
        let entries = fs::read_dir(&self.dir).context(IoSnafu {
            op: "list",
            path: &self.dir,
        })?;
        for entry in entries {
            let entry = entry.context(IoSnafu {
                op: "list",
                path: &self.dir,
            })?;
            if let Ok(artifact) = ArtifactId::parse(&entry.file_name().to_string_lossy()) {
                out.push(artifact);
            }
        }
        out.sort();
        Ok(out)
    }

    /// The send's plan of `artifact`.
    pub fn read_plan(&self, artifact: &ArtifactId) -> Result<Option<SendPlan>> {
        PublicationStore::read_record(&self.plan_path(artifact))
    }

    /// Keeps the send's plan of `artifact`, and starts its log of stored copies afresh.
    pub fn write_plan(&self, artifact: &ArtifactId, plan: &SendPlan, fresh: bool) -> Result<()> {
        if fresh {
            remove_if_present(&self.sent_path(artifact))?;
        }
        PublicationStore::write_record(&self.plan_path(artifact), plan)
    }

    /// The copies a send of `artifact` stored, as its log names them. A line a crash cut short
    /// is cut off, so the next line starts whole.
    pub fn sent(&self, artifact: &ArtifactId) -> Result<BTreeSet<(ObjectName, CopyId)>> {
        let path = self.sent_path(artifact);
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(BTreeSet::new()),
            Err(error) => {
                return Err(error).context(IoSnafu {
                    op: "read",
                    path: &path,
                });
            }
        };
        let whole = bytes
            .iter()
            .rposition(|&b| b == b'\n')
            .map_or(0, |at| at + 1);
        if whole != bytes.len() {
            let file = OpenOptions::new()
                .write(true)
                .open(&path)
                .context(IoSnafu {
                    op: "open",
                    path: &path,
                })?;
            file.set_len(whole as u64).context(IoSnafu {
                op: "cut the torn line of",
                path: &path,
            })?;
        }
        let text = String::from_utf8_lossy(&bytes[..whole]);
        Ok(text
            .lines()
            .filter_map(|line| {
                let (name, copy) = line.split_once(' ')?;
                Some((ObjectName::parse(name).ok()?, CopyId::parse(copy).ok()?))
            })
            .collect())
    }

    /// Logs that a send of `artifact` stored `copy` of `name`.
    pub fn append_sent(
        &self,
        artifact: &ArtifactId,
        name: &ObjectName,
        copy: &CopyId,
    ) -> Result<()> {
        let path = self.sent_path(artifact);
        let mut file: File = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .context(IoSnafu {
                op: "open",
                path: &path,
            })?;
        file.write_all(format!("{name} {copy}\n").as_bytes())
            .context(IoSnafu {
                op: "append to",
                path: &path,
            })
    }
}

#[cfg(test)]
#[path = "journal.test.rs"]
mod tests;
