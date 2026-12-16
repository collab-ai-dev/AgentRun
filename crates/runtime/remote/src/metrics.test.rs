use agentrun_metrics::{Registry, TextEncoder};

use super::*;

#[test]
fn the_collections_the_process_serves_register_with_no_name_conflict() {
    static REGISTRY: Registry = Registry::new();
    for collection in collections() {
        REGISTRY.register_collection(*collection);
    }
    let text = TextEncoder::encode_to_string(&REGISTRY);
    assert!(
        text.contains("agentrun_metrics_name_conflicts_total 0\n"),
        "{text}"
    );
    // Its own families, its devices', its pagers', the origin client's and its publications'.
    for family in [
        "agentrun_remote_backings ",
        "agentrun_remote_decoded_cache_capacity_bytes ",
        "agentrun_remote_device_ahead_devices ",
        "agentrun_remote_device_ahead_misses_total ",
        "agentrun_remote_ublk_reads_total{",
        "agentrun_remote_fetched_bytes_total{kind=\"rootfs\"}",
        "agentrun_remote_scheduler_startup_floor_holds_total ",
        "agentrun_pager_",
        "agentrun_origin_",
        "agentrun_publication_",
    ] {
        assert!(text.contains(family), "{family} is not served");
    }
}
