//! The node's cgroup tree, each VMM's leaf and a resizable VM's vCPU child.
//!
//! | Group | Holds | Weight and limit |
//! |---|---|---|
//! | `vms/` | Every VMM | `memory.max` the node's schedulable memory |
//! | `vms/<backend id>/` | One VMM process | `cpu.weight` 1000 until its guest answers, or 2 s after the claim at the latest; then 100 per vCPU (1 to 10000), or `cpu.idle` for a best-effort VM. `memory.max` |
//! | `vms/<backend id>/vcpus/` | A resizable VM's vCPU threads, threaded | `cpu.max` `vcpus × 100000` per `100000` µs |
//!
//! A leaf is never reused, because page cache stays charged to it. The node sets no
//! `memory.high` on a VMM leaf. The arithmetic and the schedules here are pure; the writes are
//! file writes under the tree's mount.

use std::collections::{HashMap, VecDeque};
use std::hash::Hash;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use agentrun_domain::SandboxClass;
use agentrun_identity::BackendId;
use sha2::{Digest, Sha256};

/// Where cgroup v2 is mounted.
pub const CGROUP_MOUNT: &str = "/sys/fs/cgroup";
/// A leaf's weight from when it is made until its guest answers.
pub const START_CPU_WEIGHT: u32 = 1000;
/// How long after a claim the owed share is written whether or not the guest answered.
pub const SHARE_DEADLINE: Duration = Duration::from_secs(2);
/// The period of a vCPU child's `cpu.max`, in µs.
pub const CPU_MAX_PERIOD_US: u64 = 100_000;
/// How often a removal of a retired leaf is tried again.
pub const REMOVAL_RETRY: Duration = Duration::from_millis(200);
/// How many times a removal is tried.
pub const REMOVAL_ATTEMPTS: u32 = 50;
/// How long a killed leaf has to empty.
pub const KILLED_LEAF_EMPTY: Duration = Duration::from_secs(5);
/// The default `pool.process.ready_leaves`.
pub const DEFAULT_READY_LEAVES: usize = 1024;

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

/// When each claimed leaf is owed its share: at its guest's answer, or 2 s after its claim at
/// the latest. The pool thread writes what is due, off the create's path.
#[derive(Debug)]
pub struct ShareSchedule<K> {
    pending: HashMap<K, (CpuShare, Instant)>,
    answered: Vec<(K, CpuShare)>,
}

impl<K> Default for ShareSchedule<K> {
    fn default() -> Self {
        ShareSchedule {
            pending: HashMap::new(),
            answered: Vec::new(),
        }
    }
}

impl<K: Eq + Hash + Clone> ShareSchedule<K> {
    /// Records the share a claimed VM is owed and its deadline.
    pub fn claim(&mut self, key: K, share: CpuShare, now: Instant) {
        self.pending.insert(key, (share, now + SHARE_DEADLINE));
    }

    /// The guest answered: its share is due now.
    pub fn answered(&mut self, key: &K) {
        if let Some((share, _)) = self.pending.remove(key) {
            self.answered.push((key.clone(), share));
        }
    }

    /// The VM ended: its leaf is skipped.
    pub fn ended(&mut self, key: &K) {
        self.pending.remove(key);
        self.answered.retain(|(k, _)| k != key);
    }

    /// Adoption writes an adopted VM's owed share at once.
    pub fn adopted(&mut self, key: K, share: CpuShare) {
        self.pending.remove(&key);
        self.answered.push((key, share));
    }

    /// The shares due now: every answered one, then every one past its deadline.
    pub fn take_due(&mut self, now: Instant) -> Vec<(K, CpuShare)> {
        let mut due = std::mem::take(&mut self.answered);
        let late: Vec<K> = self
            .pending
            .iter()
            .filter(|(_, (_, deadline))| *deadline <= now)
            .map(|(key, _)| key.clone())
            .collect();
        for key in late {
            if let Some((share, _)) = self.pending.remove(&key) {
                due.push((key, share));
            }
        }
        due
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

/// What one pass of the leaf pool's thread does, in this order: write every due share, remove at
/// most one retired leaf, make at most one leaf. A burst of teardowns never holds back the
/// leaves a create waits for.
#[derive(Debug, PartialEq, Eq)]
pub struct LeafPass<L> {
    pub remove: Option<L>,
    pub make: bool,
}

/// The stock of empty leaves for inline spawns, and the leaves waiting to be removed.
#[derive(Debug)]
pub struct LeafPool<L> {
    target: usize,
    ready: VecDeque<L>,
    making: bool,
    retired: VecDeque<Retired<L>>,
    abandoned: Vec<L>,
}

impl<L: Clone + PartialEq> LeafPool<L> {
    /// A pool that keeps `target` ready leaves (`pool.process.ready_leaves`).
    pub fn new(target: usize) -> Self {
        LeafPool {
            target,
            ready: VecDeque::new(),
            making: false,
            retired: VecDeque::new(),
            abandoned: Vec::new(),
        }
    }

    /// Takes a ready leaf for an inline spawn; none where the stock is empty (the create makes
    /// its own).
    pub fn take(&mut self) -> Option<L> {
        self.ready.pop_front()
    }

    /// The ready leaves.
    pub fn ready(&self) -> usize {
        self.ready.len()
    }

    /// Retires a leaf whose VM ended; a killed leaf has 5 s to empty before the first removal.
    pub fn retire(&mut self, leaf: L, now: Instant, killed: bool) {
        let next_try = if killed { now + KILLED_LEAF_EMPTY } else { now };
        self.retired.push_back(Retired {
            leaf,
            attempts: 0,
            next_try,
        });
    }

    /// Plans one pass.
    pub fn pass(&mut self, now: Instant) -> LeafPass<L> {
        let remove = self
            .retired
            .iter()
            .find(|r| r.next_try <= now)
            .map(|r| r.leaf.clone());
        let make = !self.making && self.ready.len() < self.target;
        if make {
            self.making = true;
        }
        LeafPass { remove, make }
    }

    /// The pass's removal succeeded.
    pub fn removed(&mut self, leaf: &L) {
        self.retired.retain(|r| &r.leaf != leaf);
    }

    /// The pass's removal failed: tried again in 200 ms, up to 50 times, then abandoned (and
    /// counted).
    pub fn removal_failed(&mut self, leaf: &L, now: Instant) {
        if let Some(index) = self.retired.iter().position(|r| &r.leaf == leaf)
            && let Some(mut retired) = self.retired.remove(index)
        {
            retired.attempts += 1;
            if retired.attempts >= REMOVAL_ATTEMPTS {
                self.abandoned.push(retired.leaf);
            } else {
                retired.next_try = now + REMOVAL_RETRY;
                self.retired.push_back(retired);
            }
        }
    }

    /// The pass made a leaf (none where `leaf` is none: the make failed).
    pub fn made(&mut self, leaf: Option<L>) {
        self.making = false;
        if let Some(leaf) = leaf {
            self.ready.push_back(leaf);
        }
    }

    /// The leaves whose removal gave up.
    pub fn abandoned(&self) -> &[L] {
        &self.abandoned
    }

    /// The leaves waiting for removal.
    pub fn retired(&self) -> usize {
        self.retired.len()
    }
}

/// The leaf's writes: cgroup v2's interface files, which are plain files to the process, so the
/// writes build and run over any directory tree.
mod files {
    use std::fs::{self, File, OpenOptions};
    use std::io;
    use std::os::unix::fs::FileExt;

    use super::{CgroupLeaf, CgroupTree, CpuShare, START_CPU_WEIGHT, cpu_max};

    fn write(path: &std::path::Path, text: &str) -> io::Result<()> {
        fs::write(path, text)
    }

    fn make_dir(path: &std::path::Path) -> io::Result<()> {
        match fs::create_dir(path) {
            Err(error) if error.kind() != io::ErrorKind::AlreadyExists => Err(error),
            _ => Ok(()),
        }
    }

    /// The controllers every leaf needs, delegated from the group above the node's.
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

        /// Writes `vms/`'s `memory.max`: every VMM together.
        pub fn write_vms_memory_max(&self, bytes: u64) -> io::Result<()> {
            write(&self.vms().join("memory.max"), &bytes.to_string())
        }
    }

    impl CgroupLeaf {
        /// Makes the leaf with `cpu.weight` 1000; a resizable VM's leaf gets its threaded
        /// `vcpus` child with `+cpu` in the leaf's `subtree_control`.
        pub fn make(&self, resizable: bool) -> io::Result<()> {
            fs::create_dir(self.path())?;
            write(
                &self.path().join("cpu.weight"),
                &START_CPU_WEIGHT.to_string(),
            )?;
            if resizable {
                write(&self.path().join("cgroup.subtree_control"), "+cpu")?;
                fs::create_dir(self.vcpus())?;
                write(&self.vcpus().join("cgroup.type"), "threaded")?;
            }
            Ok(())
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
