//! What a node tells its cell of the disk versions of its sandboxes, so that a tenant finds them
//! in one list.
//!
//! For each sandbox the node knows what the cell was told last: the sizes, and 16 bytes for each
//! version. From that and the list as it is it makes the difference, and it names the digest of
//! both. The cell applies a difference only over the list that it stands on, and asks for the
//! whole one otherwise. So a report that is lost, doubled or late does no harm, and after a start
//! only what differs is sent: the first call of a process, and one each hour, names every sandbox
//! with its digest.
//!
//! A take only marks its sandbox. The sandboxes that changed take turns, and one that always
//! changes keeps no other waiting.

use std::collections::{BTreeMap, VecDeque};
use std::time::{Duration, Instant};

use agentrun_error::BoxError;
use agentrun_identity::{DiskVersionId, SandboxId, Uuid};
use ahash::{AHashMap, AHashSet};
use parking_lot::{Condvar, Mutex};
use sha2::{Digest, Sha256};

use super::record::{Durability, VersionRecord};

/// The rows of a report: a sandbox is one, and each version that it names is one.
pub const REPORT_ROWS: usize = 80;

/// The sandboxes of one page of the roster.
pub const ROSTER_PAGE: usize = 1_000;

/// The versions of a sandbox that ended and wait for a report. One past it is told as dropped.
const ENDED_WAITING: usize = 256;

/// From the first change to its report, and from an answer to the next report: the changes of one
/// moment are one report.
const GATHER: Duration = Duration::from_secs(5);

/// From a call that had no answer to the next one.
const AFTER_NO_ANSWER: Duration = Duration::from_secs(30);

/// Between two rosters.
const ROSTER_EVERY: Duration = Duration::from_secs(3_600);

/// How often a node whose cell has not accepted it yet looks again.
const UNTIL_REGISTERED: Duration = Duration::from_secs(1);

/// The full reports that follow each other without a wait.
const IN_A_ROW: usize = 10;

/// A version of a sandbox that ended: its tenant deleted it, its time passed, or its sandbox
/// ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EndedVersion {
    /// The version, as it was last.
    pub record: VersionRecord,
    /// When, in Unix milliseconds.
    pub ended_at_ms: u64,
}

/// A version as the list of its sandbox has it now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    /// Its record.
    pub record: VersionRecord,
    /// The first half of the SHA-256 of its JSON as the list shows it.
    pub sum: [u8; 16],
}

/// The [`Listed::sum`] of a version whose JSON is `json`.
pub fn sum_of(json: &[u8]) -> [u8; 16] {
    let mut sum = [0; 16];
    sum.copy_from_slice(&Sha256::digest(json)[..16]);
    sum
}

/// The versions of one sandbox as its store has them now.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ListNow {
    /// The size of its disks that keep versions.
    pub size_bytes: u64,
    /// What the versions take on the node.
    pub held_bytes: u64,
    /// The versions.
    pub versions: Vec<Listed>,
}

/// What the cell was told of one sandbox.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Told {
    size_bytes: u64,
    held_bytes: u64,
    /// By the UUIDs of the versions, ascending: 32 bytes for each.
    versions: Vec<(Uuid, [u8; 16])>,
}

impl Told {
    fn of(list: &ListNow) -> Self {
        let mut versions: Vec<_> = (list.versions.iter())
            .map(|version| (version.record.id.uuid(), version.sum))
            .collect();
        versions.sort_unstable_by_key(|(uuid, _)| *uuid);
        Told {
            size_bytes: list.size_bytes.max(1),
            held_bytes: list.held_bytes,
            versions,
        }
    }

    /// SHA-256 over both sizes, 64 bits each and little endian, and then for each version its
    /// UUID and its sum.
    fn digest(&self) -> String {
        let mut hash = Sha256::new();
        hash.update(self.size_bytes.to_le_bytes());
        hash.update(self.held_bytes.to_le_bytes());
        for (uuid, sum) in &self.versions {
            hash.update(uuid.as_bytes());
            hash.update(sum);
        }
        format!("sha256:{:x}", hash.finalize())
    }
}

/// What changed of one sandbox.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ListChange {
    /// The digest of what the cell was told before; none where this begins the whole list.
    pub base: Option<String>,
    /// The digest of the list after this change.
    pub digest: String,
    /// The size of the disks that keep versions, at least 1.
    pub size_bytes: u64,
    /// What the versions take on the node.
    pub held_bytes: u64,
    /// Whether nothing is left of the store.
    pub gone: bool,
    /// The versions that were taken or changed.
    pub versions: Vec<VersionRecord>,
    /// Those that ended.
    pub ended: Vec<EndedVersion>,
    /// Those that a rule dropped.
    pub dropped: Vec<DiskVersionId>,
}

/// A page of the roster: it speaks for the sandboxes after `after` up to `upto`, by their text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RosterPage {
    /// The last sandbox of the page before.
    pub after: Option<SandboxId>,
    /// The last one of this page; none on the last page.
    pub upto: Option<SandboxId>,
    /// Each sandbox with the digest of its list.
    pub disks: Vec<(SandboxId, String)>,
}

/// The node's calls to its cell for the list of its versions. Both answer the sandboxes that the
/// cell wants whole; an error is no answer.
pub trait VersionIndex: Send + Sync {
    /// Whether the node has a cell.
    fn available(&self) -> bool;
    /// Whether the cell has accepted this run of the node.
    fn ready(&self) -> bool;
    /// Tells what changed.
    fn report(&self, changes: &[(SandboxId, ListChange)]) -> Result<Vec<SandboxId>, BoxError>;
    /// Names the sandboxes that have versions.
    fn roster(&self, page: &RosterPage) -> Result<Vec<SandboxId>, BoxError>;
}

/// A node that nobody asks for its versions but its own callers.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoVersionIndex;

impl VersionIndex for NoVersionIndex {
    fn available(&self) -> bool {
        false
    }

    fn ready(&self) -> bool {
        false
    }

    fn report(&self, _changes: &[(SandboxId, ListChange)]) -> Result<Vec<SandboxId>, BoxError> {
        Ok(Vec::new())
    }

    fn roster(&self, _page: &RosterPage) -> Result<Vec<SandboxId>, BoxError> {
        Ok(Vec::new())
    }
}

/// The lists as they are.
pub trait Lists {
    /// Every sandbox that has a store, in any order.
    fn sandboxes(&self) -> Vec<SandboxId>;
    /// The list of `sandbox`; none where it has no store any more.
    fn list(&self, sandbox: SandboxId) -> Result<Option<ListNow>, BoxError>;
}

#[derive(Debug, Default)]
struct Disk {
    /// None where nobody knows what the cell has: the next report is the whole list.
    told: Option<Told>,
    ended: VecDeque<EndedVersion>,
}

#[derive(Debug, Default)]
struct State {
    /// Whether anybody is told. A node without a cell notes nothing.
    open: bool,
    disks: AHashMap<SandboxId, Disk>,
    changed: VecDeque<SandboxId>,
    queued: AHashSet<SandboxId>,
    /// When the first of the changes that wait came.
    since: Option<Instant>,
    /// When the oldest change came that the cell has not said it knows.
    behind: Option<Instant>,
}

impl State {
    fn push(&mut self, sandbox: SandboxId, now: Instant) -> bool {
        if self.queued.insert(sandbox) {
            self.changed.push_back(sandbox);
        }
        let first = self.since.is_none();
        self.since.get_or_insert(now);
        self.behind.get_or_insert(now);
        first
    }
}

/// What the cell was told, and what waits to be told.
#[derive(Debug, Default)]
pub struct Reports {
    state: Mutex<State>,
    woken: Condvar,
}

/// One sandbox of a report that was made.
#[derive(Debug)]
struct Sent {
    /// What the cell has once it applied it; none where nothing is left.
    told: Option<Told>,
    ended: Vec<DiskVersionId>,
    /// Whether something found no row.
    more: bool,
}

/// A report that was made and not answered yet.
#[derive(Debug, Default)]
struct Filled {
    changes: Vec<(SandboxId, ListChange)>,
    sent: Vec<Sent>,
    /// Whether changes were left for the next one.
    full: bool,
}

impl Reports {
    /// Begins to note changes: the node has a cell.
    pub fn open(&self) {
        self.state.lock().open = true;
    }

    /// Ends the wait of the thread.
    pub fn close(&self) {
        self.state.lock().open = false;
        self.woken.notify_all();
    }

    /// The store of `sandbox` changed, or went.
    pub fn changed(&self, sandbox: SandboxId) {
        let mut state = self.state.lock();
        if state.open && state.push(sandbox, Instant::now()) {
            drop(state);
            self.woken.notify_one();
        }
    }

    /// The version `record` ended at `now_ms`, or at its end time where that came before. The
    /// end of a durable one is in its record, and nobody is told of it here.
    pub fn ended(&self, record: &VersionRecord, now_ms: u64) {
        if matches!(record.durability, Durability::Durable { .. }) {
            return;
        }
        let mut state = self.state.lock();
        if !state.open {
            return;
        }
        let disk = state.disks.entry(record.id.sandbox()).or_default();
        if disk.ended.len() >= ENDED_WAITING {
            disk.ended.pop_front();
        }
        disk.ended.push_back(EndedVersion {
            record: record.clone(),
            ended_at_ms: record.expires_at_ms.map_or(now_ms, |end| end.min(now_ms)),
        });
    }

    /// How many sandboxes wait to be told of.
    pub fn waiting(&self) -> usize {
        self.state.lock().changed.len()
    }

    /// How long ago the oldest change came that the cell has not said it knows; none where it
    /// knows them all.
    pub fn behind(&self) -> Option<std::time::Duration> {
        self.state.lock().behind.map(|since| since.elapsed())
    }

    /// Sleeps until `until`, or until something changed where nothing had. `false` where the
    /// reports are closed.
    pub fn wait(&self, until: Instant) -> bool {
        let mut state = self.state.lock();
        let quiet = state.since.is_none();
        while state.open && Instant::now() < until {
            if quiet && state.since.is_some() {
                break;
            }
            self.woken.wait_until(&mut state, until);
        }
        state.open
    }

    /// Makes a report of what waits, from the lists as they are now; none where nothing does.
    fn fill(&self, lists: &dyn Lists) -> Option<Filled> {
        let mut filled = Filled::default();
        let mut rows = REPORT_ROWS;
        // Those that wait now: one that changes meanwhile is for the next report.
        let mut left = {
            let mut state = self.state.lock();
            state.since = None;
            state.changed.len()
        };
        while left > 0 && rows >= 2 {
            left -= 1;
            let sandbox = {
                let mut state = self.state.lock();
                let Some(sandbox) = state.changed.pop_front() else {
                    break;
                };
                state.queued.remove(&sandbox);
                sandbox
            };
            // With no lock held: it reads the store, which takes changes meanwhile. What comes
            // after the read marks the sandbox again.
            let list = lists.list(sandbox);
            let mut state = self.state.lock();
            match list {
                Ok(Some(list)) => {
                    let disk = state.disks.entry(sandbox).or_default();
                    if let Some((change, sent)) = difference(sandbox, disk, &list, rows - 1) {
                        rows -=
                            1 + change.versions.len() + change.ended.len() + change.dropped.len();
                        filled.changes.push((sandbox, change));
                        filled.sent.push(sent);
                    }
                }
                Ok(None) => {
                    rows -= 1;
                    let gone = ListChange {
                        digest: Told::default().digest(),
                        size_bytes: 1,
                        gone: true,
                        ..ListChange::default()
                    };
                    filled.changes.push((sandbox, gone));
                    filled.sent.push(Sent {
                        told: None,
                        ended: Vec::new(),
                        more: false,
                    });
                }
                Err(error) => {
                    // The roster names it with an empty list, and the cell asks for it then.
                    state.disks.entry(sandbox).or_default().told = None;
                    tracing::warn!(%sandbox, %error, "the disk versions of a sandbox cannot be read: the cell is told of them later");
                }
            }
        }
        let mut state = self.state.lock();
        if !state.changed.is_empty() {
            state.since.get_or_insert_with(Instant::now);
            filled.full = left > 0;
        }
        filled.full |= filled.sent.iter().any(|sent| sent.more);
        if filled.changes.is_empty() && state.changed.is_empty() {
            state.behind = None;
        }
        (!filled.changes.is_empty()).then_some(filled)
    }

    /// The cell answered: what it did not ask for whole counts as told.
    fn answered(&self, filled: Filled, whole: &[SandboxId]) {
        let mut state = self.state.lock();
        if !filled.full {
            // What waits now came while the report was on its way.
            state.behind = (!state.changed.is_empty()).then(Instant::now);
        }
        for ((sandbox, change), sent) in filled.changes.into_iter().zip(filled.sent) {
            if change.gone {
                // Only where it was not made again meanwhile.
                if !state.queued.contains(&sandbox) {
                    state.disks.remove(&sandbox);
                }
                continue;
            }
            let asked = whole.contains(&sandbox);
            let disk = state.disks.entry(sandbox).or_default();
            if asked {
                disk.told = None;
            } else {
                disk.told = sent.told;
                disk.ended
                    .retain(|ended| !sent.ended.contains(&ended.record.id));
            }
            if asked || sent.more {
                state.push(sandbox, Instant::now());
            }
        }
    }

    /// Nobody knows what the cell has of the report: its sandboxes are told again over the list
    /// that was told before it. Where the cell did apply it, it asks for the whole list then, or
    /// has it already.
    fn unanswered(&self, filled: &Filled) {
        let mut state = self.state.lock();
        for (sandbox, _) in &filled.changes {
            state.push(*sandbox, Instant::now());
        }
    }

    fn told_digest(&self, sandbox: SandboxId) -> Option<String> {
        let state = self.state.lock();
        let told = state.disks.get(&sandbox)?.told.as_ref()?;
        Some(told.digest())
    }

    /// The cell answered a page of the roster: `read` are the lists that were read for it.
    fn rostered(&self, read: Vec<(SandboxId, Told)>, whole: &[SandboxId]) {
        let mut state = self.state.lock();
        for (sandbox, told) in read {
            state.disks.entry(sandbox).or_default().told = Some(told);
        }
        for sandbox in whole {
            state.disks.entry(*sandbox).or_default().told = None;
            state.push(*sandbox, Instant::now());
        }
    }
}

/// What `disk` was not told of `list`, in at most `rows` rows for its versions: first what ended,
/// then what was dropped, then what was taken or changed. What finds no row is in no digest and
/// follows in the next report. None where there is nothing to tell.
fn difference(
    sandbox: SandboxId,
    disk: &Disk,
    list: &ListNow,
    mut rows: usize,
) -> Option<(ListChange, Sent)> {
    let present: BTreeMap<Uuid, &Listed> = (list.versions.iter())
        .map(|version| (version.record.id.uuid(), version))
        .collect();
    let mut told: BTreeMap<Uuid, [u8; 16]> = (disk.told.iter())
        .flat_map(|told| told.versions.iter().copied())
        .collect();
    let mut change = ListChange {
        base: disk.told.as_ref().map(Told::digest),
        size_bytes: list.size_bytes.max(1),
        held_bytes: list.held_bytes,
        ..ListChange::default()
    };
    let mut more = false;
    let mut row = || {
        let free = rows > 0;
        rows = rows.saturating_sub(1);
        more |= !free;
        free
    };
    for ended in &disk.ended {
        if row() {
            told.remove(&ended.record.id.uuid());
            change.ended.push(ended.clone());
        }
    }
    let waits: AHashSet<Uuid> = disk.ended.iter().map(|e| e.record.id.uuid()).collect();
    let dropped: Vec<Uuid> = (told.keys())
        .filter(|uuid| !present.contains_key(uuid) && !waits.contains(uuid))
        .copied()
        .collect();
    for uuid in dropped {
        if row() {
            told.remove(&uuid);
            change.dropped.push(DiskVersionId::new(sandbox, uuid));
        }
    }
    for (uuid, version) in &present {
        if told.get(uuid) != Some(&version.sum) && row() {
            told.insert(*uuid, version.sum);
            change.versions.push(version.record.clone());
        }
    }
    let told = Told {
        size_bytes: change.size_bytes,
        held_bytes: change.held_bytes,
        versions: told.into_iter().collect(),
    };
    change.digest = told.digest();
    if change.ended.is_empty() && !more && change.base.as_ref() == Some(&change.digest) {
        return None;
    }
    let sent = Sent {
        told: Some(told),
        ended: change.ended.iter().map(|ended| ended.record.id).collect(),
        more,
    };
    Some((change, sent))
}

/// What a turn of the reporter told.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ToldNow {
    /// The reports that were answered.
    pub reports: u64,
    /// The sandboxes that the cell asked for whole.
    pub whole: u64,
    /// The calls that had no answer: one at most, since it ends the turn.
    pub unanswered: u64,
}

/// When the node tells what.
#[derive(Debug, Default)]
pub struct Reporter {
    roster_at: Option<Instant>,
    not_before: Option<Instant>,
}

impl Reporter {
    /// Tells what is due at `now`; answers what it told, and when it has to come back.
    pub fn turn(
        &mut self,
        reports: &Reports,
        index: &dyn VersionIndex,
        lists: &dyn Lists,
        now: Instant,
    ) -> (ToldNow, Instant) {
        let mut told = ToldNow::default();
        if !index.ready() {
            return (told, now + UNTIL_REGISTERED);
        }
        if let Some(at) = self.not_before.filter(|at| *at > now) {
            return (told, at);
        }
        // The roster comes before the first report: it says what the cell has.
        if self.roster_at.is_none_or(|at| at <= now) {
            match roster(reports, index, lists) {
                Ok(whole) => {
                    told.whole += whole;
                    self.roster_at = Some(now + ROSTER_EVERY);
                }
                Err(error) => {
                    tracing::warn!(%error, "the cell did not answer which disk versions it has of this node: it is asked again");
                    told.unanswered += 1;
                    return (told, self.wait(now + AFTER_NO_ANSWER));
                }
            }
        }
        let roster_at = self.roster_at.unwrap_or(now + ROSTER_EVERY);
        let Some(since) = reports.state.lock().since else {
            return (told, roster_at);
        };
        if since + GATHER > now {
            return (told, roster_at.min(since + GATHER));
        }
        for _ in 0..IN_A_ROW {
            let Some(filled) = reports.fill(lists) else {
                break;
            };
            match index.report(&filled.changes) {
                Ok(whole) => {
                    let full = filled.full;
                    told.reports += 1;
                    told.whole += whole.len() as u64;
                    reports.answered(filled, &whole);
                    if !full {
                        break;
                    }
                }
                Err(error) => {
                    tracing::warn!(%error, "the cell did not answer a report of disk versions: it is told again");
                    told.unanswered += 1;
                    reports.unanswered(&filled);
                    return (told, self.wait(now + AFTER_NO_ANSWER));
                }
            }
        }
        (told, self.wait(now + GATHER))
    }

    fn wait(&mut self, until: Instant) -> Instant {
        self.not_before = Some(until);
        until
    }
}

/// Names every sandbox that has a store, a page at a time; how many the cell asked for whole.
fn roster(reports: &Reports, index: &dyn VersionIndex, lists: &dyn Lists) -> Result<u64, BoxError> {
    let mut sandboxes = lists.sandboxes();
    // The cell compares their text.
    sandboxes.sort_by_cached_key(SandboxId::to_string);
    sandboxes.dedup();
    let mut pages: Vec<&[SandboxId]> = sandboxes.chunks(ROSTER_PAGE).collect();
    if pages.is_empty() {
        // A node that has none says so: what the cell has of it ends.
        pages.push(&[]);
    }
    let last = pages.len() - 1;
    let mut asked = 0;
    let mut after = None;
    for (number, sandboxes) in pages.into_iter().enumerate() {
        let mut read = Vec::new();
        let mut disks = Vec::with_capacity(sandboxes.len());
        for sandbox in sandboxes {
            // What it was told, and not what the list is: a change that waits for its report is
            // no difference.
            let digest = match reports.told_digest(*sandbox) {
                Some(digest) => digest,
                None => match lists.list(*sandbox) {
                    Ok(Some(list)) => {
                        let told = Told::of(&list);
                        let digest = told.digest();
                        read.push((*sandbox, told));
                        digest
                    }
                    Ok(None) => continue,
                    // The cell asks for it and does not end it.
                    Err(error) => {
                        tracing::warn!(%sandbox, %error, "the disk versions of a sandbox cannot be read: the cell is told that it has some");
                        Told::default().digest()
                    }
                },
            };
            disks.push((*sandbox, digest));
        }
        let page = RosterPage {
            after,
            upto: sandboxes.last().copied().filter(|_| number < last),
            disks,
        };
        let whole = index.roster(&page)?;
        reports.rostered(read, &whole);
        asked += whole.len() as u64;
        after = page.upto;
    }
    Ok(asked)
}

#[cfg(test)]
#[path = "report.test.rs"]
mod tests;
