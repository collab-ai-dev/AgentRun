//! What a store keeps for the uploads of its versions: which of them wait, the chain that the
//! next one goes over, and the one step that makes a sent version durable.
//!
//! Three things say all of it, and an open reads them again. The record of a version says that
//! it waits, or what the origin has of it. `uploaded.json` names the chain that was sent last
//! and the newest file of it here: with that file the next upload finds by names what changed.
//! And `upload/` exists exactly while a version waits, so that the end of a sandbox takes
//! nothing away that is still to be sent.

use std::path::{Path, PathBuf};

use agentrun_chains::names::index_name;
use agentrun_chains::versions::{UPLOAD_DIR, UPLOADED_FILE, release_head};
use agentrun_chains::{DiskChain, link_or_copy};
use agentrun_identity::DiskVersionId;
use serde::{Deserialize, Serialize};
use snafu::ResultExt;

use super::error::{ChainSnafu, InvalidSnafu, NotFoundSnafu, RecordSnafu, Result};
use super::record::{Disk, Durability, DurableChain, UploadRefused, VersionRecord, document_name};
use super::store::VersionStore;

/// The chain that the last upload of the data disk left at the origin.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Uploaded {
    /// The newest file of the version that was sent, which the store holds; absent where its
    /// files went for room. It is a help for the next upload and no promise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub head: Option<String>,
    /// What the origin has of it.
    pub chain: DurableChain,
}

/// What an upload reads, laid out by links in a directory of its own: no fold and no drop takes
/// a file of it away.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UploadFiles {
    /// The directory.
    pub dir: PathBuf,
    /// The newest file of the version's data disk.
    pub head: String,
    /// The base of the disk.
    pub base: PathBuf,
    /// The newest file of the version sent last, and what the origin has of it, whose document
    /// and block sets lie in the directory too; none where the chain begins anew.
    pub earlier: Option<(String, DurableChain)>,
}

/// A version that was sent, as its store takes it over.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SentChain {
    /// What the origin has of it.
    pub chain: DurableChain,
    /// The files that are new in it, each under its name in the store.
    pub files: Vec<(String, PathBuf)>,
}

impl VersionStore {
    /// The chain that the next upload goes over, as the store holds it.
    pub(super) fn read_uploaded(&self) -> Result<Option<Uploaded>> {
        let bytes = self.dir.read_file(UPLOADED_FILE).context(ChainSnafu {
            what: "read the last upload",
        })?;
        let Some(bytes) = bytes else {
            return Ok(None);
        };
        let mut uploaded: Uploaded = serde_json::from_slice(&bytes).map_err(|error| {
            RecordSnafu {
                file: UPLOADED_FILE,
                reason: error.to_string(),
            }
            .build()
        })?;
        uploaded.head = uploaded.head.filter(|head| self.dir.holds(head));
        Ok(Some(uploaded))
    }

    fn put_uploaded(&self, uploaded: &Uploaded) -> Result<()> {
        let bytes = serde_json::to_vec(uploaded).map_err(|error| {
            RecordSnafu {
                file: UPLOADED_FILE,
                reason: error.to_string(),
            }
            .build()
        })?;
        self.dir
            .put_file(UPLOADED_FILE, &bytes)
            .context(ChainSnafu {
                what: "write the last upload",
            })
    }

    /// The chain that the last upload left at the origin.
    pub fn uploaded(&self) -> Option<&Uploaded> {
        self.uploaded.as_ref()
    }

    /// The files that the oldest version which waits stands on, newest first, where no upload of
    /// this store came before it; none where one did, and where nothing waits.
    pub(crate) fn first_to_go_over(&self) -> Result<Vec<String>> {
        let waits = self.versions.iter().find(|version| version.uploading());
        let Some(cut) = waits.and_then(|version| version.cuts.get(&Disk::Data)) else {
            return Ok(Vec::new());
        };
        if self.uploaded.is_some() {
            return Ok(Vec::new());
        }
        let chain = DiskChain::from_head(self.dir.path(), &cut.head).context(ChainSnafu {
            what: "walk the chain of an upload",
        })?;
        Ok(chain
            .sealed()
            .iter()
            .map(|delta| delta.name.clone())
            .collect())
    }

    /// The first of `names` that is the newest file of a version of this store which the origin
    /// has, and what it has of it.
    pub(crate) fn durable_under(&self, names: &[String]) -> Option<Uploaded> {
        let of_version = |name: &String| {
            self.versions.iter().rev().find_map(|version| {
                let head = &version.cuts.get(&Disk::Data)?.head;
                match &version.durability {
                    Durability::Durable { chain } if head == name && !chain.layers.is_empty() => {
                        Some(chain)
                    }
                    _ => None,
                }
            })
        };
        let of_last = |name: &String| {
            (self.uploaded.as_ref())
                .filter(|uploaded| uploaded.head.as_ref() == Some(name))
                .map(|uploaded| &uploaded.chain)
        };
        names.iter().find_map(|name| {
            let chain = of_version(name).or_else(|| of_last(name))?;
            Some(Uploaded {
                head: Some(name.clone()),
                chain: chain.clone(),
            })
        })
    }

    /// Lets the next upload go over `found`, whose newest file this store has and whose document
    /// and block sets lie in `from`. `false` where an upload of this store came before, and where
    /// a fold took that file in meanwhile.
    pub(crate) fn go_over(&mut self, found: Uploaded, from: &Path) -> Result<bool> {
        let Some(head) = (found.head.clone()).filter(|head| self.counted.files.contains_key(head))
        else {
            return Ok(false);
        };
        if self.uploaded.is_some() {
            return Ok(false);
        }
        let taken = self.take_chain_over(&found, from);
        if taken.is_err() {
            // What was linked is reached by nothing: it goes.
            self.rebuild()?;
        } else {
            self.counted.add_head(&head, Vec::new());
            self.uploaded = Some(found);
        }
        taken.map(|()| true)
    }

    fn take_chain_over(&self, found: &Uploaded, from: &Path) -> Result<()> {
        let document = document_name(&found.chain.document);
        for name in found.chain.files() {
            let path = from.join(&name);
            // A block set that is not there costs a join; the document has to be.
            if self.dir.holds(&name) || (name != document && !path.exists()) {
                continue;
            }
            link_or_copy(&path, &self.dir.file(&name)).context(ChainSnafu {
                what: "take over the chain that a clone began as",
            })?;
        }
        self.put_uploaded(found)
    }

    /// The versions that wait for the origin, oldest first. One past its end time waits no more.
    pub fn waiting(&self, now_ms: u64) -> Vec<DiskVersionId> {
        self.versions
            .iter()
            .filter(|version| version.uploading())
            .filter(|version| version.expires_at_ms.is_none_or(|end| end > now_ms))
            .map(|version| version.id)
            .collect()
    }

    /// Whether a version waits for the origin.
    pub fn uploading(&self) -> bool {
        self.versions.iter().any(VersionRecord::uploading)
    }

    /// Lays out in `into`, by links, what an upload of `id` reads. `None` where the version does
    /// not wait any more. The encode then reads with no lock held.
    pub fn lay_out_upload(&self, id: DiskVersionId, into: &Path) -> Result<Option<UploadFiles>> {
        let Some(version) = self.version(id).filter(|version| version.uploading()) else {
            return Ok(None);
        };
        let (Some(cut), Some(base)) = (
            version.cuts.get(&Disk::Data),
            self.bases.get(&Disk::Data).map(|base| &base.name),
        ) else {
            return InvalidSnafu {
                what: "only a version of the data disk goes to the origin",
            }
            .fail();
        };
        self.link_chain(&cut.head, into)?;
        let mut earlier = None;
        if let Some(uploaded) = &self.uploaded
            && let Some(head) = self.uploaded_head(uploaded)
        {
            self.link_chain(&head, into)?;
            for name in uploaded.chain.files() {
                // A block set that is not there costs a join, and never the upload.
                if self.dir.holds(&name) {
                    self.link_out(&name, into)?;
                }
            }
            earlier = Some((head, uploaded.chain.clone()));
        }
        Ok(Some(UploadFiles {
            dir: into.to_path_buf(),
            head: cut.head.clone(),
            base: self.dir.file(base),
            earlier,
        }))
    }

    /// The newest file of the version sent last: the one it holds for the next upload, or else
    /// that of a version which has the same chain at the origin and so reads the same.
    fn uploaded_head(&self, uploaded: &Uploaded) -> Option<String> {
        uploaded.head.clone().or_else(|| {
            self.versions
                .iter()
                .rev()
                .find(|version| {
                    matches!(&version.durability, Durability::Durable { chain }
                        if chain.document == uploaded.chain.document && !chain.layers.is_empty())
                })
                .and_then(|version| version.cuts.get(&Disk::Data))
                .map(|cut| cut.head.clone())
        })
    }

    fn link_chain(&self, head: &str, into: &Path) -> Result<()> {
        let chain = DiskChain::from_head(self.dir.path(), head).context(ChainSnafu {
            what: "walk the chain of an upload",
        })?;
        for delta in chain.sealed() {
            self.link_out(&delta.name, into)?;
            let index = index_name(&delta.name);
            if self.dir.holds(&index) {
                self.link_out(&index, into)?;
            }
        }
        Ok(())
    }

    fn link_out(&self, name: &str, into: &Path) -> Result<()> {
        let to = into.join(name);
        if to.exists() {
            return Ok(());
        }
        link_or_copy(&self.dir.file(name), &to)
            .map(drop)
            .context(ChainSnafu {
                what: "lay out a file of an upload",
            })
    }

    /// Reads the version again for its commit, and notes in the same step that a commit of it is
    /// out: labels, `keep` and the end time are those of now, and no call that would change them
    /// comes in between. `None` where the version does not wait any more.
    pub fn begin_commit(&mut self, id: DiskVersionId) -> Option<VersionRecord> {
        let record = self
            .version(id)
            .filter(|version| version.uploading())
            .cloned()?;
        if !self.committing.contains(&id) {
            self.committing.push(id);
        }
        Some(record)
    }

    /// Whether the control store may be recording `id` now: nobody knows yet what it has.
    pub fn commit_is_out(&self, id: DiskVersionId) -> bool {
        self.committing.contains(&id)
    }

    /// The commit of `id` was answered.
    pub fn commit_ended(&mut self, id: DiskVersionId) {
        self.committing.retain(|out| *out != id);
    }

    /// The control store has recorded `id` with what was sent: the store takes the document and
    /// the block set over, names the chain for the next upload, and then writes the version as
    /// durable. Doing it twice is doing it once. `false` where the version is not here any more:
    /// its record ends as the version did, and the next upload goes over the chain before.
    pub fn recorded(&mut self, id: DiskVersionId, sent: &SentChain) -> Result<bool> {
        self.commit_ended(id);
        let recorded = self.record_in_order(id, sent);
        if recorded.is_err() {
            self.rebuild()?;
        }
        recorded
    }

    fn record_in_order(&mut self, id: DiskVersionId, sent: &SentChain) -> Result<bool> {
        let Some(place) = self.waiting_place(id) else {
            return Ok(false);
        };
        let Some(head) = self.versions[place]
            .cuts
            .get(&Disk::Data)
            .map(|cut| cut.head.clone())
        else {
            return Ok(false);
        };
        // A stop between the two writes left the first: its layers are taken as they are, or the
        // new one would be in the list twice.
        let chain = match &self.uploaded {
            Some(uploaded) if uploaded.chain.document == sent.chain.document => {
                uploaded.chain.clone()
            }
            _ => sent.chain.clone(),
        };
        for (name, from) in &sent.files {
            if !self.dir.holds(name) {
                link_or_copy(from, &self.dir.file(name)).context(ChainSnafu {
                    what: "take over a file of an upload",
                })?;
            }
        }
        let uploaded = Uploaded {
            head: Some(head.clone()),
            chain: chain.clone(),
        };
        self.put_uploaded(&uploaded)?;
        crate::kp::kp_du1(&self.sandbox());
        self.counted.add_head(&head, Vec::new());
        let before = self.uploaded.replace(uploaded);
        let mut left = Vec::new();
        if let Some(before) = before {
            if let Some(head) = &before.head {
                left.extend(release_head(&mut self.counted, head));
            }
            left.extend(before.chain.files());
        }
        self.settle(place, Durability::Durable { chain }, None)?;
        left.retain(|name| !self.names_file(name));
        self.close_upload(&mut left);
        self.out(&left)?;
        Ok(true)
    }

    /// The control store recorded `id` in an earlier try, with the document `document`, whose
    /// layers this node cannot tell any more. The version is durable; the next upload goes over
    /// the one before it, whose layers are all at the origin.
    pub fn recorded_before(&mut self, id: DiskVersionId, document: &str) -> Result<bool> {
        self.commit_ended(id);
        let chain = DurableChain {
            document: document.to_owned(),
            layers: Vec::new(),
        };
        self.end_wait(id, Durability::Durable { chain }, None)
    }

    /// Gives the upload of `id` up: the version is on this node alone, and says why.
    pub fn give_up(&mut self, id: DiskVersionId, why: UploadRefused) -> Result<bool> {
        self.commit_ended(id);
        self.end_wait(id, Durability::LOCAL, Some(why))
    }

    fn end_wait(
        &mut self,
        id: DiskVersionId,
        durability: Durability,
        refused: Option<UploadRefused>,
    ) -> Result<bool> {
        let Some(place) = self.waiting_place(id) else {
            return Ok(false);
        };
        self.settle(place, durability, refused)?;
        let mut left = Vec::new();
        self.close_upload(&mut left);
        self.out(&left)?;
        Ok(true)
    }

    fn waiting_place(&self, id: DiskVersionId) -> Option<usize> {
        self.versions
            .iter()
            .position(|version| version.id == id && version.uploading())
    }

    fn settle(
        &mut self,
        place: usize,
        durability: Durability,
        refused: Option<UploadRefused>,
    ) -> Result<()> {
        let mut record = self.versions[place].clone();
        record.durability = durability;
        record.upload_refused = refused;
        self.dir
            .write_record(record.sequence, &record.encode()?)
            .context(ChainSnafu {
                what: "write the record of a version",
            })?;
        self.versions[place] = record;
        self.changed();
        Ok(())
    }

    /// Whether a version or the next upload names the document or block set `name`.
    fn names_file(&self, name: &str) -> bool {
        let of_versions = self.versions.iter().filter_map(|version| {
            if let Durability::Durable { chain } = &version.durability {
                Some(chain)
            } else {
                None
            }
        });
        of_versions
            .chain(self.uploaded.iter().map(|uploaded| &uploaded.chain))
            .any(|chain| chain.files().iter().any(|file| file == name))
    }

    /// `upload/` goes with the last version that waits.
    fn close_upload(&self, left: &mut Vec<String>) {
        if !self.uploading() {
            left.push(UPLOAD_DIR.to_owned());
        }
    }

    /// What the version `dropped`, which has left the list, leaves behind of its upload: its
    /// document and block sets where nothing else names them, and `upload/` where it was the
    /// last that waited. A node that kept them would claim objects at the origin for a version
    /// that nobody has.
    pub(super) fn left_by_upload(&mut self, dropped: &VersionRecord) -> Vec<String> {
        self.commit_ended(dropped.id);
        let mut left = Vec::new();
        match &dropped.durability {
            Durability::Local {} => {}
            Durability::Uploading {} => self.close_upload(&mut left),
            Durability::Durable { chain } => {
                left.extend(chain.files());
                left.retain(|name| !self.names_file(name));
            }
        }
        left
    }

    /// Lets the files of the version that was sent last go for room. The next upload is a whole
    /// one then, unless a version still has them. Answers whether there was anything to let go.
    pub fn let_uploaded_go(&mut self) -> Result<bool> {
        let Some(mut uploaded) = self.uploaded.clone() else {
            return Ok(false);
        };
        let Some(head) = uploaded.head.take() else {
            return Ok(false);
        };
        self.put_uploaded(&uploaded)?;
        self.uploaded = Some(uploaded);
        let freed = release_head(&mut self.counted, &head);
        self.out(&freed)?;
        Ok(true)
    }

    /// Drops every version that does not wait for the origin: what the end of a sandbox leaves.
    /// Answers how many went.
    pub fn drop_all_but_waiting(&mut self, now_ms: u64) -> Result<usize> {
        let goes: Vec<DiskVersionId> = self
            .versions
            .iter()
            .filter(|version| !version.uploading())
            .map(|version| version.id)
            .collect();
        for id in &goes {
            self.end_version(*id, now_ms)?;
        }
        Ok(goes.len())
    }

    /// Asks for the upload of `id` where it is on this node alone: an amend, or a take.
    pub fn request_upload(&mut self, id: DiskVersionId) -> Result<VersionRecord> {
        if self.version(id).is_none() {
            return NotFoundSnafu { id }.fail();
        }
        self.amend(id, |record| {
            if matches!(record.durability, Durability::Local {}) {
                record.durability = Durability::UPLOADING;
                record.upload_refused = None;
            }
        })
    }
}

#[cfg(test)]
#[path = "uploads.test.rs"]
mod tests;
