//! The store object of one sandbox's disk versions: its records in memory, the counts of its
//! files, and every change of both in the order that leaves a whole store at each step.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use agentrun_chains::versions::{
    BaseIdentity, ChainFile, Counted, CountedFile, DiskBase, GIVEN_FILE, PRESENT_FILE, Placed,
    SourceRules, Space, Stay, StoreFold, UPLOAD_DIR, UPLOADED_FILE, VersionFacts, VersionSource,
    VersionsDir, count_store, drop_kept_bases, file_of, for_room, keep_base, place_fold,
    record_name, release_head, take_out, which_stay,
};
use agentrun_chains::{DeltaRoot, DiskChain, Hold};
use agentrun_identity::{DiskVersionId, SandboxId};
use ahash::{AHashMap, AHashSet};
use serde::{Deserialize, Serialize};
use snafu::{ResultExt, ensure};

use super::error::{
    ChainSnafu, HeadKnownSnafu, InvalidSnafu, KnownSnafu, NotFoundSnafu, OverSnafu, OverWhy, Result,
};
use super::record::{CutRecord, Disk, Durability, VersionRecord};
use super::report::Reports;
use super::uploads::Uploaded;

/// What a sandbox lets its versions take, and which of them its rules hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Policy {
    /// The rules for the versions that a call of the tenant took.
    pub call: SourceRules,
    /// The rules for the versions that a schedule of the node took.
    pub schedule: SourceRules,
    /// The most the versions may take beside the disks themselves.
    pub max_bytes: u64,
}

impl Policy {
    /// The rules of `source`.
    pub fn rules(&self, source: VersionSource) -> SourceRules {
        match source {
            VersionSource::Call => self.call,
            VersionSource::Schedule => self.schedule,
        }
    }
}

impl Default for Policy {
    /// No rule and no bound: nothing is dropped.
    fn default() -> Self {
        Policy {
            call: SourceRules::default(),
            schedule: SourceRules::default(),
            max_bytes: u64::MAX,
        }
    }
}

/// One disk of a take: the chain that the cut left in the VM's directory.
#[derive(Clone, Debug)]
pub struct TakeCut<'a> {
    /// The VM's directory.
    pub dir: &'a Path,
    /// The sealed file that the cut left: the head of the version's chain.
    pub head: &'a str,
    /// The disk's size.
    pub size_bytes: u64,
    /// What the chain stands on.
    pub base: BaseIdentity,
    /// The base as a file, which the first take of the disk keeps by a link; `None` for a base
    /// that is known by its content alone.
    pub base_file: Option<&'a Path>,
    /// The group by which every VMM reads the store's files.
    pub readers: u32,
    /// Whether the disk began as a version of another sandbox: the files below the head are
    /// the source's too.
    pub began_as_version: bool,
}

/// One take.
#[derive(Clone, Debug)]
pub struct Take<'a> {
    /// The ID, new for each attempt.
    pub id: DiskVersionId,
    /// The disks it has.
    pub cuts: BTreeMap<Disk, TakeCut<'a>>,
    /// Who asked.
    pub source: VersionSource,
    /// The tenant's labels.
    pub labels: BTreeMap<String, String>,
    /// Whether the tenant marked it to keep.
    pub keep: bool,
    /// When it ends.
    pub expires_at_ms: Option<u64>,
    /// Whether it is to go to the origin.
    pub durable: bool,
    /// The clock.
    pub now_ms: u64,
}

/// The newest chain of one disk as a compaction reads it, newest first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChainView {
    /// The disk.
    pub disk: Disk,
    /// The head of its newest version.
    pub head: String,
    /// Its files, with the facts the choice of a fold needs.
    pub files: Vec<ChainFile>,
    /// The inode of each file.
    pub inodes: Vec<u64>,
    /// The places whose maps nobody read yet: their data and zeros read as 0 until then.
    pub unread: Vec<usize>,
}

/// One disk of a version held for a start.
#[derive(Debug)]
pub struct CheckedOut {
    /// The hold that keeps the chain.
    pub hold: Hold,
    /// The disk.
    pub disk: Disk,
    /// The head of the chain in the hold.
    pub head: String,
    /// The disk's size.
    pub size_bytes: u64,
    owner: PathBuf,
    /// Whether the hold has the chain's index: where not, the start builds it there, with no
    /// lock of the store.
    pub indexed: bool,
}

impl CheckedOut {
    /// Builds the chain's index in the hold where it has none. Call it with no lock held: it
    /// reads the maps of every file.
    pub fn ensure_index(&mut self) -> Result<()> {
        let chain = self.hold.chain(&self.head).context(ChainSnafu {
            what: "walk a held chain",
        })?;
        agentrun_chains::index::ensure_index(&chain).context(ChainSnafu {
            what: "build the index of a held chain",
        })?;
        self.indexed = true;
        Ok(())
    }

    /// Takes the index of the chain that `head` heads in `dir` for the held one, where it names
    /// just the held files; answers whether it did. It needs no lock: an index is renamed into
    /// its place when it is whole, and it names its files by their inodes.
    pub fn take_index(&mut self, dir: &Path, head: &str) -> bool {
        self.indexed = self.indexed
            || (self.hold.chain(&self.head)).is_ok_and(|chain| link_index(dir, head, &chain));
        self.indexed
    }

    /// Lets the hold go, after the VM has its links or the start failed.
    pub fn release(self) -> Result<()> {
        let released = self.hold.release().context(ChainSnafu {
            what: "release the hold of a start",
        });
        let _ = std::fs::remove_file(&self.owner);
        released
    }
}

/// What the newest chain of each disk holds of distinct blocks, and the files that it was read
/// of: other files say another number.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Present {
    pub(super) inodes: Vec<u64>,
    pub(super) bytes: u64,
}

/// The store of one sandbox's disk versions.
#[derive(Debug)]
pub struct VersionStore {
    root: DeltaRoot,
    pub(super) dir: VersionsDir,
    sandbox: SandboxId,
    policy: Policy,
    /// The records, oldest first.
    pub(super) versions: Vec<VersionRecord>,
    /// The first sequence number that no version ever had.
    next: u64,
    pub(super) counted: Counted,
    pub(super) bases: BTreeMap<Disk, DiskBase>,
    inherited: BTreeMap<Disk, Vec<u64>>,
    /// What the map of a file owns as data and as zeros, by its inode: read once for each file.
    maps: AHashMap<u64, (u64, u64)>,
    /// The name of the newest cut of each disk, which may be younger than the newest version
    /// and which no file says.
    newest_cut: BTreeMap<Disk, String>,
    /// The distinct blocks of the newest chains, as they were read last. It is written down, so
    /// that a new process does not read every map again.
    present: Present,
    /// What holds the space, where the last compaction ended over it.
    over: Option<OverWhy>,
    /// The chain that the next upload of the data disk goes over.
    pub(super) uploaded: Option<Uploaded>,
    /// The versions whose commit is on its way to the control store, or was never answered.
    pub(super) committing: Vec<DiskVersionId>,
    /// What left the store and waits to be unlinked with no lock held.
    gone: Vec<PathBuf>,
    /// The files that were looked at for blocks that they never wrote, by inode; and the one
    /// that is not looked through yet, with the first block that was not. It is not written
    /// down: a new process looks at each file once more and finds nothing.
    looked_at: AHashSet<u64>,
    looking_at: Option<(u64, u64)>,
    /// The turn of the starts that build an index of a version.
    index_builders: Arc<parking_lot::Mutex<()>>,
    /// Who is told of each change, where anybody is.
    reports: Option<Arc<Reports>>,
}

impl VersionStore {
    /// Opens the store of `sandbox` under `root`, or answers `None` where it has none and
    /// `create` is not set: a sandbox that never took a version has no directory.
    pub fn open(
        root: &DeltaRoot,
        sandbox: SandboxId,
        policy: Policy,
        create: bool,
    ) -> Result<Option<Self>> {
        let name = sandbox.to_string();
        let versions = root.versions().context(ChainSnafu {
            what: "open its directory",
        })?;
        if !create && !versions.join(&name).is_dir() {
            return Ok(None);
        }
        let dir = VersionsDir::open(root, &name).context(ChainSnafu {
            what: "open its directory",
        })?;
        let mut store = VersionStore {
            root: root.clone(),
            dir,
            sandbox,
            policy,
            versions: Vec::new(),
            next: 0,
            counted: Counted::default(),
            bases: BTreeMap::new(),
            inherited: BTreeMap::new(),
            maps: AHashMap::new(),
            newest_cut: BTreeMap::new(),
            present: Present::default(),
            over: None,
            uploaded: None,
            committing: Vec::new(),
            gone: Vec::new(),
            looked_at: AHashSet::new(),
            looking_at: None,
            index_builders: Arc::default(),
            reports: None,
        };
        store.rebuild()?;
        // A store that an earlier process left over its space refuses the first take too.
        if store.counted.all_bytes() > store.policy.max_bytes {
            store.over = Some(store.what_holds());
        }
        Ok(Some(store))
    }

    /// Reads the directory again: the records, the bases, the counts by the headers. What no
    /// version reaches leaves the store. An open calls it, and so does every change that
    /// failed on its way, in place of an undo of each step.
    pub fn rebuild(&mut self) -> Result<()> {
        let records = self.dir.records().context(ChainSnafu {
            what: "read its records",
        })?;
        let mut versions = Vec::with_capacity(records.len());
        for (sequence, bytes) in &records {
            versions.push(VersionRecord::decode(&record_name(*sequence), bytes)?);
        }
        self.next = self.next.max(self.dir.given(&records).context(ChainSnafu {
            what: "read the sequence given",
        })?);
        self.bases.clear();
        self.inherited.clear();
        let mut kept = vec![
            GIVEN_FILE.to_owned(),
            UPLOADED_FILE.to_owned(),
            UPLOAD_DIR.to_owned(),
            PRESENT_FILE.to_owned(),
        ];
        for disk in Disk::ALL {
            let id = self.dir.disk_id(disk.name()).context(ChainSnafu {
                what: "read a disk's base identity",
            })?;
            if let Some(bytes) = id {
                let base = DiskBase::decode(&bytes).context(ChainSnafu {
                    what: "read a disk's base identity",
                })?;
                kept.push(base.name.clone());
                self.bases.insert(disk, base);
            }
            let inodes = self.dir.inherited(disk.name()).context(ChainSnafu {
                what: "read the inherited files",
            })?;
            if !inodes.is_empty() {
                self.inherited.insert(disk, inodes);
            }
            kept.push(format!("{}.id", disk.name()));
            kept.push(format!("{}.inherited", disk.name()));
        }
        let mut heads = Vec::new();
        for version in &versions {
            heads.extend(version.cuts.values().map(|cut| cut.head.clone()));
            if let Durability::Durable { chain } = &version.durability {
                kept.push(format!("{}.document", chain.document));
                kept.extend(chain.files());
            }
        }
        self.present = self.read_present()?;
        self.uploaded = self.read_uploaded()?;
        if let Some(uploaded) = &self.uploaded {
            kept.extend(uploaded.chain.files());
            heads.extend(uploaded.head.clone());
        }
        self.counted = count_store(&self.dir, &heads, &kept).context(ChainSnafu {
            what: "count its files",
        })?;
        self.versions = versions;
        self.changed();
        let unreached = std::mem::take(&mut self.counted.unreached);
        self.out(&unreached)
    }

    /// Tells `reports` of each change from now on.
    pub fn tell(&mut self, reports: &Arc<Reports>) {
        self.reports = Some(Arc::clone(reports));
    }

    /// The list of the versions, or what they take, is another one now.
    pub(super) fn changed(&self) {
        if let Some(reports) = &self.reports {
            reports.changed(self.sandbox);
        }
    }

    /// The present content that was written down; the default where there is none, or none that
    /// can be read: it is read of the files again then.
    fn read_present(&self) -> Result<Present> {
        let bytes = self.dir.read_file(PRESENT_FILE).context(ChainSnafu {
            what: "read its present content",
        })?;
        Ok(bytes
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default())
    }

    /// The sandbox.
    pub fn sandbox(&self) -> SandboxId {
        self.sandbox
    }

    /// The delta root it lies under.
    pub fn root(&self) -> &DeltaRoot {
        &self.root
    }

    /// Its directory.
    pub fn dir(&self) -> &VersionsDir {
        &self.dir
    }

    /// Its versions, oldest first.
    pub fn versions(&self) -> &[VersionRecord] {
        &self.versions
    }

    /// The version `id`.
    pub fn version(&self, id: DiskVersionId) -> Option<&VersionRecord> {
        self.versions.iter().find(|version| version.id == id)
    }

    /// The base that the versions of `disk` stand on; none before its first version.
    pub fn base_of(&self, disk: Disk) -> Option<&BaseIdentity> {
        self.bases.get(&disk).map(|base| &base.base)
    }

    /// The first sequence number that no version ever had.
    pub fn next_sequence(&self) -> u64 {
        self.next
    }

    /// The counts of its files.
    pub fn counted(&self) -> &Counted {
        &self.counted
    }

    /// What it may take and which versions its rules hold.
    pub fn policy(&self) -> Policy {
        self.policy
    }

    /// New rules: a lower one drops at the next compaction, a higher one brings nothing back.
    pub fn set_policy(&mut self, policy: Policy) {
        self.policy = policy;
    }

    /// The name of the newest cut of `disk` that this process recorded or was told of.
    pub fn newest_cut(&self, disk: Disk) -> Option<&str> {
        self.newest_cut.get(&disk).map(String::as_str)
    }

    /// The counts, for a test that proves the model by breaking them.
    #[cfg(test)]
    pub(crate) fn counted_mut(&mut self) -> &mut Counted {
        &mut self.counted
    }

    /// What left the store since the last call: names in `merging/`. The caller gives its lock
    /// back and then calls [`unlink`], so that no block is freed under a lock a take waits for.
    pub fn drain_gone(&mut self) -> Vec<PathBuf> {
        std::mem::take(&mut self.gone)
    }

    /// Refuses a take of a store whose last compaction ended over its space with nothing left
    /// to drop. The usual case reads one field.
    pub fn check_room(&self) -> Result<()> {
        let Some(why) = self.over else {
            return Ok(());
        };
        let bytes = self.space().of_versions();
        ensure!(
            bytes <= self.policy.max_bytes,
            OverSnafu {
                why,
                bytes,
                max_bytes: self.policy.max_bytes,
            }
        );
        Ok(())
    }

    /// Records a version: the files first and the oldest first, then the record, whose rename
    /// makes the version exist. A take that fails on its way leaves no file of it.
    pub fn take(&mut self, take: &Take<'_>) -> Result<VersionRecord> {
        let taken = self.take_in_order(take);
        if taken.is_err() {
            // The directory says what is there: no undo of single steps.
            self.rebuild()?;
        }
        taken
    }

    fn take_in_order(&mut self, take: &Take<'_>) -> Result<VersionRecord> {
        ensure!(self.version(take.id).is_none(), KnownSnafu { id: take.id });
        ensure!(
            take.id.sandbox() == self.sandbox,
            InvalidSnafu {
                what: "the ID names another sandbox",
            }
        );
        ensure!(
            !take.cuts.is_empty(),
            InvalidSnafu {
                what: "a version has one disk or both",
            }
        );
        // What each disk has to link, newest first.
        let mut missing: BTreeMap<Disk, Vec<String>> = BTreeMap::new();
        for (disk, cut) in &take.cuts {
            ensure!(!self.dir.holds(cut.head), HeadKnownSnafu { name: cut.head });
            let chain = DiskChain::from_head(cut.dir, cut.head).context(ChainSnafu {
                what: "walk the chain of a cut",
            })?;
            let names: Vec<String> = chain
                .sealed()
                .iter()
                .map(|delta| delta.name.clone())
                .take_while(|name| !self.dir.holds(name))
                .collect();
            match self.bases.get(disk) {
                Some(base) => base.check(&cut.base).context(ChainSnafu {
                    what: "check the base of a disk",
                })?,
                None => {
                    let base = DiskBase {
                        base: cut.base.clone(),
                        name: disk.base_name(),
                        readers: cut.readers,
                    };
                    if let Some(file) = cut.base_file {
                        keep_base(&self.dir, &self.sandbox.to_string(), file, &base.name).context(
                            ChainSnafu {
                                what: "keep the base of a disk",
                            },
                        )?;
                    }
                    if cut.began_as_version {
                        let below: Vec<u64> = chain.inodes().into_iter().skip(1).collect();
                        self.dir
                            .put_inherited(disk.name(), &below)
                            .context(ChainSnafu {
                                what: "write the inherited files",
                            })?;
                        self.inherited.insert(*disk, below);
                    }
                    let bytes = base.encode().context(ChainSnafu {
                        what: "write a disk's base identity",
                    })?;
                    self.dir
                        .put_disk_id(disk.name(), &bytes)
                        .context(ChainSnafu {
                            what: "write a disk's base identity",
                        })?;
                    self.bases.insert(*disk, base);
                }
            }
            missing.insert(*disk, names);
        }
        if take.durable {
            self.dir.open_upload().context(ChainSnafu {
                what: "open its upload directory",
            })?;
        }
        let mut linked: BTreeMap<Disk, Vec<(String, CountedFile)>> = BTreeMap::new();
        for (disk, names) in &missing {
            let from = take.cuts[disk].dir;
            let mut files = Vec::with_capacity(names.len());
            for name in names.iter().rev() {
                self.dir.link_delta(from, name).context(ChainSnafu {
                    what: "link a file of a cut",
                })?;
                let file = file_of(&self.dir, name).context(ChainSnafu {
                    what: "count a file of a cut",
                })?;
                files.push((name.clone(), file));
            }
            files.reverse();
            linked.insert(*disk, files);
        }
        let record = VersionRecord {
            id: take.id,
            sequence: self.next,
            cuts: take
                .cuts
                .iter()
                .map(|(disk, cut)| {
                    (
                        *disk,
                        CutRecord {
                            head: cut.head.to_owned(),
                            size_bytes: cut.size_bytes,
                        },
                    )
                })
                .collect(),
            source: take.source,
            taken_at_ms: take
                .now_ms
                .max(self.versions.last().map_or(0, |last| last.taken_at_ms)),
            labels: take.labels.clone(),
            keep: take.keep,
            durability: if take.durable {
                Durability::UPLOADING
            } else {
                Durability::LOCAL
            },
            expires_at_ms: take.expires_at_ms,
            upload_refused: None,
            amendments: 0,
        };
        self.dir
            .write_record(record.sequence, &record.encode()?)
            .context(ChainSnafu {
                what: "write the record of a version",
            })?;
        self.next += 1;
        for (disk, files) in linked {
            let head = take.cuts[&disk].head;
            self.counted.add_head(head, files);
            self.newest_cut.insert(disk, head.to_owned());
        }
        self.versions.push(record.clone());
        self.changed();
        Ok(record)
    }

    /// Tells the store of a cut that stood and was not recorded: the newest cut of the disk is
    /// younger than its newest version.
    pub fn note_cut(&mut self, disk: Disk, head: &str) {
        self.newest_cut.insert(disk, head.to_owned());
    }

    /// Drops the version `id`: the record first, then what only it named.
    pub fn delete(&mut self, id: DiskVersionId) -> Result<VersionRecord> {
        let place = self
            .versions
            .iter()
            .position(|version| version.id == id)
            .ok_or_else(|| NotFoundSnafu { id }.build())?;
        self.drop_at(place)
    }

    /// Drops the version `id`, which ends at `now_ms`: its tenant deleted it, its time passed or
    /// its sandbox ended. The lists of the tenant say so for a while.
    pub fn end_version(&mut self, id: DiskVersionId, now_ms: u64) -> Result<VersionRecord> {
        let ended = self.delete(id)?;
        if let Some(reports) = &self.reports {
            reports.ended(&ended, now_ms);
        }
        Ok(ended)
    }

    /// New labels, keep or end time of the version `id`, written whole by a rename.
    pub fn amend(
        &mut self,
        id: DiskVersionId,
        change: impl FnOnce(&mut VersionRecord),
    ) -> Result<VersionRecord> {
        let place = self
            .versions
            .iter()
            .position(|version| version.id == id)
            .ok_or_else(|| NotFoundSnafu { id }.build())?;
        let mut record = self.versions[place].clone();
        change(&mut record);
        // What a version is never changes: its ID, its place and its files.
        let old = &self.versions[place];
        record.id = old.id;
        record.sequence = old.sequence;
        record.cuts = old.cuts.clone();
        if record.uploading() && !old.uploading() {
            // Before the record: the cleanup of an ended sandbox looks at the directory alone.
            self.dir.open_upload().context(ChainSnafu {
                what: "open its upload directory",
            })?;
        }
        self.dir
            .write_record(record.sequence, &record.encode()?)
            .context(ChainSnafu {
                what: "write the record of a version",
            })?;
        self.versions[place] = record.clone();
        self.changed();
        Ok(record)
    }

    fn drop_at(&mut self, place: usize) -> Result<VersionRecord> {
        let dropped = self.drop_in_order(place);
        if dropped.is_err() {
            self.rebuild()?;
        }
        dropped
    }

    fn drop_in_order(&mut self, place: usize) -> Result<VersionRecord> {
        let sequence = self.versions[place].sequence;
        if place + 1 == self.versions.len() {
            // The number of the newest version must outlive it.
            self.dir.give(self.next).context(ChainSnafu {
                what: "write the sequence given",
            })?;
        }
        self.dir.remove_record(sequence).context(ChainSnafu {
            what: "remove the record of a version",
        })?;
        let record = self.versions.remove(place);
        self.changed();
        let mut freed = Vec::new();
        for cut in record.cuts.values() {
            freed.extend(release_head(&mut self.counted, &cut.head));
        }
        freed.extend(self.left_by_upload(&record));
        self.out(&freed)?;
        Ok(record)
    }

    /// Takes `names` out of the store: renamed into `merging/`, to be unlinked by whoever
    /// drains them. An inherited file's number leaves its list before its last name can go.
    pub(super) fn out(&mut self, names: &[String]) -> Result<()> {
        let gone = take_out(&self.root, &self.dir, names).context(ChainSnafu {
            what: "take files out",
        })?;
        self.gone.extend(gone);
        self.forget_gone_inodes()
    }

    fn forget_gone_inodes(&mut self) -> Result<()> {
        let live: ahash::AHashSet<u64> = self.counted.files.values().map(|f| f.inode).collect();
        self.maps.retain(|inode, _| live.contains(inode));
        for disk in Disk::ALL {
            let Some(list) = self.inherited.get_mut(&disk) else {
                continue;
            };
            let before = list.len();
            list.retain(|inode| live.contains(inode));
            if list.len() != before {
                self.dir
                    .put_inherited(disk.name(), list)
                    .context(ChainSnafu {
                        what: "write the inherited files",
                    })?;
            }
        }
        Ok(())
    }

    /// The facts of each version for the rules, newest first.
    pub fn facts(&self) -> Vec<VersionFacts> {
        self.versions
            .iter()
            .rev()
            .map(|version| VersionFacts {
                sequence: version.sequence,
                source: version.source,
                keep: version.keep,
                uploading: version.uploading(),
                has_root: version.cuts.contains_key(&Disk::Root),
                has_data: version.cuts.contains_key(&Disk::Data),
                taken_at_ms: version.taken_at_ms,
            })
            .collect()
    }

    /// Drops every version that no rule holds. Answers how many went.
    pub fn drop_by_rules(&mut self) -> Result<usize> {
        let facts = self.facts();
        let policy = self.policy;
        let stays = which_stay(&facts, |source| policy.rules(source));
        let goes: Vec<u64> = facts
            .iter()
            .zip(&stays)
            .filter(|(_, stay)| **stay == Stay::Goes)
            .map(|(version, _)| version.sequence)
            .collect();
        for sequence in &goes {
            if let Some(place) = self.versions.iter().position(|v| v.sequence == *sequence) {
                self.drop_at(place)?;
            }
        }
        Ok(goes.len())
    }

    /// Drops one version for room, if one may go. Answers whether one went.
    pub fn drop_for_room(&mut self) -> Result<bool> {
        let facts = self.facts();
        let Some(at) = for_room(&facts) else {
            return Ok(false);
        };
        let place = self.versions.len() - 1 - at;
        self.drop_at(place)?;
        Ok(true)
    }

    /// Whether a disk of the sandbox began as a version of another: the store of a clone.
    pub fn is_clone(&self) -> bool {
        !self.inherited.is_empty()
    }

    /// Whether a version may still go for room.
    pub fn may_drop(&self) -> bool {
        for_room(&self.facts()).is_some()
    }

    /// The head of the newest version that has `disk`.
    pub fn head(&self, disk: Disk) -> Option<&str> {
        self.versions
            .iter()
            .rev()
            .find_map(|version| version.cuts.get(&disk))
            .map(|cut| cut.head.as_str())
    }

    /// The newest chain of `disk`, or `None` where no version has the disk.
    pub fn chain(&self, disk: Disk) -> Result<Option<ChainView>> {
        let Some(head) = self.head(disk).map(str::to_owned) else {
            return Ok(None);
        };
        let chain = DiskChain::from_head(self.dir.path(), &head).context(ChainSnafu {
            what: "walk its newest chain",
        })?;
        let inherited = self.inherited.get(&disk);
        let mut view = ChainView {
            disk,
            head,
            files: Vec::with_capacity(chain.sealed().len()),
            inodes: chain.inodes(),
            unread: Vec::new(),
        };
        for (place, delta) in chain.sealed().iter().enumerate() {
            let map = self.maps.get(&delta.inode).copied();
            if map.is_none() {
                view.unread.push(place);
            }
            let (held_bytes, zero_bytes) = map.unwrap_or((0, 0));
            view.files.push(ChainFile {
                name: delta.name.clone(),
                level: delta.level(),
                entered: self
                    .counted
                    .files
                    .get(&delta.name)
                    .is_some_and(|file| file.names > 1),
                inherited: inherited.is_some_and(|list| list.contains(&delta.inode)),
                held_bytes,
                zero_bytes,
            });
        }
        Ok(Some(view))
    }

    /// What the map of the file with the inode `inode` owns as data and as zeros, read with no
    /// lock by the caller.
    pub fn learn_map(&mut self, inode: u64, held_bytes: u64, zero_bytes: u64) {
        if self.counted.files.values().any(|file| file.inode == inode) {
            self.maps.insert(inode, (held_bytes, zero_bytes));
        }
    }

    /// Places a fold of the newest chain of the head `head`. `false` where its run changed
    /// meanwhile: the fold is gone, and the compaction ends there.
    pub fn place(&mut self, head: &str, fold: &StoreFold) -> Result<bool> {
        let placed = place_fold(&self.root, &self.dir, &mut self.counted, head, fold);
        match placed {
            Ok(Placed::Yes(gone)) => {
                self.gone.extend(gone);
                self.forget_gone_inodes()?;
                self.changed();
                Ok(true)
            }
            Ok(Placed::No) => Ok(false),
            Err(error) => {
                self.rebuild()?;
                Err(error).context(ChainSnafu {
                    what: "place a fold",
                })
            }
        }
    }

    /// Holds the disk `disk` of the version `id` for one start: its chain, and its index where
    /// it has one, linked into a hold of their own that the operation `operation` owns. From
    /// here until the hold goes no rule, delete, end time, fold or end of the store can take a
    /// file of it away. A refused check leaves no hold.
    pub fn check_out(
        &self,
        id: DiskVersionId,
        disk: Disk,
        base: &BaseIdentity,
        operation: &str,
        now_ms: u64,
    ) -> Result<CheckedOut> {
        let version = self
            .version(id)
            .filter(|version| version.expires_at_ms.is_none_or(|at| at > now_ms))
            .ok_or_else(|| NotFoundSnafu { id }.build())?;
        let cut = version.cuts.get(&disk).ok_or_else(|| {
            InvalidSnafu {
                what: "the version has no such disk",
            }
            .build()
        })?;
        if let Some(ours) = self.bases.get(&disk) {
            ours.check(base).context(ChainSnafu {
                what: "check the base of a disk",
            })?;
        }
        let name = format!("{}-{}", id.uuid(), disk.name());
        hold_chain(
            &self.root,
            self.dir.path(),
            &name,
            disk,
            &cut.head,
            cut.size_bytes,
            operation,
        )
    }

    /// The turn of the starts that build an index of a version, one at a time: starts of one
    /// version build one index together. It is a lock of its own, which no take waits for; take
    /// it with the store's lock let go.
    pub fn index_builders(&self) -> Arc<parking_lot::Mutex<()>> {
        Arc::clone(&self.index_builders)
    }

    /// Takes the index that a start has in its hold over into the store, where the chain is
    /// still the files that the index was built for. A fold of any of them meanwhile leaves it
    /// out: the next start builds one.
    pub fn adopt_index(&mut self, held: &CheckedOut) -> Result<bool> {
        use std::os::unix::fs::MetadataExt;
        let index = agentrun_chains::names::index_name(&held.head);
        if !self.counted.files.contains_key(&held.head) {
            return Ok(false);
        }
        let inodes = |chain: agentrun_chains::Result<DiskChain>| {
            chain.map(|chain| chain.inodes()).context(ChainSnafu {
                what: "walk a chain for its index",
            })
        };
        let ours = inodes(DiskChain::from_head(self.dir.path(), &held.head))?;
        if ours != inodes(held.hold.chain(&held.head))? {
            return Ok(false);
        }
        let from = held.hold.dir().join(&index);
        if !from.exists() || self.dir.holds(&index) {
            return Ok(false);
        }
        self.dir
            .link_delta(held.hold.dir(), &index)
            .context(ChainSnafu {
                what: "take an index over",
            })?;
        if let Some(file) = self.counted.files.get_mut(&held.head) {
            file.index_bytes = std::fs::metadata(self.dir.file(&index))
                .map(|meta| meta.blocks() * 512)
                .unwrap_or(0);
        }
        Ok(true)
    }

    /// Reads the sizes of the files again: a compaction does it first, since the blocks of a
    /// file are not final when a take links it.
    pub fn refresh_sizes(&mut self) {
        self.counted.refresh_sizes(&self.dir);
    }

    /// The next file to look through for blocks that it never wrote: its path, its inode and
    /// the block to go on from. `None` once every file was looked at.
    pub(super) fn next_unlooked(&mut self) -> Option<(PathBuf, u64, u64)> {
        let counted = &self.counted;
        if self.looked_at.len() > 2 * counted.files.len() {
            let here: AHashSet<u64> = counted.files.values().map(|file| file.inode).collect();
            self.looked_at.retain(|inode| here.contains(inode));
        }
        let (name, file) = counted
            .files
            .iter()
            .find(|(_, file)| !self.looked_at.contains(&file.inode))?;
        let from = (self.looking_at)
            .filter(|(inode, _)| *inode == file.inode)
            .map_or(0, |(_, from)| from);
        Some((self.dir.file(name), file.inode, from))
    }

    /// The file `inode` was looked through up to the block `from`, or whole.
    pub(super) fn looked(&mut self, inode: u64, from: Option<u64>) {
        self.looking_at = from.map(|from| (inode, from));
        if from.is_none() {
            self.looked_at.insert(inode);
        }
    }

    /// The space of the store, with the present content as it was read last.
    pub fn space(&self) -> Space {
        Space {
            all_bytes: self.counted.all_bytes(),
            present_bytes: self.present.bytes,
        }
    }

    /// The files of the newest chains, and what they hold of distinct blocks where that was read
    /// of these very files.
    pub(super) fn present(&self) -> Result<(Vec<u64>, Option<u64>)> {
        let mut inodes = Vec::new();
        for disk in Disk::ALL {
            if let Some(head) = self.head(disk) {
                let chain = DiskChain::from_head(self.dir.path(), head).context(ChainSnafu {
                    what: "walk its newest chain",
                })?;
                inodes.extend(chain.inodes());
            }
        }
        let known = (self.present.inodes == inodes).then_some(self.present.bytes);
        Ok((inodes, known))
    }

    /// Takes over what the caller read, with no lock held, of the files `inodes`.
    pub(super) fn learn_present(&mut self, inodes: Vec<u64>, bytes: u64) {
        let present = Present { inodes, bytes };
        let written = serde_json::to_vec(&present)
            .map_err(|error| error.to_string())
            .and_then(|json| {
                (self.dir.put_file(PRESENT_FILE, &json)).map_err(|error| error.to_string())
            });
        if let Err(error) = written {
            // The next process reads the maps again.
            tracing::debug!(sandbox = %self.sandbox, error, "the present content of a store was not written down");
        }
        if self.present.bytes != bytes {
            self.changed();
        }
        self.present = present;
    }

    /// What a compaction ended with: over its space with nothing left to drop, or not.
    pub fn set_over(&mut self, over: bool) {
        self.over = over.then(|| self.what_holds());
    }

    /// Whether the last compaction ended over the space.
    pub fn over(&self) -> Option<OverWhy> {
        self.over
    }

    /// What holds the space when nothing may be dropped: versions the tenant keeps, or else
    /// versions that wait for the origin.
    fn what_holds(&self) -> OverWhy {
        if self.versions.iter().any(|version| version.keep) {
            OverWhy::Kept
        } else if self.versions.iter().any(VersionRecord::uploading) {
            OverWhy::Uploading
        } else {
            OverWhy::Kept
        }
    }

    /// Ends the store: what it kept on other file systems goes first, then its directory, by a
    /// rename into `merging/`. Answers the path to remove with no lock held.
    pub fn end(self) -> Result<PathBuf> {
        drop_kept_bases(&self.dir).context(ChainSnafu {
            what: "drop its kept bases",
        })?;
        self.dir.stage_end(&self.root).context(ChainSnafu {
            what: "take its directory away",
        })
    }
}

/// Links the chain that `head` heads in `dir`, and its index where it has one, into a hold of
/// `root` that the operation `operation` owns, named by `name` and the operation: the disk `disk`
/// for one start. A failure leaves no hold.
pub(super) fn hold_chain(
    root: &DeltaRoot,
    dir: &Path,
    name: &str,
    disk: Disk,
    head: &str,
    size_bytes: u64,
    operation: &str,
) -> Result<CheckedOut> {
    // The owner is a small file of the operation: a start that died leaves a hold whose
    // owner the next start of the process has removed, and the sweep of holds takes it. Each
    // disk of the start has one of its own, since each hold goes with its own.
    let owner = (root.merging()).join(format!("start-{operation}-{}", disk.name()));
    std::fs::write(&owner, b"").map_err(|error| {
        super::error::RecordSnafu {
            file: owner.display().to_string(),
            reason: error.to_string(),
        }
        .build()
    })?;
    let held = Hold::create(root, &format!("{name}-{operation}"), &owner)
        .and_then(|hold| {
            // The start makes an index where it finds none here.
            let linked = (hold.link_chain(dir, head)).map(|chain| link_index(dir, head, &chain));
            match linked {
                Ok(indexed) => Ok((hold, indexed)),
                Err(error) => {
                    let _ = hold.release();
                    Err(error)
                }
            }
        })
        .context(ChainSnafu {
            what: "hold a version for a start",
        });
    match held {
        Ok((hold, indexed)) => Ok(CheckedOut {
            hold,
            disk,
            head: head.to_owned(),
            size_bytes,
            owner,
            indexed,
        }),
        Err(error) => {
            let _ = std::fs::remove_file(&owner);
            Err(error)
        }
    }
}

/// Links the index of the chain that `head` heads in `from` beside the head of `chain`, where it
/// names the files of `chain`; answers whether it did.
fn link_index(from: &Path, head: &str, chain: &DiskChain) -> bool {
    use agentrun_chains::names::index_name;
    let Some(own) = chain.head() else {
        return false;
    };
    let to = chain.dir().join(index_name(&own.name));
    if agentrun_chains::link_or_copy(&from.join(index_name(head)), &to).is_err() {
        return false;
    }
    // The VMM refuses a disk whose index names other files: better none.
    let fits = agentrun_chains::index::index_fits(chain);
    if !fits {
        let _ = std::fs::remove_file(&to);
    }
    fits
}

/// Unlinks what left a store. Call it with no lock held: the last name of a large file takes
/// tens of milliseconds to go.
pub fn unlink(gone: Vec<PathBuf>) {
    for path in gone {
        let removed = match std::fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_dir() => std::fs::remove_dir_all(&path),
            Ok(_) => std::fs::remove_file(&path),
            Err(_) => Ok(()),
        };
        if let Err(error) = removed {
            tracing::warn!(path = %path.display(), %error, "a file that left a version store stays until the next start");
        }
    }
}

#[cfg(test)]
#[path = "store.test.rs"]
mod tests;
