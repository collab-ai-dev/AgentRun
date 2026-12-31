//! Start guards: what a start holds before its VM may exist. A guard that drops gives back what
//! it holds at once; a start keeps it only by one consuming handover, once a VM may exist, after
//! which the VMM's exit releases it.

use std::sync::Arc;

use agentrun_launch::{
    ChildEntry, ChildTicket, GateEntry, GatePlace, LaunchLease, MemoryReservation, Refusal,
    RestoreGate,
};
use agentrun_vmm_driver::Driver;
use parking_lot::{Condvar, Mutex};

use crate::engine::Core;
use crate::flat::{FlatLease, MappedImage};
use crate::metrics::METRICS;

/// What a start holds before its VM may exist: its launch ledger lease, its host memory
/// reservation, and the lease of the flat memory image it maps.
pub struct StartGuard<'a, D: Driver + 'static> {
    core: &'a Core<D>,
    lease: Option<LaunchLease>,
    reservation: Option<MemoryReservation>,
    flat: Option<(FlatLease, MappedImage)>,
}

/// What a start's guard hands its VMM's launch, which keeps it until the VMM exits.
#[derive(Debug, Default)]
pub(crate) struct Handover {
    /// The launch ledger lease.
    pub(crate) lease: Option<LaunchLease>,
    /// The host memory reservation.
    pub(crate) reservation: Option<MemoryReservation>,
    /// The lease of the flat memory image the VMM maps.
    pub(crate) flat: Option<FlatLease>,
}

impl<'a, D: Driver + 'static> StartGuard<'a, D> {
    pub(crate) fn new(core: &'a Core<D>) -> Self {
        StartGuard {
            core,
            lease: None,
            reservation: None,
            flat: None,
        }
    }

    /// Holds the lease of the flat memory image the start maps.
    pub(crate) fn hold_flat(&mut self, lease: FlatLease, image: MappedImage) {
        self.flat = Some((lease, image));
    }

    /// The flat memory image the start maps, under the lease it holds.
    pub(crate) fn mapped(&self) -> Option<&MappedImage> {
        self.flat.as_ref().map(|(_, image)| image)
    }

    /// Holds a launch ledger lease.
    pub(crate) fn hold_lease(&mut self, lease: LaunchLease) {
        if let Some(old) = self.lease.replace(lease) {
            self.core.release_lease(old);
        }
    }

    /// Holds a host memory reservation.
    pub(crate) fn hold_reservation(&mut self, reservation: MemoryReservation) {
        if let Some(old) = self.reservation.replace(reservation) {
            self.core.host_memory.give_back(&old);
        }
    }

    /// The consuming handover once a VM may exist: the VMM's launch keeps what the guard held.
    pub(crate) fn hand_over(mut self) -> Handover {
        Handover {
            lease: self.lease.take(),
            reservation: self.reservation.take(),
            flat: self.flat.take().map(|(lease, _)| lease),
        }
    }
}

impl<D: Driver + 'static> Drop for StartGuard<'_, D> {
    fn drop(&mut self) {
        if let Some(lease) = self.lease.take() {
            self.core.release_lease(lease);
        }
        if let Some(reservation) = self.reservation.take() {
            self.core.host_memory.give_back(&reservation);
        }
    }
}

impl<D: Driver + 'static> std::fmt::Debug for StartGuard<'_, D> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StartGuard")
            .field("lease", &self.lease)
            .field("reservation", &self.reservation)
            .field("flat", &self.flat)
            .finish()
    }
}

/// The gate, and the places it handed to children that have not taken them yet.
#[derive(Debug)]
struct Gate {
    queue: RestoreGate,
    handed: ahash::AHashMap<u64, GatePlace>,
}

/// The restore gate with the places it hands to waiting fork children: a child waits until the
/// place that a leaving restore freed is handed to its ticket, on a thread that it has already or
/// on none.
#[derive(Debug)]
pub struct RestoreGates {
    gate: Mutex<Gate>,
    /// Tells the children that wait on a thread.
    woken: Condvar,
    /// Tells those that wait on none.
    told: tokio::sync::Notify,
}

impl RestoreGates {
    /// The gate of `gate`'s bound, with no child waiting.
    pub(crate) fn new(gate: RestoreGate) -> Self {
        RestoreGates {
            gate: Mutex::new(Gate {
                queue: gate,
                handed: ahash::AHashMap::new(),
            }),
            woken: Condvar::new(),
            told: tokio::sync::Notify::new(),
        }
    }

    /// The places held.
    pub(crate) fn held(&self) -> u64 {
        self.gate.lock().queue.held()
    }

    /// The fork children waiting.
    pub(crate) fn waiting(&self) -> usize {
        self.gate.lock().queue.waiting()
    }

    fn held_now(gate: &RestoreGate) {
        let now = i64::try_from(gate.held()).unwrap_or(i64::MAX);
        METRICS.restores_held.set(now);
        if now > METRICS.restores_held_peak.value() {
            METRICS.restores_held_peak.set(now);
        }
    }

    /// Gives `place` back; a place handed to a waiting child wakes it.
    fn leave(&self, place: GatePlace) {
        let mut gate = self.gate.lock();
        let handoff = gate.queue.leave(place);
        METRICS
            .restores_held
            .set(i64::try_from(gate.queue.held()).unwrap_or(i64::MAX));
        let handed = handoff.is_some();
        if let Some(handoff) = handoff {
            gate.handed.insert(handoff.ticket.id(), handoff.place);
        }
        drop(gate);
        if handed {
            self.woken.notify_all();
            self.told.notify_waiters();
        }
    }

    fn waited_in_vain() -> Refusal {
        METRICS.restores_refused_total.inc();
        Refusal::capacity(format!(
            "{}: a fork child waited for a place until its deadline",
            agentrun_launch::RESTORE_GATE_FULL
        ))
    }
}

/// A child's ticket. One that goes with no place taken gives the ticket up, or the place that was
/// handed to it meanwhile.
struct Ticket<'a> {
    gates: &'a Arc<RestoreGates>,
    ticket: ChildTicket,
}

impl Ticket<'_> {
    /// The place, where one was handed to the ticket.
    fn taken(&self) -> Option<RestorePlace> {
        let place = self.gates.gate.lock().handed.remove(&self.ticket.id())?;
        Some(RestorePlace::of(self.gates, place))
    }
}

impl Drop for Ticket<'_> {
    fn drop(&mut self) {
        self.gates.gate.lock().queue.cancel_child(self.ticket);
        drop(self.taken());
    }
}

/// A place in the restore gate, held for the restore's whole run.
#[derive(Debug)]
pub struct RestorePlace {
    gates: Arc<RestoreGates>,
    place: Option<GatePlace>,
}

impl RestorePlace {
    fn of(gates: &Arc<RestoreGates>, place: GatePlace) -> Self {
        RestorePlace {
            gates: Arc::clone(gates),
            place: Some(place),
        }
    }

    /// Takes a place, or refuses as retryable capacity: the gate refuses rather than waits.
    pub(crate) fn enter(
        gates: &Arc<RestoreGates>,
        entry: GateEntry,
    ) -> Result<RestorePlace, Refusal> {
        let mut gate = gates.gate.lock();
        match gate.queue.try_enter(entry) {
            Ok(place) => {
                RestoreGates::held_now(&gate.queue);
                Ok(RestorePlace::of(gates, place))
            }
            Err(refusal) => {
                METRICS.restores_refused_total.inc();
                Err(refusal)
            }
        }
    }

    /// A child's place where the gate has room and no older child waits, else its ticket.
    fn ask(gates: &Arc<RestoreGates>) -> Result<RestorePlace, Ticket<'_>> {
        let mut gate = gates.gate.lock();
        match gate.queue.enter_child() {
            ChildEntry::Placed(place) => {
                RestoreGates::held_now(&gate.queue);
                Ok(RestorePlace::of(gates, place))
            }
            ChildEntry::Waiting(ticket) => Err(Ticket { gates, ticket }),
        }
    }

    /// A fork child's place: at once where the gate has room and no older child waits, else
    /// the first place a leaving restore frees, waited for until `deadline`. A child still
    /// waiting at its deadline gives its ticket up and is refused as retryable capacity.
    pub(crate) fn enter_child(
        gates: &Arc<RestoreGates>,
        deadline: std::time::Instant,
    ) -> Result<RestorePlace, Refusal> {
        let ticket = match RestorePlace::ask(gates) {
            Ok(place) => return Ok(place),
            Err(ticket) => ticket,
        };
        let mut gate = gates.gate.lock();
        loop {
            if let Some(place) = gate.handed.remove(&ticket.ticket.id()) {
                drop(gate);
                return Ok(RestorePlace::of(gates, place));
            }
            if gates.woken.wait_until(&mut gate, deadline).timed_out()
                && !gate.handed.contains_key(&ticket.ticket.id())
            {
                drop(gate);
                return Err(RestoreGates::waited_in_vain());
            }
        }
    }

    /// [`RestorePlace::enter_child`] that waits on no thread. One whose caller goes away takes no
    /// place.
    pub(crate) async fn child(
        gates: &Arc<RestoreGates>,
        deadline: std::time::Instant,
    ) -> Result<RestorePlace, Refusal> {
        let ticket = match RestorePlace::ask(gates) {
            Ok(place) => return Ok(place),
            Err(ticket) => ticket,
        };
        loop {
            let told = gates.told.notified();
            tokio::pin!(told);
            // Counted before the look, so that no place handed between the two is missed.
            told.as_mut().enable();
            if let Some(place) = ticket.taken() {
                return Ok(place);
            }
            if tokio::time::timeout_at(deadline.into(), told)
                .await
                .is_err()
            {
                return (ticket.taken()).ok_or_else(RestoreGates::waited_in_vain);
            }
        }
    }
}

impl Drop for RestorePlace {
    fn drop(&mut self) {
        if let Some(place) = self.place.take() {
            self.gates.leave(place);
        }
    }
}

#[cfg(test)]
#[path = "guards.test.rs"]
mod tests;
