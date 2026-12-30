//! The recording of guests' diagnostics: a create that asks for it has its guest drained every
//! drain period, and what the guest recorded goes to the diagnostics store, which the public
//! read serves for running and ended sandboxes alike.
//!
//! - The ask is on the row (`diagnostics`): the create's sampling period, list length, watermark
//!   and whether command lines are sampled, with what the sandbox was sold as.
//! - Each drain asks the guest with no sandbox lock held, bounded by [`ASK_BOUND`], and is skipped
//!   while the recovery gate refuses. The request carries a lease of the larger of three drain
//!   periods and 10 minutes, and confirms the offer of the guest's last answer whose rows the
//!   writer appended: the offer advances only then, so a batch the writer dropped is offered
//!   again. A new run's agent starts its offers again.
//! - A sentry report is kept only where something happened: lines of its log, an error, a stuck
//!   finding of its watchdog, or a sample of the guest past its watermark.

use std::sync::Arc;
use std::time::Duration;

use agentrun_domain::{SandboxClass, Size};
use agentrun_guest_wire::operations::{
    DiagnosticTrigger, GetDiagnosticsRequest, GetDiagnosticsResponse, SentryDiagnostics,
};
use agentrun_identity::{ExecutionId, SandboxId};
use agentrun_node_store::{
    DIAGNOSTICS_FILE, DiagnosticsBatch, DiagnosticsRange, DiagnosticsStore, NodeState,
    SampleRecord, Section, SentryRecord,
};
use agentrun_vmm_driver::Driver;
use ahash::AHashMap;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::engine::Engine;
use crate::error::{EngineError, Result};
use crate::metrics::{DrainEnd, METRICS};
use crate::settings::EngineSettings;
use crate::subsystems::GuestTarget;

/// The bound of one ask of a guest.
pub const ASK_BOUND: Duration = Duration::from_secs(5);

/// The shortest lease a drain gives the guest's recording.
const MIN_LEASE: Duration = Duration::from_secs(600);

/// The most samples one read answers.
pub const MAX_READ_SAMPLES: usize = 2_000;

/// A create's recording of its guest's diagnostics; a value it leaves out takes the node's.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DiagnosticsAsk {
    /// The guest's sampling period, in seconds.
    pub period_secs: Option<u32>,
    /// The processes each list of a sample names.
    pub top_n: Option<u32>,
    /// The guest's watermark, in percent.
    pub watermark_percent: Option<u32>,
    /// Whether a sample's processes carry their command lines.
    pub include_cmdline: bool,
}

/// The row's section: the ask and what the sandbox was sold as.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DiagnosticsSection {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    period_secs: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    top_n: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    watermark_percent: Option<u32>,
    include_cmdline: bool,
    /// The guest runs a sentry, whose reports the drain asks for.
    sentry: bool,
    class: String,
    template_ref: String,
    disk_mib: u64,
}

impl DiagnosticsSection {
    /// The section a create records.
    pub(crate) fn of(
        ask: &DiagnosticsAsk,
        sentry: bool,
        class: SandboxClass,
        template_ref: &str,
        disk_mib: u64,
    ) -> Option<Section> {
        let section = DiagnosticsSection {
            period_secs: ask.period_secs,
            top_n: ask.top_n,
            watermark_percent: ask.watermark_percent,
            include_cmdline: ask.include_cmdline,
            sentry,
            class: class.as_str().to_owned(),
            template_ref: template_ref.to_owned(),
            disk_mib,
        };
        serde_json::to_value(section).ok().and_then(Section::new)
    }
}

/// The recording the row's create asked for; none where it asked for none. An archive carries
/// it, so the run its resume starts is recorded as the one it resumes was.
pub fn row_diagnostics(entry: &agentrun_node_store::SandboxEntry) -> Option<DiagnosticsAsk> {
    let section = entry.record.diagnostics.as_ref()?;
    let section = section.decode::<DiagnosticsSection>().ok()?;
    Some(DiagnosticsAsk {
        period_secs: section.period_secs,
        top_n: section.top_n,
        watermark_percent: section.watermark_percent,
        include_cmdline: section.include_cmdline,
    })
}

/// The diagnostics store, where it opened, and the offers its writer confirmed by sandbox.
pub(crate) struct Recorder {
    store: Option<Arc<DiagnosticsStore>>,
    confirmed: Arc<Mutex<AHashMap<SandboxId, (ExecutionId, u64)>>>,
}

impl std::fmt::Debug for Recorder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Recorder")
            .field("open", &self.store.is_some())
            .finish_non_exhaustive()
    }
}

impl Recorder {
    /// Opens the store in the system directory; a store that does not open leaves the node
    /// recording nothing, which a read and a drain then say.
    pub(crate) fn open(settings: &EngineSettings) -> Recorder {
        let path = settings.system_dir.join(DIAGNOSTICS_FILE);
        let store = match DiagnosticsStore::open(&path, settings.diagnostics.limits) {
            Ok(store) => Some(Arc::new(store)),
            Err(error) => {
                tracing::warn!(path = %path.display(), %error, "the diagnostics store did not open: no guest is recorded");
                None
            }
        };
        Recorder {
            store,
            confirmed: Arc::new(Mutex::new(AHashMap::new())),
        }
    }

    fn store(&self) -> Result<&Arc<DiagnosticsStore>> {
        self.store.as_ref().ok_or_else(|| EngineError::Unsupported {
            what: "diagnostics: the node's diagnostics store did not open".to_owned(),
            location: snafu::location!(),
        })
    }
}

/// What one drain pass did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DrainReport {
    /// Guests asked.
    pub asked: usize,
    /// Guests that answered.
    pub answered: usize,
    /// Samples handed to the writer.
    pub samples: usize,
    /// Batches the writer's full queue dropped.
    pub dropped: usize,
}

/// One guest to drain.
#[derive(Clone, Debug)]
pub(crate) struct DrainTarget {
    target: GuestTarget,
    section: DiagnosticsSection,
    size: Size,
}

/// What one ask did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Drained {
    samples: usize,
    dropped: bool,
}

fn something_happened(sentry: &SentryDiagnostics, sampled: bool) -> bool {
    sampled
        || !sentry.log.is_empty()
        || sentry.error.is_some()
        || !sentry.health.stuck.is_empty()
        || sentry.health.table_busy
        || sentry.health.async_stuck_ms.is_some_and(|ms| ms > 0)
}

fn wire_text<T: Serialize>(value: &T) -> String {
    match serde_json::to_value(value) {
        Ok(serde_json::Value::String(text)) => text,
        _ => String::new(),
    }
}

impl<D: Driver + 'static> Engine<D> {
    /// The running guests whose create asked for diagnostics.
    pub(crate) fn diagnostics_targets(&self) -> Vec<DrainTarget> {
        let core = &self.core;
        if core.gate.in_inventory() {
            return Vec::new();
        }
        let mut targets = Vec::new();
        for (sandbox, backend, generation) in core.live.sandboxes() {
            let Some(entry) = core.row(&sandbox) else {
                continue;
            };
            if entry.state != NodeState::Running || entry.record.backend_id != Some(backend) {
                continue;
            }
            let Some(section) = entry
                .record
                .diagnostics
                .as_ref()
                .and_then(|section| section.decode::<DiagnosticsSection>().ok())
            else {
                continue;
            };
            if let Some(target) = core.target(&entry, backend, generation) {
                targets.push(DrainTarget {
                    target,
                    section,
                    size: entry.record.size,
                });
            }
        }
        // The offers of runs no longer drained are forgotten.
        let drained: ahash::AHashSet<SandboxId> = targets
            .iter()
            .map(|drain| drain.target.sandbox_id)
            .collect();
        core.diagnostics
            .confirmed
            .lock()
            .retain(|sandbox, _| drained.contains(sandbox));
        targets
    }

    /// Drains every guest that asked, at most `drain_threads` at once; what a background pass
    /// spreads over the drain period.
    pub fn drain_diagnostics(&self) -> DrainReport {
        let targets = self.diagnostics_targets();
        let threads = self.core.settings.diagnostics.drain_threads.max(1);
        let mut report = DrainReport::default();
        for chunk in targets.chunks(threads) {
            let answers: Vec<Result<Drained>> = std::thread::scope(|scope| {
                let asks: Vec<_> = chunk
                    .iter()
                    .map(|target| scope.spawn(move || self.drain_target(target)))
                    .collect();
                asks.into_iter().filter_map(|ask| ask.join().ok()).collect()
            });
            for answer in answers {
                report.asked += 1;
                if let Ok(drained) = answer {
                    report.answered += 1;
                    report.samples += drained.samples;
                    report.dropped += usize::from(drained.dropped);
                }
            }
        }
        report
    }

    /// Asks one guest for what it recorded and hands it to the writer; answers the samples
    /// handed.
    pub(crate) fn drain_one(&self, drain: &DrainTarget) -> Result<usize> {
        self.drain_target(drain).map(|drained| drained.samples)
    }

    fn drain_target(&self, drain: &DrainTarget) -> Result<Drained> {
        let drained = self.ask_and_keep(drain);
        let end = match &drained {
            Ok(_) => DrainEnd::Answered,
            Err(_) => DrainEnd::Failed,
        };
        METRICS.diagnostics_drains_total.with(end).inc();
        if let Ok(kept) = &drained {
            if kept.dropped {
                METRICS.diagnostics_batches_refused_total.inc();
            } else {
                (METRICS.diagnostics_samples_total).add(kept.samples as u64);
            }
        }
        drained
    }

    fn ask_and_keep(&self, drain: &DrainTarget) -> Result<Drained> {
        let core = &self.core;
        let store = Arc::clone(core.diagnostics.store()?);
        let settings = &core.settings.diagnostics;
        let target = &drain.target;
        let section = &drain.section;
        let sandbox = target.sandbox_id;
        let execution = target.execution_id;
        let ack_offer = core
            .diagnostics
            .confirmed
            .lock()
            .get(&sandbox)
            .filter(|(run, _)| *run == execution)
            .map(|(_, offer)| *offer);
        let lease = (settings.drain_period * 3).max(MIN_LEASE);
        let request = GetDiagnosticsRequest {
            lease_ms: u32::try_from(lease.as_millis()).unwrap_or(u32::MAX),
            period_ms: section
                .period_secs
                .unwrap_or(settings.period_secs)
                .max(1)
                .saturating_mul(1_000),
            top_n: section.top_n.unwrap_or(settings.top_n).max(1),
            include_cmdline: section.include_cmdline.then_some(true),
            watermark_percent: section
                .watermark_percent
                .unwrap_or(settings.watermark_percent)
                .min(100),
            ack_offer,
            sentry: section.sentry.then_some(true),
        };
        let answer = core
            .guest
            .diagnostics(target, &request, ASK_BOUND)
            .map_err(|error| crate::restore::guest_failure(sandbox, error))?;
        Ok(self.store_answer(&store, drain, answer))
    }

    /// Hands an answer's rows to the writer, whose append confirms its offer.
    fn store_answer(
        &self,
        store: &DiagnosticsStore,
        drain: &DrainTarget,
        answer: GetDiagnosticsResponse,
    ) -> Drained {
        let core = &self.core;
        let target = &drain.target;
        let sandbox = target.sandbox_id;
        let execution = target.execution_id;
        let stored_ms = core.now_ms();
        let execution_text = wire_text(&execution.uuid());
        let tenant = sandbox.tenant().to_string();
        let instance = serde_json::json!({
            "vcpus": drain.size.vcpus(),
            "mem_mib": drain.size.mem_mib(),
            "disk_mib": drain.section.disk_mib.max(1),
            "class": drain.section.class,
            "template_ref": drain.section.template_ref,
        });
        let sampled = !answer.samples.is_empty();
        let samples: Vec<SampleRecord> = answer
            .samples
            .iter()
            .filter_map(|sample| {
                Some(SampleRecord {
                    sandbox_id: sandbox.to_string(),
                    execution_id: execution_text.clone(),
                    tenant_id: tenant.clone(),
                    guest_ms: i64::try_from(sample.at_unix_ms).unwrap_or(i64::MAX),
                    seq: i64::try_from(sample.seq).unwrap_or(i64::MAX),
                    event: sample.trigger == DiagnosticTrigger::Event,
                    stored_ms,
                    instance: instance.clone(),
                    body: serde_json::to_value(sample).ok()?,
                })
            })
            .collect();
        let sentries: Vec<SentryRecord> = answer
            .sentries
            .iter()
            .flatten()
            .filter(|sentry| something_happened(sentry, sampled))
            .filter_map(|sentry| {
                let mut body = serde_json::to_value(sentry).ok()?;
                let object = body.as_object_mut()?;
                object.remove("dump");
                object.insert(
                    "execution_id".to_owned(),
                    serde_json::Value::String(execution_text.clone()),
                );
                object.insert("stored_at_ms".to_owned(), serde_json::json!(stored_ms));
                Some(SentryRecord {
                    sandbox_id: sandbox.to_string(),
                    tenant_id: tenant.clone(),
                    stored_ms,
                    body,
                })
            })
            .collect();
        let offer = answer.offer;
        let confirmed = Arc::clone(&core.diagnostics.confirmed);
        let confirm = move || {
            confirmed.lock().insert(sandbox, (execution, offer));
        };
        let count = samples.len();
        if samples.is_empty() && sentries.is_empty() {
            confirm();
            return Drained::default();
        }
        let handed = store.offer(DiagnosticsBatch {
            samples,
            sentries,
            confirm: Some(Box::new(confirm)),
        });
        if !handed {
            tracing::debug!(%sandbox, "the diagnostics writer's queue is full: the batch is offered again");
        }
        Drained {
            samples: if handed { count } else { 0 },
            dropped: !handed,
        }
    }

    /// The samples the node stored for `sandbox` whose guest time is within
    /// `[from_ms, to_ms]`, and its sentry reports stored within it, oldest first, at most
    /// `limit` (clamped to [`MAX_READ_SAMPLES`]). A sandbox the node holds no row and nothing
    /// stored of is not found, and neither is stock that no take handed over.
    pub fn read_diagnostics(
        &self,
        sandbox: SandboxId,
        from_ms: i64,
        to_ms: i64,
        limit: usize,
    ) -> Result<DiagnosticsRange> {
        let core = &self.core;
        core.check_alive()?;
        let store = core.diagnostics.store()?;
        let text = sandbox.to_string();
        let stored = |error| EngineError::Store {
            source: error,
            location: snafu::location!(),
        };
        let known = match core.row(&sandbox) {
            Some(row) => !crate::entry::is_stock(&row),
            None => store.holds(&text).map_err(stored)?,
        };
        if !known {
            return Err(EngineError::NotFound {
                sandbox,
                location: snafu::location!(),
            });
        }
        store
            .read(&text, from_ms, to_ms, limit.clamp(1, MAX_READ_SAMPLES))
            .map_err(stored)
    }

    /// Waits until the diagnostics writer wrote what was handed to it (tests and shutdown).
    pub fn flush_diagnostics(&self) {
        if let Some(store) = &self.core.diagnostics.store {
            store.flush();
        }
    }
}

#[cfg(test)]
#[path = "diagnostics.test.rs"]
mod tests;
