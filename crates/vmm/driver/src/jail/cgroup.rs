//! The node's cgroup tree, each VMM's leaf and a resizable VM's vCPU child.
//!
//! | Group | Holds | Weight and limit |
//! |---|---|---|
//! | `vms/` | Every VMM | `memory.max` the node's schedulable memory |
//! | `vms/<backend id>/` | One VMM process | `cpu.weight` 1000 until its guest answers, or 2 s after the claim at the latest; then 100 per vCPU (1 to 10000). A best-effort VM gets `cpu.idle` at its claim. `memory.max` |
//! | `vms/<backend id>/vcpus/` | A resizable VM's vCPU threads, threaded | `cpu.max` `vcpus × 100000` per `100000` µs |
//!
//! A leaf is never reused, because page cache stays charged to it. The node sets no
//! `memory.high` on a VMM leaf. The arithmetic and the schedules here are pure; the writes are
//! file writes under the tree's mount.
//!
//! The leaf pool ([`LeafPool`], pure) keeps `pool.process.ready_leaves` empty leaves for inline
//! spawns, each named by the backend ID minted when it was made, and the retired leaves waiting
//! to be removed. Its keeper ([`LeafKeeper`]) runs it on a thread of its own, together with the
//! CPU shares claimed leaves are owed ([`ShareSchedule`]): an answered guest, a take or a
//! retirement wakes it, and otherwise it sleeps until its next work falls due. Each pass writes
//! every share due, so that the starts behind an answered guest get its CPU at once, then removes
//! at most one retired leaf and makes at most one leaf, so a burst of teardowns never holds back
//! the leaves a create waits for. A ready leaf is plain: a resizable VM's spawn that takes one
//! adds its threaded `vcpus` child before the VMM is in it.

use std::collections::{HashMap, VecDeque};
use std::hash::Hash;
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use agentrun_domain::SandboxClass;
use agentrun_identity::{BackendId, BackendKind};
use parking_lot::{Condvar, Mutex};
use sha2::{Digest, Sha256};

use crate::discovery::Presence;
use crate::pool_metrics::METRICS;
use crate::stock::text_of;

/// Where cgroup v2 is mounted.
pub const CGROUP_MOUNT: &str = "/sys/fs/cgroup";
/// A leaf's weight from when it is made until its guest answers.
pub const START_CPU_WEIGHT: u32 = 1000;
/// How long after a claim the owed share is written whether or not the guest answered.
pub const SHARE_DEADLINE: Duration = Duration::from_secs(2);
/// The period of a vCPU child's `cpu.max`, in µs.
pub const CPU_MAX_PERIOD_US: u64 = 100_000;
/// The most tasks one VMM may have, where the tree has the `pids` controller: several times the
/// threads of the largest VMM, so that only one that runs away meets it, inside its own leaf.
pub const VMM_PIDS_MAX: u32 = 1024;
/// How often a removal of a retired leaf is tried again.
pub const REMOVAL_RETRY: Duration = Duration::from_millis(200);
/// How many times a removal is tried.
pub const REMOVAL_ATTEMPTS: u32 = 50;
/// How long a killed leaf has to empty where nobody saw its VMM's exit.
pub const KILLED_LEAF_EMPTY: Duration = Duration::from_secs(5);
/// The default `pool.process.ready_leaves`.
pub const DEFAULT_READY_LEAVES: usize = 1024;
/// How long a failed make holds the next one back, doubling to [`MAKE_HOLD_MAX`].
pub const MAKE_HOLD: Duration = Duration::from_millis(10);
/// The longest a failed make holds the next one back.
pub const MAKE_HOLD_MAX: Duration = Duration::from_secs(5);

/// The node's group under the cgroup root: `agentrun-<node id>-<8 hex>`, the hex the first
/// four bytes of the SHA-256 of the system directory's path.
pub fn node_group_name(node_id: &str, system_dir: &Path) -> String {
    let digest = Sha256::digest(system_dir.as_os_str().as_encoded_bytes());
    format!("agentrun-{node_id}-{}", hex::encode(&digest[..4]))
}

/// The node's cgroup tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CgroupTree {
    root: PathBuf,
}

impl CgroupTree {
    /// The tree of a node under a cgroup mount.
    pub fn new(mount: &Path, node_id: &str, system_dir: &Path) -> Self {
        CgroupTree {
            root: mount.join(node_group_name(node_id, system_dir)),
        }
    }

    /// The tree of a proof: a group of this process and this proof alone.
    #[cfg(target_os = "linux")]
    fn of_a_proof(mount: &Path) -> Self {
        static PROOFS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let nth = PROOFS.fetch_add(1, Ordering::Relaxed);
        CgroupTree {
            root: mount.join(format!("agentrun-proof-{}-{nth}", std::process::id())),
        }
    }

    /// The node's group.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The group of every VMM.
    pub fn vms(&self) -> PathBuf {
        self.root.join("vms")
    }

    /// The leaf of one VMM.
    pub fn leaf(&self, backend_id: BackendId) -> CgroupLeaf {
        CgroupLeaf {
            path: self.vms().join(backend_id.to_string()),
        }
    }

    /// The names of the groups under `vms/`: none where `vms/` is missing.
    pub fn leaf_names(&self) -> io::Result<Vec<String>> {
        let entries = match std::fs::read_dir(self.vms()) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error),
        };
        let mut names = Vec::new();
        for entry in entries {
            let entry = entry?;
            if entry.file_type()?.is_dir()
                && let Some(name) = entry.file_name().to_str()
            {
                names.push(name.to_owned());
            }
        }
        names.sort();
        Ok(names)
    }
}

/// The leaves among `names` that another control process start of the backend `kind` left
/// (not `start`'s) and that no run directory names (`has_run_dir`): those discovery and adoption
/// leave alone are left out.
pub fn left_by_others(
    names: &[String],
    kind: BackendKind,
    start: u64,
    has_run_dir: impl Fn(BackendId) -> bool,
) -> Vec<BackendId> {
    names
        .iter()
        .filter_map(|name| BackendId::parse(name).ok())
        .filter(|id| id.kind() == kind && id.start() != start && !has_run_dir(*id))
        .collect()
}

/// Ends every process still in `leaves`, which no run directory names, and answers them all to be
/// retired: no socket and no file of such a VMM is left to reach it by.
pub fn end_left(leaves: impl Iterator<Item = CgroupLeaf>) -> Vec<CgroupLeaf> {
    let mut killed = 0;
    let leaves: Vec<CgroupLeaf> = leaves
        .inspect(|leaf| {
            if leaf.process() == Presence::There {
                match leaf.kill() {
                    Ok(()) => killed += 1,
                    Err(error) => {
                        tracing::warn!(leaf = %leaf.path().display(), %error, "a VMM that no run directory names was not ended");
                    }
                }
            }
        })
        .collect();
    if killed > 0 {
        tracing::warn!(
            killed,
            "VMMs of an earlier start that no run directory names are ended"
        );
    }
    leaves
}

/// One VMM's leaf.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CgroupLeaf {
    path: PathBuf,
}

impl CgroupLeaf {
    /// A leaf at a path.
    pub fn at(path: PathBuf) -> Self {
        CgroupLeaf { path }
    }

    /// The leaf's directory.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// A resizable VM's vCPU child.
    pub fn vcpus(&self) -> PathBuf {
        self.path.join("vcpus")
    }

    /// The leaf's `memory.max`.
    pub fn memory_max(&self) -> PathBuf {
        self.path.join("memory.max")
    }

    /// The vCPU child's `cgroup.threads`, which a resizable VM's VMM inherits open.
    pub fn vcpu_threads(&self) -> PathBuf {
        self.vcpus().join("cgroup.threads")
    }
}

/// The CPU share a VM is owed once its guest answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CpuShare {
    /// `cpu.weight`.
    Weight(u32),
    /// `cpu.idle = 1`.
    Idle,
}

/// The weight a running VM is owed: 100 per vCPU, from 1 to 10,000.
pub fn owed_weight(vcpus: u32) -> u32 {
    vcpus.saturating_mul(100).clamp(1, 10_000)
}

/// A vCPU child's `cpu.max` text: `vcpus × 100000` in each `100000` µs.
pub fn cpu_max(vcpus: u32) -> String {
    format!(
        "{} {CPU_MAX_PERIOD_US}",
        u64::from(vcpus) * CPU_MAX_PERIOD_US
    )
}

/// The resident overhead a VMM's leaf allows beside its guest's memory (`capacity.overhead`,
/// `capacity.memory.vmm_page_cache_mib`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MemoryOverhead {
    pub base_mib: u64,
    pub per_guest_gib_mib: u64,
    pub per_vcpu_mib: u64,
    pub page_cache_mib: u64,
}

impl Default for MemoryOverhead {
    fn default() -> Self {
        MemoryOverhead {
            base_mib: 48,
            per_guest_gib_mib: 16,
            per_vcpu_mib: 4,
            page_cache_mib: 128,
        }
    }
}

impl MemoryOverhead {
    /// A leaf's `memory.max` in bytes: the guest's memory plus the resident overhead plus the
    /// page cache allowance.
    pub fn memory_max_bytes(&self, guest_mib: u64, vcpus: u32) -> u64 {
        let guest_gib = guest_mib.div_ceil(1024);
        let mib = guest_mib
            .saturating_add(self.base_mib)
            .saturating_add(self.per_guest_gib_mib.saturating_mul(guest_gib))
            .saturating_add(self.per_vcpu_mib.saturating_mul(u64::from(vcpus)))
            .saturating_add(self.page_cache_mib);
        mib.saturating_mul(1 << 20)
    }
}

/// When each claimed leaf is owed its share: a weight at its guest's answer, or 2 s after its
/// claim at the latest; the idle class at the claim, since a best-effort VM never competes with
/// the starts beside it. The keeper's thread writes what is due, off the create's path.
#[derive(Debug)]
pub struct ShareSchedule<K> {
    pending: HashMap<K, (CpuShare, Instant)>,
    /// The deadlines of the claims in their order, which is theirs too: each waits as long. One
    /// whose claim is settled is passed over.
    deadlines: VecDeque<(Instant, K)>,
    due: Vec<(K, CpuShare)>,
}

impl<K> Default for ShareSchedule<K> {
    fn default() -> Self {
        ShareSchedule {
            pending: HashMap::new(),
            deadlines: VecDeque::new(),
            due: Vec::new(),
        }
    }
}

impl<K: Eq + Hash + Clone> ShareSchedule<K> {
    /// Records the share a claimed VM is owed and its deadline.
    pub fn claim(&mut self, key: K, share: CpuShare, now: Instant) {
        match share {
            CpuShare::Idle => self.due.push((key, share)),
            CpuShare::Weight(_) => {
                let deadline = now + SHARE_DEADLINE;
                self.pending.insert(key.clone(), (share, deadline));
                self.deadlines.push_back((deadline, key));
            }
        }
    }

    /// The guest answered: its share is due now. A share that was written already is not again.
    pub fn answered(&mut self, key: &K) {
        if let Some((share, _)) = self.pending.remove(key) {
            self.due.push((key.clone(), share));
        }
    }

    /// The VM ended: its leaf is skipped.
    pub fn ended(&mut self, key: &K) {
        self.pending.remove(key);
        self.due.retain(|(k, _)| k != key);
    }

    /// Adoption writes an adopted VM's owed share at once.
    pub fn adopted(&mut self, key: K, share: CpuShare) {
        self.pending.remove(&key);
        self.due.push((key, share));
    }

    /// The shares due now: every answered one, then every one past its deadline.
    pub fn take_due(&mut self, now: Instant) -> Vec<(K, CpuShare)> {
        let mut due = std::mem::take(&mut self.due);
        while let Some((_, key)) = self.deadlines.pop_front_if(|(at, _)| *at <= now) {
            if self.pending.get(&key).is_some_and(|(_, at)| *at <= now)
                && let Some((share, _)) = self.pending.remove(&key)
            {
                due.push((key, share));
            }
        }
        due
    }

    /// When the next share is due: now, at the first deadline of a claim still waiting, or none.
    pub fn next_due(&mut self, now: Instant) -> Option<Instant> {
        if !self.due.is_empty() {
            return Some(now);
        }
        let pending = &self.pending;
        while (self.deadlines)
            .pop_front_if(|(_, key)| !pending.contains_key(key))
            .is_some()
        {}
        self.deadlines.front().map(|(at, _)| (*at).max(now))
    }

    /// The claims still waiting.
    pub fn pending(&self) -> usize {
        self.pending.len()
    }
}

/// The share a VM of a class and size is owed.
pub fn owed_share(class: SandboxClass, vcpus: u32) -> CpuShare {
    match class {
        SandboxClass::LatencySensitive => CpuShare::Weight(owed_weight(vcpus)),
        SandboxClass::BestEffort => CpuShare::Idle,
    }
}

#[derive(Debug)]
struct Retired<L> {
    leaf: L,
    attempts: u32,
    next_try: Instant,
}

/// What one pass of the leaf pool's thread does, in this order: remove at most one retired
/// leaf, make at most one leaf. A burst of teardowns never holds back the leaves a create waits
/// for.
#[derive(Debug, PartialEq, Eq)]
pub struct LeafPass<L> {
    pub remove: Option<L>,
    pub make: bool,
}

/// The stock of empty leaves for inline spawns (`R`, each named by its backend ID), and the
/// leaves (`L`) waiting to be removed. Pure: no threads, no I/O.
#[derive(Debug)]
pub struct LeafPool<R, L> {
    target: usize,
    ready: VecDeque<R>,
    making: bool,
    /// The hold the last failed make set, doubling with each failure in a row.
    make_hold: Option<Duration>,
    /// No make before this instant.
    make_after: Option<Instant>,
    retired: VecDeque<Retired<L>>,
    /// The retired leaves a pass took out to remove.
    removing: Vec<Retired<L>>,
    /// The leaves whose removal gave up: counted, not kept.
    abandoned: usize,
    /// Failed makes in a row.
    failed_makes: u32,
}

impl<R, L: Clone + PartialEq> LeafPool<R, L> {
    /// A pool that keeps `target` ready leaves (`pool.process.ready_leaves`).
    pub fn new(target: usize) -> Self {
        LeafPool {
            target,
            ready: VecDeque::new(),
            making: false,
            make_hold: None,
            make_after: None,
            retired: VecDeque::new(),
            removing: Vec::new(),
            abandoned: 0,
            failed_makes: 0,
        }
    }

    /// The ready leaves the pool keeps.
    pub fn target(&self) -> usize {
        self.target
    }

    /// Takes the oldest ready leaf for an inline spawn; none where the stock is empty (the
    /// create makes its own).
    pub fn take(&mut self) -> Option<R> {
        self.ready.pop_front()
    }

    /// The ready leaves.
    pub fn ready(&self) -> usize {
        self.ready.len()
    }

    /// Retires a leaf whose VM ended. One whose VMM was seen to exit is empty and goes at the next
    /// pass; where the exit was `unseen` it has [`KILLED_LEAF_EMPTY`] before the first removal.
    pub fn retire(&mut self, leaf: L, now: Instant, unseen: bool) {
        let next_try = if unseen { now + KILLED_LEAF_EMPTY } else { now };
        self.retired.push_back(Retired {
            leaf,
            attempts: 0,
            next_try,
        });
    }

    /// Plans one pass: takes the due retired leaf out of the queue, so two passes never try the
    /// same leaf, and plans a make where the stock is short and no failed make holds it back.
    pub fn pass(&mut self, now: Instant) -> LeafPass<L> {
        let remove = self
            .retired
            .iter()
            .position(|r| r.next_try <= now)
            .and_then(|at| self.retired.remove(at))
            .map(|retired| {
                let leaf = retired.leaf.clone();
                self.removing.push(retired);
                leaf
            });
        let make = !self.making
            && self.ready.len() < self.target
            && self.make_after.is_none_or(|after| now >= after);
        if make {
            self.making = true;
        }
        LeafPass { remove, make }
    }

    /// The pass's removal succeeded.
    pub fn removed(&mut self, leaf: &L) {
        self.removing.retain(|r| &r.leaf != leaf);
    }

    /// The pass's removal failed: tried again in 200 ms, up to 50 times, then abandoned (and
    /// counted). Answers whether it gave up.
    pub fn removal_failed(&mut self, leaf: &L, now: Instant) -> bool {
        let Some(index) = self.removing.iter().position(|r| &r.leaf == leaf) else {
            return false;
        };
        let mut retired = self.removing.swap_remove(index);
        retired.attempts += 1;
        if retired.attempts >= REMOVAL_ATTEMPTS {
            self.abandoned += 1;
            true
        } else {
            retired.next_try = now + REMOVAL_RETRY;
            self.retired.push_back(retired);
            false
        }
    }

    /// The pass made a leaf; none where the make failed, which holds the next make back for
    /// 10 ms, doubling with each failure in a row up to 5 s.
    pub fn made(&mut self, leaf: Option<R>, now: Instant) {
        self.making = false;
        match leaf {
            Some(leaf) => {
                self.ready.push_back(leaf);
                self.make_hold = None;
                self.make_after = None;
                self.failed_makes = 0;
            }
            None => {
                self.failed_makes = self.failed_makes.saturating_add(1);
                let hold = self
                    .make_hold
                    .map_or(MAKE_HOLD, |hold| hold.saturating_mul(2).min(MAKE_HOLD_MAX));
                self.make_hold = Some(hold);
                self.make_after = Some(now + hold);
            }
        }
    }

    /// When the pool's thread has work again: now where a removal or a make is due, the
    /// instant the next one falls due, or none where nothing is left to do until a take or a
    /// retirement.
    pub fn next_work(&self, now: Instant) -> Option<Instant> {
        let removal = self.retired.iter().map(|r| r.next_try.max(now)).min();
        let make = (!self.making && self.ready.len() < self.target)
            .then(|| self.make_after.map_or(now, |after| after.max(now)));
        match (removal, make) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    /// Empties the pool at a stop: the ready leaves and every retired one, to be removed; the
    /// pool makes no more.
    pub fn drain(&mut self) -> (Vec<R>, Vec<L>) {
        self.target = 0;
        let ready = self.ready.drain(..).collect();
        let mut retired: Vec<L> = self.retired.drain(..).map(|r| r.leaf).collect();
        retired.extend(self.removing.drain(..).map(|r| r.leaf));
        (ready, retired)
    }

    /// The leaves whose removal gave up.
    pub fn abandoned(&self) -> usize {
        self.abandoned
    }

    /// The makes that failed in a row; none since the last that succeeded.
    pub fn failed_makes(&self) -> u32 {
        self.failed_makes
    }

    /// The leaves waiting for removal, those a pass is removing among them.
    pub fn retired(&self) -> usize {
        self.retired.len() + self.removing.len()
    }
}

/// Makes one ready leaf: the backend ID it is named by, and the leaf.
pub type MakeLeaf<L> = Box<dyn Fn() -> io::Result<(BackendId, L)> + Send + Sync>;
/// Removes one leaf.
pub type RemoveLeaf<L> = Box<dyn Fn(&L) -> io::Result<()> + Send + Sync>;
/// Writes one leaf's CPU share.
pub type WriteShare<L> = Box<dyn Fn(&L, CpuShare) -> io::Result<()> + Send + Sync>;

/// What a keeper does to the leaves: each call runs outside its lock.
pub struct LeafWork<L> {
    pub make: MakeLeaf<L>,
    pub remove: RemoveLeaf<L>,
    pub share: WriteShare<L>,
}

impl<L> std::fmt::Debug for LeafWork<L> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LeafWork").finish_non_exhaustive()
    }
}

struct Kept<L> {
    pool: LeafPool<(BackendId, L), L>,
    shares: ShareSchedule<L>,
}

/// The leaf pool and the owed CPU shares, run on a thread of their own: an answered guest, a take
/// or a retirement wakes the thread, which otherwise sleeps until the next share, removal or make
/// falls due.
pub struct LeafKeeper<L> {
    kept: Mutex<Kept<L>>,
    wake: Condvar,
    stopping: AtomicBool,
    thread: Mutex<Option<JoinHandle<()>>>,
    work: LeafWork<L>,
}

impl<L> std::fmt::Debug for LeafKeeper<L> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LeafKeeper").finish_non_exhaustive()
    }
}

/// Runs one write over a leaf: a panic in it is its error, so the keeper settles the leaf it was
/// at and goes on.
fn guarded<T>(what: &str, work: impl FnOnce() -> io::Result<T>) -> io::Result<T> {
    catch_unwind(AssertUnwindSafe(work)).unwrap_or_else(|panic| {
        let text = text_of(panic.as_ref());
        Err(io::Error::other(format!("{what} panicked: {text}")))
    })
}

/// Puts the stock and the leaves to remove into the process's metrics.
fn publish<R, L: Clone + PartialEq>(pool: &LeafPool<R, L>) {
    METRICS.leaves(pool.ready(), pool.retired());
}

impl<L: Clone + Eq + Hash + Send + std::fmt::Debug + 'static> LeafKeeper<L> {
    /// A keeper of `target` ready leaves, which does `work`.
    pub fn new(target: usize, work: LeafWork<L>) -> Arc<Self> {
        Arc::new(LeafKeeper {
            kept: Mutex::new(Kept {
                pool: LeafPool::new(target),
                shares: ShareSchedule::default(),
            }),
            wake: Condvar::new(),
            stopping: AtomicBool::new(false),
            thread: Mutex::new(None),
            work,
        })
    }

    /// Takes the oldest ready leaf and its backend ID; none where the stock is empty: the start
    /// then makes its own.
    pub fn take(&self) -> Option<(BackendId, L)> {
        let mut kept = self.kept.lock();
        let taken = kept.pool.take();
        publish(&kept.pool);
        drop(kept);
        match &taken {
            Some(_) => {
                self.wake.notify_one();
            }
            None => METRICS.leaf_made_inline(),
        }
        taken
    }

    /// The VM of a leaf was claimed: its share is written at its guest's answer or its deadline,
    /// the idle class now.
    pub fn owe_share(&self, leaf: L, share: CpuShare) {
        let mut kept = self.kept.lock();
        // A deadline before this one is waited for already, and what is due then is looked for.
        let first = kept.shares.pending() == 0;
        kept.shares.claim(leaf, share, Instant::now());
        drop(kept);
        if first || share == CpuShare::Idle {
            self.wake.notify_one();
        }
    }

    /// The guest of a leaf's VM answered: its share is written now.
    pub fn guest_answered(&self, leaf: &L) {
        self.kept.lock().shares.answered(leaf);
        self.wake.notify_one();
    }

    /// The VM of a leaf was adopted: its share is written now, whatever it had.
    pub fn adopt_share(&self, leaf: L, share: CpuShare) {
        self.kept.lock().shares.adopted(leaf, share);
        self.wake.notify_one();
    }

    /// The VM of a leaf ends: it is owed no share any more.
    pub fn forget_share(&self, leaf: &L) {
        self.kept.lock().shares.ended(leaf);
    }

    /// Retires a leaf whose VM ended, as [`LeafPool::retire`] does.
    pub fn retire(&self, leaf: L, unseen: bool) {
        let mut kept = self.kept.lock();
        kept.shares.ended(&leaf);
        kept.pool.retire(leaf, Instant::now(), unseen);
        publish(&kept.pool);
        drop(kept);
        self.wake.notify_one();
    }

    /// Retires the leaves another control process start left: `the leaves a previous process
    /// left are retired`.
    pub fn retire_left(&self, leaves: Vec<L>) -> usize {
        let count = leaves.len();
        if count > 0 {
            let now = Instant::now();
            let mut kept = self.kept.lock();
            for leaf in leaves {
                kept.pool.retire(leaf, now, false);
            }
            publish(&kept.pool);
            drop(kept);
            tracing::info!(count, "the leaves a previous process left are retired");
            self.wake.notify_one();
        }
        count
    }

    /// The ready leaves.
    pub fn ready(&self) -> usize {
        self.kept.lock().pool.ready()
    }

    /// The leaves waiting for removal.
    pub fn retired(&self) -> usize {
        self.kept.lock().pool.retired()
    }

    /// The leaves whose removal gave up.
    pub fn abandoned(&self) -> usize {
        self.kept.lock().pool.abandoned()
    }

    /// The makes that failed in a row.
    pub fn failed_makes(&self) -> u32 {
        self.kept.lock().pool.failed_makes()
    }

    /// One pass, on the calling thread: writes every share due, removes at most one due retired
    /// leaf, then makes at most one leaf. Answers whether it did any of it.
    pub fn run_pass(&self) -> bool {
        let now = Instant::now();
        let (shares, pass) = {
            let mut kept = self.kept.lock();
            (kept.shares.take_due(now), kept.pool.pass(now))
        };
        let did = !shares.is_empty() || pass.remove.is_some() || pass.make;
        for (leaf, share) in shares {
            self.write_share(&leaf, share);
        }
        if let Some(leaf) = &pass.remove {
            self.remove(leaf);
        }
        if pass.make {
            self.make();
        }
        did
    }

    fn write_share(&self, leaf: &L, share: CpuShare) {
        match guarded("the write of a CPU share", || {
            (self.work.share)(leaf, share)
        }) {
            Ok(()) => {}
            // Its VM ended meanwhile.
            Err(error) if is_gone(&error) => {}
            Err(error) => {
                METRICS.share_unwritten();
                tracing::warn!(leaf = ?leaf, %error, "a VMM keeps the CPU weight of its start");
            }
        }
    }

    fn remove(&self, leaf: &L) {
        let removed = guarded("a leaf's removal", || (self.work.remove)(leaf));
        let mut kept = self.kept.lock();
        match removed {
            // A leaf already gone is removed.
            Ok(()) => {
                kept.pool.removed(leaf);
                publish(&kept.pool);
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                kept.pool.removed(leaf);
                publish(&kept.pool);
            }
            Err(error) => {
                if kept.pool.removal_failed(leaf, Instant::now()) {
                    publish(&kept.pool);
                    drop(kept);
                    METRICS.leaf_unremoved();
                    tracing::warn!(leaf = ?leaf, %error, "a retired leaf is left in place: its removal gave up");
                } else {
                    tracing::debug!(%error, "a retired leaf is not empty yet");
                }
            }
        }
    }

    fn make(&self) {
        let made = guarded("a leaf's make", || (self.work.make)());
        let mut kept = self.kept.lock();
        let failed_before = kept.pool.failed_makes();
        match made {
            Ok(made) => {
                kept.pool.made(Some(made), Instant::now());
                publish(&kept.pool);
                drop(kept);
                if failed_before > 0 {
                    tracing::info!(failed = failed_before, "the leaf keeper makes leaves again");
                }
            }
            Err(error) => {
                kept.pool.made(None, Instant::now());
                let failed = kept.pool.failed_makes();
                drop(kept);
                // A host that keeps refusing is told of at 1, 2, 4, 8... failures in a row.
                if failed.is_power_of_two() {
                    tracing::warn!(%error, failed, "a ready leaf cannot be made; creates make their own until one can");
                }
            }
        }
    }

    /// Runs the pool on a thread of its own, named `name`, until [`LeafKeeper::stop`].
    pub fn start(self: &Arc<Self>, name: &str) -> io::Result<()> {
        let mut thread = self.thread.lock();
        if thread.is_some() {
            return Ok(());
        }
        let keeper = Arc::clone(self);
        *thread = Some(
            std::thread::Builder::new()
                .name(name.to_owned())
                .spawn(move || keeper.serve())?,
        );
        Ok(())
    }

    fn serve(&self) {
        while !self.stopping.load(Ordering::Acquire) {
            self.run_pass();
            let mut kept = self.kept.lock();
            if self.stopping.load(Ordering::Acquire) {
                break;
            }
            let now = Instant::now();
            let next = [kept.shares.next_due(now), kept.pool.next_work(now)];
            match next.into_iter().flatten().min() {
                Some(at) if at <= now => {}
                Some(at) => {
                    self.wake.wait_until(&mut kept, at);
                }
                None => self.wake.wait(&mut kept),
            }
        }
    }

    /// Stops the thread and waits for it.
    pub fn stop(&self) {
        {
            let _kept = self.kept.lock();
            self.stopping.store(true, Ordering::Release);
            self.wake.notify_all();
        }
        let thread = self.thread.lock().take();
        if let Some(thread) = thread {
            let _ = thread.join();
        }
    }

    /// Empties the pool at a stop: every ready and retired leaf is removed, once.
    pub fn drain(&self) {
        let (ready, retired) = self.kept.lock().pool.drain();
        for leaf in ready.iter().map(|(_, leaf)| leaf).chain(retired.iter()) {
            if let Err(error) = guarded("a leaf's removal", || (self.work.remove)(leaf)) {
                tracing::debug!(%error, "a leaf is left at the stop");
            }
        }
    }
}

/// Whether a write failed because its group is gone: the file, or the group under an open one.
fn is_gone(error: &io::Error) -> bool {
    error.kind() == io::ErrorKind::NotFound
        || error.raw_os_error() == Some(rustix::io::Errno::NODEV.raw_os_error())
}

/// The leaf's writes: cgroup v2's interface files, which are plain files to the process, so the
/// writes build and run over any directory tree.
mod files {
    use std::fs::{self, File, OpenOptions};
    use std::io;
    use std::os::unix::fs::FileExt;

    use super::{
        CgroupLeaf, CgroupTree, CpuShare, Presence, START_CPU_WEIGHT, VMM_PIDS_MAX, cpu_max,
    };

    fn write(path: &std::path::Path, text: &str) -> io::Result<()> {
        fs::write(path, text)
    }

    fn make_dir(path: &std::path::Path) -> io::Result<()> {
        match fs::create_dir(path) {
            Err(error) if error.kind() != io::ErrorKind::AlreadyExists => Err(error),
            _ => Ok(()),
        }
    }

    /// The controllers every leaf needs, enabled from the group above the node's down.
    const DELEGATED: &str = "+cpu +memory";

    impl CgroupTree {
        /// Makes the node's group and `vms/` where they are missing, with `cpu` and `memory`
        /// enabled down to the leaves: the parent's `subtree_control` (the root group, which
        /// keeps what it had), the node's group's and `vms/`'s. Without it no leaf takes a
        /// weight or a memory limit, and a spawn into a leaf under a missing `vms/` fails.
        pub fn make(&self) -> io::Result<()> {
            if let Some(parent) = self.root().parent() {
                write(&parent.join("cgroup.subtree_control"), DELEGATED)?;
            }
            make_dir(self.root())?;
            write(&self.root().join("cgroup.subtree_control"), DELEGATED)?;
            make_dir(&self.vms())?;
            write(&self.vms().join("cgroup.subtree_control"), DELEGATED)
        }

        /// Proves, in a tree of its own that goes with it, that this host makes a node's tree
        /// under `mount`, and then a process in a leaf of it.
        #[cfg(target_os = "linux")]
        pub fn prove(mount: &std::path::Path) -> (io::Result<()>, io::Result<()>) {
            let tree = CgroupTree::of_a_proof(mount);
            let leaf = tree.vms().join("proof");
            let made = tree.make();
            let born = match &made {
                Ok(()) => {
                    fs::create_dir(&leaf).and_then(|()| crate::jail::spawn::prove_leaf(&leaf))
                }
                Err(_) => Err(io::Error::other("the cgroup tree was not made")),
            };
            for group in [leaf, tree.vms(), tree.root().to_path_buf()] {
                let _ = fs::remove_dir(group);
            }
            (made, born)
        }

        /// Enables one more controller (`io`, `pids`) down to the leaves of a tree that was
        /// made: every leaf there gets its files too.
        pub fn enable(&self, controller: &str) -> io::Result<()> {
            let vms = self.vms();
            for group in self.root().parent().into_iter().chain([self.root(), &vms]) {
                write(
                    &group.join("cgroup.subtree_control"),
                    &format!("+{controller}"),
                )?;
            }
            Ok(())
        }

        /// Makes the group `name` beside `vms/` for one process of the node that is no VMM, held
        /// to `memory_max` bytes; answers its directory, whose `cgroup.procs` takes the process.
        pub fn make_beside(&self, name: &str, memory_max: u64) -> io::Result<std::path::PathBuf> {
            let group = self.root().join(name);
            make_dir(&group)?;
            write(&group.join("memory.max"), &memory_max.to_string())?;
            Ok(group)
        }

        /// Writes `vms/`'s `memory.max`: every VMM together.
        pub fn write_vms_memory_max(&self, bytes: u64) -> io::Result<()> {
            write(&self.vms().join("memory.max"), &bytes.to_string())
        }
    }

    impl CgroupLeaf {
        /// Makes the leaf with `cpu.weight` 1000, and with `pids.max` where the tree has the
        /// controller; a resizable VM's leaf gets its threaded `vcpus` child
        /// ([`CgroupLeaf::make_vcpus`]).
        /// A step that fails after the directory was made removes what was made, so no leaf
        /// is left half-made.
        pub fn make(&self, resizable: bool) -> io::Result<()> {
            fs::create_dir(self.path())?;
            let rest = || -> io::Result<()> {
                write(
                    &self.path().join("cpu.weight"),
                    &START_CPU_WEIGHT.to_string(),
                )?;
                self.write_pids_max()?;
                if resizable {
                    self.make_vcpus()?;
                }
                Ok(())
            };
            rest().inspect_err(|_| {
                let _ = fs::remove_dir(self.vcpus());
                let _ = fs::remove_dir(self.path());
            })
        }

        /// Bounds the leaf's tasks, where the tree has the controller: without it there is no
        /// such file.
        pub fn write_pids_max(&self) -> io::Result<()> {
            let path = self.path().join("pids.max");
            match OpenOptions::new().write(true).open(path) {
                Ok(file) => file
                    .write_at(VMM_PIDS_MAX.to_string().as_bytes(), 0)
                    .map(drop),
                Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
                Err(error) => Err(error),
            }
        }

        /// Adds a resizable VM's threaded `vcpus` child, with `+cpu` in the leaf's
        /// `subtree_control`, to a plain leaf (a ready one) before the VMM is in it.
        pub fn make_vcpus(&self) -> io::Result<()> {
            write(&self.path().join("cgroup.subtree_control"), "+cpu")?;
            fs::create_dir(self.vcpus())?;
            write(&self.vcpus().join("cgroup.type"), "threaded")
        }

        /// Opens the leaf's `memory.max` for writing, so a claim walks no path of the cgroup
        /// filesystem.
        pub fn open_memory_max(&self) -> io::Result<File> {
            OpenOptions::new().write(true).open(self.memory_max())
        }

        /// Opens the vCPU child's `cgroup.threads` for the VMM to inherit.
        pub fn open_vcpu_threads(&self) -> io::Result<File> {
            OpenOptions::new().write(true).open(self.vcpu_threads())
        }

        /// Writes the vCPU child's `cpu.max`.
        pub fn write_cpu_max(&self, vcpus: u32) -> io::Result<()> {
            write(&self.vcpus().join("cpu.max"), &cpu_max(vcpus))
        }

        /// Writes the leaf's share.
        pub fn write_share(&self, share: CpuShare) -> io::Result<()> {
            match share {
                CpuShare::Weight(weight) => {
                    write(&self.path().join("cpu.weight"), &weight.to_string())
                }
                CpuShare::Idle => write(&self.path().join("cpu.idle"), "1"),
            }
        }

        /// Whether a process is in the leaf or in its child, as the kernel says it: a leaf that is
        /// not there holds none.
        pub fn process(&self) -> Presence {
            let missing = |error: &io::Error| error.kind() == io::ErrorKind::NotFound;
            match fs::read_to_string(self.path().join("cgroup.events")) {
                Ok(events) => match events
                    .lines()
                    .find_map(|line| line.strip_prefix("populated "))
                {
                    Some("0") => Presence::NotThere,
                    Some(_) => Presence::There,
                    None => Presence::Unknown,
                },
                Err(error) if missing(&error) => match fs::symlink_metadata(self.path()) {
                    Err(error) if missing(&error) => Presence::NotThere,
                    _ => Presence::Unknown,
                },
                Err(_) => Presence::Unknown,
            }
        }

        /// Sends `SIGKILL` to every process of the leaf and of its child.
        pub fn kill(&self) -> io::Result<()> {
            write(&self.path().join("cgroup.kill"), "1")
        }

        /// Removes the empty leaf (and its child).
        pub fn remove(&self) -> io::Result<()> {
            match fs::remove_dir(self.vcpus()) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
            fs::remove_dir(self.path())
        }
    }

    /// Writes `memory.max` through a descriptor opened when the process was made.
    pub fn write_memory_max(file: &File, bytes: u64) -> io::Result<()> {
        file.write_at(bytes.to_string().as_bytes(), 0).map(|_| ())
    }
}

pub use files::write_memory_max;

#[cfg(test)]
#[path = "cgroup.test.rs"]
mod tests;
