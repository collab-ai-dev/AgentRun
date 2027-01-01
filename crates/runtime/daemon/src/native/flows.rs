//! The watch over the hub's connection tracking table: every few seconds a look at how full it is
//! and at whose new flows were refused, told as metrics and log lines, and a trim on a thread of
//! its own where three quarters of it are taken.

use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_identity::SandboxId;
use agentrun_net::{HubLook, NET_METRICS, RefusedFlow, TrimPace};
use parking_lot::Mutex;

use super::kernel::HubKernel;
use super::slots::SlotBook;

/// How often the maintenance thread looks.
pub const LOOK_EVERY: Duration = Duration::from_secs(5);

/// How often the log names the sandboxes whose flows are refused.
const TELL_EVERY: Duration = Duration::from_secs(60);

/// The most sandboxes one log line names.
const NAMED: usize = 16;

#[derive(Debug, Default)]
struct Watched {
    /// The refused packets at the last look, TCP, others and past the direct flows: the hub's counters outlive the
    /// process, so the first look counts nothing.
    refused: Option<[u64; 3]>,
    told: Option<Instant>,
    /// The workers' packets to denied destinations at the last look. The start of the process
    /// made the counter anew, so the first look counts from 0.
    denied: u64,
    told_denied: Option<Instant>,
    tight: bool,
    failing: bool,
    trimming: bool,
    pace: TrimPace,
}

/// What the looks at the hub found.
#[derive(Debug, Default)]
pub struct FlowWatch(Arc<Mutex<Watched>>);

/// At most [`NAMED`] sandboxes, then how many more there are.
fn names(sandboxes: &[SandboxId]) -> String {
    let mut text: Vec<String> = sandboxes
        .iter()
        .take(NAMED)
        .map(ToString::to_string)
        .collect();
    if sandboxes.len() > NAMED {
        text.push(format!("and {} more", sandboxes.len() - NAMED));
    }
    text.join(", ")
}

/// What a counter counted since it was `last`. One made again counts from 0.
fn since(now: u64, last: u64) -> u64 {
    now.checked_sub(last).unwrap_or(now)
}

/// Whether a line last written at `told` may be written again, which this notes.
fn is_due(told: &mut Option<Instant>, now: Instant) -> bool {
    let due = told.is_none_or(|told| now.saturating_duration_since(told) >= TELL_EVERY);
    if due {
        *told = Some(now);
    }
    due
}

fn tell_denied(watched: &mut Watched, look: &HubLook, now: Instant) {
    let Some(counted) = look.denied_dials else {
        return;
    };
    let packets = since(counted, std::mem::replace(&mut watched.denied, counted));
    NET_METRICS.denied_dials(packets);
    if packets > 0 && is_due(&mut watched.told_denied, now) {
        tracing::warn!(
            packets,
            "egress workers sent to destinations the node denies, and the kernel dropped it: a sandbox older than the deny lists of this start reached for one, or a worker's verdict was wrong"
        );
    }
}

impl FlowWatch {
    /// One look at the hub, and a trim begun where one is due.
    pub fn look(&self, kernel: &Arc<dyn HubKernel>, slots: &Arc<SlotBook>) {
        let look = match kernel.look() {
            Ok(look) => look,
            Err(error) => {
                if !std::mem::replace(&mut self.0.lock().failing, true) {
                    tracing::warn!(%error, "the hub's connection table was not looked at; the next look tries again");
                }
                return;
            }
        };
        NET_METRICS.connections(&look.fill, look.root_entries);
        let now = Instant::now();
        let mut watched = self.0.lock();
        watched.failing = false;
        self.tell_refused(&mut watched, &look, slots, now);
        tell_denied(&mut watched, &look, now);
        let tight = look.fill.is_tight();
        if tight && !watched.tight {
            tracing::warn!(
                entries = look.fill.entries,
                maximum = look.fill.maximum,
                "the hub's connection table is three quarters full: past its maximum the kernel drops new flows of every guest"
            );
        }
        watched.tight = tight;
        if !watched.trimming && watched.pace.is_due(&look.fill, now) {
            watched.trimming = true;
            drop(watched);
            self.begin_trim(kernel, slots, look.fill.excess());
        }
    }

    fn tell_refused(&self, watched: &mut Watched, look: &HubLook, slots: &SlotBook, now: Instant) {
        let counted = [
            look.refused_tcp,
            look.refused_datagrams,
            look.refused_direct,
        ];
        let Some(last) = watched.refused.replace(counted) else {
            return;
        };
        let [tcp, datagrams, direct] = std::array::from_fn(|at| since(counted[at], last[at]));
        for (flow, packets) in [
            (RefusedFlow::Tcp, tcp),
            (RefusedFlow::Datagrams, datagrams),
            (RefusedFlow::Direct, direct),
        ] {
            NET_METRICS.refused_flows(flow, packets);
        }
        if tcp + datagrams + direct == 0 || !is_due(&mut watched.told, now) {
            return;
        }
        let sandboxes = names(&slots.holders_of(&look.refused_taps, &[]));
        if tcp + datagrams > 0 {
            tracing::warn!(
                tcp,
                datagrams,
                %sandboxes,
                "guests open new flows past network.native.hub.flows_per_second: the packets past it are dropped"
            );
        }
        if direct > 0 {
            tracing::warn!(
                direct,
                %sandboxes,
                "guests open direct flows past network.native.workers.max_flows_per_sandbox: the packets past it are dropped"
            );
        }
    }

    /// Trims on a thread of its own: a table of millions takes seconds, and the maintenance
    /// thread has releases to serve.
    fn begin_trim(&self, kernel: &Arc<dyn HubKernel>, slots: &Arc<SlotBook>, excess: u64) {
        let (kernel, slots) = (Arc::clone(kernel), Arc::clone(slots));
        let watched = Arc::clone(&self.0);
        let body = move || {
            let started = Instant::now();
            let deleted = match kernel.trim(excess) {
                Ok(trimmed) => {
                    let zones: Vec<u16> = trimmed.zones.iter().map(|(zone, _)| *zone).collect();
                    NET_METRICS.trimmed(trimmed.deleted);
                    tracing::warn!(
                        excess,
                        deleted = trimmed.deleted,
                        kept = trimmed.level,
                        millis = started.elapsed().as_millis() as u64,
                        sandboxes = %names(&slots.holders_of(&[], &zones)),
                        "the hub's connection table was trimmed: the guests that held the most lost entries of flows that carry no connection"
                    );
                    trimmed.deleted
                }
                Err(error) => {
                    tracing::warn!(%error, "the hub's connection table was not trimmed");
                    0
                }
            };
            let mut watched = watched.lock();
            watched.pace.ended(deleted, Instant::now());
            watched.trimming = false;
        };
        let spawned = std::thread::Builder::new()
            .name("hub-trim".to_owned())
            .spawn(body);
        if let Err(error) = spawned {
            tracing::warn!(%error, "the hub's connection table was not trimmed: no thread");
            let mut watched = self.0.lock();
            watched.pace.ended(0, Instant::now());
            watched.trimming = false;
        }
    }
}

#[cfg(test)]
#[path = "flows.test.rs"]
mod tests;
