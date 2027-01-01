use std::time::Duration;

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
    LOCAL.device_taken();
    LOCAL.device_taken();
    LOCAL.device_left();
    LOCAL.refill_failed();
    assert_eq!(LOCAL.hits(), 1);
    let text = TextEncoder::encode_to_string(&REGISTRY);
    assert!(text.contains("agentrun_remote_device_stock_hits_total 1\n"));
    assert!(text.contains("agentrun_remote_ublk_start_enomem_retries_total 2\n"));
    assert!(text.contains("agentrun_remote_ublk_host_device_limit 8192\n"));
    assert!(text.contains("agentrun_remote_ublk_devices_held 1\n"));
}

#[test]
fn the_read_families_encode_by_path_step_and_thread_kind() {
    static LOCAL: UblkMetrics = UblkMetrics::new();
    static REGISTRY: Registry = Registry::new();
    REGISTRY.register_collection(&LOCAL);
    LOCAL.read(ReadPath::Ring);
    LOCAL.read(ReadPath::Ring);
    LOCAL.read(ReadPath::RingThenPool);
    LOCAL.read(ReadPath::Detached);
    LOCAL.read_step(ReadStep::Ring, Duration::from_micros(120));
    LOCAL.read_step(ReadStep::Commit, Duration::from_micros(30));
    LOCAL.pool_wait(Duration::from_micros(300));
    LOCAL.read_step(ReadStep::Pool, Duration::from_micros(700));
    LOCAL.threads(ThreadKind::Ring, 64);
    LOCAL.threads(ThreadKind::Pool, 65);
    LOCAL.threads(ThreadKind::Pool, -1);
    LOCAL.busy(ThreadKind::Ring, Duration::from_millis(2));
    LOCAL.pool_queued(7);
    assert_eq!(LOCAL.reads_of(ReadPath::Ring), 2);
    assert_eq!(LOCAL.reads_of(ReadPath::Pool), 0);
    assert_eq!(
        LOCAL.steps_of(ReadStep::Ring),
        (1, Duration::from_micros(120).as_nanos() as u64)
    );
    // A pooled read's wait is not its pool step: the step is its read on the pool thread.
    assert_eq!(
        LOCAL.steps_of(ReadStep::Pool),
        (1, Duration::from_micros(700).as_nanos() as u64)
    );
    assert_eq!(LOCAL.threads_of(ThreadKind::Pool), 64);
    assert_eq!(
        LOCAL.busy_of(ThreadKind::Ring),
        Duration::from_millis(2).as_nanos() as u64
    );
    let text = TextEncoder::encode_to_string(&REGISTRY);
    assert!(
        text.contains("agentrun_remote_ublk_reads_total{path=\"ring\"} 2\n"),
        "{text}"
    );
    assert!(text.contains("agentrun_remote_ublk_reads_total{path=\"ring_then_pool\"} 1\n"));
    assert!(text.contains("agentrun_remote_ublk_reads_total{path=\"detached\"} 1\n"));
    assert!(text.contains("agentrun_remote_ublk_read_steps_total{step=\"commit\"} 1\n"));
    assert!(text.contains("agentrun_remote_ublk_threads{kind=\"pool\"} 64\n"));
    assert!(text.contains("agentrun_remote_ublk_pool_queued_tasks 7\n"));
    assert!(text.contains("agentrun_remote_ublk_read_pool_wait_seconds_bucket{le=\"0.001\"} 1\n"));
}

#[test]
fn the_stock_levels_encode_by_shape() {
    static LOCAL: UblkMetrics = UblkMetrics::new();
    static REGISTRY: Registry = Registry::new();
    REGISTRY.register_collection(&LOCAL);
    LOCAL.stock_level(StockShape::Memory, 250, 256);
    LOCAL.stock_level(StockShape::Other, 0, 1);
    assert_eq!(LOCAL.stock_of(StockShape::Memory), (250, 256));
    let text = TextEncoder::encode_to_string(&REGISTRY);
    assert!(
        text.contains("agentrun_remote_device_stock_available{shape=\"memory\"} 250\n"),
        "{text}"
    );
    assert!(text.contains("agentrun_remote_device_stock_target{shape=\"other\"} 1\n"));
    assert!(text.contains("agentrun_remote_device_stock_available{shape=\"disk\"} 0\n"));
}
