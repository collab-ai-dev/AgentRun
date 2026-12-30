use std::os::unix::fs::MetadataExt;

use super::*;
use crate::testing::FakeNode;

#[test]
fn a_pass_takes_the_runs_in_turn_and_forgets_those_that_ended() {
    let runs = RUNS_PER_PASS + 10;
    let mut running: BTreeMap<_, _> = (0..runs)
        .map(|_| (crate::testing::sandbox(), ExecutionGeneration(1)))
        .collect();
    let order: Vec<SandboxId> = running.keys().copied().collect();
    let ids = |turn: Vec<(SandboxId, _)>| turn.into_iter().map(|(id, _)| id).collect::<Vec<_>>();
    let mut host_bytes = HostBytes::default();
    assert_eq!(ids(host_bytes.turn(&running)), order[..RUNS_PER_PASS]);
    let second = ids(host_bytes.turn(&running));
    assert_eq!(second[..10], order[RUNS_PER_PASS..]);
    assert_eq!(second[10..], order[..RUNS_PER_PASS - 10]);

    host_bytes.samples = order.iter().zip(1..).map(|(id, n)| (*id, n)).collect();
    let (largest, all) = host_bytes.largest();
    assert_eq!(largest.len(), NAMED);
    assert_eq!(largest[0], (order[runs - 1], runs as u64));
    assert_eq!(all, (runs * (runs + 1) / 2) as u64);
    // One look at each run is enough where they are few, and one that ended is gone.
    running.retain(|id, _| *id == order[0]);
    assert_eq!(ids(host_bytes.turn(&running)), order[..1]);
    assert_eq!(host_bytes.largest(), (vec![(order[0], 1)], 1));
    running.clear();
    assert!(host_bytes.turn(&running).is_empty());
    assert_eq!(host_bytes.largest(), (Vec::new(), 0));
}

#[test]
fn a_run_holds_what_its_guest_wrote_and_no_file_that_another_name_links() {
    let node = FakeNode::local();
    let sandbox = node.create();
    let dir = std::fs::canonicalize(node.run_dir_of(sandbox)).unwrap();
    let engine = node.engine();
    let held = || {
        engine.sample_host_bytes();
        engine.core.host_bytes.lock().samples[&sandbox]
    };
    let before = held();
    let written = dir.join("written");
    std::fs::write(&written, vec![7u8; 1 << 20]).unwrap();
    let blocks = std::fs::metadata(&written).unwrap().blocks() * 512;
    assert!(blocks >= 1 << 20);
    assert_eq!(held(), before + blocks);
    std::fs::hard_link(&written, dir.parent().unwrap().join("held")).unwrap();
    assert_eq!(held(), before, "it does not go with the run");
}
