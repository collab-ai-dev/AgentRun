use agentrun_metrics::{Registry, TextEncoder};

use super::*;

#[test]
fn the_families_encode() {
    static LOCAL: UblkMetrics = UblkMetrics::new();
    static REGISTRY: Registry = Registry::new();
    REGISTRY.register_collection(&LOCAL);
    LOCAL.stock_take(true);
    LOCAL.stock_take(false);
    LOCAL.enomem_retries(2);
    LOCAL.host_room(10, 8192);
    LOCAL.held(3);
    LOCAL.refill_failed();
    assert_eq!(LOCAL.hits(), 1);
    let text = TextEncoder::encode_to_string(&REGISTRY);
    assert!(text.contains("agentrun_remote_device_stock_hits_total 1\n"));
    assert!(text.contains("agentrun_remote_ublk_start_enomem_retries_total 2\n"));
    assert!(text.contains("agentrun_remote_ublk_host_device_limit 8192\n"));
}
