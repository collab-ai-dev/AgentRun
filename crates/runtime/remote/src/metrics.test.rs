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
        "agentrun_remote_proportional_set_bytes ",
        "agentrun_remote_decoded_cache_capacity_bytes ",
        "agentrun_remote_device_ahead_devices ",
        "agentrun_remote_device_ahead_misses_total ",
        "agentrun_remote_device_reads_waiting{kind=\"disk\"}",
        "agentrun_remote_device_reads_waiting_for_room ",
        "agentrun_remote_ublk_reads_total{",
        "agentrun_remote_fetched_bytes_total{kind=\"rootfs\"}",
        "agentrun_remote_scheduler_startup_floor_holds_total ",
        "agentrun_remote_scheduler_in_flight{class=\"startup\"}",
        "agentrun_remote_scheduler_floor{class=\"memory_fill\"}",
        "agentrun_remote_scheduler_floor{class=\"disk_fill\"}",
        "agentrun_remote_scheduler_floor_changes_total{why=\"cut\"}",
        "agentrun_remote_scheduler_window_budget_bytes ",
        "agentrun_remote_origin_first_byte_seconds{quantile=\"0.5\"}",
        "agentrun_remote_fetch_response_buffers ",
        "agentrun_remote_fetch_response_buffer_bytes{ended=\"true\"}",
        "agentrun_pager_",
        "agentrun_origin_",
        "agentrun_publication_",
    ] {
        assert!(text.contains(family), "{family} is not served");
    }
}

#[test]
fn the_proportional_set_size_is_the_rollup_s_pss_line_in_bytes() {
    let rollup = "55d0c0a00000-7ffd5b1fe000 ---p 00000000 00:00 0                          [rollup]\n\
                  Rss:              123456 kB\n\
                  Pss:               98765 kB\n\
                  Pss_Anon:          90000 kB\n\
                  Pss_File:           8765 kB\n";
    assert_eq!(proportional_set_of(rollup), Some(98_765 * 1_024));
    assert_eq!(proportional_set_of("Rss: 1 kB\nPss_Anon: 1 kB\n"), None);
    assert_eq!(proportional_set_of("Pss: many kB\n"), None);
}

/// Linux states a proportional set size of every process.
#[cfg(target_os = "linux")]
#[test]
fn the_process_reads_its_own_proportional_set_size() {
    assert!(read_proportional_set().is_some_and(|bytes| bytes > 0));
}
