#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_domain::SandboxClass;
use agentrun_error::ErrorExt as _;
use agentrun_launch::PressureLevel;
use agentrun_node_store::{NodeState, WriterUse};

use crate::testing::{FakeNode, mutation, sandbox};
use crate::{EngineError, PauseRequest, SnapshotRequest};

/// A disk of a million MiB: the pauses of these tests have room on it.
const SIZE: u64 = 1_000_000 << 20;

fn pause() -> PauseRequest {
    PauseRequest {
        mutation: mutation(),
        filesystem_only: false,
        drop_page_cache: false,
        hook_timeout_ms: None,
        archived: false,
    }
}

/// The disk reads `used` of a million MiB; a sweep takes the reading.
fn read(node: &FakeNode, used: u64) -> PressureLevel {
    node.disk.set(SIZE, SIZE - (used << 20));
    node.engine().sweep();
    node.engine().core.pressure.lock().disk_level()
}

fn disk_full(result: Result<impl std::fmt::Debug, EngineError>) {
    let error = result.unwrap_err();
    assert!(matches!(error, EngineError::DiskFull { .. }), "{error:?}");
    assert!(error.is_retryable());
    assert_eq!(
        error.status_code(),
        agentrun_error::StatusCode::Internal(agentrun_error::InternalCode::DiskFull)
    );
}

#[test]
fn the_disk_reading_sets_the_pressure_and_critical_refuses_what_adds_bytes() {
    let node = FakeNode::new();
    let running = node.create();
    let paused = node.create();
    node.engine().pause(paused, pause()).unwrap();

    assert_eq!(read(&node, 970_000), PressureLevel::Critical);
    disk_full(node.engine().create(node.boot_request(sandbox())));
    disk_full(node.engine().pause(running, pause()));
    disk_full(node.engine().resume(paused, mutation()));
    disk_full(node.engine().snapshot(
        running,
        SnapshotRequest {
            mutation: mutation(),
            hook_timeout_ms: None,
        },
    ));
    assert_eq!(
        node.engine().get(running).unwrap().state(),
        NodeState::Running
    );
    assert_eq!(
        node.engine().get(paused).unwrap().state(),
        NodeState::Paused
    );

    // High: a best-effort start is refused, the default class admitted.
    assert_eq!(read(&node, 915_000), PressureLevel::High);
    let mut best_effort = node.boot_request(sandbox());
    best_effort.class = SandboxClass::BestEffort;
    assert!(node.engine().create(best_effort.clone()).is_err());
    node.engine().create(node.boot_request(sandbox())).unwrap();

    // Elevated: best effort is admitted.
    assert_eq!(read(&node, 865_000), PressureLevel::Elevated);
    best_effort.sandbox_id = sandbox();
    node.engine().create(best_effort).unwrap();

    // A level falls only once the reading is 0.02 below its threshold.
    assert_eq!(read(&node, 840_000), PressureLevel::Elevated);
    assert_eq!(read(&node, 500_000), PressureLevel::Normal);
    node.engine().resume(paused, mutation()).unwrap();
    assert_eq!(
        node.engine().get(paused).unwrap().state(),
        NodeState::Running
    );
}

#[test]
fn a_node_of_several_data_directories_refuses_root_full_what_its_full_shard_must_hold() {
    let node = FakeNode::local_with(|settings| {
        settings.data_dirs = vec![
            settings.data_dir.clone(),
            settings.data_dir.join("second-data"),
        ];
    });
    let first = node.settings.data_dir.clone();
    let second = first.join("second-data");
    // Each shard is read again. Not the node's pressure: here the two are one filesystem, whose use
    // is the first one's.
    let read = || node.engine().core.disk_readings.refresh();
    // A run in the first shard: the second has no room at its boot, which ties to nothing.
    node.disk.set_at(&first, 500_000);
    node.disk.set_at(&second, 980_000);
    read();
    let running = node.create();
    let generation = node
        .engine()
        .get(running)
        .unwrap()
        .entry()
        .record
        .execution_generation;
    let local = node.local.as_ref().unwrap();
    use crate::subsystems::StartAssembly as _;
    assert_eq!(local.run_data_dir(running, generation), Some(first.clone()));
    node.disk.set_at(&first, 980_000);
    node.disk.set_at(&second, 500_000);
    read();

    // A boot over holes ties nothing: it runs in the shard with room.
    let elsewhere = sandbox();
    node.engine().create(node.boot_request(elsewhere)).unwrap();
    let generation = node
        .engine()
        .get(elsewhere)
        .unwrap()
        .entry()
        .record
        .execution_generation;
    assert_eq!(local.run_data_dir(elsewhere, generation), Some(second));
    // What the full first shard must hold is refused.
    let error = node.engine().pause(running, pause()).unwrap_err();
    assert!(matches!(error, EngineError::RootFull { .. }), "{error:?}");
    assert!(error.to_string().contains("98.0 %"), "{error}");
    assert!(error.is_retryable());

    node.disk.set_at(&first, 500_000);
    read();
    node.engine().pause(running, pause()).unwrap();
}

#[test]
fn a_node_of_one_data_directory_is_never_refused_root_full() {
    let node = FakeNode::new();
    node.disk.set(SIZE, SIZE - (970_000 << 20));
    // Not swept: the pressure is not read, and the one directory is never judged alone.
    node.engine().create(node.boot_request(sandbox())).unwrap();
}

#[test]
fn a_sweep_releases_each_hold_whose_checkpoint_is_gone_past_its_grace_and_keeps_the_rest() {
    let node = FakeNode::with(crate::subsystems::TemplateHooks::default(), |settings| {
        settings.orphan_age_guard = std::time::Duration::ZERO;
    });
    let root = agentrun_chains::DeltaRoot::open(&node.settings.data_dir.join("deltas")).unwrap();
    let checkpoints = node.dir.path().join("hold-owners");
    std::fs::create_dir_all(&checkpoints).unwrap();
    let kept_owner = checkpoints.join("kept");
    std::fs::create_dir_all(&kept_owner).unwrap();
    let kept = agentrun_chains::Hold::create(&root, "kept", &kept_owner).unwrap();
    let gone_owner = checkpoints.join("gone");
    std::fs::create_dir_all(&gone_owner).unwrap();
    let gone = agentrun_chains::Hold::create(&root, "gone", &gone_owner).unwrap();
    std::fs::remove_dir(&gone_owner).unwrap();

    let report = node.engine().sweep();
    assert_eq!(report.holds_released, 1, "{report:?}");
    assert!(!gone.dir().exists());
    assert!(kept.dir().is_dir());
    assert_eq!(node.engine().sweep().holds_released, 0);
}

#[test]
fn a_sweep_keeps_a_hold_whose_checkpoint_is_gone_within_its_grace() {
    let node = FakeNode::with(crate::subsystems::TemplateHooks::default(), |settings| {
        settings.orphan_age_guard = std::time::Duration::from_secs(600);
    });
    let root = agentrun_chains::DeltaRoot::open(&node.settings.data_dir.join("deltas")).unwrap();
    let owner = node.dir.path().join("hold-owner");
    std::fs::create_dir_all(&owner).unwrap();
    let hold = agentrun_chains::Hold::create(&root, "young", &owner).unwrap();
    std::fs::remove_dir(&owner).unwrap();
    // A capture holds its deltas before it publishes its directory.
    assert_eq!(node.engine().sweep().holds_released, 0);
    assert!(hold.dir().is_dir());
}

/// A node whose orphan guard is no wait, with a checkpoint directory that nothing names.
fn node_with_an_orphan() -> (FakeNode, std::path::PathBuf) {
    let node = FakeNode::with(crate::subsystems::TemplateHooks::default(), |settings| {
        settings.orphan_age_guard = std::time::Duration::ZERO;
    });
    let orphan = node.settings.snapshots_dir().join("nobodys");
    std::fs::create_dir_all(&orphan).unwrap();
    agentrun_chains::name_boot(&node.settings.snapshots_dir(), "boot-1").unwrap();
    (node, orphan)
}

fn beside(node: &FakeNode, statements: &str) {
    agentrun_node_store::testkit::run_beside(node.engine().store().node().path(), statements)
        .unwrap();
}

#[test]
fn a_sweep_that_cannot_read_a_table_of_claims_removes_nothing() {
    for table in ["artifacts", "publication_intents"] {
        let (node, orphan) = node_with_an_orphan();
        beside(&node, &format!("ALTER TABLE {table} RENAME TO away"));
        let report = node.engine().sweep();
        assert_eq!(report.orphans_removed, 0, "{table}");
        assert!(report.orphans_incomplete, "{table}");
        assert!(orphan.is_dir(), "{table}");
        beside(&node, &format!("ALTER TABLE away RENAME TO {table}"));
        let report = node.engine().sweep();
        assert_eq!(report.orphans_removed, 1, "{table}");
        assert!(!report.orphans_incomplete, "{table}");
        assert!(!orphan.exists(), "{table}");
        // The boot the directory names is no orphan: without it a restart would discard it whole.
        let boot = agentrun_chains::boot_of(&node.settings.snapshots_dir());
        assert_eq!(boot.as_deref(), Some("boot-1"), "{table}");
    }
}

#[test]
fn a_claim_that_does_not_decode_stops_the_removal_until_its_row_is_deleted() {
    for row in [
        "INSERT INTO artifacts VALUES ('broken', 'checkpoint', 1, x'7b')",
        "INSERT INTO publication_intents VALUES ('broken', 'sending', 1, NULL, x'7b7d')",
        // A phase of no build of this node: its job may have work left.
        "INSERT INTO publication_intents VALUES ('broken', 'halfway', 1, NULL, x'7b7d')",
    ] {
        let (node, orphan) = node_with_an_orphan();
        beside(&node, row);
        let report = node.engine().sweep();
        assert!(report.orphans_incomplete, "{row}");
        assert!(orphan.is_dir(), "{row}");
        beside(
            &node,
            "DELETE FROM artifacts; DELETE FROM publication_intents;",
        );
        assert_eq!(node.engine().sweep().orphans_removed, 1, "{row}");
    }
    // A job that ended claims nothing, so what its row holds stops no pass.
    let (node, orphan) = node_with_an_orphan();
    beside(
        &node,
        "INSERT INTO publication_intents VALUES ('broken', 'failed', 1, 1, x'7b7d')",
    );
    assert_eq!(node.engine().sweep().orphans_removed, 1);
    assert!(!orphan.exists());
}

#[test]
fn a_claimed_directory_is_known_by_another_spelling_of_its_path() {
    let (node, orphan) = node_with_an_orphan();
    let snapshots = node.settings.snapshots_dir();
    let link = node.dir.path().join("another-spelling");
    std::os::unix::fs::symlink(&snapshots, &link).unwrap();
    let claimed = snapshots.join("claimed");
    std::fs::create_dir_all(&claimed).unwrap();
    beside(
        &node,
        &format!(
            "INSERT INTO artifacts VALUES ('a', 'checkpoint', 1, CAST('{{\"directory\": \"{}\"}}' AS BLOB))",
            link.join("claimed").display()
        ),
    );
    let report = node.engine().sweep();
    assert_eq!(report.orphans_removed, 1);
    assert!(claimed.is_dir());
    assert!(!orphan.exists());
}

/// Its mounts' policy never lets the expiry pause it, and nobody is there to change that: it
/// ends, rather than run on past the time it was asked for.
#[test]
fn an_expired_sandbox_whose_mounts_forbid_its_pause_is_ended() {
    let dir = tempfile::tempdir().unwrap();
    let node = FakeNode::with_mounts(
        crate::subsystems::TemplateHooks::default(),
        crate::testing::live_mounts(dir.path(), 4) as _,
    );
    let id = crate::testing::sandbox();
    let options =
        crate::testing::mounted(vec![crate::testing::live_mount("data", "/data", "vol-a")]);
    let request = node.boot_request(id);
    node.engine().create_with_options(request, options).unwrap();
    // No request leaves such a row: the lifecycle is written past the checks.
    let mut row = node.engine().get(id).unwrap().entry().to_draft();
    row.record.lifecycle.on_expiry = agentrun_node_store::ExpiryAction::Pause;
    let operation = agentrun_identity::OperationId::new_create();
    let core = &node.engine().core;
    core.commit(&operation, WriterUse::Step, id, Some(row), &[], None)
        .unwrap();
    // An idle time the node sets by itself leaves it alone.
    node.clock.advance(31 * 60 * 1_000);
    let report = node.engine().sweep();
    assert_eq!((report.own_pauses, report.own_pause_failures), (0, 0));
    assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Running);
    node.clock.advance(24 * 60 * 60 * 1_000);
    node.engine().sweep();
    let row = node.engine().core.row_any(&id).unwrap().unwrap();
    assert_eq!(row.state, NodeState::Ended);
    assert_eq!(
        row.record.end_reason.as_deref(),
        Some("expiry_pause_refused")
    );
    assert!(node.guest.script.lock().unmounted.is_empty());
}

/// What holds the mount may let it go: the expiry asks again, less and less often, and ends the
/// sandbox once that took too long.
#[test]
fn an_expired_sandbox_with_a_busy_disk_is_asked_again_for_a_time_and_then_ended() {
    let dir = tempfile::tempdir().unwrap();
    let adapter = crate::testing::live_mounts(dir.path(), 4);
    adapter.plane().reconcile(&|_| false).unwrap();
    let node = FakeNode::with_mounts(crate::subsystems::TemplateHooks::default(), adapter as _);
    let expired = |busy: bool| {
        let id = crate::testing::sandbox();
        let mut request = node.boot_request(id);
        request.lifecycle.on_expiry = agentrun_node_store::ExpiryAction::Pause;
        request.lifecycle.expiry_pause_kind =
            Some(crate::entry::disk_pause::FILESYSTEM_ONLY.to_owned());
        request.lifecycle.ttl_secs = Some(60);
        let disk = crate::testing::scratch_disk("cache");
        let options = crate::testing::mounted(vec![disk]);
        node.engine().create_with_options(request, options).unwrap();
        if busy {
            node.guest.script.lock().busy.push(id);
        }
        id
    };
    let id = expired(true);
    node.clock.advance(61_000);
    node.engine().sweep();
    let asked = node.engine().own_pause_retry(&id).unwrap();
    assert_eq!(asked.attempt, 1);
    // The wait before the next try holds for the expiry too.
    node.engine().sweep();
    assert_eq!(node.engine().own_pause_retry(&id).unwrap(), asked);
    node.clock.advance(10_001);
    node.engine().sweep();
    assert_eq!(node.engine().own_pause_retry(&id).unwrap().attempt, 2);
    assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Running);
    // Another whose process let go in time is paused.
    let freed = expired(true);
    node.clock.advance(61_000);
    node.engine().sweep();
    node.guest.script.lock().busy.retain(|busy| *busy != freed);
    node.clock.advance(10_001);
    node.engine().sweep();
    assert_eq!(node.engine().get(freed).unwrap().state(), NodeState::Paused);
    node.clock.advance(600_000);
    node.engine().sweep();
    let row = node.engine().core.row_any(&id).unwrap().unwrap();
    assert_eq!(row.state, NodeState::Ended);
    assert_eq!(
        row.record.end_reason.as_deref(),
        Some("expiry_pause_refused")
    );
}

/// The sweep takes the expired one after the other: one that cannot end now is passed over.
#[test]
fn an_expired_sandbox_that_cannot_end_yet_delays_none_behind_it() {
    let dir = tempfile::tempdir().unwrap();
    let adapter = crate::testing::live_mounts(dir.path(), 4);
    adapter.plane().reconcile(&|_| false).unwrap();
    let node = FakeNode::with_mounts(crate::subsystems::TemplateHooks::default(), adapter as _);
    let create = |pauses: bool| {
        let id = crate::testing::sandbox();
        let mut request = node.boot_request(id);
        if pauses {
            request.lifecycle.on_expiry = agentrun_node_store::ExpiryAction::Pause;
            request.lifecycle.expiry_pause_kind =
                Some(crate::entry::disk_pause::FILESYSTEM_ONLY.to_owned());
        }
        request.lifecycle.ttl_secs = Some(60);
        let options = crate::testing::mounted(vec![crate::testing::scratch_disk("cache")]);
        node.engine().create_with_options(request, options).unwrap();
        id
    };
    // On both sides of each that ends or pauses: one whose disk is busy, one that is held.
    let mut busy = Vec::new();
    let mut held = Vec::new();
    let mut ends = Vec::new();
    let mut pauses = Vec::new();
    for _ in 0..2 {
        busy.push(create(true));
        ends.push(create(false));
        held.push(create(false));
        pauses.push(create(true));
    }
    node.guest.script.lock().busy.extend(&busy);
    let core = &node.engine().core;
    let locks: Vec<_> = held
        .iter()
        .map(|id| core.locks.try_acquire(*id).unwrap())
        .collect();
    node.clock.advance(61_000);
    node.engine().sweep();
    let states = |ids: &[agentrun_identity::SandboxId]| {
        ids.iter()
            .map(|id| core.row_any(id).unwrap().unwrap().state)
            .collect::<Vec<_>>()
    };
    assert_eq!(states(&ends), [NodeState::Ended; 2]);
    assert_eq!(states(&pauses), [NodeState::Paused; 2]);
    assert_eq!(states(&busy), [NodeState::Running; 2]);
    assert_eq!(states(&held), [NodeState::Running; 2]);
    // Whoever held them let go: the next sweep ends them.
    drop(locks);
    node.engine().sweep();
    assert_eq!(states(&held), [NodeState::Ended; 2]);
}
