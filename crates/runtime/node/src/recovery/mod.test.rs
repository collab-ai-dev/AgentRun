use std::panic::{AssertUnwindSafe, catch_unwind};

use agentrun_node_store::NodeState;

use crate::kp::{Crash, Point, hook};
use crate::testing::FakeNode;

#[test]
fn a_restart_killed_at_the_adoption_of_a_vmm_leaves_it_to_the_next_restart() {
    let mut node = FakeNode::new();
    let id = node.create();
    let before = node.engine().get(id).unwrap();
    node.crash();
    let reached = std::sync::Arc::new(parking_lot::Mutex::new(Vec::new()));
    let seen = std::sync::Arc::clone(&reached);
    hook::arm(move |point, _| {
        seen.lock().push(point);
        point == Point::Named("AD1")
    });
    let restarted = node.open();
    let crashed = catch_unwind(AssertUnwindSafe(|| restarted.start()));
    hook::disarm();
    assert!(
        crashed.unwrap_err().downcast_ref::<Crash>().is_some(),
        "the restart did not die at its adoption"
    );
    assert_eq!(reached.lock().last(), Some(&Point::Named("AD1")));
    restarted.halt();
    // The VMM still runs; the next restart takes inventory again and adopts it.
    assert_eq!(node.host.live_of(id).len(), 1);
    node.boot();
    let after = node.engine().get(id).unwrap();
    assert_eq!(after.state(), NodeState::Running);
    assert_eq!(after.execution_id(), before.execution_id());
    assert_eq!(after.backend_id(), before.backend_id());
}

#[test]
fn a_restart_takes_back_the_tap_queues_its_adopted_vmms_hold_for_their_runs_network() {
    let mut node = FakeNode::new();
    node.host.hold_tap_queues(2);
    let id = node.create();
    assert!(
        node.network.taken_back.lock().is_empty(),
        "a VMM the node started itself is lent its queue, not taken back from"
    );
    let generation = node.network.launched.lock()[0].1;
    node.restart();
    assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Running);
    assert_eq!(*node.network.taken_back.lock(), vec![(id, generation, 2)]);
}

#[test]
fn a_restart_sweeps_the_deltas_no_run_and_no_process_owns_and_keeps_every_live_runs() {
    let mut node = FakeNode::local();
    let id = node.create();
    let backend = node.engine().get(id).unwrap().backend_id();
    node.crash();
    let root = agentrun_chains::DeltaRoot::open(&node.settings.data_dir.join("deltas")).unwrap();
    let live: Vec<String> = std::fs::read_dir(root.vms())
        .unwrap()
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    assert!(!live.is_empty(), "the live run laid nothing out");
    let gone_process =
        agentrun_identity::BackendId::new(agentrun_identity::BackendKind::Firecracker, 1, 9_999)
            .unwrap()
            .to_string();
    root.vm(&gone_process).unwrap();
    // A process the discovery did not find whose run directory still stands (its removal
    // failed): its directory stays for its run directory alone.
    let kept_process =
        agentrun_identity::BackendId::new(agentrun_identity::BackendKind::Firecracker, 1, 9_998)
            .unwrap()
            .to_string();
    root.vm(&kept_process).unwrap();
    std::fs::write(root.vms().join(&kept_process).join("witness"), b"kept").unwrap();
    let kept_run_dir = node
        .settings
        .system_dir
        .join(agentrun_vmm_driver::jail::run_dir::VMS_DIR)
        .join(&kept_process);
    std::fs::create_dir_all(&kept_run_dir).unwrap();
    let gone_run = format!("{}.g1", crate::testing::sandbox());
    root.vm(&gone_run).unwrap();
    root.vm("not-a-run").unwrap();
    agentrun_chains::Pin::create(&root, "publish-left", std::path::Path::new("/gone")).unwrap();
    std::fs::write(root.merging().join(".x.fold.1.2.tmp"), b"partial").unwrap();

    // A witness in each live directory: a sweep that took one is not hidden by a later layout.
    for name in &live {
        let dir = root.vms().join(name);
        if std::fs::symlink_metadata(&dir).unwrap().is_dir() {
            std::fs::write(dir.join("witness"), b"live").unwrap();
        }
    }

    let engine = node.open();
    let (report, _) = engine.start().unwrap();
    node.engine = Some(engine);
    assert_eq!(report.deltas_swept, 4, "{report:?}");
    assert!(!root.vms().join(&gone_process).exists());
    assert!(
        root.vms().join(&kept_process).join("witness").exists(),
        "a process directory whose run directory stands was swept"
    );
    assert!(kept_run_dir.exists());
    assert!(!root.vms().join(&gone_run).exists());
    assert!(root.vms().join("not-a-run").exists());
    assert!(!root.pins().join("publish-left").exists());
    assert!(!root.merging().join(".x.fold.1.2.tmp").exists());
    for name in &live {
        let dir = root.vms().join(name);
        let meta = std::fs::symlink_metadata(&dir);
        assert!(meta.is_ok(), "the live run's {name} went");
        if meta.unwrap().is_dir() {
            assert!(
                dir.join("witness").exists(),
                "the live run's {name} was swept and laid out again"
            );
        }
    }
    let read = node.engine().get(id).unwrap();
    assert_eq!(read.state(), NodeState::Running);
    assert_eq!(read.backend_id(), backend);
}
