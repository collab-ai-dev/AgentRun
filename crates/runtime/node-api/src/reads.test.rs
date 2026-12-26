#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_api::models as public;
use agentrun_guest_wire::operations::{MemoryMetricScope, OomKill, OomScope};
use agentrun_identity::{ExecutionId, SandboxId, TenantId};
use agentrun_internal_api::models as internal;
use agentrun_node::{BindingPhase, BindingView, ExportEntry, ExportsView, GuestMetrics, UsageView};

use super::{binding_status, exports_status, public_of, usage_status};

fn sandbox() -> SandboxId {
    SandboxId::standalone_create(
        TenantId::parse("abcdefgh").unwrap(),
        agentrun_identity::NodeTag::parse("n0000001").unwrap(),
    )
}

#[test]
fn a_run_with_no_native_network_answers_the_empty_bindings_digest() {
    let view = BindingView {
        run_id: ExecutionId::from_uuid(agentrun_identity::Uuid::now_v7()),
        operation_id: None,
        desired_revision: 1,
        prepared_revision: None,
        active_revision: Some(1),
        last_applied_revision: 1,
        recorded_revision: 1,
        phase: BindingPhase::Applied,
        active_digest: None,
        observed_at_ms: 5,
        failure: None,
    };
    let status = binding_status(&view).unwrap();
    assert_eq!(status.phase, internal::NetworkBindingPhase::Applied);
    let digest = status.active_digest.clone().unwrap();
    assert!(
        digest.starts_with("sha256:") && digest.len() == 71,
        "{digest}"
    );
    let answer: public::NetworkBindingStatus = public_of("a binding", &status).unwrap();
    assert_eq!(answer.run_id, view.run_id.uuid().to_string());
    assert_eq!(answer.active_revision, Some(1));
}

#[test]
fn usage_carries_the_guests_counters_without_its_memory_scope() {
    let guest = GuestMetrics {
        load1_milli: 10,
        mem_available_bytes: 1 << 20,
        mem_total_bytes: 2 << 20,
        memory_scope: MemoryMetricScope::GuestVisibleNotHostResident,
        process_count: 3,
        uptime_us: 7,
        oom_kills: 1,
        recent_oom_kills: vec![OomKill {
            pid: 42,
            process: "worker".into(),
            at_unix_ms: 6,
            scope: OomScope::Cgroup,
            rss_bytes: Some(4096),
        }],
        supervised: vec![agentrun_guest_wire::operations::SupervisedCommand {
            name: "web".into(),
            running: true,
            execution_id: Some(17),
            restarts: 2,
            liveness_kills: 1,
            last_end: Some(agentrun_guest_wire::operations::SupervisedEnd {
                exit_code: 137,
                oom_killed: false,
                liveness: true,
                at_unix_ms: 5,
            }),
        }],
        hooks: None,
    };
    let view = UsageView {
        sandbox_id: sandbox(),
        execution_id: ExecutionId::from_uuid(agentrun_identity::Uuid::now_v7()),
        sampled_at_ms: 9,
        cpu_usec: 100,
        memory_bytes: 200,
        memory_peak_bytes: Some(300),
        io: Some(agentrun_vmm_driver::VmIo {
            read_bytes: 7,
            write_bytes: 9,
        }),
        network: Some(agentrun_node::subsystems::NetworkTraffic {
            to_guest_bytes: 5_000,
            to_guest_packets: 4,
            from_guest_bytes: 300,
            from_guest_packets: 3,
            since_ms: 1_700_000_000_000,
        }),
        guest: Some(guest),
        daemon: Some(agentrun_node::DaemonFigures {
            cpu_count: 2,
            cpu_used_pct: 12.5,
            mem_total: 512 << 20,
            mem_used: 100 << 20,
            mem_cache: Some(0),
            disk_used: None,
            disk_total: Some(1 << 30),
        }),
        agent_unresponsive_since_ms: Some(1_700_000_000_000),
    };
    let usage = usage_status(&view);
    assert_eq!(usage.agent_unresponsive_since_ms, Some(1_700_000_000_000));
    let held = usage.guest.as_ref().unwrap();
    assert_eq!((held.process_count, held.oom_kills), (3, 1));
    assert_eq!(held.recent_oom_kills.len(), 1);
    // A supervised name converts without the execution under it.
    assert_eq!(held.supervised.len(), 1);
    assert_eq!(
        (
            held.supervised[0].restarts,
            held.supervised[0].liveness_kills
        ),
        (2, 1)
    );
    let answer: public::SandboxUsage = public_of("usage", &usage).unwrap();
    let host = &answer.host;
    assert_eq!(host.cpu_usec, 100);
    assert_eq!(host.memory_peak_bytes, Some(300));
    assert_eq!(
        (host.io_read_bytes, host.io_write_bytes),
        (Some(7), Some(9))
    );
    let network = answer.network.as_ref().unwrap();
    assert_eq!(
        (network.to_guest_bytes, network.from_guest_bytes),
        (5_000, 300)
    );
    assert_eq!(
        (network.to_guest_packets, network.from_guest_packets),
        (4, 3)
    );
    assert_eq!(network.since_ms, 1_700_000_000_000);
    let envd = answer.envd.as_ref().unwrap();
    assert_eq!((envd.cpu_count, envd.cpu_used_pct), (2, 12.5));
    assert_eq!((envd.mem_total, envd.mem_used), (512 << 20, 100 << 20));
    assert_eq!(
        (envd.mem_cache, envd.disk_used, envd.disk_total),
        (Some(0), None, Some(1 << 30))
    );
    let guest = answer.guest.unwrap();
    assert_eq!(guest.uptime_us, 7);
    assert_eq!(guest.supervised[0].name, "web");
    assert!(guest.supervised[0].last_end.as_ref().unwrap().liveness);
    // A silent guest leaves its part out.
    let bare = usage_status(&UsageView {
        guest: None,
        daemon: None,
        network: None,
        memory_peak_bytes: None,
        io: None,
        ..view
    });
    assert!(bare.guest.is_none() && bare.envd.is_none());
    assert!(
        bare.network.is_none(),
        "a guest nothing counts has no zeros"
    );
    assert_eq!(
        (bare.host.memory_peak_bytes, bare.host.io_read_bytes),
        (None, None)
    );
    // An agent that answers is reported answering.
    let answering = usage_status(&UsageView {
        agent_unresponsive_since_ms: None,
        ..bare_view()
    });
    assert!(answering.agent_unresponsive_since_ms.is_none());
}

fn bare_view() -> UsageView {
    UsageView {
        sandbox_id: sandbox(),
        execution_id: ExecutionId::from_uuid(agentrun_identity::Uuid::now_v7()),
        sampled_at_ms: 9,
        cpu_usec: 100,
        memory_bytes: 200,
        memory_peak_bytes: None,
        io: None,
        network: None,
        guest: None,
        daemon: None,
        agent_unresponsive_since_ms: Some(5),
    }
}

#[test]
fn exports_answer_each_entry_with_its_index() {
    let view = ExportsView {
        export_path: Some("/exports".into()),
        exports: vec![ExportEntry {
            toolkit: "tk".into(),
            name: "tools".into(),
            digest: format!("sha256:{}", "a".repeat(64)),
            size_bytes: 4096,
            copy: None,
            index: 2,
        }],
    };
    let status = exports_status(&view);
    assert_eq!(status.exports[0].index, 2);
    let answer: public::SandboxExports = public_of("exports", &status).unwrap();
    assert_eq!(answer.export_path.as_deref(), Some("/exports"));
    assert_eq!(answer.exports[0].name, "tools");
}

#[test]
fn a_sentry_dump_answers_bounded_parts_and_the_watchdogs_check() {
    use agentrun_guest_wire::operations::{SentryDiagnostics, SentryHealth, SentryLauncher};
    let long_log: String = (0..10_000).map(|i| format!("{{\"line\":{i}}}\n")).collect();
    let sentry = SentryDiagnostics {
        launcher: SentryLauncher::Oci,
        container: Some("web".into()),
        log: long_log,
        log_dropped_bytes: 0,
        metrics: Vec::new(),
        health: SentryHealth {
            timeout_ms: 1_000,
            table_busy: false,
            stuck: Vec::new(),
            async_stuck_ms: None,
        },
        dump: Some("x".repeat(2 << 20)),
        error: None,
    };
    let sentries = vec![sentry; 70];
    let status = super::sentry_dumps_status("sbx", &sentries).unwrap();
    assert_eq!(status.sentries.len(), 64);
    let first = &status.sentries[0];
    assert_eq!(first.dump.as_ref().unwrap().len(), 1 << 20);
    assert!(first.log.len() <= 64 << 10);
    assert!(first.log.starts_with("{\"line\""), "whole lines only");
    assert_eq!(first.health.async_stuck_ms, 0);
    let answer: public::SandboxSentryDumps = public_of("dumps", &status).unwrap();
    assert_eq!(answer.sentries[0].container.as_deref(), Some("web"));
}
