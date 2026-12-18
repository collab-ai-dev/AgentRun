//! Slots: the share of a host a worker of the run takes for its scenarios. A slot is three node
//! names, `node-a` to `node-c` (suffixed `-s<n>` past slot 0), each with a fixed plane of its
//! own: a range of 4,096 packet marks, a guest /24 and the network account
//! `agentrun-net-<node>`. A node claims its marks and its account on the host for longer than it
//! runs (a restarted node recovers its marks), and its start refuses a host where another node's
//! claim overlaps its range or names its account; so a plane is fixed by its slot and its letter,
//! never hashed from a name, and two workers never share a slot.
//!
//! Over a real backend a slot is held by a lock on `slot-<n>.lock` in a host-wide directory
//! (`AGENTRUN_ACCEPTANCE_SLOT_DIR`, default `/run/agentrun-acceptance`), so the workers of one run
//! and of other runs never share one. With its lock held and before anything of it is touched, a
//! slot is passed over where a claim on the host would refuse one of its nodes, as that node's
//! own start would. A run waits for a free slot up to `AGENTRUN_ACCEPTANCE_SLOT_WAIT` seconds
//! (default 600), and makes the network accounts of the slots it holds. On the simulated backend
//! a slot is a worker's index and takes no lock: the suffixed names run there on every change.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// The slots of a host.
pub const SLOTS: u32 = 16;

/// The nodes of a slot: `node-a` to `node-c`.
pub const SLOT_NODES: u32 = 3;

thread_local! {
    /// The slot of the scenario this thread runs.
    static CURRENT: Cell<u32> = const { Cell::new(0) };
}

/// Runs this thread's scenario in slot `slot`: the nodes it names are the slot's.
pub fn enter(slot: u32) {
    CURRENT.with(|current| current.set(slot));
}

/// The slot of the scenario this thread runs.
pub fn current() -> u32 {
    CURRENT.with(Cell::get)
}

/// The name node `base` (`node-a` to `node-c`) has in this thread's slot.
pub fn node_name(base: &str) -> String {
    name_in(base, current())
}

/// `base` in slot `slot`: as it is in slot 0 or where it already carries the slot's suffix.
fn name_in(base: &str, slot: u32) -> String {
    if slot == 0 || base.ends_with(&format!("-s{slot}")) {
        base.to_owned()
    } else {
        format!("{base}-s{slot}")
    }
}

/// Every node name of slot `slot`.
pub fn names(slot: u32) -> Vec<String> {
    (0..SLOT_NODES)
        .map(|letter| {
            let base = format!("node-{}", char::from(b'a' + letter as u8));
            name_in(&base, slot)
        })
        .collect()
}

/// The plane of node `node`: its slot's first plane plus its letter's place.
pub fn plane(node: &str) -> Result<u32, String> {
    let refused = || {
        format!(
            "a node of a scenario is node-a to node-{} with its slot's suffix, not {node}",
            char::from(b'a' + (SLOT_NODES - 1) as u8)
        )
    };
    let rest = node.strip_prefix("node-").ok_or_else(refused)?;
    let (letter, slot) = match rest.split_once("-s") {
        Some((letter, slot)) => (letter, slot.parse::<u32>().map_err(|_| refused())?),
        None => (rest, 0),
    };
    let [letter] = letter.as_bytes() else {
        return Err(refused());
    };
    let letter = u32::from(letter.wrapping_sub(b'a'));
    if letter >= SLOT_NODES || slot >= SLOTS || names(slot)[letter as usize] != node {
        return Err(refused());
    }
    Ok(slot * SLOT_NODES + letter)
}

/// A slot a worker holds: over a real backend, with the lock that keeps every other worker and
/// run out of it.
#[derive(Debug)]
pub struct Slot {
    /// Its index, `0..SLOTS` over a real backend.
    pub index: u32,
    _lock: Option<std::fs::File>,
}

/// The slots left to scenarios that never answered: their locks are held until the process
/// exits, since those scenarios may still run their nodes under the slots' names.
static LEFT: parking_lot::Mutex<Vec<Slot>> = parking_lot::Mutex::new(Vec::new());

impl Slot {
    /// Leaves the slot to a scenario that never answered: no worker of the run takes it again,
    /// and no other run takes it while this process lives.
    pub fn leave(self) {
        LEFT.lock().push(self);
    }
}

/// The scenarios that never answered and whose slot was taken back for the next: their threads
/// start no process under the slot's names again.
static ABANDONED: parking_lot::Mutex<Vec<String>> = parking_lot::Mutex::new(Vec::new());

/// Takes the slot back from `scenario`, which never answered: its thread starts no process again.
/// A start the thread has under way ends first ([`unless_abandoned`]), so the stop of the slot's
/// nodes that follows finds the process it made.
pub fn abandon(scenario: &str) {
    ABANDONED.lock().push(scenario.to_owned());
}

/// Runs `start` unless this thread runs a scenario whose slot was taken back. The list of those
/// scenarios is held across the check and the start: a take-back waits for a start under way, and
/// a start after it starts nothing.
pub fn unless_abandoned<T>(start: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    let abandoned = ABANDONED.lock();
    if std::thread::current()
        .name()
        .is_some_and(|name| abandoned.iter().any(|scenario| scenario == name))
    {
        return Err(
            "the scenario never answered and its slot went to the next: it starts no process"
                .to_owned(),
        );
    }
    start()
}

/// The take-back's own check: a take-back that comes while a start is under way returns only
/// once that start ended, and the thread starts nothing after it.
pub fn self_check() -> Result<(), String> {
    // A name no scenario of the catalog has, and no other run of the check.
    static RUNS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let name = format!(
        "slot self-check {}: a scenario that never answered",
        RUNS.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    );
    let (started, starting) = std::sync::mpsc::channel();
    let ended = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (release, waiting) = std::sync::mpsc::channel::<()>();
    let thread = {
        let ended = std::sync::Arc::clone(&ended);
        std::thread::Builder::new()
            .name(name.clone())
            .spawn(move || {
                let first = unless_abandoned(|| {
                    let _ = started.send(());
                    std::thread::sleep(Duration::from_millis(200));
                    ended.store(true, std::sync::atomic::Ordering::SeqCst);
                    Ok(())
                });
                let _ = waiting.recv();
                (first, unless_abandoned(|| Ok(())))
            })
            .map_err(|e| format!("the slot self-check's thread: {e}"))?
    };
    starting
        .recv_timeout(Duration::from_secs(10))
        .map_err(|_| "the slot self-check's start never began".to_owned())?;
    abandon(&name);
    let waited = ended.load(std::sync::atomic::Ordering::SeqCst);
    let _ = release.send(());
    let (first, second) = thread
        .join()
        .map_err(|_| "the slot self-check's thread panicked".to_owned())?;
    first.map_err(|why| format!("a start before the take-back was refused: {why}"))?;
    if !waited {
        return Err("a take-back returned while a start was under way".to_owned());
    }
    if second.is_ok() {
        return Err("a thread whose slot was taken back started again".to_owned());
    }
    Ok(())
}

/// The host-wide directory of the slots' locks.
fn dir() -> PathBuf {
    std::env::var_os("AGENTRUN_ACCEPTANCE_SLOT_DIR")
        .map_or_else(|| PathBuf::from("/run/agentrun-acceptance"), PathBuf::from)
}

/// How long a run waits for a free slot.
fn wait() -> Duration {
    Duration::from_secs(
        std::env::var("AGENTRUN_ACCEPTANCE_SLOT_WAIT")
            .ok()
            .and_then(|text| text.parse().ok())
            .unwrap_or(600),
    )
}

/// Takes up to `count` slots for the run's workers: the simulated backend's first `count`; over a
/// real backend the first free ones, at least one, waiting up to the slot wait (none where
/// `waits` is false), with the accounts of each made.
pub fn claim(count: usize, waits: bool) -> Result<Vec<Slot>, String> {
    if !crate::real::is_real() {
        return Ok((0..count)
            .map(|index| Slot {
                index: u32::try_from(index).unwrap_or(u32::MAX),
                _lock: None,
            })
            .collect());
    }
    let dir = dir();
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("make the slots' directory {}: {e}", dir.display()))?;
    let deadline = Instant::now() + if waits { wait() } else { Duration::ZERO };
    let mut said = false;
    loop {
        let (held, refused) = take(&dir, count)?;
        if !held.is_empty() {
            if held.len() < count {
                println!(
                    "{} of the {count} slots asked for are free: {}",
                    held.len(),
                    refused.join("; ")
                );
            }
            let indices: Vec<u32> = held.iter().map(|slot| slot.index).collect();
            crate::real::make_accounts(&indices, &dir)?;
            println!("slots of this host: {indices:?}");
            return Ok(held);
        }
        if Instant::now() >= deadline {
            return Err(format!(
                "no slot of the host's {SLOTS} is free: {}",
                refused.join("; ")
            ));
        }
        if !said {
            println!("waiting for a free slot: {}", refused.join("; "));
            said = true;
        }
        std::thread::sleep(Duration::from_secs(5));
    }
}

/// One pass over the host's slots: up to `count` held, and why each other was passed over.
fn take(dir: &Path, count: usize) -> Result<(Vec<Slot>, Vec<String>), String> {
    let tables = crate::real::host_tables()?;
    let mut held = Vec::new();
    let mut refused = Vec::new();
    for index in 0..SLOTS {
        if held.len() == count {
            break;
        }
        let path = dir.join(format!("slot-{index}.lock"));
        let lock = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&path)
            .map_err(|e| format!("open {}: {e}", path.display()))?;
        match lock.try_lock() {
            Ok(()) => {}
            Err(std::fs::TryLockError::WouldBlock) => {
                refused.push(format!("slot {index} is held by another worker or run"));
                continue;
            }
            Err(std::fs::TryLockError::Error(error)) => {
                return Err(format!("lock {}: {error}", path.display()));
            }
        }
        // Before the run touches anything of the slot: a claim on the host that refuses one of
        // its nodes' planes passes the slot over.
        if let Some(why) = crate::real::slot_refusal(index, &tables) {
            refused.push(format!("slot {index}: {why}"));
            continue;
        }
        held.push(Slot {
            index,
            _lock: Some(lock),
        });
    }
    Ok((held, refused))
}
