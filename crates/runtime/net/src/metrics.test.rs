use std::time::Duration;

use agentrun_metrics::{Registry, TextEncoder};

use super::*;
use crate::ipam::IpamCounts;

#[test]
fn the_families_encode_with_their_labels() {
    static METRICS: NetMetrics = NetMetrics::new();
    static REGISTRY: Registry = Registry::new();
    REGISTRY.register_collection(&METRICS);
    METRICS.admissions(3, 1);
    METRICS.marks_remaining(1_000);
    METRICS.ipam(
        IpamCounts {
            live: 5,
            sweeping: 2,
            cooling: 1,
            free: 10,
            apart: 1,
        },
        (true, false),
    );
    let fill = crate::conntrack::TableFill {
        entries: 700,
        maximum: 1_000,
    };
    METRICS.connections(&fill, Some(9));
    METRICS.refused_flows(RefusedFlow::Tcp, 3);
    METRICS.trimmed(5);
    METRICS.refused_transaction(ConnectionTable::Root);
    METRICS.answer(AdmissionOutcome::Admitted);
    METRICS.oldest_retirement(Some(std::time::Duration::from_millis(4_200)));
    METRICS.workers(&WorkerCounts {
        ready: 2,
        silent: 1,
        preparing: 3,
        version_blocked: true,
        used: 70,
        free: 30,
        unserved: 4,
        ..WorkerCounts::default()
    });
    METRICS.slots(&SlotCounts {
        ready: 7,
        held: 3,
        strays: 2,
        target: 1_024,
        waiting: 1,
        ..SlotCounts::default()
    });
    METRICS.slot_supplied(Supplied::Waited);
    METRICS.slot_doomed(Doom::Late);
    METRICS.slot_step(
        SlotStep::OwnBuild,
        StepEnd::Failed,
        Duration::from_millis(3),
    );
    METRICS.slot_step(SlotStep::Build, StepEnd::Waits, Duration::ZERO);
    METRICS.sweep_waits(Some(Duration::from_secs(7)));
    METRICS.swept(Duration::from_millis(3));
    METRICS.uplink(true);
    METRICS.early_reuse(2);
    METRICS.transaction_waited(TableSocket::HubGates, Duration::from_micros(30));
    METRICS.batch_sent(TableSocket::HubGates, 3, Duration::from_micros(30));
    METRICS.transaction_ended(TableSocket::Root, TransactionEnd::Refused);
    METRICS.leader_panicked();
    let text = TextEncoder::encode_to_string(&REGISTRY);
    assert!(text.contains("agentrun_native_admissions 3\n"), "{text}");
    assert!(text.contains("agentrun_native_marks_remaining 1000\n"));
    assert!(text.contains("agentrun_native_admission_retiring_seconds 4\n"));
    assert!(text.contains("agentrun_native_admissions_unserved 4\n"));
    assert!(text.contains("agentrun_native_worker_groups{state=\"silent\"} 1\n"));
    assert!(text.contains("agentrun_native_worker_groups{state=\"preparing\"} 3\n"));
    assert!(text.contains("agentrun_native_worker_groups{state=\"stopping\"} 0\n"));
    assert!(text.contains("agentrun_native_worker_version_blocked 1\n"));
    assert!(text.contains("agentrun_native_worker_places{state=\"free\"} 30\n"));
    assert!(
        text.contains("agentrun_native_network_ipam_slots{family=\"ipv4\",state=\"live\"} 5\n")
    );
    assert!(
        text.contains("agentrun_native_network_ipam_slots{family=\"ipv6\",state=\"live\"} 0\n")
    );
    assert!(text.contains("agentrun_native_conntrack_entries{table=\"hub\"} 700\n"));
    assert!(text.contains("agentrun_native_conntrack_entries{table=\"root\"} 9\n"));
    assert!(text.contains("agentrun_native_conntrack_maximum 1000\n"));
    assert!(text.contains("agentrun_native_flows_refused_total{protocol=\"tcp\"} 3\n"));
    assert!(text.contains("agentrun_native_conntrack_trimmed_total 5\n"));
    assert!(text.contains("agentrun_native_refused_transactions_total{table=\"root\"} 1\n"));
    assert!(text.contains("agentrun_native_sweep_waiting 2\n"));
    assert!(text.contains("agentrun_native_sweep_apart 1\n"));
    assert!(text.contains("agentrun_native_admission_answers_total{outcome=\"admitted\"} 1\n"));
    assert!(text.contains("agentrun_native_slot_stock_target 1024\n"));
    assert!(text.contains("agentrun_native_slots{place=\"ready\"} 7\n"));
    assert!(text.contains("agentrun_native_slots{place=\"stray\"} 2\n"));
    assert!(text.contains("agentrun_native_slot_waits 1\n"));
    assert!(text.contains("agentrun_native_slots_supplied_total{outcome=\"waited\"} 1\n"));
    assert!(text.contains("agentrun_native_slots_doomed_total{reason=\"late\"} 1\n"));
    assert!(
        text.contains(
            "agentrun_native_slot_steps_total{step=\"own_build\",outcome=\"failed\"} 1\n"
        )
    );
    assert!(text.contains("agentrun_native_early_reuse_total 2\n"));
    assert!(
        text.contains("agentrun_nft_transactions_total{socket=\"root\",outcome=\"refused\"} 1\n")
    );
    for (family, bucket) in [
        ("wait_seconds", "0.00005"),
        ("send_seconds", "0.00005"),
        ("batch_transactions", "4"),
    ] {
        let line =
            format!("agentrun_nft_{family}_bucket{{socket=\"hub_gates\",le=\"{bucket}\"}} 1\n");
        assert!(text.contains(&line), "{line}{text}");
    }
    assert!(text.contains("agentrun_nft_leader_panics_total 1\n"));
}
