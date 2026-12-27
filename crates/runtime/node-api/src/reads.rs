//! The wire answers of the engine's reads of a sandbox's sub-resources and of the node's
//! snapshots: the internal models the control routes answer, which the public routes answer in
//! the public shape.

use agentrun_api::models as public;
use agentrun_internal_api::models as internal;
use agentrun_node::{
    BindingPhase, BindingView, DiagnosticsRange, ExportsView, GuestMetrics, GuestSentry,
    SnapshotView, UsageView,
};

use crate::error::Result;
use crate::record::{no_network, same_shape};

/// The wire status of a run's network binding: a run with no native network answers the
/// digest of the empty binding its record states.
pub(crate) fn binding_status(view: &BindingView) -> Result<internal::NetworkBindingStatus> {
    let active_digest = match &view.active_digest {
        Some(digest) => Some(digest.clone()),
        None => Some(no_network()?.policy_digest),
    };
    Ok(internal::NetworkBindingStatus {
        run_id: view.run_id.uuid(),
        operation_id: view.operation_id.map(|operation| operation.uuid()),
        desired_revision: view.desired_revision,
        prepared_revision: view.prepared_revision,
        active_revision: view.active_revision,
        last_applied_revision: view.last_applied_revision,
        recorded_revision: view.recorded_revision,
        phase: match view.phase {
            BindingPhase::Pending => internal::NetworkBindingPhase::Pending,
            BindingPhase::Preparing => internal::NetworkBindingPhase::Preparing,
            BindingPhase::Transferring => internal::NetworkBindingPhase::Transferring,
            BindingPhase::Applied => internal::NetworkBindingPhase::Applied,
            BindingPhase::Closing => internal::NetworkBindingPhase::Closing,
            BindingPhase::Closed => internal::NetworkBindingPhase::Closed,
        },
        active_digest,
        observed_at_ms: view.observed_at_ms,
        failure: view.failure.clone(),
    })
}

/// The guest's part of a usage reading: the agent's counters without its memory scope, and each
/// supervised name without the execution under it, which the usage does not name. A reading
/// whose shape does not convert is left out rather than failing the whole read.
fn guest_usage(metrics: &GuestMetrics) -> Option<internal::SandboxGuestUsage> {
    let mut value = serde_json::to_value(metrics).ok()?;
    if let Some(object) = value.as_object_mut() {
        object.remove("memory_scope");
        if let Some(supervised) = object
            .get_mut("supervised")
            .and_then(serde_json::Value::as_array_mut)
        {
            for command in supervised
                .iter_mut()
                .filter_map(serde_json::Value::as_object_mut)
            {
                command.remove("execution_id");
            }
        }
    }
    match serde_json::from_value(value) {
        Ok(guest) => Some(guest),
        Err(error) => {
            tracing::warn!(%error, "a guest's counters do not convert: they are left out");
            None
        }
    }
}

/// The wire answer of a usage reading.
pub(crate) fn usage_status(view: &UsageView) -> internal::SandboxUsage {
    internal::SandboxUsage {
        sandbox_id: view.sandbox_id.to_string(),
        execution_id: view.execution_id.uuid(),
        sampled_at_ms: u64::try_from(view.sampled_at_ms).unwrap_or(0),
        host: internal::SandboxHostUsage {
            cpu_usec: view.cpu_usec,
            memory_bytes: view.memory_bytes,
            memory_peak_bytes: view.memory_peak_bytes,
            io_read_bytes: view.io.map(|io| io.read_bytes),
            io_write_bytes: view.io.map(|io| io.write_bytes),
        },
        network: view.network.map(|traffic| internal::SandboxNetworkUsage {
            to_guest_bytes: traffic.to_guest_bytes,
            to_guest_packets: traffic.to_guest_packets,
            from_guest_bytes: traffic.from_guest_bytes,
            from_guest_packets: traffic.from_guest_packets,
            since_ms: u64::try_from(traffic.since_ms).unwrap_or(0),
        }),
        guest: view.guest.as_ref().and_then(guest_usage),
        envd: view.daemon.map(|figures| internal::SandboxEnvdUsage {
            cpu_count: figures.cpu_count,
            // Of a guest's word only a number that JSON has goes on.
            cpu_used_pct: if figures.cpu_used_pct.is_finite() {
                figures.cpu_used_pct.max(0.0)
            } else {
                0.0
            },
            mem_total: figures.mem_total,
            mem_used: figures.mem_used,
            mem_cache: figures.mem_cache,
            disk_used: figures.disk_used,
            disk_total: figures.disk_total,
        }),
        agent_unresponsive_since_ms: view
            .agent_unresponsive_since_ms
            .and_then(|ms| u64::try_from(ms).ok()),
    }
}

/// The wire answer of a sandbox's exports.
pub(crate) fn exports_status(view: &ExportsView) -> internal::NodeSandboxExports {
    internal::NodeSandboxExports {
        export_path: view.export_path.clone(),
        exports: view
            .exports
            .iter()
            .map(|export| internal::NodeExport {
                toolkit: export.toolkit.clone(),
                name: export.name.clone(),
                digest: export.digest.clone(),
                size_bytes: export.size_bytes,
                index: export.index,
                copy: None,
            })
            .collect(),
    }
}

/// The most sentries a dump answers.
pub(crate) const MAX_SENTRIES: usize = 64;
/// The most bytes of one sentry's dump.
const MAX_DUMP_BYTES: usize = 1 << 20;
/// The most bytes of one sentry's log.
const MAX_LOG_BYTES: usize = 64 << 10;

/// The head of `text` that fits `limit` bytes, cut at a character's boundary.
fn bounded(text: &str, limit: usize) -> String {
    if text.len() <= limit {
        return text.to_owned();
    }
    let mut end = limit;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_owned()
}

/// The tail of a log that fits `limit` bytes: its newest whole lines.
fn newest_lines(log: &str, limit: usize) -> String {
    if log.len() <= limit {
        return log.to_owned();
    }
    let mut start = log.len() - limit;
    while !log.is_char_boundary(start) {
        start += 1;
    }
    let tail = &log[start..];
    match tail.find('\n') {
        Some(newline) => tail[newline + 1..].to_owned(),
        None => String::new(),
    }
}

/// The wire answer of a sentry dump: at most 64 sentries, each dump at most 1 MiB and each log
/// its newest lines within 64 KiB.
pub(crate) fn sentry_dumps_status(
    sandbox: &str,
    sentries: &[GuestSentry],
) -> Result<internal::SandboxSentryDumps> {
    let sentries = sentries
        .iter()
        .take(MAX_SENTRIES)
        .map(|sentry| {
            let mut health = serde_json::to_value(&sentry.health).map_err(|error| {
                crate::error::NodeApiError::invalid(format!("a sentry's health: {error}"))
            })?;
            if let Some(object) = health.as_object_mut()
                && object
                    .get("async_stuck_ms")
                    .is_none_or(serde_json::Value::is_null)
            {
                object.insert("async_stuck_ms".to_owned(), serde_json::json!(0));
            }
            Ok(internal::SandboxSentryDump {
                launcher: match sentry.launcher {
                    agentrun_node::GuestSentryLauncher::Agent => {
                        internal::SandboxSentryLauncher::Agent
                    }
                    agentrun_node::GuestSentryLauncher::Oci => internal::SandboxSentryLauncher::Oci,
                },
                container: sentry.container.clone(),
                dump: sentry
                    .dump
                    .as_deref()
                    .map(|dump| bounded(dump, MAX_DUMP_BYTES)),
                log: newest_lines(&sentry.log, MAX_LOG_BYTES),
                health: same_shape("a sentry's health", &health)?,
                error: sentry.error.clone(),
            })
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(internal::SandboxSentryDumps {
        sandbox_id: sandbox.to_owned(),
        sentries,
    })
}

/// The public answer of a snapshot this node holds: sealed on the node, which is all a
/// standalone node offers.
pub(crate) fn snapshot_answer(view: &SnapshotView) -> public::Snapshot {
    let at = u64::try_from(view.created_at_ms).unwrap_or(0);
    public::Snapshot {
        artifact_id: view.artifact_id.to_string(),
        tenant_id: view.artifact_id.tenant().to_string(),
        state: public::ArtifactState::Ready,
        sandbox_id: Some(view.sandbox_id.to_string()),
        vcpus: Some(view.size.vcpus()),
        mem_mib: Some(view.size.mem_mib()),
        disk_mib: Some(view.disk_mib),
        created_at_ms: at,
        updated_at_ms: at,
    }
}

/// An internal answer in its public shape.
/// The range of a diagnostics read: `from_ms` (0), `to_ms` (the largest value) and `limit`
/// (2,000, clamped to it), each an int64 of at least 0 (the limit at least 1).
pub(crate) fn diagnostics_query(params: &[(String, String)]) -> Result<(i64, i64, usize)> {
    let number = |name: &str, default: i64, least: i64| -> Result<i64> {
        match crate::control::param(params, name) {
            None => Ok(default),
            Some(text) => text
                .parse::<i64>()
                .ok()
                .filter(|value| *value >= least)
                .ok_or_else(|| {
                    crate::error::NodeApiError::invalid(format!(
                        "{name}: an integer of at least {least}"
                    ))
                }),
        }
    };
    let from_ms = number("from_ms", 0, 0)?;
    let to_ms = number("to_ms", i64::MAX, 0)?;
    let limit = number("limit", 2_000, 1)?.min(2_000);
    Ok((from_ms, to_ms, usize::try_from(limit).unwrap_or(2_000)))
}

/// The wire answer of a diagnostics read.
pub(crate) fn diagnostics_status(
    sandbox: agentrun_identity::SandboxId,
    range: &DiagnosticsRange,
) -> Result<internal::SandboxDiagnostics> {
    let samples: Vec<serde_json::Value> = range
        .samples
        .iter()
        .map(|sample| {
            serde_json::json!({
                "execution_id": sample.execution_id,
                "stored_at_ms": sample.stored_ms.max(0),
                "instance": sample.instance,
                "sample": sample.body,
            })
        })
        .collect();
    let sentries: Vec<&serde_json::Value> =
        range.sentries.iter().map(|sentry| &sentry.body).collect();
    let mut answer = serde_json::json!({
        "sandbox_id": sandbox.to_string(),
        "samples": samples,
        "truncated": range.truncated,
    });
    if !sentries.is_empty() {
        answer["sentries"] = serde_json::json!(sentries);
    }
    same_shape("a diagnostics read", &answer)
}

pub(crate) fn public_of<T: serde::Serialize, U: serde::de::DeserializeOwned>(
    what: &'static str,
    value: &T,
) -> Result<U> {
    same_shape(what, value)
}

#[cfg(test)]
#[path = "reads.test.rs"]
mod tests;
