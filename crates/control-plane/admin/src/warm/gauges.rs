//! What each warm profile asks for and has, as series that come and go with the profiles: a round
//! of the tenure's holder replaces them all, and the loss of the tenure removes them.
//!
//! The first [`NAMED_MAX`] profiles, by their tenant and ID, have series of their own; the others
//! are one more, under [`OTHER`]. All the families together never have more than [`SERIES_MAX`].

use std::time::Duration;

use agentrun_internal_api::models::StoreWarmProfile;
use agentrun_metrics::{Descriptor, MetricFamily, MetricKind, Sample};
use parking_lot::Mutex;

use super::plan::{Want, tiers};

/// The most series the families have together.
pub const SERIES_MAX: usize = 1024;

/// The series of one profile: its ready stock, what is being built, its target and its backoff.
const PER_PROFILE: usize = 4;

/// The profiles that have series of their own.
pub const NAMED_MAX: usize = SERIES_MAX / PER_PROFILE - 1;

/// The tenant and the profile of the series that hold every other profile. No tenant has this ID:
/// it is too short for one.
pub const OTHER: &str = "other";

/// What serves a profile whose source names a key.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Held {
    ready: u64,
    /// Being built, or made and not yet reported.
    creating: u64,
    /// The time until a create that failed is tried again.
    backoff: Duration,
}

/// One profile, or all those that have no series of their own.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Row {
    tenant: String,
    profile: String,
    target: u64,
    /// None where nobody knows: the profile names no key, or too few nodes are heard.
    held: Option<Held>,
}

/// What the profiles of the cell ask for and have.
#[derive(Debug)]
pub struct Rows<'a> {
    profiles: &'a [&'a StoreWarmProfile],
    held: Vec<Option<Held>>,
}

impl<'a> Rows<'a> {
    /// The targets of `profiles`, which are in the order of their tenants and IDs; nothing is known
    /// of their stock yet.
    pub fn of(profiles: &'a [&'a StoreWarmProfile]) -> Self {
        Rows {
            profiles,
            held: vec![None; profiles.len()],
        }
    }

    /// Shares the stock of a key out among the profiles that name it, in their order: each has up
    /// to its count, and what is above them all is the last one's. So the profiles' stock adds up
    /// to the cell's, and a key that is short is short for somebody.
    pub fn share(&mut self, want: &Want, mut ready: u64, mut creating: u64, backoff: Duration) {
        for (nth, owner) in want.owners.iter().enumerate() {
            let (running, frozen) = tiers(self.profiles[*owner]);
            let is_last = nth + 1 == want.owners.len();
            let mut room = if want.frozen { frozen } else { running };
            let mut takes = |left: &mut u64| {
                let taken = if is_last { *left } else { room.min(*left) };
                room = room.saturating_sub(taken);
                *left -= taken;
                taken
            };
            let held = self.held[*owner].get_or_insert_default();
            held.ready += takes(&mut ready);
            held.creating += takes(&mut creating);
            held.backoff = held.backoff.max(backoff);
        }
    }

    fn rows(&self) -> Vec<Row> {
        let mut rows: Vec<Row> = Vec::new();
        for (nth, (profile, held)) in self.profiles.iter().zip(&self.held).enumerate() {
            let target = u64::from(profile.count);
            if nth < NAMED_MAX {
                rows.push(Row {
                    tenant: profile.tenant_id.clone(),
                    profile: profile.id.clone(),
                    target,
                    held: *held,
                });
                continue;
            }
            if nth == NAMED_MAX {
                rows.push(Row {
                    tenant: OTHER.to_owned(),
                    profile: OTHER.to_owned(),
                    target: 0,
                    held: None,
                });
            }
            let other = &mut rows[NAMED_MAX];
            other.target += target;
            if let Some(held) = held {
                let sum = other.held.get_or_insert_default();
                sum.ready += held.ready;
                sum.creating += held.creating;
                sum.backoff = sum.backoff.max(held.backoff);
            }
        }
        rows
    }

    /// The series of each family.
    pub(crate) fn series(&self) -> WarmSeries {
        let mut series = WarmSeries::default();
        for row in self.rows() {
            let of = |state, value: u64| Series {
                tenant: row.tenant.clone(),
                profile: row.profile.clone(),
                state,
                value: i64::try_from(value).unwrap_or(i64::MAX),
            };
            series.target.push(of("", row.target));
            if let Some(held) = row.held {
                series.stock.push(of("ready", held.ready));
                series.stock.push(of("creating", held.creating));
                let left = u64::try_from(held.backoff.as_nanos()).unwrap_or(u64::MAX);
                series.backoff.push(of("", left));
            }
        }
        series
    }
}

/// The series of every family, for one moment.
#[derive(Debug, Default)]
pub(crate) struct WarmSeries {
    pub(crate) stock: Vec<Series>,
    pub(crate) target: Vec<Series>,
    pub(crate) backoff: Vec<Series>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Series {
    tenant: String,
    profile: String,
    /// Empty in a family that has no such label.
    state: &'static str,
    value: i64,
}

/// A gauge by tenant and profile, and by the state of the stock where `BY_STATE`.
#[derive(Debug)]
pub struct ProfileGauge<const BY_STATE: bool> {
    descriptor: Descriptor,
    series: Mutex<Vec<Series>>,
}

impl<const BY_STATE: bool> ProfileGauge<BY_STATE> {
    /// A gauge with no series.
    pub const fn new(descriptor: Descriptor) -> Self {
        ProfileGauge {
            descriptor,
            series: Mutex::new(Vec::new()),
        }
    }

    /// These are its series from now on.
    pub(crate) fn replace(&self, series: Vec<Series>) {
        *self.series.lock() = series;
    }
}

impl<const BY_STATE: bool> MetricFamily for ProfileGauge<BY_STATE> {
    fn descriptor(&self) -> &Descriptor {
        &self.descriptor
    }

    fn kind(&self) -> MetricKind {
        MetricKind::Gauge
    }

    fn label_names(&self) -> &'static [&'static str] {
        if BY_STATE {
            &["tenant", "profile", "state"]
        } else {
            &["tenant", "profile"]
        }
    }

    fn label_value(&self, _series: usize, _label: usize) -> &'static str {
        ""
    }

    fn visit(&self, visitor: &mut dyn FnMut(usize, Sample<'_>)) {
        for (at, series) in self.series.lock().iter().enumerate() {
            visitor(at, Sample::Gauge(series.value));
        }
    }

    fn visit_labelled(&self, visitor: &mut dyn FnMut(&[&str], Sample<'_>)) {
        let labels = self.label_names().len();
        for series in self.series.lock().iter() {
            let values = [&*series.tenant, &*series.profile, series.state];
            visitor(&values[..labels], Sample::Gauge(series.value));
        }
    }
}

#[cfg(test)]
#[path = "gauges.test.rs"]
mod tests;
