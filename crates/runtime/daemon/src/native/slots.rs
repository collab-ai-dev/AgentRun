//! The slot stock composed: the stock's decisions ([`SlotStock`]) carried out over the IPAM's
//! generations ([`Ipam`]), the hub's slot elements ([`HubTables`]) and the kernel
//! ([`HubKernel`]).
//!
//! One lock holds the book, and no call to the kernel is made under it. Whoever waits does so for
//! an event, on the condition of its kind: a claim for a slot or a permit, a worker for work, the
//! sweep for a pass that is due.
//!
//! - **Refill workers** ask the stock for their next work ([`SlotBook::work`]): build a slot (a
//!   generation, its TAP, one transaction of its elements), attach the queue of one an earlier
//!   process left, recycle a ready released slot into a new generation in one transaction, or
//!   destroy one (its elements, then its TAP); every generation a recycle or a destroy leaves goes
//!   to the sweep. A step that fails or panics costs its slot and nothing else.
//! - **A claim** ([`SlotBook::claim`]) gives a sandbox's run a ready slot at once; with none it
//!   builds the run's own slot under an inline permit, or waits for a refill until its
//!   deadline. A run keeps its slot until its release, which hands the slot back to the stock:
//!   it is ready for a recycle once every VMM lent its queue for the run has exited (as the
//!   engine reports) and an egress worker confirmed each of its admissions' retirement.
//! - **The sweep** takes the retired generations when a pass is due, and gives them back to
//!   the IPAM once the pass deleted what they left.
//! - **Restart**: at stop every slot the process holds stays in the hub and is recorded in
//!   `<system_dir>/slot-stock.json`; the next start reads the record once, removes it and holds
//!   each slot's generation again. It attaches nothing by itself: a held slot takes back a copy of
//!   the queue each adopted VMM holds, or attaches at its first need, and the refill workers
//!   attach the stocked ones beside the starts. A process that was killed recorded nothing: the
//!   slots of its running guests are taken over as the store names them with each run's admission
//!   ([`SlotBook::held_slot`]), and its stock is reclaimed.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Bound;
use std::panic::AssertUnwindSafe;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_error::{BoxError, ErrorExt as _};
use agentrun_identity::{BackendId, SandboxId, Uuid};
use agentrun_net::{
    Attaching, BuildTicket, Doom, Halved, HostNames, HubTables, IfName, Ipam, NET_METRICS,
    NetError, Purge, Refusal, ReleaseTicket, Retired, RunningStarts, SlotCounts, SlotElements,
    SlotGeneration, SlotStep, SlotStock, StepEnd, StockSettings, Stray, Supplied, SweepPass,
    TapSettings, Told, Work, Zone,
};
use agentrun_node::StandingSlot;
use agentrun_node::subsystems::{
    AddressState, HeldSlot, HeldSlotState, NetworkState, StockState, SweepPassState, SweepState,
    TakenSlots,
};
use ahash::AHashMap;
use parking_lot::{Condvar, Mutex, MutexGuard};
use serde::{Deserialize, Serialize};

use super::kernel::{HubKernel, SlotQueue};

/// The record of the slots a stopped process left in the hub.
pub const STOCK_RECORD: &str = "slot-stock.json";

/// The record's schema.
const RECORD_SCHEMA: u32 = 2;

/// The most generations one sweep pass takes.
pub const SWEEP_MOST: usize = 4_096;

/// How soon a claim whose own build failed tries another.
const OWN_BUILD_AGAIN: Duration = Duration::from_millis(100);

/// The errnos that no second try answers otherwise: a right this process has not.
const NOT_PERMITTED: [i32; 2] = [1, 13];

/// One slot: a TAP in the hub serving one generation.
#[derive(Debug)]
pub struct Slot {
    /// The name its TAP is hashed from: a stock name, or a create's own.
    name: String,
    tap: IfName,
    generation: SlotGeneration,
    queue: Arc<dyn SlotQueue>,
    /// The digest of the plan it was built by.
    plan: Arc<str>,
    /// Something of its generation may outlast its recycle or its destruction: see [`Retired`].
    dirty: bool,
}

impl Slot {
    fn elements(&self) -> SlotElements {
        SlotElements {
            tap: self.tap.clone(),
            index: self.queue.index(),
            generation: self.generation,
        }
    }

    fn claimed(&self) -> Claimed {
        Claimed {
            tap: self.tap.clone(),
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

/// An admission, by its epoch and mark.
type AdmissionMarkKey = (u64, u32);

/// A slot a sandbox's run holds.
#[derive(Debug)]
struct Held {
    slot: Slot,
    run: u64,
    /// The run's admissions whose retirement no worker confirmed yet: a socket of each may be open
    /// on the slot's generation.
    admissions: Vec<AdmissionMarkKey>,
    /// The run is an earlier process's, and nothing named its admission yet.
    is_unknown: bool,
    /// The VMMs that hold a copy of the slot's queue: each reported launched for the run (or
    /// adopted at a start) and not reported exited yet. A run has one or two.
    vmms: Vec<BackendId>,
    /// The run's VM is held stopped for a handoff: a row that pauses releases nothing.
    is_kept: bool,
}

/// A released slot, by its ticket in the stock: what it still waits for.
#[derive(Debug)]
struct Leaving {
    generation: SlotGeneration,
    admissions: Vec<AdmissionMarkKey>,
    is_unknown: bool,
    vmms: Vec<BackendId>,
}

/// Whose slot an unconfirmed admission is open on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Owner {
    Held(SandboxId),
    Leaving(ReleaseTicket),
}

/// A claim under way: two of one run make one slot, and a release of the run meanwhile takes it.
#[derive(Clone, Copy, Debug)]
struct Claiming {
    run: u64,
    number: u64,
}

#[derive(Debug)]
struct Book {
    ipam: Ipam,
    stock: SlotStock<Slot>,
    /// In their order, so that a page of them is read and no more.
    held: BTreeMap<SandboxId, Held>,
    claiming: AHashMap<SandboxId, Claiming>,
    next_claim: u64,
    /// Claims that wait for a slot or a permit.
    waiting: usize,
    /// Every admission a slot waits for, with that slot's holder.
    owners: AHashMap<AdmissionMarkKey, Owner>,
    leaving: AHashMap<ReleaseTicket, Leaving>,
    /// The released slot whose queue each VMM still holds.
    exiting: AHashMap<BackendId, ReleaseTicket>,
    /// An allocation found the pools spent while generations waited for the sweep.
    pool_spent: bool,
    /// Slots lent to pooled VMM processes born holding their queues, by token: beside the stock,
    /// until a run takes one or its process gives it back unused.
    pooled: AHashMap<u64, Slot>,
    next_token: u64,
    /// The one worker that sleeps with a limit, and until when: the others wait for an event.
    timed_worker: Option<Instant>,
    /// The node stops: no slot is given out, and the workers end.
    is_closed: bool,
    /// The addresses given out early that the metrics know of.
    early_told: u64,
    last_pass: Option<EndedPass>,
}

/// The last pass of the sweep over retired generations.
#[derive(Clone, Copy, Debug)]
struct EndedPass {
    at: Instant,
    took: Duration,
    /// The generations that it took, and those of them that it did not remove.
    taken: usize,
    left: usize,
}

/// What the book is built from.
#[derive(Clone, Debug)]
pub struct SlotSettings {
    /// What every TAP is made with.
    pub tap: TapSettings,
    /// The stock's settings.
    pub stock: StockSettings,
    /// The digest of the build plan: a slot of another plan serves the run that holds it, and no
    /// other after it.
    pub plan: String,
    /// Where the record of a stopped process's slots is kept.
    pub record: PathBuf,
}

/// What the next process does with a recorded slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum SlotState {
    /// Stocks it.
    Stocked,
    /// Holds it for the run it names.
    Held,
    /// Recycles it: nothing of the run that held it is left.
    Released,
    /// Destroys it.
    Doomed,
}

/// One slot of the record.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SlotRecord {
    name: String,
    tap: String,
    zone: u16,
    subnet: u32,
    plan: String,
    state: SlotState,
    /// The sandbox and run that hold it, of one held.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    held_by: Option<(String, u64)>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StockRecord {
    schema: u32,
    /// Where the pools go on: what they gave out last is given out again last.
    next_zone: u16,
    next_subnet: u32,
    slots: Vec<SlotRecord>,
}

/// What a takeover found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TakenOver {
    /// Slots stocked again.
    pub stocked: usize,
    /// Slots held again by their sandbox's run.
    pub held: usize,
    /// Slots to be recycled.
    pub released: usize,
    /// Slots queued for destruction.
    pub doomed: usize,
    /// Records refused (a generation held twice, a TAP that is gone).
    pub refused: usize,
    /// TAPs no slot accounts for, queued for destruction.
    pub strays: usize,
    /// The elements of every slot kept, which the hub's seal builds.
    pub elements: Vec<SlotElements>,
}

/// A step on a slot that did not succeed.
#[derive(Debug)]
struct Failure {
    end: StepEnd,
    error: BoxError,
}

impl Failure {
    /// Whether another try would end the same.
    fn is_final(&self) -> bool {
        let error = self.error.as_any().downcast_ref::<NetError>();
        match error {
            // Where generations come back, the step waits for one and did not fail.
            Some(NetError::PoolSpent { .. }) => self.end == StepEnd::Failed,
            Some(error) => error
                .os_error()
                .is_some_and(|errno| NOT_PERMITTED.contains(&errno)),
            None => false,
        }
    }
}

impl From<BoxError> for Failure {
    fn from(error: BoxError) -> Self {
        Failure {
            end: StepEnd::Failed,
            error,
        }
    }
}

/// Runs a step's work on the kernel. A panic of it is the step's failure, so that what the step
/// held is accounted for as after any other, and its thread goes on.
fn caught<T>(work: impl FnOnce() -> Result<T, BoxError>) -> Result<T, Failure> {
    match std::panic::catch_unwind(AssertUnwindSafe(work)) {
        Ok(done) => done.map_err(Failure::from),
        Err(_) => Err(Failure {
            end: StepEnd::Panicked,
            error: failed("a step on a slot panicked"),
        }),
    }
}

/// The slot stock of a node over its kernel.
pub struct SlotBook {
    names: HostNames,
    tables: HubTables,
    kernel: Arc<dyn HubKernel>,
    settings: SlotSettings,
    plan: Arc<str>,
    /// The starts that run: what the stock makes way for.
    starts: RunningStarts,
    book: Mutex<Book>,
    /// A slot was stocked or a permit came free: one claim that waits looks again.
    supplied: Condvar,
    /// A claim ended: another of the same run looks again.
    claimed: Condvar,
    /// The stock has work.
    work: Condvar,
    /// A pass over the retired generations may be due earlier than before.
    sweep: Condvar,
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

fn stopping() -> BoxError {
    failed("no slot is given out: the node is stopping")
}

impl Book {
    fn retire(&mut self, generation: SlotGeneration, dirty: bool) {
        self.ipam.retire(generation, dirty, Instant::now());
    }

    /// The slot of `held` goes back to the stock, with what it still waits for.
    fn give_back(&mut self, held: Held, plan: &str) {
        let Held {
            mut slot,
            admissions,
            is_unknown,
            vmms,
            ..
        } = held;
        if &*slot.plan != plan {
            slot.dirty |= !admissions.is_empty();
            for key in admissions {
                self.owners.remove(&key);
            }
            self.stock.doom(slot, Doom::OtherBuild);
            return;
        }
        // Nothing says that an admission nobody named is over: the stock destroys the slot at the
        // release bound.
        let is_retired = admissions.is_empty() && !is_unknown;
        let generation = slot.generation;
        let now = Instant::now();
        let ticket = self.stock.release(slot, is_retired, vmms.is_empty(), now);
        let Some(ticket) = ticket else {
            return;
        };
        for key in &admissions {
            self.owners.insert(*key, Owner::Leaving(ticket));
        }
        for vmm in &vmms {
            self.exiting.insert(*vmm, ticket);
        }
        self.leaving.insert(
            ticket,
            Leaving {
                generation,
                admissions,
                is_unknown,
                vmms,
            },
        );
    }

    /// Forgets what a released slot waited for, once it waits no more.
    fn left(&mut self, ticket: ReleaseTicket) {
        let Some(leaving) = self.leaving.remove(&ticket) else {
            return;
        };
        for key in leaving.admissions {
            self.owners.remove(&key);
        }
        for vmm in leaving.vmms {
            self.exiting.remove(&vmm);
        }
    }

    /// What the stock does next, and the end of the bookkeeping of what it gave up.
    fn next_work(&mut self, busy: bool) -> Work<Slot> {
        let work = self.stock.next_work(Instant::now(), busy);
        for ticket in self.stock.take_given_up() {
            self.left(ticket);
        }
        work
    }

    fn counts(&self) -> SlotCounts {
        SlotCounts {
            ready: self.stock.ready(),
            attaching: self.stock.attaching(),
            pooled: self.pooled.len(),
            held: self.held.len(),
            released: self.stock.released(),
            doomed: self.stock.doomed(),
            strays: self.stock.strays(),
            target: self.stock.target(),
            waiting: self.waiting,
        }
    }

    fn hold(&mut self, sandbox: SandboxId, run: u64, slot: Slot) -> Claimed {
        let claimed = slot.claimed();
        let held = Held {
            slot,
            run,
            admissions: Vec::new(),
            is_unknown: false,
            vmms: Vec::new(),
            is_kept: false,
        };
        self.held.insert(sandbox, held);
        claimed
    }
}

impl SlotBook {
    /// The book of `ipam`'s generations over `kernel`.
    pub fn new(
        names: HostNames,
        tables: HubTables,
        kernel: Arc<dyn HubKernel>,
        ipam: Ipam,
        settings: SlotSettings,
    ) -> Result<SlotBook, BoxError> {
        let stock = SlotStock::new(settings.stock).map_err(BoxError::new)?;
        Ok(SlotBook {
            names,
            tables,
            kernel,
            plan: settings.plan.as_str().into(),
            settings,
            starts: RunningStarts::default(),
            book: Mutex::new(Book {
                ipam,
                stock,
                held: BTreeMap::new(),
                claiming: AHashMap::new(),
                next_claim: 0,
                waiting: 0,
                owners: AHashMap::new(),
                leaving: AHashMap::new(),
                exiting: AHashMap::new(),
                pool_spent: false,
                pooled: AHashMap::new(),
                next_token: 1,
                timed_worker: None,
                is_closed: false,
                early_told: 0,
                last_pass: None,
            }),
            supplied: Condvar::new(),
            claimed: Condvar::new(),
            work: Condvar::new(),
            sweep: Condvar::new(),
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

    /// Where every slot is.
    pub fn counts(&self) -> SlotCounts {
        self.book.lock().counts()
    }

    /// What the book holds, for an operator.
    pub fn state(&self) -> NetworkState {
        let taken = |how| NET_METRICS.supplied(how);
        let book = self.book.lock();
        let (counts, addresses) = (book.counts(), book.ipam.counts());
        NetworkState {
            hub: self.names.hub(),
            uplink: self.names.uplink_root().to_string(),
            stock: StockState {
                target: counts.target,
                ready: counts.ready,
                building: book.stock.building() + book.stock.recycling(),
                attaching: counts.attaching,
                pooled: counts.pooled,
                held: counts.held,
                released: counts.released,
                doomed: counts.doomed,
                strays: counts.strays,
                waiting: counts.waiting,
            },
            taken: TakenSlots {
                ready: taken(Supplied::Ready),
                waited: taken(Supplied::Waited),
                built: taken(Supplied::Built),
                refused: taken(Supplied::Refused),
            },
            addresses: AddressState {
                in_use: addresses.live,
                sweeping: addresses.sweeping,
                cooling: addresses.cooling,
                free: addresses.free,
            },
            sweep: SweepState {
                waiting: book.ipam.waiting_for_sweep(),
                oldest_secs: (book.ipam.oldest_retired()).map(|since| since.elapsed().as_secs()),
                apart: book.ipam.set_apart(),
                last: book.last_pass.map(|pass| SweepPassState {
                    ended_secs_ago: pass.at.elapsed().as_secs(),
                    took_ms: u64::try_from(pass.took.as_millis()).unwrap_or(u64::MAX),
                    taken: pass.taken,
                    left: pass.left,
                }),
            },
        }
    }

    /// The slots that runs hold, of the `most` sandboxes that come after `after`.
    pub fn held_page(&self, after: Option<SandboxId>, most: usize) -> Vec<HeldSlotState> {
        let from = after.map_or(Bound::Unbounded, Bound::Excluded);
        let book = self.book.lock();
        let held = book.held.range((from, Bound::Unbounded)).take(most);
        held.map(|(sandbox, held)| HeldSlotState {
            sandbox: *sandbox,
            run: held.run,
            tap: held.slot.tap.to_string(),
            zone: held.slot.generation.zone.get(),
            subnet: held.slot.generation.subnet,
            admissions: held.admissions.len(),
            vmms: held.vmms.len(),
        })
        .collect()
    }

    /// Generations waiting for the sweep.
    pub fn sweeping(&self) -> usize {
        self.book.lock().ipam.waiting_for_sweep()
    }

    /// What waits apart from the sweep's queue, for an object the kernel did not delete.
    pub fn set_apart(&self) -> usize {
        self.book.lock().ipam.set_apart()
    }

    /// The slot run `run` of `sandbox` holds. A run whose VM runs is never given another: its VMM
    /// was born with the queue of this one.
    pub fn held_claim(&self, sandbox: &SandboxId, run: u64) -> Result<Claimed, BoxError> {
        match self.claimed(sandbox) {
            Some((holds, claimed)) if holds == run => Ok(claimed),
            _ => Err(failed(format!(
                "run {run} of {sandbox} holds no network slot"
            ))),
        }
    }

    /// The generation the admission `key` of `sandbox` is open on: of the slot it was opened on,
    /// held or released. One an earlier process opened is on the slot the sandbox's run holds,
    /// as is one that is retired already, where nothing else is open there.
    pub fn generation_of(
        &self,
        sandbox: &SandboxId,
        key: AdmissionMarkKey,
    ) -> Option<SlotGeneration> {
        let book = self.book.lock();
        let held = match book.owners.get(&key) {
            Some(Owner::Leaving(ticket)) => {
                return book.leaving.get(ticket).map(|leaving| leaving.generation);
            }
            Some(Owner::Held(holder)) => book.held.get(holder),
            None => (book.held.get(sandbox)).filter(|held| held.admissions.is_empty()),
        };
        held.map(|held| held.slot.generation)
    }

    /// The generation `sandbox`'s run holds, where it holds a slot.
    pub fn claimed(&self, sandbox: &SandboxId) -> Option<(u64, Claimed)> {
        let book = self.book.lock();
        let held = book.held.get(sandbox)?;
        Some((held.run, held.slot.claimed()))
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
            plan: slot.plan.to_string(),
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
            held.is_kept = kept;
        }
    }

    /// Whether the slot of `sandbox`'s run is kept with its held VM.
    pub fn keeps(&self, sandbox: &SandboxId) -> bool {
        self.kept_run(sandbox).is_some()
    }

    /// The run of `sandbox` whose slot is kept with its held VM, where one is.
    pub fn kept_run(&self, sandbox: &SandboxId) -> Option<u64> {
        let book = self.book.lock();
        let held = book.held.get(sandbox).filter(|held| held.is_kept)?;
        Some(held.run)
    }

    /// The queue of the slot `sandbox`'s run holds, to be asked without the book's lock.
    fn queue_of(&self, sandbox: &SandboxId, run: Option<u64>) -> Option<Arc<dyn SlotQueue>> {
        let book = self.book.lock();
        let held = book.held.get(sandbox)?;
        run.is_none_or(|run| held.run == run)
            .then(|| Arc::clone(&held.slot.queue))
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
        match self.queue_of(sandbox, Some(run)) {
            Some(own) => own.take_back(queue),
            None => Ok(false),
        }
    }

    /// A copy of the TAP queue of the slot `sandbox`'s run holds, for its VMM.
    pub fn lend(&self, sandbox: &SandboxId) -> Option<Result<std::os::fd::OwnedFd, BoxError>> {
        Some(self.queue_of(sandbox, None)?.lend())
    }

    /// The generation of `sandbox`'s slot leaves something that its recycle does not remove: the
    /// evidence of a live update.
    pub fn mark_dirty(&self, sandbox: &SandboxId) {
        if let Some(held) = self.book.lock().held.get_mut(sandbox) {
            held.slot.dirty = true;
        }
    }

    /// The starts of VMs that run on the node: whoever starts one says so from its begin to its
    /// end, and the stock makes way for it.
    pub fn starts(&self) -> &RunningStarts {
        &self.starts
    }

    // The conditions: each is signalled under the lock by whoever makes it true.

    /// Wakes a worker where the stock has work.
    fn wake_worker(&self, book: &Book) {
        if book.stock.has_more() {
            self.work.notify_one();
        }
    }

    /// Wakes a claim where one waits and could go on: each wakes the next, so a slot that comes
    /// back wakes one of them and not all.
    fn wake_claim(&self, book: &Book) {
        if book.waiting > 0 && (book.stock.ready() > 0 || book.stock.may_build_inline()) {
            self.supplied.notify_one();
        }
    }

    /// Wakes the sweep where its next pass may be earlier than it knows.
    fn wake_sweep(&self, book: &Book) {
        let waiting = book.ipam.waiting_for_sweep();
        if waiting == 1 || book.ipam.sweep_due(Instant::now(), book.pool_spent) {
            self.sweep.notify_one();
        }
    }

    fn retire(&self, book: &mut Book, generation: SlotGeneration, dirty: bool) {
        book.retire(generation, dirty);
        self.wake_sweep(book);
    }

    /// A generation, or why there is none now.
    fn allocate(&self) -> Result<SlotGeneration, Failure> {
        let mut book = self.book.lock();
        let allocated = book.ipam.allocate(Instant::now());
        allocated.map_err(|error| {
            book.pool_spent = book.ipam.waiting_for_sweep() > 0;
            self.wake_sweep(&book);
            let end = if book.ipam.comes_back() {
                StepEnd::Waits
            } else {
                StepEnd::Failed
            };
            Failure {
                end,
                error: BoxError::new(error),
            }
        })
    }

    /// Builds one slot named `name` over a new generation: its TAP, then its elements in one
    /// transaction. What a failed step made is queued for destruction.
    fn build(&self, name: String, tap: IfName) -> Result<Slot, Failure> {
        let generation = self.allocate()?;
        let queue = match caught(|| self.kernel.make_tap(&tap, self.settings.tap)) {
            Ok(queue) => queue,
            Err(failure) => {
                let mut book = self.book.lock();
                if failure.end == StepEnd::Panicked {
                    book.stock.stray(tap, Instant::now());
                }
                self.retire(&mut book, generation, false);
                self.wake_worker(&book);
                return Err(failure);
            }
        };
        let mut slot = Slot {
            name,
            tap,
            generation,
            queue,
            plan: Arc::clone(&self.plan),
            dirty: false,
        };
        let elements = self.tables.build(&slot.elements());
        if let Err(failure) = caught(|| self.kernel.hub(&elements, "a slot's build")) {
            slot.dirty = true;
            let mut book = self.book.lock();
            book.stock.doom(slot, Doom::NotBuilt);
            self.wake_worker(&book);
            return Err(failure);
        }
        Ok(slot)
    }

    /// Destroys a slot: its elements in one transaction, then its TAP. What of its generation a
    /// failed step left goes with the sweep, and a TAP that stays is removed later.
    fn destroy(&self, slot: &Slot) -> StepEnd {
        let elements = self.tables.destroy_slot(&slot.elements());
        let unkeyed = caught(|| self.kernel.hub(&elements, "a slot's destroy"));
        let removed = caught(|| slot.queue.destroy());
        let mut book = self.book.lock();
        self.retire(&mut book, slot.generation, slot.dirty || unkeyed.is_err());
        if removed.is_err() {
            book.stock.stray(slot.tap.clone(), Instant::now());
        }
        drop(book);
        let mut end = StepEnd::Done;
        for (failure, what) in [
            (unkeyed.err(), "a slot's elements were not removed"),
            (removed.err(), "a slot's TAP was not removed"),
        ] {
            if let Some(failure) = failure {
                tracing::warn!(tap = %slot.tap, error = %failure.error, "{what}");
                end = failure.end;
            }
        }
        end
    }

    /// Recycles a ready released slot into a new generation: one transaction moves its TAP's
    /// keys and builds the new generation's elements, then the queue is drained and reset. A
    /// failed step dooms the slot, and either generation may have elements left. With no
    /// generation to give now, the slot waits for one that comes back.
    fn recycle(&self, mut slot: Slot) -> StepEnd {
        let next = match self.allocate() {
            Ok(next) => next,
            Err(failure) => {
                let mut book = self.book.lock();
                if failure.end == StepEnd::Waits {
                    book.stock.recycle_waits(slot, Instant::now());
                } else {
                    tracing::warn!(tap = %slot.tap, error = %failure.error, "a slot is not recycled: it is destroyed");
                    book.stock.recycle_failed(slot);
                }
                self.wake_worker(&book);
                return failure.end;
            }
        };
        let moves = self.tables.regenerate(&slot.elements(), &next);
        let moved = caught(|| {
            self.kernel.hub(&moves, "a slot's recycle")?;
            slot.queue.reset()
        });
        let mut book = self.book.lock();
        match moved {
            Ok(()) => {
                let old = std::mem::replace(&mut slot.generation, next);
                let dirty = std::mem::replace(&mut slot.dirty, false);
                self.retire(&mut book, old, dirty);
                book.stock.recycled(slot, Instant::now());
                self.wake_claim(&book);
                StepEnd::Done
            }
            Err(failure) => {
                tracing::warn!(tap = %slot.tap, error = %failure.error, "a slot's recycle failed: it is destroyed");
                self.retire(&mut book, next, true);
                slot.dirty = true;
                book.stock.recycle_failed(slot);
                self.wake_worker(&book);
                failure.end
            }
        }
    }

    /// Attaches the queue of a slot an earlier process stocked.
    fn attach(&self, attaching: Attaching<Slot>, ticket: BuildTicket) -> StepEnd {
        let begun = Instant::now();
        let attached = caught(|| attaching.slot.queue.attach());
        let now = Instant::now();
        let mut book = self.book.lock();
        let end = match attached {
            Ok(true) => {
                book.stock
                    .attached(ticket, attaching.slot, now - begun, now);
                self.wake_claim(&book);
                return StepEnd::Done;
            }
            Ok(false) => {
                tracing::debug!(tap = %attaching.slot.tap, "another process holds a stocked slot's queue");
                book.stock.attach_failed(ticket, attaching, true, now);
                StepEnd::Waits
            }
            Err(failure) => {
                tracing::warn!(tap = %attaching.slot.tap, error = %failure.error, "a stocked slot's queue was not attached: it is destroyed");
                book.stock.attach_failed(ticket, attaching, false, now);
                failure.end
            }
        };
        self.wake_worker(&book);
        end
    }

    /// A refill's build, under a fresh stock name.
    fn build_stocked(&self, ticket: BuildTicket) -> StepEnd {
        let begun = Instant::now();
        let name = Uuid::now_v7().to_string();
        let tap = self.names.stock_tap(&name);
        let built = self.build(name, tap);
        let now = Instant::now();
        let mut book = self.book.lock();
        match built {
            Ok(slot) => {
                let ended = book.stock.built(ticket, slot, now - begun, now);
                self.wake_claim(&book);
                drop(book);
                if let Some(Told { failures, since }) = ended {
                    tracing::info!(failures, ?since, "slots are built again");
                }
                StepEnd::Done
            }
            Err(failure) if failure.end == StepEnd::Waits => {
                book.stock.build_waits(ticket, now);
                StepEnd::Waits
            }
            Err(Failure { end, error }) => {
                let told = book.stock.build_failed(ticket, now);
                self.wake_worker(&book);
                drop(book);
                if let Some(Told { failures, since }) = told {
                    tracing::warn!(%error, failures, ?since, "a slot's build failed");
                }
                end
            }
        }
    }

    /// Removes a TAP no slot accounts for. No element names it by a generation in use: the hub's
    /// seal kept none, or the sweep of the slot it belonged to removes them.
    fn remove(&self, stray: Stray) -> StepEnd {
        let removed = caught(|| self.kernel.remove_tap(&stray.tap));
        let Err(failure) = removed else {
            return StepEnd::Done;
        };
        tracing::warn!(tap = %stray.tap, error = %failure.error, "a TAP no slot accounts for was not removed: it is tried again");
        let mut book = self.book.lock();
        book.stock.stray_stays(stray, Instant::now());
        failure.end
    }

    fn carry_out(&self, work: Work<Slot>) {
        let begun = Instant::now();
        let (step, end) = match work {
            Work::Idle(_) => return,
            Work::Build(ticket) => (SlotStep::Build, self.build_stocked(ticket)),
            Work::Attach(attaching, ticket) => (SlotStep::Attach, self.attach(attaching, ticket)),
            Work::Recycle(slot) => (SlotStep::Recycle, self.recycle(slot)),
            Work::Destroy(slot) => {
                let end = self.destroy(&slot);
                self.book.lock().stock.destroyed();
                (SlotStep::Destroy, end)
            }
            Work::Remove(stray) => {
                let end = self.remove(stray);
                self.book.lock().stock.destroyed();
                (SlotStep::Remove, end)
            }
        };
        NET_METRICS.slot_step(step, end, begun.elapsed());
    }

    /// One refill worker's step: the stock's next work, carried out. Answers how long the
    /// worker waits before its next step by time alone, zero where it did something.
    pub fn work_once(&self) -> Option<Duration> {
        let work = self.book.lock().next_work(self.starts.busy(Instant::now()));
        match work {
            Work::Idle(bound) => bound,
            work => {
                self.carry_out(work);
                Some(Duration::ZERO)
            }
        }
    }

    /// One refill worker: the stock's work until [`SlotBook::close`]. With none it sleeps until an
    /// event brings some. Of the workers that sleep, one alone wakes for what time brings.
    pub fn work(&self) {
        let mut book = self.book.lock();
        while !book.is_closed {
            let busy = self.starts.busy(Instant::now());
            match book.next_work(busy) {
                Work::Idle(bound) => self.sleep(&mut book, bound),
                work => {
                    // Another does what is left, or minds the time while this one works.
                    if book.stock.has_more() || book.timed_worker.is_none() {
                        self.work.notify_one();
                    }
                    MutexGuard::unlocked(&mut book, || self.carry_out(work));
                }
            }
        }
    }

    fn sleep(&self, book: &mut MutexGuard<'_, Book>, bound: Option<Duration>) {
        let until = bound.map(|bound| Instant::now() + bound);
        let is_earliest = |until: &Instant| book.timed_worker.is_none_or(|other| *until < other);
        let Some(until) = until.filter(is_earliest) else {
            self.work.wait(book);
            return;
        };
        book.timed_worker = Some(until);
        self.work.wait_until(book, until);
        if book.timed_worker == Some(until) {
            book.timed_worker = None;
        }
    }

    /// Gives run `run` of `sandbox` a slot: the one it holds, a ready one at once, or the run's
    /// own built under an inline permit; with neither it waits for a refill until `deadline`.
    /// A slot of an earlier run of the sandbox is released first: its VMM is gone. Two claims of
    /// one run get one slot, and a run released while its claim waits gets none.
    pub fn claim(
        &self,
        sandbox: SandboxId,
        run: u64,
        deadline: Instant,
    ) -> Result<Claimed, BoxError> {
        let mut book = self.book.lock();
        loop {
            if book.is_closed {
                return Err(stopping());
            }
            let held = book.held.get(&sandbox);
            if let Some(held) = held.filter(|held| held.run == run) {
                return Ok(held.slot.claimed());
            }
            let claiming = book.claiming.get(&sandbox);
            let later = held
                .map(|held| held.run)
                .max(claiming.map(|claiming| claiming.run));
            if later.is_some_and(|later| later > run) {
                return Err(failed(format!(
                    "a later run of {sandbox} has the slot run {run} asks for"
                )));
            }
            if claiming.is_none_or(|claiming| claiming.run != run) {
                break;
            }
            if self.claimed.wait_until(&mut book, deadline).timed_out() {
                return Err(failed(format!(
                    "another claim of run {run} of {sandbox} still waits at this one's deadline"
                )));
            }
        }
        if let Some(earlier) = book.held.remove(&sandbox) {
            book.give_back(earlier, &self.plan);
            self.wake_worker(&book);
        }
        let number = book.next_claim;
        book.next_claim += 1;
        book.claiming.insert(sandbox, Claiming { run, number });
        let slot = self.supply(&mut book, sandbox, run, number, deadline);
        let stands = book
            .claiming
            .get(&sandbox)
            .is_some_and(|claiming| claiming.number == number);
        if stands {
            book.claiming.remove(&sandbox);
        }
        self.claimed.notify_all();
        let slot = slot?;
        if stands && !book.is_closed {
            return Ok(book.hold(sandbox, run, slot));
        }
        // The run ended, or the node stops: no guest used the slot.
        book.stock.returned_unused(slot, Instant::now());
        self.wake_claim(&book);
        self.wake_worker(&book);
        if book.is_closed {
            return Err(stopping());
        }
        Err(failed(format!(
            "run {run} of {sandbox} was released while it waited for its slot"
        )))
    }

    /// A slot for the claim `number`: a ready one, unless others wait for it already, or its own.
    fn supply(
        &self,
        book: &mut MutexGuard<'_, Book>,
        sandbox: SandboxId,
        run: u64,
        number: u64,
        deadline: Instant,
    ) -> Result<Slot, BoxError> {
        let mut waits = false;
        let mut failure: Option<(BoxError, Instant)> = None;
        let supplied = loop {
            let now = Instant::now();
            if book.is_closed {
                break Err(stopping());
            }
            let claiming = book.claiming.get(&sandbox);
            if claiming.is_none_or(|claiming| claiming.number != number) {
                break Err(failed(format!(
                    "run {run} of {sandbox} was released while it waited for a slot"
                )));
            }
            let before = if waits { 0 } else { book.waiting };
            if book.stock.ready() > before
                && let Some(slot) = book.stock.take(now)
            {
                break Ok((
                    slot,
                    if waits {
                        Supplied::Waited
                    } else {
                        Supplied::Ready
                    },
                ));
            }
            if !waits {
                waits = true;
                book.waiting += 1;
                book.stock.missed(now);
                self.wake_worker(book);
            }
            let again_at = failure.as_ref().map(|(_, at)| *at);
            if again_at.is_none_or(|at| at <= now) && book.stock.inline_permit() {
                // What failed under the run's own name may not be gone yet.
                let (name, tap) = if failure.is_none() {
                    let tap = self.names.sandbox_tap(&sandbox, run);
                    (format!("{sandbox}/{run}"), tap)
                } else {
                    let name = Uuid::now_v7().to_string();
                    let tap = self.names.stock_tap(&name);
                    (name, tap)
                };
                let begun = Instant::now();
                let built = MutexGuard::unlocked(book, || self.build(name, tap));
                let took = begun.elapsed();
                book.stock.inline_done();
                let end = built.as_ref().err().map_or(StepEnd::Done, |f| f.end);
                NET_METRICS.slot_step(SlotStep::OwnBuild, end, took);
                match built {
                    Ok(slot) => break Ok((slot, Supplied::Built)),
                    Err(failed) if failed.is_final() => break Err(failed.error),
                    Err(failed) => {
                        tracing::warn!(%sandbox, error = %failed.error, "a start's own slot was not built: it waits for one, and builds again");
                        failure = Some((failed.error, Instant::now() + OWN_BUILD_AGAIN));
                        // Its permit may be what another waits for.
                        self.wake_claim(book);
                    }
                }
                continue;
            }
            if now >= deadline {
                let last = match &failure {
                    Some((error, _)) => format!("; its own build failed: {error}"),
                    None => String::new(),
                };
                break Err(failed(format!(
                    "no ready slot and no build permit for {sandbox} by its deadline{last}"
                )));
            }
            let until = again_at
                .filter(|at| *at > now)
                .map_or(deadline, |at| at.min(deadline));
            self.supplied.wait_until(book, until);
        };
        book.waiting -= usize::from(waits);
        self.wake_claim(book);
        self.wake_worker(book);
        match supplied {
            Ok((slot, how)) => {
                NET_METRICS.slot_supplied(how);
                Ok(slot)
            }
            Err(error) => {
                NET_METRICS.slot_supplied(Supplied::Refused);
                Err(error)
            }
        }
    }

    /// A ready slot for a pooled VMM process to be born holding: taken from the stock, moving
    /// no target of it, and kept aside under its token with a copy of its TAP queue lent.
    /// None where no slot is ready that a start does not need first.
    pub fn take_for_pool(&self) -> Option<agentrun_vmm_driver::PooledSlot> {
        let now = Instant::now();
        let (token, queue) = {
            let mut book = self.book.lock();
            if book.is_closed {
                return None;
            }
            let waiting = book.waiting;
            let slot = book
                .stock
                .take_for_pool(now, waiting, self.starts.busy(now))?;
            let queue = Arc::clone(&slot.queue);
            let token = book.next_token;
            book.next_token += 1;
            book.pooled.insert(token, slot);
            self.wake_worker(&book);
            (token, queue)
        };
        match caught(|| queue.lend()) {
            Ok(queue) => Some(agentrun_vmm_driver::PooledSlot { token, queue }),
            Err(failure) => {
                // A queue that cannot be lent now is not stocked again: the next take would
                // find it as broken. A refill worker destroys it.
                let mut book = self.book.lock();
                if let Some(slot) = book.pooled.remove(&token) {
                    tracing::warn!(tap = %slot.tap, error = %failure.error, "a slot's queue was not lent to a pooled process: it is destroyed");
                    book.stock.doom(slot, Doom::NotLent);
                    self.wake_worker(&book);
                }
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
        let Some(slot) = book.pooled.remove(&token) else {
            return;
        };
        if book.is_closed {
            book.stock.returned_at_stop(slot);
            return;
        }
        book.stock.returned_unused(slot, Instant::now());
        self.wake_claim(&book);
        self.wake_worker(&book);
    }

    /// Run `run` of `sandbox` takes the slot `token` its claimed pooled process was born
    /// holding, as its slot. Refused (none) where the run holds a slot already or claims one, or
    /// the token names no pooled slot: the start sends the process back, and the slot goes with
    /// it. A slot of an earlier run of the sandbox is released first: its VMM is gone.
    pub fn take_pooled(&self, sandbox: SandboxId, run: u64, token: u64) -> Option<Claimed> {
        let mut book = self.book.lock();
        let held = book.held.get(&sandbox).map(|held| held.run);
        let claims = book.claiming.get(&sandbox).map(|claiming| claiming.run);
        if held.max(claims).is_some_and(|other| other >= run) {
            return None;
        }
        let slot = book.pooled.remove(&token)?;
        book.stock.taken_with_process(Instant::now());
        NET_METRICS.slot_supplied(Supplied::Ready);
        if let Some(earlier) = book.held.remove(&sandbox) {
            book.give_back(earlier, &self.plan);
            self.wake_worker(&book);
        }
        Some(book.hold(sandbox, run, slot))
    }

    /// The run of `sandbox` opened the admission `key` on its slot: the slot is not recycled
    /// before a worker confirmed that it is retired.
    pub fn opened(&self, sandbox: &SandboxId, key: AdmissionMarkKey) {
        let mut book = self.book.lock();
        let Book { held, owners, .. } = &mut *book;
        if let Some(held) = held.get_mut(sandbox) {
            held.is_unknown = false;
            if !held.admissions.contains(&key) {
                held.admissions.push(key);
                owners.insert(key, Owner::Held(*sandbox));
            }
        }
    }

    /// An egress worker confirmed the admission `key` is retired: a released slot that waited
    /// for it alone is ready for its recycle.
    pub fn retired(&self, key: AdmissionMarkKey) {
        let mut book = self.book.lock();
        match book.owners.remove(&key) {
            Some(Owner::Held(sandbox)) => {
                if let Some(held) = book.held.get_mut(&sandbox) {
                    held.admissions.retain(|open| *open != key);
                }
            }
            Some(Owner::Leaving(ticket)) => {
                let Some(leaving) = book.leaving.get_mut(&ticket) else {
                    return;
                };
                leaving.admissions.retain(|open| *open != key);
                if leaving.admissions.is_empty()
                    && !leaving.is_unknown
                    && book.stock.retired(ticket)
                {
                    book.left(ticket);
                    self.wake_worker(&book);
                }
            }
            None => {}
        }
    }

    /// Releases the slot run `run` of `sandbox` holds, or one an earlier run left, once the run
    /// ended; answers the generation it served. A later run's slot stays its own: the claim of
    /// that run gave the earlier one back. The slot is ready once its admissions are retired and
    /// every VMM that holds its queue exited: a killed VMM may still be exiting. A claim of the run
    /// that still waits is told, and gets no slot.
    pub fn release(&self, sandbox: &SandboxId, run: u64) -> Option<SlotGeneration> {
        let mut book = self.book.lock();
        let claims = book.claiming.get(sandbox).map(|claiming| claiming.run);
        if claims.is_some_and(|claims| claims <= run) {
            book.claiming.remove(sandbox);
            self.supplied.notify_all();
        }
        if book.held.get(sandbox)?.run > run {
            return None;
        }
        let held = book.held.remove(sandbox)?;
        let generation = held.slot.generation;
        book.give_back(held, &self.plan);
        self.wake_worker(&book);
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
    /// its admissions are retired. An exit of a VMM never counted changes nothing.
    pub fn vmm_exited(&self, sandbox: &SandboxId, run: u64, backend: BackendId) {
        let mut book = self.book.lock();
        if let Some(held) = book.held.get_mut(sandbox)
            && held.run == run
        {
            held.vmms.retain(|vmm| *vmm != backend);
            return;
        }
        let Some(ticket) = book.exiting.remove(&backend) else {
            return;
        };
        let Some(leaving) = book.leaving.get_mut(&ticket) else {
            return;
        };
        leaving.vmms.retain(|vmm| *vmm != backend);
        if leaving.vmms.is_empty() && book.stock.exited(ticket) {
            book.left(ticket);
            self.wake_worker(&book);
        }
    }

    /// Waits until a sweep pass is due. Answers `false` once the book is closed.
    pub fn await_sweep(&self) -> bool {
        let mut book = self.book.lock();
        loop {
            if book.is_closed {
                return false;
            }
            let now = Instant::now();
            let retired = book.ipam.sweep_at(now, book.pool_spent);
            match retired.into_iter().chain(book.ipam.apart_at()).min() {
                Some(at) if at <= now => return true,
                Some(at) => {
                    self.sweep.wait_until(&mut book, at);
                }
                None => self.sweep.wait(&mut book),
            }
        }
    }

    /// The generations a sweep pass takes now, where one is due; they stay held until
    /// [`SlotBook::pass_ended`].
    pub fn sweep_due(&self) -> Option<Vec<Retired>> {
        let mut book = self.book.lock();
        if !book.ipam.sweep_due(Instant::now(), book.pool_spent) {
            return None;
        }
        book.pool_spent = false;
        Some(book.ipam.sweep_batch(SWEEP_MOST))
    }

    /// Generations may be free again: whoever waited for one looks again.
    fn gave_back(&self, book: &mut Book) {
        book.stock.swept();
        self.wake_worker(book);
        self.wake_claim(book);
    }

    /// A pass over the generations of [`SlotBook::sweep_due`] ended, `took` after it began: the
    /// IPAM gives out again what is done (the addresses after the reuse delay), sets apart what
    /// failed alone, and keeps the rest for the next pass.
    pub fn pass_ended(&self, pass: &Halved<Retired>, took: Duration) {
        let mut book = self.book.lock();
        let (at, left) = (Instant::now(), pass.alone.len() + pass.again.len());
        book.ipam.pass_ended(pass, at);
        book.last_pass = Some(EndedPass {
            at,
            took,
            taken: pass.done.len() + left,
            left,
        });
        self.gave_back(&mut book);
    }

    /// The pass over what was set apart, where one is due.
    pub fn apart_pass(&self) -> Option<SweepPass> {
        self.book.lock().ipam.apart_pass(Instant::now())
    }

    /// The pass of [`SlotBook::apart_pass`] ended: the zones of `kept` stay apart. Answers how
    /// much is given out again.
    pub fn apart_ended(&self, kept: &BTreeSet<u16>) -> usize {
        let mut book = self.book.lock();
        let freed = book.ipam.apart_ended(kept, Instant::now());
        self.gave_back(&mut book);
        freed
    }

    /// Holds back the zones of the objects the purge at start could not delete. Answers how many.
    pub fn hold_back(&self, refused: &[Refusal]) -> usize {
        let mut book = self.book.lock();
        let now = Instant::now();
        refused
            .iter()
            .filter(|refusal| book.ipam.hold_back(refusal.zone, now))
            .count()
    }

    /// Records the pools and the stock in the process's metrics.
    pub fn observe(&self) {
        let mut book = self.book.lock();
        let uplink = book.ipam.uplink();
        NET_METRICS.ipam(
            book.ipam.counts(),
            (uplink.v4.is_some(), uplink.v6.is_some()),
        );
        NET_METRICS.sweep_waits(book.ipam.oldest_retired().map(|since| since.elapsed()));
        NET_METRICS.slots(&book.counts());
        let early = book.ipam.given_early();
        NET_METRICS.early_reuse(early - book.early_told);
        book.early_told = early;
    }

    /// Gives out no slot any more: every claim that waits is refused, and the workers and the
    /// sweep end. What pooled processes hold still comes back, for the record.
    pub fn close(&self) {
        self.book.lock().is_closed = true;
        self.supplied.notify_all();
        self.claimed.notify_all();
        self.work.notify_all();
        self.sweep.notify_all();
    }

    /// The stop, once the book is closed and its workers ended: every slot the process holds stays
    /// in the hub and is recorded with what the next process does with it. A slot of a pooled
    /// process that has not ended is destroyed then, since its queue may be held. Answers the slots
    /// recorded.
    pub fn record(&self) -> Result<usize, BoxError> {
        let mut book = self.book.lock();
        let record = |slot: &Slot, state, held_by| SlotRecord {
            name: slot.name.clone(),
            tap: slot.tap.as_str().to_owned(),
            zone: slot.generation.zone.get(),
            subnet: slot.generation.subnet,
            plan: slot.plan.to_string(),
            state,
            held_by,
        };
        let mut slots = Vec::new();
        for (sandbox, held) in std::mem::take(&mut book.held) {
            let held_by = Some((sandbox.to_string(), held.run));
            slots.push(record(&held.slot, SlotState::Held, held_by));
        }
        for (_, slot) in book.pooled.drain() {
            slots.push(record(&slot, SlotState::Doomed, None));
        }
        let drained = book.stock.drain();
        let released = drained.released.iter().map(|(waits, slot)| {
            let state = match waits {
                None => SlotState::Released,
                Some(_) => SlotState::Doomed,
            };
            (slot, state)
        });
        let ready = drained.ready.iter().map(|slot| (slot, SlotState::Stocked));
        let doomed = drained.doomed.iter().map(|slot| (slot, SlotState::Doomed));
        for (slot, state) in ready.chain(released).chain(doomed) {
            slots.push(record(slot, state, None));
        }
        let count = slots.len();
        let (next_zone, next_subnet) = book.ipam.position();
        let bytes = serde_json::to_vec(&StockRecord {
            schema: RECORD_SCHEMA,
            next_zone,
            next_subnet,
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
    /// record is read once and removed. Each slot is found by its name in one list of the hub's
    /// links and its generation held again; nothing is attached. A stocked slot of this plan is
    /// stocked again (up to the high watermark) once a worker attached its queue, a held one is held
    /// again by its run whatever its plan, and every other is queued for destruction.
    pub fn take_over(&self, standing: &[StandingSlot]) -> Result<TakenOver, BoxError> {
        let recorded = self.recorded();
        let mut links: AHashMap<IfName, u32> = self
            .kernel
            .links()?
            .into_iter()
            .filter(|(name, _)| self.names.is_tap(name.as_str()))
            .collect();
        let mut taken = TakenOver::default();
        let mut book = self.book.lock();
        let entries = match recorded {
            Some(record) => {
                book.ipam.go_on_at(record.next_zone, record.next_subnet);
                record.slots
            }
            None => standing.iter().map(standing_record).collect(),
        };
        for entry in entries {
            // One TAP serves one slot: a second record of it finds no link.
            let found = IfName::new(entry.tap.clone())
                .ok()
                .and_then(|tap| links.remove_entry(&tap));
            let Some((tap, index)) = found else {
                tracing::warn!(tap = entry.tap, "a recorded slot's TAP is not there");
                taken.refused += 1;
                continue;
            };
            let zone = Zone::new(entry.zone).map_err(BoxError::new);
            let held = zone.and_then(|zone| {
                let held = book.ipam.hold(zone, entry.subnet);
                held.map_err(BoxError::new)
            });
            let generation = match held {
                Ok(generation) => generation,
                Err(error) => {
                    tracing::warn!(%tap, %error, "a recorded slot's generation is not held again");
                    taken.refused += 1;
                    // Its TAP is no slot's now.
                    links.insert(tap, index);
                    continue;
                }
            };
            let slot = Slot {
                name: entry.name,
                queue: self.kernel.found_tap(&tap, index),
                tap,
                generation,
                plan: entry.plan.into(),
                // The seal leaves none of its elements, but a run's live update left evidence.
                dirty: entry.state != SlotState::Stocked,
            };
            let is_ours = slot.plan == self.plan;
            let holder = entry
                .held_by
                .and_then(|(sandbox, run)| Some((SandboxId::parse(&sandbox).ok()?, run)))
                .filter(|(sandbox, _)| !book.held.contains_key(sandbox));
            let elements = slot.elements();
            match (entry.state, holder) {
                (SlotState::Held, Some((sandbox, run))) => {
                    if !is_ours {
                        tracing::warn!(%sandbox, tap = %slot.tap, "a run goes on over a slot of another plan: it is destroyed at the run's end");
                    }
                    book.hold(sandbox, run, slot);
                    if let Some(held) = book.held.get_mut(&sandbox) {
                        held.is_unknown = true;
                    }
                    taken.held += 1;
                    taken.elements.push(elements);
                }
                (SlotState::Stocked, _) if is_ours => {
                    if book.stock.adopt(slot) {
                        taken.stocked += 1;
                        taken.elements.push(elements);
                    } else {
                        taken.doomed += 1;
                    }
                }
                (SlotState::Released, _) if is_ours => {
                    book.stock.release(slot, true, true, Instant::now());
                    taken.released += 1;
                }
                // A held slot no run takes again is destroyed, never stocked: a VMM may still hold
                // its queue.
                _ => {
                    let why = if is_ours {
                        Doom::Late
                    } else {
                        Doom::OtherBuild
                    };
                    book.stock.doom(slot, why);
                    taken.doomed += 1;
                }
            }
        }
        taken.strays = links.len();
        for (tap, _) in links {
            book.stock.stray(tap, Instant::now());
        }
        Ok(taken)
    }

    /// The purge at start, over what the takeover holds. It is asked before any generation is
    /// given out: one given out later would be purged with the stale ones.
    pub fn purge(&self) -> Purge {
        Purge::new(self.book.lock().ipam.held_zones().map(|zone| zone.get()))
    }

    /// The record of the stopped process; none where no record is there. It is removed.
    fn recorded(&self) -> Option<StockRecord> {
        let path = &self.settings.record;
        let bytes = std::fs::read(path).ok()?;
        if let Err(error) = std::fs::remove_file(path) {
            tracing::warn!(%error, "the slot record was not removed");
        }
        match serde_json::from_slice::<StockRecord>(&bytes) {
            Ok(record) if record.schema == RECORD_SCHEMA => Some(record),
            Ok(_) | Err(_) => {
                tracing::warn!("the slot record is of another shape: its stock is not taken over");
                None
            }
        }
    }
}

/// The slot of a `standing` run, as a stop would have recorded it.
fn standing_record(run: &StandingSlot) -> SlotRecord {
    SlotRecord {
        name: run.slot.name.clone(),
        tap: run.slot.tap.clone(),
        zone: run.slot.zone,
        subnet: run.slot.subnet,
        plan: run.slot.plan.clone(),
        state: SlotState::Held,
        held_by: Some((run.sandbox.to_string(), run.generation)),
    }
}

#[cfg(test)]
#[path = "slots.test.rs"]
mod tests;
