//! Start guards: what a start holds before its VM may exist. A guard that drops gives back what
//! it holds at once; a start keeps it only by one consuming handover, once a VM may exist, after
//! which the VMM's exit releases it.

use agentrun_launch::{
    ChildEntry, GateEntry, GatePlace, LaunchLease, MemoryReservation, Refusal, RestoreGate,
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

/// The restore gate with the places it hands to waiting fork children: a child waits on
/// `woken` until the place a leaving restore freed is handed to its ticket.
#[derive(Debug)]
pub struct RestoreGates {
    gate: Mutex<RestoreGate>,
    handed: Mutex<ahash::AHashMap<u64, GatePlace>>,
    woken: Condvar,
}

impl RestoreGates {
    /// The gate of `gate`'s bound, with no child waiting.
    pub(crate) fn new(gate: RestoreGate) -> Self {
        RestoreGates {
            gate: Mutex::new(gate),
            handed: Mutex::new(ahash::AHashMap::new()),
            woken: Condvar::new(),
        }
    }

    /// The places held.
    pub(crate) fn held(&self) -> u64 {
        self.gate.lock().held()
    }

    /// The fork children waiting.
    pub(crate) fn waiting(&self) -> usize {
        self.gate.lock().waiting()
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
        let handoff = gate.leave(place);
        METRICS
            .restores_held
            .set(i64::try_from(gate.held()).unwrap_or(i64::MAX));
        drop(gate);
        if let Some(handoff) = handoff {
            self.handed
                .lock()
                .insert(handoff.ticket.id(), handoff.place);
            self.woken.notify_all();
        }
    }
}

/// A place in the restore gate, held for the restore's whole run.
#[derive(Debug)]
pub struct RestorePlace<'a> {
    gates: &'a RestoreGates,
    place: Option<GatePlace>,
}

impl<'a> RestorePlace<'a> {
    /// Takes a place, or refuses as retryable capacity: the gate refuses rather than waits.
    pub(crate) fn enter(
        gates: &'a RestoreGates,
        entry: GateEntry,
    ) -> Result<RestorePlace<'a>, Refusal> {
        let mut gate = gates.gate.lock();
        match gate.try_enter(entry) {
            Ok(place) => {
                RestoreGates::held_now(&gate);
                Ok(RestorePlace {
                    gates,
                    place: Some(place),
                })
            }
            Err(refusal) => {
                METRICS.restores_refused_total.inc();
                Err(refusal)
            }
        }
    }

    /// A fork child's place: at once where the gate has room and no older child waits, else
    /// the first place a leaving restore frees, waited for until `deadline`. A child still
    /// waiting at its deadline gives its ticket up and is refused as retryable capacity.
    pub(crate) fn enter_child(
        gates: &'a RestoreGates,
        deadline: std::time::Instant,
    ) -> Result<RestorePlace<'a>, Refusal> {
        let ticket = {
            let mut gate = gates.gate.lock();
            match gate.enter_child() {
                ChildEntry::Placed(place) => {
                    RestoreGates::held_now(&gate);
                    return Ok(RestorePlace {
                        gates,
                        place: Some(place),
                    });
                }
                ChildEntry::Waiting(ticket) => ticket,
            }
        };
        let mut handed = gates.handed.lock();
        loop {
            if let Some(place) = handed.remove(&ticket.id()) {
                return Ok(RestorePlace {
                    gates,
                    place: Some(place),
                });
            }
            if gates.woken.wait_until(&mut handed, deadline).timed_out() {
                if let Some(place) = handed.remove(&ticket.id()) {
                    return Ok(RestorePlace {
                        gates,
                        place: Some(place),
                    });
                }
                drop(handed);
                let cancelled = gates.gate.lock().cancel_child(ticket);
                if !cancelled {
                    // The place was handed between the wait and the cancel: it is on its way
                    // to `handed`, and taken.
                    let mut handed = gates.handed.lock();
                    loop {
                        if let Some(place) = handed.remove(&ticket.id()) {
                            return Ok(RestorePlace {
                                gates,
                                place: Some(place),
                            });
                        }
                        gates.woken.wait(&mut handed);
                    }
                }
                METRICS.restores_refused_total.inc();
                return Err(Refusal::capacity(format!(
                    "{}: a fork child waited for a place until its deadline",
                    agentrun_launch::RESTORE_GATE_FULL
                )));
            }
        }
    }
}

impl Drop for RestorePlace<'_> {
    fn drop(&mut self) {
        if let Some(place) = self.place.take() {
            self.gates.leave(place);
        }
    }
}

#[cfg(test)]
#[path = "guards.test.rs"]
mod tests;
