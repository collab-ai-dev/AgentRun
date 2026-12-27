//! The slot stock composed: the stock's decisions ([`SlotStock`]) carried out over the IPAM's
//! generations ([`Ipam`]), the hub's slot elements ([`HubTables`]) and the kernel
//! ([`HubKernel`]).
//!
//! - **Refill workers** ask the stock for their next work ([`SlotBook::work_once`]): build a
//!   slot (a generation, its TAP, one transaction of its elements), recycle a ready released
//!   slot into a new generation in one transaction, or destroy one (its elements, then its
//!   TAP); every generation a recycle or a destroy leaves goes to the sweep.
//! - **A claim** ([`SlotBook::claim`]) gives a sandbox's run a ready slot at once; with none it
//!   builds the run's own slot under an inline permit, or waits for a refill until its
//!   deadline. A run keeps its slot until its release, which hands the slot back to the stock:
//!   it is ready for a recycle once every VMM lent its queue for the run has exited (as the
//!   engine reports) and its egress worker confirmed its last admission's retirement.
//! - **The sweep** takes the retired generations when a pass is due, and gives them back to
//!   the IPAM once the pass deleted what they left.
//! - **Restart**: at stop every slot the process holds stays in the hub and is recorded in
//!   `<system_dir>/slot-stock.json`; the next start reads the record once, removes it, holds
//!   each slot's generation again, finds each held slot's TAP by name with nothing attached and
//!   attaches to each stocked slot's TAP. A held slot then takes back a copy of the queue each
//!   adopted VMM holds; one with no copy taken back is attached at its first need. A slot whose
//!   plan digest is another is queued for destruction. A process that was killed recorded
//!   nothing: the slots of its running guests are taken over as the store names them with
//!   each run's admission ([`SlotBook::held_slot`]), and its stock is reclaimed.

use std::collections::{BTreeSet, VecDeque};
use std::net::IpAddr;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use agentrun_error::BoxError;
use agentrun_identity::{BackendId, SandboxId, Uuid};
use agentrun_net::{
    Halved, HostNames, HubTables, IfName, Ipam, Purge, Refusal, ReleaseTicket, Remnant,
    SlotElements, SlotGeneration, SlotStock, StockSettings, SweepPass, Work, Zone,
};
use agentrun_node::StandingSlot;
use agentrun_node::subsystems::HeldSlot;
use ahash::{AHashMap, AHashSet};
use parking_lot::{Condvar, Mutex, MutexGuard};
use serde::{Deserialize, Serialize};

use super::kernel::{HubKernel, SlotQueue};

/// The record of the slots a stopped process left in the hub.
pub const STOCK_RECORD: &str = "slot-stock.json";

/// The record's schema.
const RECORD_SCHEMA: u32 = 1;

/// The most generations one sweep pass takes.
pub const SWEEP_MOST: usize = 4_096;

/// How long a worker waits after a build failed.
const BUILD_BACKOFF: Duration = Duration::from_millis(100);

/// One slot: a TAP in the hub serving one generation.
#[derive(Debug)]
pub struct Slot {
    /// The name its TAP is hashed from: a stock name, or a create's own.
    name: String,
    tap: IfName,
    generation: SlotGeneration,
    queue: Box<dyn SlotQueue>,
}

impl Slot {
    fn elements(&self) -> SlotElements {
        SlotElements {
            tap: self.tap.clone(),
            index: self.queue.index(),
            generation: self.generation,
        }
    }
}

/// What a claim gives a sandbox's run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Claimed {
    /// The slot's TAP.
    pub tap: IfName,
    /// The generation it serves.
    pub generation: SlotGeneration,
}

/// The last admission of the run that holds a slot, as far as this process knows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LastAdmission {
    /// The run opened none.
    None,
    /// The run is an earlier process's, and nothing named its admission yet: a socket of it may
    /// be open.
    Unknown,
    /// This one.
    Key((u64, u32)),
}

/// A slot a sandbox's run holds.
#[derive(Debug)]
struct Held {
    slot: Slot,
    run: u64,
    /// The run's last admission, whose retirement frees the slot.
    admission: LastAdmission,
    /// The VMMs that hold a copy of the slot's queue: each reported launched for the run (or
    /// adopted at a start) and not reported exited yet. A run has one or two.
    vmms: Vec<BackendId>,
    /// The run's VM is held stopped for a handoff: a row that pauses releases nothing.
    kept: bool,
}

/// A slot released while a VMM lent its queue for the run still ran: the stock hears of the
/// exit once the last of them exited.
#[derive(Debug)]
struct Exiting {
    ticket: ReleaseTicket,
    vmms: Vec<BackendId>,
    at: Instant,
}

#[derive(Debug)]
struct Book {
    ipam: Ipam,
    stock: SlotStock<Slot>,
    held: AHashMap<SandboxId, Held>,
    /// Admissions whose retirement was queued and no worker confirmed yet.
    unconfirmed: AHashSet<(u64, u32)>,
    /// Released slots waiting for their admission's confirmation.
    awaiting: AHashMap<(u64, u32), ReleaseTicket>,
    /// Released slots waiting for the exit of the VMMs that hold their queue, by the sandbox and
    /// run that held them.
    exiting: AHashMap<(SandboxId, u64), Exiting>,
    /// An allocation found the pools spent while generations waited for the sweep.
    pool_spent: bool,
    /// Ready slots lent to pooled VMM processes born holding their queues, by token: beside
    /// the stock, until a run takes one or its process gives it back unused.
    pooled: AHashMap<u64, Slot>,
    next_token: u64,
    /// TAPs of the node in the hub that no slot of the takeover accounts for, waiting for their
    /// paced destruction: what a killed process stocked.
    strays: VecDeque<IfName>,
}

/// What the book is built from.
#[derive(Clone, Debug)]
pub struct SlotSettings {
    /// The MTU of every TAP.
    pub mtu: u32,
    /// The stock's settings.
    pub stock: StockSettings,
    /// The digest of the build plan: a recorded slot of another plan is destroyed.
    pub plan: String,
    /// Where the record of a stopped process's slots is kept.
    pub record: PathBuf,
}

/// One slot of the record.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SlotRecord {
    name: String,
    tap: String,
    zone: u16,
    subnet: u32,
    /// The sandbox and run that held it, for a slot that was not stocked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    held_by: Option<(String, u64)>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StockRecord {
    schema: u32,
    plan: String,
    slots: Vec<SlotRecord>,
}

/// What a takeover found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TakenOver {
    /// Slots stocked again.
    pub stocked: usize,
    /// Slots held again by their sandbox's run.
    pub held: usize,
    /// Slots queued for destruction.
    pub doomed: usize,
    /// Records refused (a generation held twice, a TAP that is gone).
    pub refused: usize,
    /// TAPs no slot accounts for, queued for destruction.
    pub strays: usize,
    /// The elements of every slot kept, which the hub's seal builds.
    pub elements: Vec<SlotElements>,
}

/// The slot stock of a node over its kernel.
pub struct SlotBook {
    names: HostNames,
    tables: HubTables,
    kernel: std::sync::Arc<dyn HubKernel>,
    settings: SlotSettings,
    /// The starts that run: what the stock makes way for.
    starts: std::sync::Arc<agentrun_net::RunningStarts>,
    book: Mutex<Book>,
    /// A slot was stocked: claims that wait look again.
    stocked: Condvar,
}

impl std::fmt::Debug for SlotBook {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let book = self.book.lock();
        f.debug_struct("SlotBook")
            .field("ready", &book.stock.ready())
            .field("held", &book.held.len())
            .finish_non_exhaustive()
    }
}

fn failed(reason: impl Into<String>) -> BoxError {
    BoxError::new(crate::DaemonError::refused(reason))
}

impl SlotBook {
    /// The book of `ipam`'s generations over `kernel`.
    pub fn new(
        names: HostNames,
        tables: HubTables,
        kernel: std::sync::Arc<dyn HubKernel>,
        ipam: Ipam,
        settings: SlotSettings,
    ) -> Result<SlotBook, BoxError> {
        let stock = SlotStock::new(settings.stock).map_err(BoxError::new)?;
        Ok(SlotBook {
            names,
            tables,
            kernel,
            settings,
            starts: stock.starts(),
            book: Mutex::new(Book {
                ipam,
                stock,
                held: AHashMap::new(),
                unconfirmed: AHashSet::new(),
                awaiting: AHashMap::new(),
                exiting: AHashMap::new(),
                pool_spent: false,
                pooled: AHashMap::new(),
                next_token: 1,
                strays: VecDeque::new(),
            }),
            stocked: Condvar::new(),
        })
    }

    /// Ready slots.
    pub fn ready(&self) -> usize {
        self.book.lock().stock.ready()
    }

    /// Slots runs hold.
    pub fn held(&self) -> usize {
        self.book.lock().held.len()
    }

    /// Released slots not ready yet, and slots waiting for destruction.
    pub fn returning(&self) -> (usize, usize) {
        let book = self.book.lock();
        (book.stock.released(), book.stock.doomed())
    }

    /// Released slots waiting for the exit of a VMM that holds their queue.
    pub fn exiting(&self) -> usize {
        self.book.lock().exiting.len()
    }

    /// Generations waiting for the sweep.
    pub fn sweeping(&self) -> usize {
        self.book.lock().ipam.waiting_for_sweep()
    }

    /// What waits apart from the sweep's queue, for an object the kernel did not delete.
    pub fn set_apart(&self) -> usize {
        self.book.lock().ipam.set_apart()
    }

    /// The generation `sandbox`'s run holds, where it holds a slot.
    pub fn claimed(&self, sandbox: &SandboxId) -> Option<(u64, Claimed)> {
        self.book.lock().held.get(sandbox).map(|held| {
            (
                held.run,
                Claimed {
                    tap: held.slot.tap.clone(),
                    generation: held.slot.generation,
                },
            )
        })
    }

    /// The slot run `run` of `sandbox` holds, as the store keeps it with the run's admission.
    pub fn held_slot(&self, sandbox: &SandboxId, run: u64) -> Option<HeldSlot> {
        let book = self.book.lock();
        let slot = &book.held.get(sandbox).filter(|held| held.run == run)?.slot;
        Some(HeldSlot {
            name: slot.name.clone(),
            tap: slot.tap.as_str().to_owned(),
            zone: slot.generation.zone.get(),
            subnet: slot.generation.subnet,
            plan: self.settings.plan.clone(),
        })
    }

    /// The sandboxes whose runs hold a slot, each with its run.
    pub fn holders(&self) -> Vec<(SandboxId, u64)> {
        let book = self.book.lock();
        let held = book.held.iter();
        held.map(|(sandbox, held)| (*sandbox, held.run)).collect()
    }

    /// The sandboxes whose runs hold one of these TAPs or a generation of one of these zones.
    pub fn holders_of(&self, taps: &[String], zones: &[u16]) -> Vec<SandboxId> {
        let book = self.book.lock();
        let named = |held: &&Held| {
            zones.contains(&held.slot.generation.zone.get())
                || taps.iter().any(|tap| tap == held.slot.tap.as_str())
        };
        book.held
            .iter()
            .filter(|(_, held)| named(held))
            .map(|(sandbox, _)| *sandbox)
            .collect()
    }

    /// Keeps the slot of `sandbox`'s run with its held VM, or (`kept` false) no longer.
    pub fn keep(&self, sandbox: &SandboxId, kept: bool) {
        if let Some(held) = self.book.lock().held.get_mut(sandbox) {
            held.kept = kept;
        }
    }

    /// Whether the slot of `sandbox`'s run is kept with its held VM.
    pub fn keeps(&self, sandbox: &SandboxId) -> bool {
        self.kept_run(sandbox).is_some()
    }

    /// The run of `sandbox` whose slot is kept with its held VM, where one is.
    pub fn kept_run(&self, sandbox: &SandboxId) -> Option<u64> {
        let book = self.book.lock();
        let held = book.held.get(sandbox).filter(|held| held.kept)?;
        Some(held.run)
    }

    /// Holds `queue`, a copy of its slot's queue taken back from an adopted VMM of run `run` of
    /// `sandbox`, where the run's slot holds none: the VMM's exit then detaches nothing, and the
    /// slot's recycle attaches nothing. Answers whether it was kept.
    pub fn take_back(
        &self,
        sandbox: &SandboxId,
        run: u64,
        queue: std::os::fd::OwnedFd,
    ) -> Result<bool, BoxError> {
        let book = self.book.lock();
        match book.held.get(sandbox) {
            Some(held) if held.run == run => held.slot.queue.take_back(queue),
            _ => Ok(false),
        }
    }

    /// A copy of the TAP queue of the slot `sandbox`'s run holds, for its VMM.
    pub fn lend(&self, sandbox: &SandboxId) -> Option<Result<std::os::fd::OwnedFd, BoxError>> {
        self.book
            .lock()
            .held
            .get(sandbox)
            .map(|held| held.slot.queue.lend())
    }

    /// A generation, or why there is none.
    fn allocate(&self) -> Result<SlotGeneration, BoxError> {
        let mut book = self.book.lock();
        match book.ipam.allocate(Instant::now()) {
            Ok(generation) => Ok(generation),
            Err(error) => {
                book.pool_spent = book.ipam.waiting_for_sweep() > 0;
                Err(BoxError::new(error))
            }
        }
    }

    fn retire(&self, generation: SlotGeneration) {
        self.book.lock().ipam.retire(generation, Instant::now());
    }

    /// Builds one slot named `name` over a new generation: its TAP, then its elements in one
    /// transaction. A failed step removes what it made and retires the generation.
    fn build(&self, name: String, tap: IfName) -> Result<Slot, BoxError> {
        let generation = self.allocate()?;
        let queue = match self.kernel.make_tap(&tap, self.settings.mtu) {
            Ok(queue) => queue,
            Err(error) => {
                self.retire(generation);
                return Err(error);
            }
        };
        let slot = Slot {
            name,
            tap,
            generation,
            queue,
        };
        if let Err(error) = self
            .kernel
            .hub(&self.tables.build(&slot.elements()), "a slot's build")
        {
            self.destroy(slot);
            return Err(error);
        }
        Ok(slot)
    }

    /// A stocked slot's build, under a fresh stock name.
    fn build_stocked(&self) -> Result<Slot, BoxError> {
        let name = Uuid::now_v7().to_string();
        let tap = self.names.stock_tap(&name);
        self.build(name, tap)
    }

    /// Destroys a slot: its elements in one transaction, then its TAP; its generation goes to
    /// the sweep, which deletes whatever of it a failed step left.
    fn destroy(&self, slot: Slot) {
        if let Err(error) = self.kernel.hub(
            &self.tables.destroy_slot(&slot.elements()),
            "a slot's destroy",
        ) {
            tracing::warn!(tap = %slot.tap, %error, "a slot's elements were not removed");
        }
        let generation = slot.generation;
        if let Err(error) = slot.queue.destroy() {
            tracing::warn!(tap = %slot.tap, %error, "a slot's TAP was not removed");
        }
        self.retire(generation);
    }

    /// Recycles a ready released slot into a new generation: one transaction moves its TAP's
    /// keys and builds the new generation's elements, then the queue is drained and reset. A
    /// failed step destroys the slot and retires both generations.
    fn recycle(&self, mut slot: Slot) {
        let next = match self.allocate() {
            Ok(next) => next,
            Err(error) => {
                tracing::debug!(%error, "no generation to recycle a slot into");
                self.book.lock().stock.recycle_failed();
                self.destroy(slot);
                return;
            }
        };
        let moved = self
            .kernel
            .hub(
                &self.tables.regenerate(&slot.elements(), &next),
                "a slot's recycle",
            )
            .and_then(|()| slot.queue.reset());
        match moved {
            Ok(()) => {
                let old = std::mem::replace(&mut slot.generation, next);
                let mut book = self.book.lock();
                book.ipam.retire(old, Instant::now());
                book.stock.recycled(slot);
                drop(book);
                self.stocked.notify_all();
            }
            Err(error) => {
                tracing::warn!(tap = %slot.tap, %error, "a slot's recycle failed: it is destroyed");
                {
                    let mut book = self.book.lock();
                    book.stock.recycle_failed();
                    book.ipam.retire(next, Instant::now());
                }
                self.destroy(slot);
            }
        }
    }

    /// One refill worker's step: the stock's next work, carried out. Answers how long the
    /// worker waits before its next step.
    pub fn work_once(&self) -> Duration {
        let work = {
            let mut book = self.book.lock();
            let now = Instant::now();
            let Book { exiting, stock, .. } = &mut *book;
            // A release whose VMM's exit, or whose admission's retirement, was not told in time
            // is destroyed by the stock meanwhile.
            exiting.retain(|_, entry| {
                now.saturating_duration_since(entry.at) < agentrun_net::RELEASE_READY
            });
            stock.next_work(now)
        };
        match work {
            Work::Build => {
                let started = Instant::now();
                match self.build_stocked() {
                    Ok(slot) => {
                        let now = Instant::now();
                        self.book.lock().stock.built(
                            slot,
                            now.saturating_duration_since(started),
                            now,
                        );
                        self.stocked.notify_all();
                        Duration::ZERO
                    }
                    Err(error) => {
                        tracing::warn!(%error, "a slot's build failed");
                        self.book.lock().stock.build_failed();
                        BUILD_BACKOFF
                    }
                }
            }
            Work::Recycle(slot) => {
                self.recycle(slot);
                Duration::ZERO
            }
            Work::Destroy(slot) => {
                self.destroy(slot);
                Duration::ZERO
            }
            Work::Wait(wait) => match self.next_stray() {
                Some(tap) => {
                    self.destroy_stray(&tap);
                    Duration::ZERO
                }
                None => wait,
            },
        }
    }

    /// The next TAP no slot accounts for, where one may go now.
    fn next_stray(&self) -> Option<IfName> {
        let mut book = self.book.lock();
        if book.strays.is_empty() || !book.stock.may_destroy(Instant::now()) {
            return None;
        }
        book.strays.pop_front()
    }

    /// Destroys a TAP no slot accounts for: the hub's seal kept no element of it, and its
    /// generation is no longer known, so what it left in the conntrack tables went with the
    /// purge at start.
    fn destroy_stray(&self, tap: &IfName) {
        if let Err(error) = self.kernel.find_tap(tap).and_then(|found| found.destroy()) {
            tracing::warn!(%tap, %error, "a TAP no slot accounts for was not removed");
        }
    }

    /// The starts of VMs that run on the node: whoever starts one says so from its begin to its
    /// end, and the stock makes way for it.
    pub fn starts(&self) -> &agentrun_net::RunningStarts {
        &self.starts
    }

    /// Gives run `run` of `sandbox` a slot: the one it holds, a ready one at once, or the run's
    /// own built under an inline permit; with neither it waits for a refill until `deadline`.
    /// A slot of an earlier run of the sandbox is released first: its VMM is gone.
    pub fn claim(
        &self,
        sandbox: SandboxId,
        run: u64,
        deadline: Instant,
    ) -> Result<Claimed, BoxError> {
        let mut book = self.book.lock();
        if let Some(held) = book.held.get(&sandbox) {
            if held.run == run {
                return Ok(Claimed {
                    tap: held.slot.tap.clone(),
                    generation: held.slot.generation,
                });
            }
            if let Some(earlier) = book.held.remove(&sandbox) {
                Self::give_back(&mut book, sandbox, earlier, Instant::now());
            }
        }
        let slot = self.take_or_build(&mut book, sandbox, run, deadline)?;
        let claimed = Claimed {
            tap: slot.tap.clone(),
            generation: slot.generation,
        };
        book.held.insert(
            sandbox,
            Held {
                slot,
                run,
                admission: LastAdmission::None,
                vmms: Vec::new(),
                kept: false,
            },
        );
        Ok(claimed)
    }

    fn take_or_build(
        &self,
        book: &mut MutexGuard<'_, Book>,
        sandbox: SandboxId,
        run: u64,
        deadline: Instant,
    ) -> Result<Slot, BoxError> {
        // The first look takes, or raises the stock's target by one.
        let mut look = true;
        loop {
            if look || book.stock.ready() > 0 {
                look = false;
                if let Some(slot) = book.stock.take(Instant::now()) {
                    return Ok(slot);
                }
            }
            if book.stock.inline_permit() {
                let tap = self.names.sandbox_tap(&sandbox, run);
                let built =
                    MutexGuard::unlocked(book, || self.build(format!("{sandbox}/{run}"), tap));
                book.stock.inline_done();
                return built;
            }
            if Instant::now() >= deadline {
                return Err(failed(format!(
                    "no ready slot and no build permit for {sandbox} by its deadline"
                )));
            }
            self.stocked.wait_until(book, deadline);
        }
    }

    /// A ready slot for a pooled VMM process to be born holding: taken from the stock, moving
    /// no target of it, and kept aside under its token with a copy of its TAP queue lent.
    /// None where no slot is ready.
    pub fn take_for_pool(&self) -> Option<agentrun_vmm_driver::PooledSlot> {
        let mut book = self.book.lock();
        let slot = book.stock.take_for_pool()?;
        match slot.queue.lend() {
            Ok(queue) => {
                let token = book.next_token;
                book.next_token += 1;
                book.pooled.insert(token, slot);
                Some(agentrun_vmm_driver::PooledSlot { token, queue })
            }
            Err(error) => {
                // A queue that cannot be lent now is not stocked again: the next take would
                // find it as broken. A refill worker destroys it.
                tracing::warn!(tap = %slot.tap, %error, "a slot's queue was not lent to a pooled process: it is destroyed");
                book.stock.doom(slot);
                None
            }
        }
    }

    /// Slots lent to pooled processes.
    pub fn pooled(&self) -> usize {
        self.book.lock().pooled.len()
    }

    /// The pooled process that held the slot `token` ended with no VM and no run took the slot:
    /// no guest used it, so it is ready again as it was.
    pub fn pooled_returned(&self, token: u64) {
        let mut book = self.book.lock();
        if let Some(slot) = book.pooled.remove(&token) {
            book.stock.returned_unused(slot);
            drop(book);
            self.stocked.notify_all();
        }
    }

    /// Run `run` of `sandbox` takes the slot `token` its claimed pooled process was born
    /// holding, as its slot. Refused (none) where the run holds a slot already, or the token
    /// names no pooled slot: the start sends the process back, and the slot goes with it. A
    /// slot of an earlier run of the sandbox is released first: its VMM is gone.
    pub fn take_pooled(&self, sandbox: SandboxId, run: u64, token: u64) -> Option<Claimed> {
        let mut book = self.book.lock();
        if book.held.get(&sandbox).is_some_and(|held| held.run == run) {
            return None;
        }
        let slot = book.pooled.remove(&token)?;
        book.stock.taken_with_process(Instant::now());
        if let Some(earlier) = book.held.remove(&sandbox) {
            Self::give_back(&mut book, sandbox, earlier, Instant::now());
        }
        let claimed = Claimed {
            tap: slot.tap.clone(),
            generation: slot.generation,
        };
        book.held.insert(
            sandbox,
            Held {
                slot,
                run,
                admission: LastAdmission::None,
                vmms: Vec::new(),
                kept: false,
            },
        );
        Some(claimed)
    }

    /// The run of `sandbox` opened the admission `key` on its slot.
    pub fn opened(&self, sandbox: &SandboxId, key: (u64, u32)) {
        if let Some(held) = self.book.lock().held.get_mut(sandbox) {
            held.admission = LastAdmission::Key(key);
        }
    }

    /// The admission `key`'s retirement was queued for its egress worker.
    pub fn retiring(&self, key: (u64, u32)) {
        self.book.lock().unconfirmed.insert(key);
    }

    /// An egress worker confirmed the admission `key` is retired: a released slot that waited
    /// for it is ready.
    pub fn retired(&self, key: (u64, u32)) {
        let mut book = self.book.lock();
        book.unconfirmed.remove(&key);
        if let Some(ticket) = book.awaiting.remove(&key) {
            book.stock.retired(ticket);
        }
    }

    /// Releases the slot run `run` of `sandbox` holds, or one an earlier run left, once the run
    /// ended; answers the generation it served. A later run's slot stays its own: the claim of
    /// that run gave the earlier one back. The slot is ready once its admission is retired and
    /// every VMM that holds its queue exited: a killed VMM may still be exiting.
    pub fn release(&self, sandbox: &SandboxId, run: u64) -> Option<SlotGeneration> {
        let mut book = self.book.lock();
        if book.held.get(sandbox)?.run > run {
            return None;
        }
        let held = book.held.remove(sandbox)?;
        let generation = held.slot.generation;
        Self::give_back(&mut book, *sandbox, held, Instant::now());
        Some(generation)
    }

    /// The engine launched (or adopted) the VMM `backend` for run `run` of `sandbox`: it holds
    /// the queue of the slot the run holds, if any, until its exit is reported. A launch of
    /// another run, or of a sandbox that holds no slot (a VM with no network), is not counted.
    pub fn vmm_launched(&self, sandbox: &SandboxId, run: u64, backend: BackendId) {
        let mut book = self.book.lock();
        if let Some(held) = book.held.get_mut(sandbox)
            && held.run == run
            && !held.vmms.contains(&backend)
        {
            held.vmms.push(backend);
        }
    }

    /// The VMM `backend` of run `run` of `sandbox` exited: the run's slot, released or not,
    /// counts it gone. A released slot is ready once the last VMM that held its queue exited and
    /// its admission is retired. An exit of a VMM never counted changes nothing.
    pub fn vmm_exited(&self, sandbox: &SandboxId, run: u64, backend: BackendId) {
        let mut book = self.book.lock();
        let Book {
            held,
            exiting,
            stock,
            ..
        } = &mut *book;
        if let Some(held) = held.get_mut(sandbox)
            && held.run == run
        {
            held.vmms.retain(|vmm| *vmm != backend);
            return;
        }
        let key = (*sandbox, run);
        let Some(entry) = exiting.get_mut(&key) else {
            return;
        };
        entry.vmms.retain(|vmm| *vmm != backend);
        if entry.vmms.is_empty() {
            stock.exited(entry.ticket);
            exiting.remove(&key);
        }
    }

    fn give_back(book: &mut Book, sandbox: SandboxId, held: Held, now: Instant) {
        let ticket = book.stock.release(held.slot, now);
        if held.vmms.is_empty() {
            book.stock.exited(ticket);
        } else {
            let entry = Exiting {
                ticket,
                vmms: held.vmms,
                at: now,
            };
            // A run holds one slot, released once: an entry of the same run found here is a
            // stale one. It is dropped without its exit, so the stock destroys its slot at the
            // release bound rather than recycle a queue a VMM may still hold.
            book.exiting.insert((sandbox, held.run), entry);
        }
        match held.admission {
            LastAdmission::Key(key) if book.unconfirmed.contains(&key) => {
                book.awaiting.insert(key, ticket);
            }
            LastAdmission::Key(_) | LastAdmission::None => book.stock.retired(ticket),
            // Nobody can say that it is over: the stock destroys the slot at the release bound.
            LastAdmission::Unknown => {}
        }
    }

    /// The generations a sweep pass takes now, where one is due; they stay held until
    /// [`SlotBook::pass_ended`].
    pub fn sweep_due(&self) -> Option<Vec<SlotGeneration>> {
        let mut book = self.book.lock();
        if !book.ipam.sweep_due(Instant::now(), book.pool_spent) {
            return None;
        }
        book.pool_spent = false;
        Some(book.ipam.sweep_batch(SWEEP_MOST))
    }

    /// A pass over the generations of [`SlotBook::sweep_due`] ended: the IPAM gives out again
    /// what is done (the addresses after the reuse delay), sets apart what failed alone, and
    /// keeps the rest for the next pass.
    pub fn pass_ended(&self, pass: &Halved<SlotGeneration>) {
        self.book.lock().ipam.pass_ended(pass, Instant::now());
    }

    /// The pass over what was set apart, where one is due.
    pub fn apart_pass(&self) -> Option<SweepPass> {
        self.book.lock().ipam.apart_pass(Instant::now())
    }

    /// The pass of [`SlotBook::apart_pass`] ended: what `kept` names stays apart. Answers how
    /// much is given out again.
    pub fn apart_ended(&self, kept: &BTreeSet<Remnant>) -> usize {
        self.book.lock().ipam.apart_ended(kept, Instant::now())
    }

    /// Holds back what the objects the purge at start could not delete belong to. Answers how
    /// much.
    pub fn hold_back(&self, refused: &[Refusal]) -> usize {
        let mut book = self.book.lock();
        let now = Instant::now();
        refused
            .iter()
            .filter(|refusal| book.ipam.hold_back(refusal.remnant, now))
            .count()
    }

    /// Records the pools and the stock in the process's metrics.
    pub fn observe(&self) {
        let book = self.book.lock();
        let uplink = book.ipam.uplink();
        agentrun_net::NET_METRICS.ipam(
            book.ipam.counts(),
            (uplink.v4.is_some(), uplink.v6.is_some()),
        );
        agentrun_net::NET_METRICS.stock(&book.stock);
    }

    /// The stop: every slot the process holds stays in the hub and is recorded, stocked or held
    /// by its run, so the next process takes them over. Answers the slots recorded.
    pub fn record(&self) -> Result<usize, BoxError> {
        let mut book = self.book.lock();
        let now = Instant::now();
        let mut slots = Vec::new();
        let record = |slot: &Slot, held_by: Option<(String, u64)>| SlotRecord {
            name: slot.name.clone(),
            tap: slot.tap.as_str().to_owned(),
            zone: slot.generation.zone.get(),
            subnet: slot.generation.subnet,
            held_by,
        };
        for (sandbox, held) in book.held.drain() {
            slots.push(record(&held.slot, Some((sandbox.to_string(), held.run))));
        }
        // A pooled process's slot no run took is recorded as stocked: the stop ends the VMM
        // stock next, and no guest used it.
        let pooled: Vec<Slot> = book.pooled.drain().map(|(_, slot)| slot).collect();
        for slot in &pooled {
            slots.push(record(slot, None));
        }
        while book.stock.ready() > 0 {
            let Some(slot) = book.stock.take(now) else {
                break;
            };
            slots.push(record(&slot, None));
        }
        let count = slots.len();
        let bytes = serde_json::to_vec(&StockRecord {
            schema: RECORD_SCHEMA,
            plan: self.settings.plan.clone(),
            slots,
        })
        .map_err(|error| failed(format!("the slot record does not encode: {error}")))?;
        let path = &self.settings.record;
        let staged = path.with_extension("json.tmp");
        std::fs::write(&staged, bytes)
            .and_then(|()| std::fs::rename(&staged, path))
            .map_err(|error| {
                BoxError::new(crate::DaemonError::io(
                    "record the slot stock in",
                    path,
                    error,
                ))
            })?;
        Ok(count)
    }

    /// The start's takeover of the slots an earlier process left: those it recorded as it
    /// stopped, or, where it was killed and recorded none, those the `standing` runs hold by the
    /// store; that process's stock is then reclaimed with every TAP nothing accounts for. The
    /// record is read once and removed; each slot's generation is held again before its TAP is
    /// attached (a stocked slot's) or found by its name (a held slot's, which takes back the
    /// queue its adopted VMM holds, or is attached at its first need where it takes none back);
    /// a slot of this plan is stocked again (up to the high watermark) or held again by its run,
    /// and every other, a held slot no run takes again among them, is queued for destruction.
    pub fn take_over(&self, standing: &[StandingSlot]) -> TakenOver {
        let record = self
            .recorded()
            .unwrap_or_else(|| self.standing_record(standing));
        let mut taken = TakenOver::default();
        let mut accounted = AHashSet::new();
        for (entry, same_plan) in record {
            let Some((tap, generation)) = self.hold_again(&entry) else {
                taken.refused += 1;
                continue;
            };
            // One TAP serves one slot: a second record of it is not another.
            if accounted.contains(&tap) {
                tracing::warn!(%tap, "a slot is recorded twice");
                self.retire(generation);
                taken.refused += 1;
                continue;
            }
            // A held slot's TAP is found by its name with nothing attached: a VMM that outlived
            // the stop may still hold its one queue. A stocked slot's queue closed with the
            // stopping process, so it is attached to again.
            let held = entry.held_by.is_some();
            let found = if held {
                self.kernel.find_tap(&tap)
            } else {
                self.kernel.attach_tap(&tap)
            };
            let queue = match found {
                Ok(queue) => queue,
                Err(error) => {
                    tracing::warn!(%tap, %error, "a recorded slot's TAP is not there");
                    self.retire(generation);
                    taken.refused += 1;
                    continue;
                }
            };
            let slot = Slot {
                name: entry.name.clone(),
                tap,
                generation,
                queue,
            };
            accounted.insert(slot.tap.clone());
            let mut book = self.book.lock();
            if !same_plan {
                book.stock.doom(slot);
                taken.doomed += 1;
                continue;
            }
            let elements = slot.elements();
            let held_by = entry
                .held_by
                .as_ref()
                .and_then(|(sandbox, run)| Some((SandboxId::parse(sandbox).ok()?, *run)));
            match held_by {
                Some((sandbox, run)) if !book.held.contains_key(&sandbox) => {
                    book.held.insert(
                        sandbox,
                        Held {
                            slot,
                            run,
                            admission: LastAdmission::Unknown,
                            vmms: Vec::new(),
                            kept: false,
                        },
                    );
                    taken.held += 1;
                    taken.elements.push(elements);
                }
                // A held slot no run takes again is destroyed, never stocked: a VMM may still
                // hold its queue.
                _ if held => {
                    book.stock.doom(slot);
                    taken.doomed += 1;
                }
                _ => {
                    if book.stock.adopt(slot) {
                        taken.stocked += 1;
                        taken.elements.push(elements);
                    } else {
                        taken.doomed += 1;
                    }
                }
            }
        }
        taken.strays = self.find_strays(&accounted);
        taken
    }

    /// Queues for destruction every TAP of the node in the hub that no slot in `accounted` has,
    /// and answers how many. A hub that lists no links leaves them for the next start.
    fn find_strays(&self, accounted: &AHashSet<IfName>) -> usize {
        let links = match self.kernel.links() {
            Ok(links) => links,
            Err(error) => {
                tracing::warn!(%error, "the hub's TAPs are not listed: one no slot accounts for stays");
                return 0;
            }
        };
        let strays: VecDeque<IfName> = links
            .into_iter()
            .filter(|link| self.names.is_tap(link.as_str()) && !accounted.contains(link))
            .collect();
        let count = strays.len();
        self.book.lock().strays = strays;
        count
    }

    /// The purge at start, over what the takeover holds, with the uplink's addresses, which no
    /// generation holds and the purge keeps. It is asked before any generation is given out: one
    /// given out later would be purged with the stale ones.
    pub fn purge(&self) -> (Purge, Vec<IpAddr>) {
        let book = self.book.lock();
        let uplink = book.ipam.uplink();
        let v4 = uplink.v4.into_iter().flat_map(|(root, hub)| [root, hub]);
        let v6 = uplink.v6.into_iter().flat_map(|(root, hub)| [root, hub]);
        let purge = Purge::new(
            book.ipam.held_zones().map(|zone| zone.get()),
            book.ipam.held_addresses(),
            book.ipam.pools().collect(),
        );
        (
            purge,
            v4.map(IpAddr::V4).chain(v6.map(IpAddr::V6)).collect(),
        )
    }

    /// The slots the stopped process recorded, each with whether this process builds by the
    /// same plan; none where no record is there. The record is removed.
    fn recorded(&self) -> Option<Vec<(SlotRecord, bool)>> {
        let path = &self.settings.record;
        let bytes = std::fs::read(path).ok()?;
        if let Err(error) = std::fs::remove_file(path) {
            tracing::warn!(%error, "the slot record was not removed");
        }
        match serde_json::from_slice::<StockRecord>(&bytes) {
            Ok(record) if record.schema == RECORD_SCHEMA => {
                let same_plan = record.plan == self.settings.plan;
                Some(
                    record
                        .slots
                        .into_iter()
                        .map(|slot| (slot, same_plan))
                        .collect(),
                )
            }
            Ok(_) | Err(_) => {
                tracing::warn!("the slot record is of another shape: its stock is not taken over");
                None
            }
        }
    }

    /// The slots of the `standing` runs, as a stop would have recorded them.
    fn standing_record(&self, standing: &[StandingSlot]) -> Vec<(SlotRecord, bool)> {
        standing
            .iter()
            .map(|run| {
                let slot = SlotRecord {
                    name: run.slot.name.clone(),
                    tap: run.slot.tap.clone(),
                    zone: run.slot.zone,
                    subnet: run.slot.subnet,
                    held_by: Some((run.sandbox.to_string(), run.generation)),
                };
                (slot, run.slot.plan == self.settings.plan)
            })
            .collect()
    }

    fn hold_again(&self, entry: &SlotRecord) -> Option<(IfName, SlotGeneration)> {
        if !self.names.is_tap(&entry.tap) {
            return None;
        }
        let tap = IfName::new(entry.tap.clone()).ok()?;
        let zone = Zone::new(entry.zone).ok()?;
        match self.book.lock().ipam.hold(zone, entry.subnet) {
            Ok(generation) => Some((tap, generation)),
            Err(error) => {
                tracing::warn!(%tap, %error, "a recorded slot's generation is not held again");
                None
            }
        }
    }

    /// Wakes every claim that waits, so it looks at the stock again.
    pub fn wake(&self) {
        self.stocked.notify_all();
    }
}

#[cfg(test)]
#[path = "slots.test.rs"]
mod tests;
