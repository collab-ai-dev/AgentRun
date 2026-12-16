use agentrun_metrics::{Registry, TextEncoder};

use super::{EngineMetrics, Read, ReadsKind};
use crate::object::BrokerKind;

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
