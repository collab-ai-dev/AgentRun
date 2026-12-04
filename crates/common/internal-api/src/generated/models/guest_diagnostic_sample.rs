// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

/// GuestDiagnosticSample : What the guest looked like at one moment, as its agent recorded it. at_unix_ms is by the guest's clock. A timer sample exists where the guest passed a watermark or a kill is new, an event sample where the guest's OOM handling acted. A guest below its watermark has none.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GuestDiagnosticSample {
    #[serde(rename = "seq")]
    pub seq: u64,
    #[serde(rename = "at_unix_ms")]
    pub at_unix_ms: u64,
    #[serde(rename = "uptime_ms")]
    pub uptime_ms: u64,
    #[serde(rename = "trigger")]
    pub trigger: Trigger,
    #[serde(rename = "period_ms")]
    pub period_ms: u64,
    #[serde(rename = "top_n")]
    pub top_n: u64,
    #[serde(rename = "online_cpus")]
    pub online_cpus: u64,
    #[serde(rename = "load1_milli")]
    pub load1_milli: u64,
    #[serde(rename = "load5_milli")]
    pub load5_milli: u64,
    #[serde(rename = "load15_milli")]
    pub load15_milli: u64,
    #[serde(rename = "procs_running")]
    pub procs_running: u64,
    #[serde(rename = "procs_blocked")]
    pub procs_blocked: u64,
    #[serde(rename = "process_count")]
    pub process_count: u64,
    #[serde(rename = "thread_count")]
    pub thread_count: u64,
    #[serde(rename = "truncated")]
    pub truncated: bool,
    #[serde(rename = "cpu")]
    pub cpu: models::GuestDiagnosticCpu,
    #[serde(rename = "memory")]
    pub memory: models::GuestDiagnosticMemory,
    #[serde(rename = "workload", skip_serializing_if = "Option::is_none")]
    pub workload: Option<models::GuestDiagnosticWorkload>,
    #[serde(rename = "guard")]
    pub guard: models::GuestDiagnosticGuard,
    #[serde(rename = "root_used_bytes", skip_serializing_if = "Option::is_none")]
    pub root_used_bytes: Option<u64>,
    #[serde(rename = "root_total_bytes", skip_serializing_if = "Option::is_none")]
    pub root_total_bytes: Option<u64>,
    #[serde(rename = "top")]
    pub top: Vec<models::GuestDiagnosticProcess>,
    #[serde(rename = "kills")]
    pub kills: Vec<models::GuestOomKill>,
    #[serde(rename = "kernel_tasks", skip_serializing_if = "Option::is_none")]
    pub kernel_tasks: Option<Vec<String>>,
}

impl GuestDiagnosticSample {
    /// What the guest looked like at one moment, as its agent recorded it. at_unix_ms is by the guest's clock. A timer sample exists where the guest passed a watermark or a kill is new, an event sample where the guest's OOM handling acted. A guest below its watermark has none.
    pub fn new(
        seq: u64,
        at_unix_ms: u64,
        uptime_ms: u64,
        trigger: Trigger,
        period_ms: u64,
        top_n: u64,
        online_cpus: u64,
        load1_milli: u64,
        load5_milli: u64,
        load15_milli: u64,
        procs_running: u64,
        procs_blocked: u64,
        process_count: u64,
        thread_count: u64,
        truncated: bool,
        cpu: models::GuestDiagnosticCpu,
        memory: models::GuestDiagnosticMemory,
        guard: models::GuestDiagnosticGuard,
        top: Vec<models::GuestDiagnosticProcess>,
        kills: Vec<models::GuestOomKill>,
    ) -> GuestDiagnosticSample {
        GuestDiagnosticSample {
            seq,
            at_unix_ms,
            uptime_ms,
            trigger,
            period_ms,
            top_n,
            online_cpus,
            load1_milli,
            load5_milli,
            load15_milli,
            procs_running,
            procs_blocked,
            process_count,
            thread_count,
            truncated,
            cpu,
            memory,
            workload: None,
            guard,
            root_used_bytes: None,
            root_total_bytes: None,
            top,
            kills,
            kernel_tasks: None,
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum Trigger {
    #[serde(rename = "timer")]
    Timer,
    #[serde(rename = "event")]
    Event,
}

impl Default for Trigger {
    fn default() -> Trigger {
        Self::Timer
    }
}
