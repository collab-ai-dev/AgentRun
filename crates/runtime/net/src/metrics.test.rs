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
    METRICS.answer(AdmissionOutcome::Admitted);
    let stock: SlotStock<u32> = SlotStock::new(StockSettings::default()).unwrap();
    METRICS.stock(&stock);
    let text = TextEncoder::encode_to_string(&REGISTRY);
    assert!(text.contains("agentrun_native_admissions 3\n"), "{text}");
    assert!(text.contains("agentrun_native_marks_remaining 1000\n"));
    assert!(
        text.contains("agentrun_native_network_ipam_slots{family=\"ipv4\",state=\"live\"} 5\n")
    );
    assert!(
        text.contains("agentrun_native_network_ipam_slots{family=\"ipv6\",state=\"live\"} 0\n")
    );
    assert!(text.contains("agentrun_native_sweep_waiting 2\n"));
    assert!(text.contains("agentrun_native_sweep_apart 1\n"));
    assert!(text.contains("agentrun_native_admission_answers_total{outcome=\"admitted\"} 1\n"));
    assert!(text.contains("agentrun_native_slot_stock_target 1024\n"));
}
