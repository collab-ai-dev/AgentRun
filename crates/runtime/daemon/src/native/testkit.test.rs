//! A kernel the native network's tests drive: it records every TAP and transaction, and fails
//! the steps a test asks it to.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};
use std::os::fd::OwnedFd;
use std::sync::Arc;

use agentrun_error::BoxError;
use agentrun_identity::NodeId;
use agentrun_net::nft::model::Transaction;
use agentrun_net::{HubLook, IfName, Purge, Purged, Refusal, SweepPass, Trimmed};
use agentrun_node_config::NodeConfiguration;
use parking_lot::Mutex;

use super::NativeSettings;
use super::kernel::{HubKernel, SlotQueue};

/// What the fake kernel holds and was asked.
#[derive(Debug, Default)]
pub(crate) struct KernelState {
    /// The TAPs in the hub, with their indexes.
    pub taps: BTreeMap<String, u32>,
    /// Every TAP ever made.
    pub made: usize,
    /// The TAPs attached to again, by name.
    pub attached: Vec<String>,
    /// The TAPs found by name with nothing attached.
    pub found: Vec<String>,
    /// Every hub transaction, by what it was.
    pub hub: Vec<&'static str>,
    /// Every root transaction, by what it was.
    pub root: Vec<&'static str>,
    /// The root transactions that write the policy table.
    pub policy_writes: usize,
    /// Every sweep pass's generation count.
    pub sweeps: Vec<usize>,
    /// Fail the next TAP builds.
    pub fail_taps: usize,
    /// Panic in each TAP build.
    pub panic_taps: bool,
    /// Fail each attach of a queue.
    pub fail_attaches: bool,
    /// Fail the next removals of a TAP.
    pub fail_removals: usize,
    /// Fail hub transactions of this kind.
    pub fail_hub: Option<&'static str>,
    /// Fail the hub transaction of this kind once this many of its kind were applied.
    pub fail_hub_after: Option<(&'static str, usize)>,
    /// TAPs whose one queue a process outside the node holds: an attach to one is refused.
    pub busy: BTreeSet<String>,
    /// Every queue taken back from a VMM and kept.
    pub taken_back: usize,
    /// Fail the next lends of a queue.
    pub fail_lends: usize,
    /// Every purge asked, with the uplink addresses it keeps.
    pub purges: Vec<Purge>,
    /// Fail the next purges.
    pub fail_purges: usize,
    /// Fail sweeps.
    pub fail_sweep: bool,
    /// What a look at the hub finds.
    pub look: HubLook,
    /// Fail the next looks.
    pub fail_looks: usize,
    /// Every trim asked, by its excess.
    pub trims: Vec<u64>,
    /// The zones a trim takes entries from.
    pub trimmed: Vec<(u16, u64)>,
    /// The zones of the objects the kernel never deletes: a sweep that meets one answers it
    /// refused, and so does the purge at start.
    pub stuck: BTreeSet<u16>,
    /// Fail root transactions of this kind, applying nothing.
    pub fail_root: Option<&'static str>,
    /// Hub transactions of this kind take this long.
    pub slow_hub: Option<(&'static str, std::time::Duration)>,
    /// The hub transactions under way that are slow, and the most there were at once.
    pub slow: (usize, usize),
    /// Root transactions of this kind apply and answer a failure, their answer lost.
    pub lose_root: Option<&'static str>,
    /// The root's set elements, by table, set and key: their comment.
    pub elements: BTreeMap<(String, String, Vec<u8>), Option<String>>,
    /// The hub's set elements, by set and key.
    pub hub_elements: BTreeSet<(String, Vec<u8>)>,
    /// What the hub's maps give, by map and key.
    pub hub_data: BTreeMap<(String, Vec<u8>), Vec<u8>>,
    /// The guests' own rates of new flows, by set and generation mark.
    pub own_rates: BTreeMap<(String, Vec<u8>), u32>,
    /// How many more changes take effect before the process that asks for them is killed; none
    /// where nothing kills it.
    pub dies_after: Option<usize>,
    /// The changes that took effect.
    pub changes: usize,
    next_index: u32,
}

/// A delete refused because something still uses the object.
fn stuck(zone: u16) -> Refusal {
    Refusal { zone, errno: 16 }
}

impl KernelState {
    /// Whether the process was killed: nothing it asks for happens any more.
    pub fn is_killed(&self) -> bool {
        self.dies_after == Some(0)
    }

    /// One change that outlives the process, which a killed one no longer makes.
    pub fn change(&mut self) -> Result<(), BoxError> {
        if self.is_killed() {
            return Err(refused("the process was killed"));
        }
        if let Some(left) = &mut self.dies_after {
            *left -= 1;
        }
        self.changes += 1;
        Ok(())
    }

    fn remove(&mut self, tap: &str) -> Result<(), BoxError> {
        if self.fail_removals > 0 {
            self.fail_removals -= 1;
            return Err(refused("the TAP stays"));
        }
        self.change()?;
        self.taps.remove(tap);
        Ok(())
    }

    fn apply_root(&mut self, transaction: &Transaction) {
        use agentrun_net::nft::model::{Command, Item};
        for command in transaction.commands() {
            match command {
                Command::AddElements { table, set, items } => {
                    for item in items {
                        if let Item::Key { key, comment, .. } = item {
                            self.elements.insert(
                                (table.name.clone(), set.clone(), key.bytes.clone()),
                                comment.clone(),
                            );
                        }
                    }
                }
                Command::DestroyElements { table, set, items } => {
                    for item in items {
                        if let Item::Key { key, .. } = item {
                            self.elements.remove(&(
                                table.name.clone(),
                                set.clone(),
                                key.bytes.clone(),
                            ));
                        }
                    }
                }
                Command::FlushSet { table, name, .. } => {
                    self.elements
                        .retain(|(of, set, _), _| *of != table.name || set != name);
                }
                _ => {}
            }
        }
    }

    fn apply_hub(&mut self, transaction: &Transaction) {
        use agentrun_net::nft::model::{Command, Item};
        for command in transaction.commands() {
            match command {
                Command::AddElements { set, items, .. } => {
                    for item in items {
                        match item {
                            Item::Key { key, data, .. } => {
                                let at = (set.clone(), key.bytes.clone());
                                self.hub_elements.insert(at.clone());
                                if let Some(data) = data {
                                    self.hub_data.insert(at, data.bytes.clone());
                                }
                            }
                            // One that is there keeps its rate.
                            Item::Limited { key, rate, .. } => {
                                self.own_rates
                                    .entry((set.clone(), key.bytes.clone()))
                                    .or_insert(*rate);
                            }
                            _ => {}
                        }
                    }
                }
                Command::DestroyElements { set, items, .. } => {
                    for item in items {
                        if let Item::Key { key, .. } = item {
                            let at = (set.clone(), key.bytes.clone());
                            self.hub_elements.remove(&at);
                            self.hub_data.remove(&at);
                            self.own_rates.remove(&at);
                        }
                    }
                }
                Command::FlushSet { name, .. } => {
                    self.hub_elements.retain(|(set, _)| set != name);
                    self.hub_data.retain(|(set, _), _| set != name);
                    self.own_rates.retain(|(set, _), _| set != name);
                }
                _ => {}
            }
        }
    }
}

/// A kernel that records.
#[derive(Debug, Default, Clone)]
pub(crate) struct FakeKernel {
    pub state: Arc<Mutex<KernelState>>,
}

#[derive(Debug)]
struct FakeQueue {
    name: String,
    index: u32,
    state: Arc<Mutex<KernelState>>,
    /// Whether the slot holds the queue: a found TAP holds none until it attaches at its first
    /// need or takes one back.
    held: Mutex<bool>,
}

impl FakeQueue {
    /// Attaches the queue where the slot holds none: refused while an outside process holds the
    /// TAP's one queue.
    fn hold(&self) -> Result<(), BoxError> {
        let mut held = self.held.lock();
        if !*held {
            let mut state = self.state.lock();
            if state.busy.contains(&self.name) {
                return Err(refused("the TAP's queue is attached (busy)"));
            }
            state.attached.push(self.name.clone());
            *held = true;
        }
        Ok(())
    }
}

fn descriptor() -> Result<OwnedFd, BoxError> {
    Ok(OwnedFd::from(tempfile::tempfile().unwrap()))
}

impl SlotQueue for FakeQueue {
    fn index(&self) -> u32 {
        self.index
    }

    fn attach(&self) -> Result<bool, BoxError> {
        if self.state.lock().fail_attaches {
            return Err(refused("no such TAP"));
        }
        Ok(self.hold().is_ok())
    }

    fn lend(&self) -> Result<OwnedFd, BoxError> {
        {
            let mut state = self.state.lock();
            if state.fail_lends > 0 {
                state.fail_lends -= 1;
                return Err(refused("no copy of the queue"));
            }
        }
        self.hold()?;
        descriptor()
    }

    fn reset(&self) -> Result<(), BoxError> {
        self.hold()
    }

    fn destroy(&self) -> Result<(), BoxError> {
        self.state.lock().remove(&self.name)
    }

    fn take_back(&self, queue: OwnedFd) -> Result<bool, BoxError> {
        drop(queue);
        let mut held = self.held.lock();
        if *held {
            return Ok(false);
        }
        self.state.lock().taken_back += 1;
        *held = true;
        Ok(true)
    }
}

fn refused(what: &str) -> BoxError {
    BoxError::new(crate::DaemonError::refused(what.to_owned()))
}

impl FakeKernel {
    fn queue(&self, name: &IfName, index: u32, held: bool) -> Arc<dyn SlotQueue> {
        Arc::new(FakeQueue {
            name: name.as_str().to_owned(),
            index,
            state: Arc::clone(&self.state),
            held: Mutex::new(held),
        })
    }
}

impl HubKernel for FakeKernel {
    fn make_tap(
        &self,
        name: &IfName,
        _settings: agentrun_net::TapSettings,
    ) -> Result<Arc<dyn SlotQueue>, BoxError> {
        let index = {
            let mut state = self.state.lock();
            assert!(!state.panic_taps, "a TAP's making panics");
            if state.fail_taps > 0 {
                state.fail_taps -= 1;
                return Err(refused("no TAP"));
            }
            if state.taps.contains_key(name.as_str()) {
                return Err(refused("a link already has the TAP's name"));
            }
            state.change()?;
            state.made += 1;
            state.next_index += 1;
            let index = state.next_index;
            state.taps.insert(name.as_str().to_owned(), index);
            index
        };
        Ok(self.queue(name, index, true))
    }

    fn found_tap(&self, name: &IfName, index: u32) -> Arc<dyn SlotQueue> {
        self.state.lock().found.push(name.as_str().to_owned());
        self.queue(name, index, false)
    }

    fn remove_tap(&self, name: &IfName) -> Result<(), BoxError> {
        self.state.lock().remove(name.as_str())
    }

    fn gate(&self, transaction: &Transaction, what: &'static str) -> Result<(), BoxError> {
        self.hub(transaction, what)
    }

    fn hub(&self, transaction: &Transaction, what: &'static str) -> Result<(), BoxError> {
        let mut state = self.state.lock();
        if let Some((_, takes)) = state.slow_hub.filter(|(slow, _)| *slow == what) {
            state.slow.0 += 1;
            state.slow.1 = state.slow.1.max(state.slow.0);
            drop(state);
            std::thread::sleep(takes);
            state = self.state.lock();
            state.slow.0 -= 1;
        }
        if state.fail_hub == Some(what) {
            return Err(refused(what));
        }
        if let Some((kind, after)) = state.fail_hub_after
            && kind == what
            && state.hub.iter().filter(|done| **done == what).count() == after
        {
            state.fail_hub_after = None;
            return Err(refused(what));
        }
        state.change()?;
        state.hub.push(what);
        state.apply_hub(transaction);
        Ok(())
    }

    fn root(&self, transaction: &Transaction, what: &'static str) -> Result<(), BoxError> {
        let mut state = self.state.lock();
        if state.fail_root == Some(what) {
            return Err(refused(what));
        }
        state.change()?;
        state.root.push(what);
        state.policy_writes += usize::from(transaction.render().contains(" ar_policy_"));
        state.apply_root(transaction);
        if state.lose_root == Some(what) {
            return Err(refused("the answer was lost"));
        }
        Ok(())
    }

    fn epoch_sockets(
        &self,
        _range: agentrun_net::MarkRange,
    ) -> Result<agentrun_net::EpochProof, BoxError> {
        Ok(agentrun_net::EpochProof::default())
    }

    fn root_element(
        &self,
        table: &agentrun_net::nft::model::TableRef,
        set: &str,
        key: &[u8],
    ) -> Result<Option<agentrun_net::nft::model::DumpedElement>, BoxError> {
        let named = (table.name.clone(), set.to_owned(), key.to_vec());
        let comment = self.state.lock().elements.get(&named).cloned();
        Ok(
            comment.map(|comment| agentrun_net::nft::model::DumpedElement {
                key: named.2,
                comment,
            }),
        )
    }

    fn links(&self) -> Result<Vec<(IfName, u32)>, BoxError> {
        let state = self.state.lock();
        let links = [("lo".to_owned(), 1), ("eth0".to_owned(), 2)];
        let taps = state
            .taps
            .iter()
            .map(|(name, index)| (name.clone(), *index));
        Ok(links
            .into_iter()
            .chain(taps)
            .map(|(name, index)| (IfName::new(name).unwrap(), index))
            .collect())
    }

    fn purge(&self, purge: &Purge) -> Result<Purged, BoxError> {
        let mut state = self.state.lock();
        if state.fail_purges > 0 {
            state.fail_purges -= 1;
            return Err(refused("the purge"));
        }
        state.change()?;
        state.purges.push(purge.clone());
        Ok(Purged {
            deleted: 0,
            sockets: 0,
            onward: Vec::new(),
            refused: state.stuck.iter().copied().map(stuck).collect(),
        })
    }

    fn sweep(&self, pass: &SweepPass) -> Result<Vec<Refusal>, BoxError> {
        let mut state = self.state.lock();
        if state.fail_sweep {
            return Err(refused("the sweep"));
        }
        state.change()?;
        state.sweeps.push(pass.generations().len());
        Ok(pass
            .zones()
            .filter(|zone| state.stuck.contains(zone))
            .map(stuck)
            .collect())
    }

    fn look(&self) -> Result<HubLook, BoxError> {
        let mut state = self.state.lock();
        if state.fail_looks > 0 {
            state.fail_looks -= 1;
            return Err(refused("the look"));
        }
        Ok(state.look.clone())
    }

    fn trim(&self, excess: u64) -> Result<Trimmed, BoxError> {
        let mut state = self.state.lock();
        state.trims.push(excess);
        Ok(Trimmed {
            deleted: state.trimmed.iter().map(|(_, count)| count).sum(),
            level: agentrun_net::TRIM_KEEPS,
            zones: state.trimmed.clone(),
        })
    }

    fn hub_namespace(&self) -> Result<OwnedFd, BoxError> {
        descriptor()
    }

    fn tap_counters(&self, name: &IfName) -> Result<agentrun_net::LinkCounters, BoxError> {
        if self.state.lock().taps.contains_key(name.as_str()) {
            Ok(agentrun_net::LinkCounters::default())
        } else {
            Err(refused("no such TAP"))
        }
    }
}

/// A native node file's settings over `root`, its stock `low`..`high` with `inline` permits.
pub(crate) fn settings(root: &std::path::Path, low: u32, high: u32, inline: u32) -> NativeSettings {
    settings_with(root, low, high, inline, &[]).unwrap()
}

/// The same for a node whose direct routes are `trusted`.
pub(crate) fn settings_with(
    root: &std::path::Path,
    low: u32,
    high: u32,
    inline: u32,
    trusted: &[&str],
) -> crate::error::Result<NativeSettings> {
    settings_of("node1", root, (low, high, inline), trusted)
}

/// The same for the node `node`, whose claim lock is under `root` too; `stock` is its low mark, its
/// high mark and its inline permits.
pub(crate) fn settings_of(
    node: &str,
    root: &std::path::Path,
    (low, high, inline): (u32, u32, u32),
    trusted: &[&str],
) -> crate::error::Result<NativeSettings> {
    let mut configuration = NodeConfiguration::default();
    configuration.node.system_dir = root.join("system");
    configuration.node.run_dir = root.join("run");
    configuration.network.native.enabled = true;
    configuration.network.native.net_uid = Some(990);
    configuration.network.native.claim_directory = Some(root.join("claims"));
    configuration.pool.slot.low_watermark = low;
    configuration.pool.slot.high_watermark = high;
    configuration.pool.slot.refill_workers = 2;
    configuration.pool.slot.inline_builds = inline;
    configuration.admission.max_network_slots = 64;
    configuration.network.native.trusted_direct =
        trusted.iter().map(|one| one.to_string()).collect();
    std::fs::create_dir_all(&configuration.node.system_dir).unwrap();
    NativeSettings::of(
        &configuration,
        NodeId::parse(node).unwrap(),
        (0x8000_0000, 0x8000_0000),
    )
}
