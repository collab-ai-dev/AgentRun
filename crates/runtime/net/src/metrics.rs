//! The native network's families as the control process reports them.

use agentrun_metrics::{Collection, Counter, Gauge, LabelSet};

use crate::ipam::IpamCounts;
use crate::stock::SlotStock;

/// An address family of the IPAM's subnets.
#[derive(Clone, Copy, Debug, LabelSet)]
#[label(name = "family")]
pub enum IpamFamily {
    /// IPv4.
    Ipv4,
    /// IPv6.
    Ipv6,
}

/// A state of the IPAM's subnets.
#[derive(Clone, Copy, Debug, LabelSet)]
#[label(name = "state")]
pub enum IpamState {
    /// Held by a live, stocked or pooled slot.
    Live,
    /// Retired, waiting for the sweep.
    Sweeping,
    /// Swept, waiting for the reuse delay.
    Cooling,
    /// Free.
    Free,
}

/// The labels of the IPAM's subnets.
#[derive(Clone, Copy, Debug, LabelSet)]
pub struct IpamSlot {
    /// The family.
    pub family: IpamFamily,
    /// The state.
    pub state: IpamState,
}

/// How the serving end answered an admission.
#[derive(Clone, Copy, Debug, LabelSet)]
#[label(name = "outcome")]
pub enum AdmissionOutcome {
    /// Served.
    Admitted,
    /// Refused.
    Refused,
    /// Gone.
    Retired,
}

/// The native network's families.
#[derive(Debug, Collection)]
#[metrics(prefix = "agentrun_")]
pub struct NetMetrics {
    /// Admissions recorded open.
    native_admissions: Gauge,
    /// Admissions retired and not yet answered as gone.
    native_admissions_retiring: Gauge,
    /// Admission marks never handed out in this epoch.
    native_marks_remaining: Gauge,
    /// The transit pools' subnets by family and state.
    native_network_ipam_slots: Gauge<IpamSlot, { IpamSlot::CARDINALITY }>,
    /// The serving end's answers to admissions.
    native_admission_answers_total: Counter<AdmissionOutcome, { AdmissionOutcome::CARDINALITY }>,
    /// Ready slots of the slot stock.
    native_slot_stock_ready: Gauge,
    /// The slot stock's target.
    native_slot_stock_target: Gauge,
    /// Slots waiting to be destroyed.
    native_slot_stock_doomed: Gauge,
    /// Retired generations waiting for the sweep.
    native_sweep_waiting: Gauge,
    /// Generations, zones and subnets with an object in the kernel that no sweep deleted.
    native_sweep_apart: Gauge,
}

/// The process's native network families.
pub static NET_METRICS: NetMetrics = NetMetrics::new();

fn gauge(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

impl NetMetrics {
    /// Records the admissions open and retiring.
    pub fn admissions(&self, open: u64, retiring: u64) {
        self.native_admissions.set(gauge(open));
        self.native_admissions_retiring.set(gauge(retiring));
    }

    /// Records the marks left in the epoch.
    pub fn marks_remaining(&self, remaining: u64) {
        self.native_marks_remaining.set(gauge(remaining));
    }

    /// Records the IPAM's counts; both families track the same subnets.
    pub fn ipam(&self, counts: IpamCounts, families: (bool, bool)) {
        for (family, carried) in [
            (IpamFamily::Ipv4, families.0),
            (IpamFamily::Ipv6, families.1),
        ] {
            for (state, value) in [
                (IpamState::Live, counts.live),
                (IpamState::Sweeping, counts.sweeping),
                (IpamState::Cooling, counts.cooling),
                (IpamState::Free, counts.free),
            ] {
                let value = if carried { gauge(value) } else { 0 };
                self.native_network_ipam_slots
                    .with(IpamSlot { family, state })
                    .set(value);
            }
        }
        self.native_sweep_waiting.set(gauge(counts.sweeping));
        self.native_sweep_apart.set(gauge(counts.apart));
    }

    /// Counts an answer of the serving end.
    pub fn answer(&self, outcome: AdmissionOutcome) {
        self.native_admission_answers_total.with(outcome).inc();
    }

    /// Records the slot stock.
    pub fn stock<T>(&self, stock: &SlotStock<T>) {
        self.native_slot_stock_ready
            .set(gauge(stock.ready() as u64));
        self.native_slot_stock_target
            .set(gauge(stock.target() as u64));
        self.native_slot_stock_doomed
            .set(gauge(stock.doomed() as u64));
    }
}

#[cfg(test)]
#[path = "metrics.test.rs"]
mod tests;
