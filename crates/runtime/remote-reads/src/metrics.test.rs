use std::time::Duration;

use agentrun_metrics::{Registry, TextEncoder};

use super::{EngineMetrics, Read, ReadsKind};
use crate::object::BrokerKind;
use crate::scheduler::{FloorChange, RequestClass};

#[test]
fn each_broker_kind_names_its_series() {
    assert_eq!(ReadsKind::from(BrokerKind::Memory), ReadsKind::Memory);
    assert_eq!(ReadsKind::from(BrokerKind::Disk), ReadsKind::Rootfs);
    assert_eq!(ReadsKind::from(BrokerKind::Fill), ReadsKind::Fill);
}

#[test]
fn each_kind_keeps_its_part_of_a_family_and_the_sum_is_the_whole() {
    let metrics = EngineMetrics::new();
    metrics.add(Read::FetchedBytes, ReadsKind::Memory, 4096);
    metrics.add(Read::FetchedBytes, ReadsKind::Rootfs, 8192);
    metrics.add(Read::FetchedBytes, ReadsKind::Fill, 1);
    metrics.add(Read::CacheHitChunks, ReadsKind::Rootfs, 3);
    assert_eq!(metrics.reads_of(ReadsKind::Memory).fetched_bytes, 4096);
    assert_eq!(metrics.reads_of(ReadsKind::Rootfs).fetched_bytes, 8192);
    assert_eq!(metrics.reads_of(ReadsKind::Fill).fetched_bytes, 1);
    assert_eq!(metrics.reads_of(ReadsKind::Memory).cache_hit_chunks, 0);
    assert_eq!(metrics.reads().fetched_bytes, 4096 + 8192 + 1);
    assert_eq!(metrics.reads().cache_hit_chunks, 3);
}

#[test]
fn the_read_families_encode_by_kind() {
    static METRICS: EngineMetrics = EngineMetrics::new();
    static REGISTRY: Registry = Registry::new();
    REGISTRY.register_collection(&METRICS);
    METRICS.add(Read::FetchedBytes, ReadsKind::Rootfs, 8192);
    METRICS.add(Read::SourceAttempts, ReadsKind::Fill, 2);
    METRICS.startup_floor_held();
    let text = TextEncoder::encode_to_string(&REGISTRY);
    assert!(
        text.contains("agentrun_remote_fetched_bytes_total{kind=\"rootfs\"} 8192"),
        "{text}"
    );
    assert!(
        text.contains("agentrun_remote_fetched_bytes_total{kind=\"memory\"} 0"),
        "{text}"
    );
    assert!(
        text.contains("agentrun_remote_source_attempts_total{kind=\"fill\"} 2"),
        "{text}"
    );
    assert!(
        text.contains("agentrun_remote_scheduler_startup_floor_holds_total 1"),
        "{text}"
    );
}

#[test]
fn the_scheduler_families_encode_by_class_and_why() {
    static METRICS: EngineMetrics = EngineMetrics::new();
    static REGISTRY: Registry = Registry::new();
    REGISTRY.register_collection(&METRICS);
    METRICS.places(RequestClass::Startup, 3, 2);
    METRICS.floors([8, 64, 1, 1]);
    METRICS.started(RequestClass::Demand);
    METRICS.floor_changed(FloorChange::Cut { from: 8, to: 4 });
    METRICS.scheduler_bounds(128, 1024);
    METRICS.window_budget(512 << 20);
    let text = TextEncoder::encode_to_string(&REGISTRY);
    for sample in [
        "agentrun_remote_scheduler_in_flight{class=\"startup\"} 3",
        "agentrun_remote_scheduler_waiting{class=\"startup\"} 2",
        "agentrun_remote_scheduler_waiting{class=\"demand\"} 0",
        "agentrun_remote_scheduler_started_total{class=\"demand\"} 1",
        "agentrun_remote_scheduler_floor{class=\"startup\"} 8",
        "agentrun_remote_scheduler_floor{class=\"publish\"} 1",
        "agentrun_remote_scheduler_floor_changes_total{why=\"cut\"} 1",
        "agentrun_remote_scheduler_floor_changes_total{why=\"raise\"} 0",
        "agentrun_remote_scheduler_budget 128",
        "agentrun_remote_scheduler_demand_ceiling 1024",
        "agentrun_remote_scheduler_window_budget_bytes 536870912",
        "agentrun_remote_scheduler_promoted_total 0",
        "agentrun_remote_scheduler_queued_total 0",
    ] {
        assert!(text.contains(sample), "{sample}: {text}");
    }
}

#[test]
fn the_origin_s_first_byte_times_and_the_response_buffers_encode() {
    static METRICS: EngineMetrics = EngineMetrics::new();
    static REGISTRY: Registry = Registry::new();
    REGISTRY.register_collection(&METRICS);
    METRICS.first_byte_times(
        Some(Duration::from_micros(2048)),
        Some(Duration::from_millis(12)),
        None,
    );
    METRICS.response_buffer_kept(4096);
    METRICS.response_buffer_kept(1000);
    METRICS.response_buffers_ended(1000);
    METRICS.response_buffer_kept(512);
    assert_eq!(METRICS.response_buffers(), (3, 4608, 1000));
    let text = TextEncoder::encode_to_string(&REGISTRY);
    for sample in [
        "agentrun_remote_origin_first_byte_seconds{quantile=\"0.1\"} 0.002048",
        "agentrun_remote_origin_first_byte_seconds{quantile=\"0.5\"} 0.012",
        "agentrun_remote_origin_first_byte_seconds{quantile=\"0.95\"} 0",
        "agentrun_remote_fetch_response_buffers 3",
        "agentrun_remote_fetch_response_buffer_bytes{ended=\"false\"} 4608",
        "agentrun_remote_fetch_response_buffer_bytes{ended=\"true\"} 1000",
    ] {
        assert!(text.contains(sample), "{sample}: {text}");
    }
    METRICS.response_buffers_dropped(1, 1000, true);
    METRICS.response_buffers_dropped(2, 4608, false);
    assert_eq!(METRICS.response_buffers(), (0, 0, 0));
}

#[test]
fn the_rooms_held_bytes_and_the_seeded_reads_encode() {
    static METRICS: EngineMetrics = EngineMetrics::new();
    static REGISTRY: Registry = Registry::new();
    REGISTRY.register_collection(&METRICS);
    let window =
        crate::budget::ByteRoom::counted(1 << 20, METRICS.scheduler_window_held_bytes.with(()));
    let guest = crate::budget::ByteRoom::counted(
        1 << 20,
        METRICS
            .scheduler_write_behind_held_bytes
            .with(super::WriteBehindClass::Guest),
    );
    let _window = window.try_take(256 << 10).unwrap();
    let _guest = guest.try_take(4096).unwrap();
    METRICS.seeded_read();
    METRICS.seeded_read();
    assert_eq!(METRICS.seeded_reads(), 2);
    METRICS.peer_fetched(4096);
    assert_eq!(METRICS.peer_fetched_bytes(), 4096);
    METRICS.peer_read_failed(false);
    METRICS.peer_read_failed(true);
    METRICS.peer_read_failed(true);
    assert_eq!(METRICS.peer_reads_failed(), (1, 2));
    let text = TextEncoder::encode_to_string(&REGISTRY);
    for sample in [
        "agentrun_remote_scheduler_window_held_bytes 262144",
        "agentrun_remote_scheduler_write_behind_held_bytes{class=\"guest\"} 4096",
        "agentrun_remote_scheduler_write_behind_held_bytes{class=\"background\"} 0",
        "agentrun_remote_peer_seeded_reads_total 2",
        "agentrun_remote_peer_fetched_bytes_total 4096",
        "agentrun_remote_peer_failed_reads_total 1",
        "agentrun_remote_peer_busy_reads_total 2",
    ] {
        assert!(text.contains(sample), "{sample}: {text}");
    }
}
