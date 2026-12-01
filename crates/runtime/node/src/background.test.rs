use std::time::{Duration, Instant};

use agentrun_node_store::NodeState;

use super::*;
use crate::testing::FakeNode;

#[test]
fn meminfo_gives_the_total_and_the_available_memory() {
    let text = "MemTotal:       16384000 kB\nMemFree:  100 kB\nMemAvailable:    8192000 kB\n";
    let reading = parse_meminfo(text).unwrap();
    assert_eq!(reading.total_bytes, 16_384_000 * 1_024);
    assert_eq!(reading.available_bytes, 8_192_000 * 1_024);
    assert!(parse_meminfo("MemTotal: 1 kB\n").is_none());
}

#[test]
fn the_chore_threads_end_a_dead_vmm_s_run() {
    let node = FakeNode::with(Default::default(), |settings| {
        settings.sweep_interval = Duration::from_secs(3_600);
        settings.agent_probe_period = Duration::from_secs(3_600);
    });
    let engine = node.engine();
    let background = engine.start_background().unwrap();
    let sandbox = node.create();
    let backend = engine.get(sandbox).unwrap().backend_id().unwrap();
    node.host.crash(backend, true);
    let until = Instant::now() + Duration::from_secs(5);
    while engine.get(sandbox).unwrap().state() != NodeState::Ended {
        assert!(Instant::now() < until, "the death was not handled");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(
        engine.get(sandbox).unwrap().end_reason(),
        Some("oom_killed")
    );
    background.stop();
    assert!(engine.ledger_view().committed.is_zero());
}
