//! The door of the engine: what a caller touches. A create is let in, its caller waits here, and
//! the engine takes what came in at its next turn. Every lock is held for one insert or one
//! read, so a caller never waits for a round, nor a round for a caller.
//!
//! A tenant's limits are read against the load the engine last told, with what came in since.
//! The engine reads them again when it queues the create, so a count that is a turn old lets
//! nothing through that does not fit.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use agentrun_identity::{OperationId, TenantId};
use agentrun_scheduling::{EnqueueRefusal, TenantLoad, TenantTerms, Unplaced};
use ahash::{AHashMap, RandomState};
use crossbeam_utils::CachePadded;
use parking_lot::Mutex;
use tokio::sync::{Notify, oneshot};

use crate::create::Create;
use crate::delivered::Delivery;
use crate::engine::{Reason, Sent, Unplaceable};

/// The parts the callers are kept in: a table that grows stalls one part of it.
const PARTS: usize = 64;

/// How a caller left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Left {
    /// It stopped waiting.
    Cancelled,
    /// Its time ended, and it waits to hear what its create left.
    Expired,
}

#[derive(Debug)]
struct Caller {
    waiter: Option<oneshot::Sender<Delivery>>,
    left: bool,
    /// The attempts that left for it, noted before each: what its answer names if the engine ends
    /// before it could say.
    sent: Vec<Sent>,
    end: End,
}

/// What is known of a create's attempts, apart from its caller's answer.
#[derive(Debug, Default)]
enum End {
    /// One may still make a sandbox, and nobody asked.
    #[default]
    Open,
    /// One may still make a sandbox, and somebody waits to hear that none can.
    Awaited(oneshot::Sender<()>),
    /// What became of each is known.
    Known,
}

/// What came in since the engine last took it.
#[derive(Debug, Default)]
pub(crate) struct CameIn {
    /// Terms installed, in order.
    pub(crate) terms: Vec<(TenantId, TenantTerms)>,
    /// Creates let in, in order.
    pub(crate) creates: Vec<Arc<Create>>,
    /// Callers that left. The create of each is among `creates`, or was before.
    pub(crate) left: Vec<(OperationId, Left)>,
}

#[derive(Debug, Default)]
struct Desk {
    came_in: CameIn,
    terms: AHashMap<TenantId, TenantTerms>,
    /// The load of each tenant that has one, as the engine last told.
    loads: AHashMap<TenantId, TenantLoad>,
    /// How many creates of each tenant came in since the engine last took them.
    waiting: AHashMap<TenantId, u32>,
    /// How many it took and has not told of.
    taken: AHashMap<TenantId, u32>,
}

/// The door.
#[derive(Debug)]
pub(crate) struct Door {
    callers: Vec<CachePadded<Mutex<AHashMap<OperationId, Caller>>>>,
    hasher: RandomState,
    desk: Mutex<Desk>,
    /// A create came in.
    pub(crate) arrival: Notify,
    /// A caller left.
    pub(crate) leaving: Notify,
    closed: AtomicBool,
}

impl Door {
    pub(crate) fn new() -> Self {
        Door {
            callers: (0..PARTS).map(|_| CachePadded::default()).collect(),
            hasher: RandomState::new(),
            desk: Mutex::default(),
            arrival: Notify::new(),
            leaving: Notify::new(),
            closed: AtomicBool::new(false),
        }
    }

    fn part(&self, operation: OperationId) -> &Mutex<AHashMap<OperationId, Caller>> {
        let hash = self.hasher.hash_one(operation);
        &self.callers[usize::try_from(hash % PARTS as u64).unwrap_or(0)]
    }

    /// Why a create of `tenant` that came now would not be let in, so its caller need prepare
    /// nothing for it. That one would be is no promise: only a submitted create is counted.
    pub(crate) fn admits(&self, tenant: TenantId) -> Result<(), Reason> {
        self.desk.lock().admits(tenant).map_err(Reason::from)
    }

    /// Lets `create` in, or refuses it with nothing changed; the caller waits on the answer.
    pub(crate) fn submit(&self, create: Create) -> Result<oneshot::Receiver<Delivery>, Reason> {
        let (operation, tenant) = (create.operation, create.tenant);
        let (sender, receiver) = oneshot::channel();
        {
            // The caller enters with its operation: a second submission of the operation is
            // refused before it can touch the first one's.
            let mut callers = self.part(operation).lock();
            if self.closed.load(Ordering::Acquire) {
                // Nothing would ever take it. Another replica may.
                return Err(Reason::Unplaced(Unplaced::NoCapacity));
            }
            if callers.contains_key(&operation) {
                return Err(Reason::Duplicate);
            }
            let mut desk = self.desk.lock();
            desk.admits(tenant)?;
            *desk.waiting.entry(tenant).or_insert(0) += 1;
            desk.came_in.creates.push(Arc::new(create));
            drop(desk);
            callers.insert(
                operation,
                Caller {
                    waiter: Some(sender),
                    left: false,
                    sent: Vec::new(),
                    end: End::Open,
                },
            );
        }
        self.arrival.notify_one();
        Ok(receiver)
    }

    /// The caller of `operation` left.
    pub(crate) fn leave(&self, operation: OperationId, how: Left) {
        {
            let mut callers = self.part(operation).lock();
            let Some(caller) = callers.get_mut(&operation) else {
                return;
            };
            caller.left = true;
            if how == Left::Cancelled {
                caller.waiter = None;
            }
        }
        self.desk.lock().came_in.left.push((operation, how));
        self.leaving.notify_one();
    }

    /// An attempt of `operation` is about to leave.
    pub(crate) fn sending(&self, operation: OperationId, attempt: Sent) {
        if let Some(caller) = self.part(operation).lock().get_mut(&operation) {
            caller.sent.push(attempt);
        }
    }

    /// The attempts that left for `operation`.
    pub(crate) fn sent(&self, operation: OperationId) -> Vec<Sent> {
        self.part(operation)
            .lock()
            .get(&operation)
            .map(|caller| caller.sent.clone())
            .unwrap_or_default()
    }

    /// Whether the caller of `operation` left: nothing more is sent for it.
    pub(crate) fn has_left(&self, operation: OperationId) -> bool {
        self.part(operation)
            .lock()
            .get(&operation)
            .is_none_or(|caller| caller.left)
    }

    /// Installs a tenant's terms, for the next create on.
    pub(crate) fn set_terms(&self, tenant: TenantId, terms: TenantTerms) {
        let mut desk = self.desk.lock();
        if desk.terms.insert(tenant, terms) != Some(terms) {
            desk.came_in.terms.push((tenant, terms));
        }
    }

    /// The terms of `tenant`: those installed, else the default.
    pub(crate) fn terms(&self, tenant: TenantId) -> TenantTerms {
        let desk = self.desk.lock();
        desk.terms.get(&tenant).copied().unwrap_or_default()
    }

    /// Takes what came in, for the engine.
    pub(crate) fn take(&self) -> CameIn {
        let mut desk = self.desk.lock();
        let waiting = std::mem::take(&mut desk.waiting);
        for (tenant, creates) in waiting {
            *desk.taken.entry(tenant).or_insert(0) += creates;
        }
        std::mem::take(&mut desk.came_in)
    }

    /// The engine tells the loads that moved: they count everything it took.
    pub(crate) fn tell_loads(&self, loads: Vec<(TenantId, TenantLoad)>) {
        let mut desk = self.desk.lock();
        desk.taken.clear();
        for (tenant, load) in loads {
            if load == TenantLoad::default() {
                desk.loads.remove(&tenant);
            } else {
                desk.loads.insert(tenant, load);
            }
        }
    }

    /// Answers the caller of `operation`. The operation stays known until it is forgotten. A
    /// sandbox whose caller is gone is a stray: the outcome says so as it is dropped, here or
    /// unread in the caller's channel, and under no lock.
    pub(crate) fn settle(&self, operation: OperationId, outcome: Delivery, ended: bool) {
        let waiter = self
            .part(operation)
            .lock()
            .get_mut(&operation)
            .and_then(|caller| {
                caller.sent = Vec::new();
                caller.waiter.take()
            });
        match waiter {
            Some(waiter) => drop(waiter.send(outcome)),
            None => drop(outcome),
        }
        if ended {
            self.ended(operation);
        }
    }

    /// What became of every attempt of `operation` is known.
    pub(crate) fn ended(&self, operation: OperationId) {
        if let Some(caller) = self.part(operation).lock().get_mut(&operation)
            && let End::Awaited(waiter) = std::mem::replace(&mut caller.end, End::Known)
        {
            let _ = waiter.send(());
        }
    }

    /// Tells when what became of every attempt of `operation` is known; none where it is, or
    /// where nothing is known of the operation. One party asks.
    pub(crate) fn end_of(&self, operation: OperationId) -> Option<oneshot::Receiver<()>> {
        let mut callers = self.part(operation).lock();
        let caller = callers.get_mut(&operation)?;
        if matches!(caller.end, End::Known) {
            return None;
        }
        let (sender, receiver) = oneshot::channel();
        caller.end = End::Awaited(sender);
        Some(receiver)
    }

    /// The operations of which an attempt may still make a sandbox: each that has one under way,
    /// and each whose caller was answered, or left, before the end of every attempt was known.
    pub(crate) fn unsettled(&self) -> usize {
        let open = |caller: &&Caller| {
            let may_have_one = !caller.sent.is_empty() || caller.waiter.is_none();
            may_have_one && !matches!(caller.end, End::Known)
        };
        self.callers
            .iter()
            .map(|part| part.lock().values().filter(open).count())
            .sum()
    }

    /// Whether the engine ended: nothing is known here any more.
    pub(crate) fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }

    /// Forgets operations: their IDs name nothing any more.
    pub(crate) fn forget(&self, operations: &[OperationId]) {
        for operation in operations {
            self.part(*operation).lock().remove(operation);
        }
    }

    /// The engine ended: nobody is let in any more, and whoever waits is told what left for it.
    /// A node may be building any of that: such a create is not one to try again.
    pub(crate) fn close(&self) {
        self.closed.store(true, Ordering::Release);
        for part in &self.callers {
            let callers = std::mem::take(&mut *part.lock());
            for caller in callers.into_values() {
                if let Some(waiter) = caller.waiter {
                    let _ = waiter.send(Err(Unplaceable::stopped(caller.sent)));
                }
            }
        }
    }
}

impl Desk {
    fn admits(&self, tenant: TenantId) -> Result<(), EnqueueRefusal> {
        let mut load = self.loads.get(&tenant).copied().unwrap_or_default();
        for counted in [&self.waiting, &self.taken] {
            load.queued = load
                .queued
                .saturating_add(counted.get(&tenant).copied().unwrap_or(0));
        }
        self.terms
            .get(&tenant)
            .copied()
            .unwrap_or_default()
            .admits(load)
    }
}

#[cfg(test)]
#[path = "door.test.rs"]
mod tests;
