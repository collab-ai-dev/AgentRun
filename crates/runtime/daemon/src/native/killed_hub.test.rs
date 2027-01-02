//! The kills over the kernel itself: a hub, its TAPs and its tables in a network namespace of the
//! test's own. Needs root and is skipped without it.

use std::collections::BTreeSet;
use std::os::fd::OwnedFd;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use agentrun_error::BoxError;
use agentrun_net::nft::model::{DumpedElement, TableRef};
use agentrun_net::sys::{NetNamespace, set_elements};
use agentrun_net::{
    EpochProof, HUB_TABLE, HubLook, IfName, LinkCounters, MarkRange, Purge, Purged, Refusal,
    SweepPass, TapSettings, Trimmed,
};
use parking_lot::Mutex;
use rustix::mount::{UnmountFlags, unmount};

use super::*;
use crate::native::testkit::settings_of;
use crate::native::{HubKernel, SlotQueue, claim_on_host};

/// How far apart the kills are: a life makes some sixty changes.
const APART: usize = 6;

/// The sets and maps of the hub that the slots, the bindings and the gates write.
const HUB_SETS: [&str; 9] = [
    "guest_open",
    "open",
    "slot_mark",
    "slot_zone",
    "intercept_dns",
    "intercept_inspected",
    "snat4",
    "snat6",
    "listen_port",
];

/// How many more changes the process makes until it is killed; none where nothing kills it.
type Left = Arc<Mutex<Option<usize>>>;

/// Makes `change` unless the process was killed before it.
fn make<T>(left: &Left, change: impl FnOnce() -> Result<T, BoxError>) -> Result<T, BoxError> {
    match &mut *left.lock() {
        Some(0) => {
            let killed = crate::DaemonError::refused("the process was killed".to_owned());
            return Err(BoxError::new(killed));
        }
        Some(left) => *left -= 1,
        None => {}
    }
    change()
}

/// The kernel as a process that is killed after some changes uses it.
#[derive(Debug)]
struct Mortal {
    kernel: Arc<dyn HubKernel>,
    left: Left,
}

#[derive(Debug)]
struct MortalQueue {
    queue: Arc<dyn SlotQueue>,
    left: Left,
}

impl Mortal {
    fn queue(&self, queue: Arc<dyn SlotQueue>) -> Arc<dyn SlotQueue> {
        let left = Arc::clone(&self.left);
        Arc::new(MortalQueue { queue, left })
    }
}

impl SlotQueue for MortalQueue {
    fn index(&self) -> u32 {
        self.queue.index()
    }

    fn attach(&self) -> Result<bool, BoxError> {
        self.queue.attach()
    }

    fn lend(&self) -> Result<OwnedFd, BoxError> {
        self.queue.lend()
    }

    fn reset(&self) -> Result<(), BoxError> {
        self.queue.reset()
    }

    fn destroy(&self) -> Result<(), BoxError> {
        make(&self.left, || self.queue.destroy())
    }

    fn take_back(&self, queue: OwnedFd) -> Result<bool, BoxError> {
        self.queue.take_back(queue)
    }
}

impl HubKernel for Mortal {
    fn make_tap(
        &self,
        name: &IfName,
        settings: TapSettings,
    ) -> Result<Arc<dyn SlotQueue>, BoxError> {
        make(&self.left, || self.kernel.make_tap(name, settings)).map(|queue| self.queue(queue))
    }

    fn found_tap(&self, name: &IfName, index: u32) -> Arc<dyn SlotQueue> {
        self.queue(self.kernel.found_tap(name, index))
    }

    fn remove_tap(&self, name: &IfName) -> Result<(), BoxError> {
        make(&self.left, || self.kernel.remove_tap(name))
    }

    fn hub(&self, transaction: &Transaction, what: &'static str) -> Result<(), BoxError> {
        make(&self.left, || self.kernel.hub(transaction, what))
    }

    fn gate(&self, transaction: &Transaction, what: &'static str) -> Result<(), BoxError> {
        make(&self.left, || self.kernel.gate(transaction, what))
    }

    fn root(&self, transaction: &Transaction, what: &'static str) -> Result<(), BoxError> {
        make(&self.left, || self.kernel.root(transaction, what))
    }

    fn links(&self) -> Result<Vec<(IfName, u32)>, BoxError> {
        self.kernel.links()
    }

    fn purge(&self, purge: &Purge) -> Result<Purged, BoxError> {
        make(&self.left, || self.kernel.purge(purge))
    }

    fn sweep(&self, pass: &SweepPass) -> Result<Vec<Refusal>, BoxError> {
        make(&self.left, || self.kernel.sweep(pass))
    }

    fn look(&self) -> Result<HubLook, BoxError> {
        self.kernel.look()
    }

    fn trim(&self, excess: u64) -> Result<Trimmed, BoxError> {
        self.kernel.trim(excess)
    }

    fn hub_namespace(&self) -> Result<OwnedFd, BoxError> {
        self.kernel.hub_namespace()
    }

    fn tap_counters(&self, name: &IfName) -> Result<LinkCounters, BoxError> {
        self.kernel.tap_counters(name)
    }

    fn root_element(
        &self,
        table: &TableRef,
        set: &str,
        key: &[u8],
    ) -> Result<Option<DumpedElement>, BoxError> {
        self.kernel.root_element(table, set, key)
    }

    fn epoch_sockets(&self, range: MarkRange) -> Result<EpochProof, BoxError> {
        self.kernel.epoch_sockets(range)
    }
}

/// A host of the test's own, whose node has a name of its own: what it makes goes with it.
struct Place {
    node: String,
    left: Left,
}

impl Place {
    /// Runs `test` on a thread in a host that is made for it.
    fn with<T: Send>(test: impl FnOnce(Place) -> T + Send) -> T {
        static PLACES: AtomicU32 = AtomicU32::new(0);
        let place = PLACES.fetch_add(1, Ordering::Relaxed);
        let node = format!("arkilled-{}-{place}", std::process::id());
        let namespace = NetNamespace::create(&node).unwrap();
        let left = Left::default();
        namespace.run(|| test(Place { node, left })).unwrap()
    }

    fn hub(&self) -> String {
        let dir = tempfile::tempdir().unwrap();
        self.settings(dir.path()).names.hub()
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        for name in [self.hub(), self.node.clone()] {
            let path = format!("/run/netns/{name}");
            let _ = unmount(&path, UnmountFlags::DETACH);
            let _ = std::fs::remove_file(&path);
        }
    }
}

impl Kernel for Place {
    const PATIENCE: Duration = Duration::from_millis(500);

    fn settings(&self, root: &Path) -> NativeSettings {
        settings_of(&self.node, root, (LOW, HIGH, 1), &[]).unwrap()
    }

    fn claim(&self, settings: NativeSettings) -> crate::error::Result<NativeHost> {
        let host = claim_on_host(settings)?;
        Ok(NativeHost {
            settings: host.settings,
            kernel: Arc::new(Mortal {
                kernel: host.kernel,
                left: Arc::clone(&self.left),
            }),
        })
    }

    fn kill_after(&self, changes: Option<usize>) {
        *self.left.lock() = changes;
    }

    fn change(&self) -> Option<()> {
        make(&self.left, || Ok(())).ok()
    }

    fn is_killed(&self) -> bool {
        *self.left.lock() == Some(0)
    }

    fn taps(&self) -> BTreeSet<String> {
        let path = format!("/run/netns/{}", self.hub());
        let hub = NetNamespace::open(Path::new(&path)).unwrap();
        // The links of the calling thread's namespace, as the kernel's own files list them.
        let links = || std::fs::read_to_string("/proc/thread-self/net/dev").unwrap();
        let links = hub.run(links).unwrap();
        (links.lines().filter_map(|line| line.split_once(':')))
            .map(|(name, _)| name.trim().to_owned())
            .filter(|name| name.starts_with("at"))
            .collect()
    }

    fn tables(&self) -> Tables {
        let path = format!("/run/netns/{}", self.hub());
        let hub = NetNamespace::open(Path::new(&path)).unwrap();
        let keys = |table: &TableRef, set: &str| -> Vec<Vec<u8>> {
            let elements = set_elements(table, set).unwrap();
            elements.into_iter().map(|element| element.key).collect()
        };
        let in_hub = || {
            let table = TableRef::inet(HUB_TABLE);
            let mut all = BTreeSet::new();
            for set in HUB_SETS {
                all.extend(
                    keys(&table, set)
                        .into_iter()
                        .map(|key| (set.to_owned(), key)),
                );
            }
            all
        };
        let claim = TableRef::inet(format!("ar_marks_{}", self.node));
        let open = keys(&claim, "open").into_iter();
        let open = open.map(|key| (claim.name.clone(), "open".to_owned(), key));
        let elements = (hub.run(in_hub).unwrap(), open.collect());
        // A dump of the elements does not say what a map gives.
        (elements, BTreeMap::new())
    }
}

/// Whether the kills have a kernel here.
fn has_a_kernel() -> bool {
    let root = rustix::process::geteuid().is_root();
    if !root {
        eprintln!("skipped: a hub of the test's own needs root");
    }
    root
}

#[test]
fn on_a_hub_of_its_own_a_killed_process_leaves_what_the_next_one_puts_in_order() {
    if !has_a_kernel() {
        return;
    }
    let kills = at_each_change(0, APART, |changes| {
        Place::with(|place| {
            let mut host = Host::over(place);
            let was_killed = host.killed_after(changes);
            host.is_in_order(&format!("killed after {changes} changes"));
            was_killed
        })
    });
    assert!(kills > 5, "only {kills} kills met a process at work");
}

/// A kill in the next start over what the first one left, and one after a stop that left a record.
#[test]
fn on_a_hub_of_its_own_a_start_that_is_killed_loses_no_run() {
    if !has_a_kernel() {
        return;
    }
    for (first, second) in [(Some(20), 2), (Some(33), 5), (None, 3), (None, 9)] {
        Place::with(|place| {
            let mut host = Host::over(place);
            match first {
                Some(changes) => assert!(host.killed_after(changes)),
                None => host.live().expect("nothing kills this process"),
            }
            assert!(host.killed_after(second));
            host.is_in_order(&format!("{first:?}, then killed after {second} changes"));
        });
    }
}
