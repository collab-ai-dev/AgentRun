use agentrun_metrics::{Registry, TextEncoder};

use super::*;

#[test]
fn the_counters_encode() {
    static LOCAL: PagerMetrics = PagerMetrics::new();
    static REGISTRY: Registry = Registry::new();
    REGISTRY.register_collection(&LOCAL);
    LOCAL.fault();
    LOCAL.served(64);
    LOCAL.zeroed(16);
    LOCAL.removed();
    LOCAL.deferred();
    LOCAL.coalesced();
    LOCAL.played(256);
    assert_eq!(LOCAL.faults(), 1);
    let text = TextEncoder::encode_to_string(&REGISTRY);
    assert!(text.contains("agentrun_pager_pages_served_total 64\n"));
    assert!(text.contains("agentrun_pager_playback_pages_total 256\n"));
}
