use agentrun_metrics::{Registry, TextEncoder};

use super::*;
use crate::ipam::IpamCounts;
use crate::stock::{SlotStock, StockSettings};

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
    METRICS.refused_flows(3, 0);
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
    let stock: SlotStock<u32> = SlotStock::new(StockSettings::default()).unwrap();
    METRICS.stock(&stock);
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
}
