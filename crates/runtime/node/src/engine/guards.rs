//! Start guards: what a start holds before its VM may exist. A guard that drops gives back what
//! it holds at once; a start keeps it only by one consuming handover, once a VM may exist, after
//! which the VMM's exit releases it.

use agentrun_launch::{GateEntry, GatePlace, LaunchLease, MemoryReservation, Refusal, RestoreGate};
use agentrun_vmm_driver::Driver;
use parking_lot::Mutex;

use crate::engine::Core;
use crate::metrics::METRICS;

/// What a start holds before its VM may exist: its launch ledger lease and its host memory
/// reservation.
pub struct StartGuard<'a, D: Driver + 'static> {
    core: &'a Core<D>,
    lease: Option<LaunchLease>,
    reservation: Option<MemoryReservation>,
}

impl<'a, D: Driver + 'static> StartGuard<'a, D> {
    pub(crate) fn new(core: &'a Core<D>) -> Self {
        StartGuard {
            core,
            lease: None,
            reservation: None,
        }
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
    pub(crate) fn hand_over(mut self) -> (Option<LaunchLease>, Option<MemoryReservation>) {
        (self.lease.take(), self.reservation.take())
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
            .finish()
    }
}

/// A place in the restore gate, held for the restore's whole run.
#[derive(Debug)]
pub struct RestorePlace<'a> {
    gate: &'a Mutex<RestoreGate>,
    place: Option<GatePlace>,
}

impl<'a> RestorePlace<'a> {
    /// Takes a place, or refuses as retryable capacity: the gate refuses rather than waits.
    pub(crate) fn enter(
        gate: &'a Mutex<RestoreGate>,
        entry: GateEntry,
    ) -> Result<RestorePlace<'a>, Refusal> {
        let mut held = gate.lock();
        match held.try_enter(entry) {
            Ok(place) => {
                let now = i64::try_from(held.held()).unwrap_or(i64::MAX);
                METRICS.restores_held.set(now);
                if now > METRICS.restores_held_peak.value() {
                    METRICS.restores_held_peak.set(now);
                }
                Ok(RestorePlace {
                    gate,
                    place: Some(place),
                })
            }
            Err(refusal) => {
                METRICS.restores_refused_total.inc();
                Err(refusal)
            }
        }
    }
}

impl Drop for RestorePlace<'_> {
    fn drop(&mut self) {
        if let Some(place) = self.place.take() {
            let mut gate = self.gate.lock();
            // No fork child waits on this node's gate before the fork coordinator exists, so a
            // handoff has no one to wake.
            let _ = gate.leave(place);
            METRICS
                .restores_held
                .set(i64::try_from(gate.held()).unwrap_or(i64::MAX));
        }
    }
}
