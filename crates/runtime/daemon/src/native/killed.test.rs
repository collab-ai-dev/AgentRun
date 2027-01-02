//! A node's process is killed at each change that its network's work makes, and the next process
//! has to put in order what it left.
//!
//! A `SIGKILL` leaves the kernel as the last change that took effect made it, the store as its
//! last commit left it, and nothing of the slot book. The fake kernel dies with the process: from
//! the chosen change on, nothing that is asked of it happens. A commit of a run's row and the
//! writing of the slot record count as changes of their own, so a kill falls between them and
//! the kernel's too. So every boundary between two changes is met, whatever steps the work has.
//!
//! A few of the same kills meet the kernel itself, in a namespace of their own.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_identity::{BackendId, BackendKind, SandboxId};
use agentrun_net::nft::model::Transaction;
use agentrun_node::subsystems::{EgressAdmission, NetworkPlane};
use agentrun_node::{StandingBinding, StandingSlot};

use super::{DIGEST, OnePolicy, admission, elements_of, network_of, settings, standing};
use super::{Elements, NativeHost, NativeSettings};
use crate::native::NativeNetwork;
use crate::native::testkit::FakeKernel;

// Network namespaces, TAPs and nf_tables are Linux's.
#[cfg(target_os = "linux")]
#[path = "killed_hub.test.rs"]
mod hub;

/// The slots the stock keeps ready.
const LOW: u32 = 1;

/// The most slots the stock keeps.
const HIGH: u32 = 2;

/// The longest a wait for the refill workers' work takes here.
const SETTLED_WITHIN: Duration = Duration::from_secs(10);

fn sandbox(n: usize) -> SandboxId {
    let ids = [
        "ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6",
        "ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v8-n9x8y7w6",
        "ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v9-n9x8y7w6",
    ];
    SandboxId::parse(ids[n]).unwrap()
}

/// The mark of the admission of run `run`, which has one.
fn mark(run: u64) -> u32 {
    0x8000_0000 + u32::try_from(run).unwrap()
}

fn vmm(run: u64) -> BackendId {
    BackendId::new(BackendKind::Firecracker, 1, run).unwrap()
}

/// The rows of the store, by sandbox: what it says of each run that is recorded running.
type Rows = BTreeMap<SandboxId, (StandingBinding, StandingSlot)>;

/// What stands in the tables: the elements, and what the hub's maps give where the kernel says it.
type Tables = (Elements, BTreeMap<(String, Vec<u8>), Vec<u8>>);

/// The kernel of the node's host, which outlives the node's processes and ends them.
trait Kernel {
    /// How long a start waits for its slot here.
    const PATIENCE: Duration;

    /// The settings of a node whose state is under `root`.
    fn settings(&self, root: &Path) -> NativeSettings;
    /// The first step of a process that starts: its host, claimed and with its tables.
    fn claim(&self, settings: NativeSettings) -> crate::error::Result<NativeHost>;
    /// Kills the process that asks for changes once `changes` more took effect; none spares it.
    fn kill_after(&self, changes: Option<usize>);
    /// A change that is not the kernel's. None once the process was killed.
    fn change(&self) -> Option<()>;
    /// Whether the process was killed.
    fn is_killed(&self) -> bool;
    /// The names of the TAPs in the hub.
    fn taps(&self) -> BTreeSet<String>;
    /// What stands in the tables.
    fn tables(&self) -> Tables;
}

impl Kernel for FakeKernel {
    const PATIENCE: Duration = Duration::from_millis(20);

    fn settings(&self, root: &Path) -> NativeSettings {
        settings(root, LOW, HIGH, 1)
    }

    fn claim(&self, settings: NativeSettings) -> crate::error::Result<NativeHost> {
        NativeHost::over(settings, Arc::new(self.clone()))
    }

    fn kill_after(&self, changes: Option<usize>) {
        self.state.lock().dies_after = changes;
    }

    fn change(&self) -> Option<()> {
        self.state.lock().change().ok()
    }

    fn is_killed(&self) -> bool {
        self.state.lock().is_killed()
    }

    fn taps(&self) -> BTreeSet<String> {
        self.state.lock().taps.keys().cloned().collect()
    }

    fn tables(&self) -> Tables {
        let elements = elements_of(self);
        (elements, self.state.lock().hub_data.clone())
    }
}

/// The host of the node, which outlives its processes.
struct Host<K> {
    dir: tempfile::TempDir,
    kernel: K,
    rows: Rows,
    /// The last run that was started: no number is given out twice.
    runs: u64,
}

impl Host<FakeKernel> {
    fn new() -> Self {
        Host::over(FakeKernel::default())
    }
}

impl<K: Kernel> Host<K> {
    fn over(kernel: K) -> Self {
        Host {
            dir: tempfile::tempdir().unwrap(),
            kernel,
            rows: Rows::new(),
            runs: 0,
        }
    }

    /// A commit of the store, or a file written: none once the process was killed.
    fn change(&self) -> Option<()> {
        self.kernel.change()
    }

    fn record(&self) -> std::path::PathBuf {
        self.kernel.settings(self.dir.path()).slots.record
    }

    /// The network of a process that starts now, told of the VMMs that run on; none where the
    /// process was killed in its start.
    fn start(&self) -> Option<Arc<NativeNetwork>> {
        let (bindings, slots): (Vec<_>, Vec<_>) = self.rows.values().cloned().unzip();
        let path: &Path = self.dir.path();
        let host = self.kernel.claim(self.kernel.settings(path)).ok()?;
        let native = network_of(host, path, Arc::new(OnePolicy), &bindings, &slots);
        let (_, native) = native.ok()?;
        for (binding, _) in self.rows.values() {
            let run = binding.generation;
            native.vmm_launched(binding.sandbox, run, vmm(run));
            (native.slots()).opened(&binding.sandbox, (1, binding.mark));
        }
        Some(native)
    }

    /// Runs sandbox `n`: its slot, its binding, its row, its gates and its VMM, in their order.
    fn run(&mut self, native: &NativeNetwork, n: usize) -> Option<()> {
        self.runs += 1;
        let (id, run) = (sandbox(n), self.runs);
        let until = Instant::now() + K::PATIENCE;
        native.lend(id, run, 1, until).ok()?;
        NetworkPlane::bind(native, id, run, DIGEST).ok()?;
        native.slots().opened(&id, (1, mark(run)));
        let binding = StandingBinding {
            sandbox: id,
            mark: mark(run),
            ..standing(run, DIGEST)
        };
        let slot = StandingSlot {
            sandbox: id,
            generation: run,
            slot: NetworkPlane::held_slot(native, id, run).unwrap(),
        };
        self.change()?;
        self.rows.insert(id, (binding, slot));
        let held = native.slots().claimed(&id).unwrap().1;
        let admitted = EgressAdmission {
            sandbox: id,
            ..admission(mark(run), run)
        };
        let opened = native.open_gates(&admitted, held.generation, Transaction::new());
        opened.ok()?;
        native.vmm_launched(id, run, vmm(run));
        Some(())
    }

    /// Ends the run of sandbox `n`, where it has one: its gates, its row, its slot and its VMM.
    fn end(&mut self, native: &NativeNetwork, n: usize) -> Option<()> {
        let id = sandbox(n);
        let Some((binding, _)) = self.rows.get(&id) else {
            return Some(());
        };
        let (run, key) = (binding.generation, (1, binding.mark));
        let generation = native.slots().generation_of(&id, key);
        native.close_gates(key.1, generation).ok()?;
        self.change()?;
        self.rows.remove(&id);
        native.release_slot(id, run);
        native.vmm_exited(id, run, vmm(run));
        native.feeds().confirm(key);
        Some(())
    }

    /// A process from its start to its stop, over runs that come and go: slots are built,
    /// stocked, given out, recycled, destroyed and recorded. None where it was killed on the
    /// way.
    fn live(&mut self) -> Option<()> {
        let native = self.start()?;
        work(&native);
        for n in 0..2 {
            self.end(&native, n)?;
            self.run(&native, n)?;
        }
        work(&native);
        self.end(&native, 0)?;
        work(&native);
        self.end(&native, 2)?;
        self.run(&native, 2)?;
        native.sweep_once();
        self.end(&native, 1)?;
        work(&native);
        self.run(&native, 0)?;
        self.stop(&native)
    }

    /// The stop of a process, which may be killed with its record half written.
    fn stop(&self, native: &NativeNetwork) -> Option<()> {
        native.close();
        self.change()?;
        if self.kernel.is_killed() {
            std::fs::write(self.record().with_extension("json.tmp"), b"{\"schema\"").unwrap();
            return None;
        }
        native.record();
        Some(())
    }

    /// Kills the process that starts next once `changes` more took effect. Answers whether that
    /// was before its end.
    fn killed_after(&mut self, changes: usize) -> bool {
        self.kernel.kill_after(Some(changes));
        let ended = self.live();
        self.kernel.kill_after(None);
        ended.is_none()
    }

    /// The next process finds its runs as the store has them, serves new ones, and nothing of the
    /// dead one stays: in the end each TAP is one slot's, and the elements of the hub and of the
    /// host's gates are those a start over these slots writes.
    fn is_in_order(&mut self, case: &str) {
        let native = self.start().expect("nothing kills this process");
        self.holds_its_runs(&native, case);
        self.settle(&native, case);
        // A new run gets a slot of its own beside those that stand.
        for n in 0..3 {
            if !self.rows.contains_key(&sandbox(n)) {
                self.run(&native, n).expect("nothing kills this process");
            }
        }
        self.holds_its_runs(&native, case);
        self.settle(&native, case);

        native.close();
        native.record();
        let record = std::fs::read(self.record()).unwrap();
        let record: serde_json::Value = serde_json::from_slice(&record).unwrap();
        let slots = record["slots"].as_array().unwrap();
        let of = |key: &str| -> BTreeSet<String> {
            slots.iter().map(|slot| slot[key].to_string()).collect()
        };
        for key in ["tap", "zone", "subnet"] {
            assert_eq!(of(key).len(), slots.len(), "{case}: a {key} is two slots'");
        }
        let taps = self.kernel.taps();
        let taps: BTreeSet<String> = taps.iter().map(|tap| format!("\"{tap}\"")).collect();
        assert_eq!(of("tap"), taps, "{case}: a TAP is no slot's");

        drop(native);
        let stood = self.kernel.tables();
        let next = self.start().expect("nothing kills this process");
        assert_eq!(self.kernel.tables(), stood, "{case}");
        self.holds_its_runs(&next, case);
    }

    /// Each run that the store has running holds the slot its row names.
    fn holds_its_runs(&self, native: &NativeNetwork, case: &str) {
        assert_eq!(native.slots().held(), self.rows.len(), "{case}");
        let taps = self.kernel.taps();
        for (binding, slot) in self.rows.values() {
            let held = NetworkPlane::held_slot(native, binding.sandbox, binding.generation);
            assert_eq!(held.as_ref(), Some(&slot.slot), "{case}");
            assert!(taps.contains(&slot.slot.tap), "{case}");
        }
    }

    /// Works until the stock is full and no TAP is left that is no slot's.
    fn settle(&self, native: &NativeNetwork, case: &str) {
        let until = Instant::now() + SETTLED_WITHIN;
        loop {
            let wait = native.slots().work_once().unwrap_or_default();
            let (ready, held) = (native.slots().ready(), native.slots().held());
            let taps = self.kernel.taps().len();
            if ready >= LOW as usize && taps == ready + held {
                return;
            }
            let counts = native.slots().counts();
            assert!(
                Instant::now() < until,
                "{case}: {taps} TAPs of {counts:?} are not in order"
            );
            std::thread::sleep(wait.min(Duration::from_millis(5)));
        }
    }
}

/// The refill workers' work until none is left now.
fn work(native: &NativeNetwork) {
    for _ in 0..64 {
        if native.slots().work_once() != Some(Duration::ZERO) {
            return;
        }
    }
}

/// The most changes a process makes here from its start to its stop, with much to spare.
const MOST_CHANGES: usize = 500;

/// Runs `scenario` with a kill after each number of changes, `apart` from one another beginning at
/// `from`, until it answers that the process reached its end alive. Answers the kills.
fn at_each_change(from: usize, apart: usize, mut scenario: impl FnMut(usize) -> bool) -> usize {
    for (kills, changes) in (from..MOST_CHANGES).step_by(apart).enumerate() {
        if !scenario(changes) {
            return kills;
        }
    }
    panic!("a process makes more than {MOST_CHANGES} changes and never ends");
}

#[test]
fn a_process_killed_at_any_step_leaves_what_the_next_one_puts_in_order() {
    let kills = at_each_change(0, 1, |changes| {
        let mut host = Host::new();
        let was_killed = host.killed_after(changes);
        host.is_in_order(&format!("killed after {changes} changes"));
        was_killed
    });
    assert!(
        kills > 20,
        "a process that makes {kills} changes does nothing"
    );
}

/// The start itself is work that a kill cuts: what the first process left is half in order when
/// the second one dies.
#[test]
fn a_process_killed_over_what_a_killed_one_left_leaves_no_less() {
    /// The distance of two kills of the second process: the first's place moves them along.
    const APART: usize = 5;
    at_each_change(0, 1, |first| {
        let mut was_killed = true;
        at_each_change(first % APART, APART, |second| {
            let mut host = Host::new();
            was_killed = host.killed_after(first);
            let again = host.killed_after(second);
            host.is_in_order(&format!("killed after {first} and then {second} changes"));
            again
        });
        was_killed
    });
}

/// A process that stopped left a record: the next one reads it once and removes it, and may die
/// before it did anything with it.
#[test]
fn a_process_killed_over_the_record_of_a_stop_loses_no_run() {
    at_each_change(0, 1, |changes| {
        let mut host = Host::new();
        host.live().expect("nothing kills this process");
        let was_killed = host.killed_after(changes);
        host.is_in_order(&format!("stopped, then killed after {changes} changes"));
        was_killed
    });
}
