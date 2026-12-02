#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;

use agentrun_cow::engine::{CowEngine, EngineOptions};
use agentrun_identity::SandboxId;
use agentrun_node_store::NodeState;

use super::{DISK_CHECKPOINT_FILE, DiskCheckpoint, FILESYSTEM_ONLY};
use crate::error::EngineError;
use crate::kp::{Crash, Point, hook};
use crate::testing::{FakeFault, FakeNode, mutation};
use crate::{PauseRequest, ResumeRequest};

/// Where each test writes into a disk, and what.
const AT: u64 = 1 << 20;
const PATTERN: u8 = 0x5a;

fn pause_disks() -> PauseRequest {
    PauseRequest {
        mutation: mutation(),
        filesystem_only: true,
        drop_page_cache: false,
        hook_timeout_ms: None,
        archived: false,
    }
}

/// The writers of the run of `sandbox` at `generation`.
fn writers(node: &FakeNode, sandbox: SandboxId, generation: u64) -> Vec<PathBuf> {
    let dir = node
        .local
        .as_ref()
        .unwrap()
        .run_dir(sandbox, agentrun_identity::ExecutionGeneration(generation));
    let mut found: Vec<PathBuf> = fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            name.starts_with("drive-") && name.ends_with(".cow")
        })
        .filter(|path| !agentrun_chains::writer::is_sealed(path).unwrap())
        .collect();
    found.sort();
    assert!(!found.is_empty(), "no writer in {}", dir.display());
    found
}

/// The guest writes `PATTERN` into each of its disks, as a VMM's engine does.
fn guest_writes(node: &FakeNode, sandbox: SandboxId) {
    let generation = node.engine().get(sandbox).unwrap().generation().0;
    for writer in writers(node, sandbox, generation) {
        let mut engine = CowEngine::open(&writer, EngineOptions::default()).unwrap();
        engine.write(AT, &[PATTERN; 4096]).unwrap();
        engine.flush().unwrap();
    }
}

/// Each disk of the running sandbox reads what the guest wrote before its pause.
fn reads_back(node: &FakeNode, sandbox: SandboxId) {
    let generation = node.engine().get(sandbox).unwrap().generation().0;
    for writer in writers(node, sandbox, generation) {
        let mut engine = CowEngine::open(&writer, EngineOptions::default()).unwrap();
        let mut back = [0u8; 4096];
        engine.read(AT, &mut back).unwrap();
        assert!(
            back.iter().all(|&byte| byte == PATTERN),
            "{} lost the guest's write",
            writer.display()
        );
    }
}

fn checkpoint_dir(node: &FakeNode, sandbox: SandboxId) -> PathBuf {
    let view = node.engine().get(sandbox).unwrap();
    PathBuf::from(&view.entry().record.snapshot.as_ref().unwrap().directory)
}

#[test]
fn a_pause_of_the_disks_alone_seals_them_and_a_cold_boot_resumes_over_them() {
    let node = FakeNode::local();
    let id = node.create();
    guest_writes(&node, id);

    let paused = node.engine().pause(id, pause_disks()).unwrap();
    assert_eq!(paused.state(), NodeState::Paused);
    let snapshot = paused.entry().record.snapshot.clone().unwrap();
    assert_eq!(snapshot.memory_form, FILESYSTEM_ONLY);
    assert!(snapshot.disk_chain.is_some(), "the seal held no disk");
    let calls = node.host.calls();
    assert!(calls.contains(&"end_keeping_disks"), "{calls:?}");
    assert!(!calls.contains(&"checkpoint"), "{calls:?}");
    assert_eq!(node.guest.script.lock().freezes, vec![(id, true)]);
    // The checkpoint holds its manifest and each disk's base, and no memory.
    let dir = checkpoint_dir(&node, id);
    let manifest = DiskCheckpoint::read(&dir).unwrap();
    assert!(!manifest.fingerprint.is_empty());
    let names: Vec<String> = fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    assert!(
        names.contains(&DISK_CHECKPOINT_FILE.to_owned()),
        "{names:?}"
    );
    assert!(names.iter().any(|name| name.ends_with(".img")), "{names:?}");
    assert!(
        !names.iter().any(|name| name.starts_with("memory")),
        "{names:?}"
    );
    node.engine().run_chores();

    // The resume boots: a new writer over the sealed chain, the guest's data on it.
    let resumed = node.engine().resume(id, mutation()).unwrap();
    assert_eq!(resumed.state(), NodeState::Running);
    assert_ne!(resumed.execution_id(), paused.execution_id());
    let calls = node.host.calls();
    assert!(!calls.contains(&"restore"), "{calls:?}");
    assert_eq!(calls.iter().filter(|call| **call == "create").count(), 2);
    reads_back(&node, id);

    // It pauses again, its disks alone, over the chain it stands on.
    guest_writes(&node, id);
    let again = node.engine().pause(id, pause_disks()).unwrap();
    assert_eq!(again.state(), NodeState::Paused);
    node.engine().run_chores();
    node.engine().resume(id, mutation()).unwrap();
    reads_back(&node, id);
}

#[test]
fn a_memory_pause_after_a_cold_boot_restores_its_memory() {
    let node = FakeNode::local();
    let id = node.create();
    node.engine().pause(id, pause_disks()).unwrap();
    node.engine().resume(id, mutation()).unwrap();
    guest_writes(&node, id);
    let mut memory = pause_disks();
    memory.filesystem_only = false;
    let paused = node.engine().pause(id, memory).unwrap();
    assert_eq!(
        paused.entry().record.snapshot.as_ref().unwrap().memory_form,
        "image"
    );
    node.engine().run_chores();
    node.engine().resume(id, mutation()).unwrap();
    assert!(node.host.calls().contains(&"restore"));
    reads_back(&node, id);
}

#[test]
fn a_guest_that_does_not_freeze_is_synced_and_its_disks_paused() {
    let node = FakeNode::local();
    let id = node.create();
    node.guest.script.lock().no_freeze.push(id);
    let paused = node.engine().pause(id, pause_disks()).unwrap();
    assert_eq!(paused.state(), NodeState::Paused);
    // The failed freeze was thawed, in case it froze part of the guest.
    assert_eq!(node.guest.script.lock().freezes, vec![(id, false)]);
}

#[test]
fn a_vmm_that_does_not_end_gives_the_guest_back_thawed_and_running() {
    let node = FakeNode::local();
    let id = node.create();
    node.host.inject(FakeFault::CaptureFails(
        agentrun_error::Disposition::NotApplied,
    ));
    let error = node.engine().pause(id, pause_disks()).unwrap_err();
    assert!(matches!(error, EngineError::Driver { .. }), "{error:?}");
    let row = node.engine().get(id).unwrap();
    assert_eq!(row.state(), NodeState::Running);
    assert_eq!(
        node.guest.script.lock().freezes,
        vec![(id, true), (id, false)]
    );
    // The guest pauses later.
    assert_eq!(
        node.engine().pause(id, pause_disks()).unwrap().state(),
        NodeState::Paused
    );
}

#[test]
fn a_cold_boot_runs_at_the_size_the_resume_names() {
    let node = FakeNode::local();
    let id = node.create_resizable();
    node.engine().pause(id, pause_disks()).unwrap();
    node.engine().run_chores();

    let sized = |vcpus: Option<u32>, mem_mib: Option<u64>| ResumeRequest {
        mutation: mutation(),
        vcpus,
        mem_mib,
        restart_application: false,
    };
    // Refused before anything is written: past the maxima, or off the 128 MiB steps from the
    // maximum.
    for (vcpus, mem, conflict) in [
        (Some(5), None, true),
        (Some(0), None, true),
        (None, Some(8_192), true),
        (None, Some(1_000), false),
    ] {
        let error = node
            .engine()
            .resume_with(id, sized(vcpus, mem))
            .unwrap_err();
        if conflict {
            assert!(
                matches!(error, EngineError::Conflict { .. }),
                "{vcpus:?} {mem:?}: {error:?}"
            );
        } else {
            assert!(
                matches!(error, EngineError::InvalidRequest { .. }),
                "{vcpus:?} {mem:?}: {error:?}"
            );
        }
        assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Paused);
    }
    // Smaller than the boot's memory and more vCPUs at once.
    let resumed = node
        .engine()
        .resume_with(id, sized(Some(3), Some(1_024)))
        .unwrap();
    assert_eq!(resumed.state(), NodeState::Running);
    assert_eq!(resumed.size().vcpus(), 3);
    assert_eq!(resumed.size().mem_mib(), 1_024);
    assert_eq!(resumed.entry().record.boot_shape.boot_mem_mib(), 1_024);
    assert_eq!(
        node.host.size(resumed.backend_id().unwrap()).unwrap(),
        resumed.size()
    );
    // Nothing is resized after a cold boot.
    assert_eq!(
        crate::resume_size(resumed.entry(), Some(3), Some(1_024)).unwrap(),
        None
    );
}

#[test]
fn a_fixed_boot_cold_boots_only_at_its_size() {
    let node = FakeNode::local();
    let id = node.create();
    node.engine().pause(id, pause_disks()).unwrap();
    let size = node.engine().get(id).unwrap().size();
    let error = node
        .engine()
        .resume_with(
            id,
            ResumeRequest {
                mutation: mutation(),
                vcpus: Some(size.vcpus() + 1),
                mem_mib: None,
                restart_application: false,
            },
        )
        .unwrap_err();
    assert!(matches!(error, EngineError::Conflict { .. }), "{error:?}");
}

#[test]
fn a_cold_boot_of_another_boot_of_its_template_is_refused_and_stays_paused() {
    let node = FakeNode::local();
    let id = node.create();
    node.engine().pause(id, pause_disks()).unwrap();
    // The checkpoint's boot is not the node's any more.
    let dir = checkpoint_dir(&node, id);
    let path = dir.join(DISK_CHECKPOINT_FILE);
    let mut manifest = DiskCheckpoint::read(&dir).unwrap();
    manifest.fingerprint = "0".repeat(64);
    let mut permissions = fs::metadata(&path).unwrap().permissions();
    std::os::unix::fs::PermissionsExt::set_mode(&mut permissions, 0o600);
    fs::set_permissions(&path, permissions).unwrap();
    fs::write(&path, serde_json::to_vec(&manifest).unwrap()).unwrap();
    let error = node.engine().resume(id, mutation()).unwrap_err();
    assert!(
        matches!(error, EngineError::ArtifactUnavailable { .. }),
        "{error:?}"
    );
    assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Paused);
    assert!(!node.host.calls().contains(&"create") || node.host.live().is_empty());
}

/// Every kill point and commit point a run of `command` reaches, in order.
fn points_of(command: impl FnOnce()) -> Vec<Point> {
    let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let record = std::rc::Rc::clone(&seen);
    hook::arm(move |point, _| {
        record.borrow_mut().push(point);
        false
    });
    command();
    hook::disarm();
    seen.take()
}

/// Runs `command` on `node` with a crash at its `index`-th point, then restarts the node.
fn crash_at(node: &mut FakeNode, index: usize, label: &str, command: impl FnOnce(&FakeNode)) {
    let mut seen = 0;
    hook::arm(move |_, _| {
        seen += 1;
        seen == index + 1
    });
    let outcome = catch_unwind(AssertUnwindSafe(|| command(node)));
    hook::disarm();
    let payload = outcome.expect_err(label);
    assert!(payload.downcast_ref::<Crash>().is_some(), "{label}");
    node.restart();
}

#[test]
fn a_crash_at_every_point_of_a_pause_of_the_disks_alone_is_recovered() {
    let points = {
        let node = FakeNode::local();
        let id = node.create();
        points_of(|| {
            node.engine().pause(id, pause_disks()).unwrap();
        })
    };
    assert!(points.contains(&Point::Named("P2")), "{points:?}");
    assert!(points.contains(&Point::Named("P3")), "{points:?}");
    for (index, point) in points.iter().enumerate() {
        let label = format!("crashed at point {index} ({point:?})");
        let mut node = FakeNode::local();
        let id = node.create();
        guest_writes(&node, id);
        crash_at(&mut node, index, &label, |node| {
            let _ = node.engine().pause(id, pause_disks());
        });
        node.engine().run_chores();
        let mut row = node.engine().get(id).unwrap();
        // A crash before the pause was journaled leaves the guest running, and it pauses.
        if !points[..=index].contains(&Point::AfterCommit) {
            assert_eq!(row.state(), NodeState::Running, "{label}");
            row = node.engine().pause(id, pause_disks()).unwrap();
        }
        // Recovery seals a checkpoint whose manifest is on disk, and runs the pause again
        // where the VM still runs: every later crash ends paused on the disks alone.
        assert_eq!(row.state(), NodeState::Paused, "{label}");
        assert_eq!(
            row.entry().record.snapshot.as_ref().unwrap().memory_form,
            FILESYSTEM_ONLY,
            "{label}"
        );
        node.engine().run_chores();
        let resumed = node.engine().resume(id, mutation()).unwrap();
        assert_eq!(resumed.state(), NodeState::Running, "{label}");
        reads_back(&node, id);
        assert_eq!(node.host.live().len(), 1, "{label}: {:?}", node.host.live());
    }
}

#[test]
fn a_crash_at_every_point_of_a_cold_boot_is_recovered() {
    let points = {
        let node = FakeNode::local();
        let id = node.create();
        node.engine().pause(id, pause_disks()).unwrap();
        points_of(|| {
            node.engine().resume(id, mutation()).unwrap();
        })
    };
    assert!(points.contains(&Point::Named("RS2")), "{points:?}");
    let resuming_commit = points
        .iter()
        .position(|point| *point == Point::Named("RS2"))
        .unwrap();
    for (index, point) in points.iter().enumerate() {
        let label = format!("crashed at point {index} ({point:?})");
        let mut node = FakeNode::local();
        let id = node.create();
        guest_writes(&node, id);
        node.engine().pause(id, pause_disks()).unwrap();
        node.engine().run_chores();
        crash_at(&mut node, index, &label, |node| {
            let _ = node.engine().resume(id, mutation());
        });
        let row = node.engine().get(id).unwrap();
        let booted = node.host.live().len();
        match row.state() {
            // Before the `resuming` commit nothing was written; after it, with no VM, recovery
            // boots again.
            NodeState::Paused => assert!(index < resuming_commit, "{label}"),
            NodeState::Running => {
                assert_eq!(booted, 1, "{label}");
                reads_back(&node, id);
            }
            // A boot whose VM started before the crash is never finalized.
            NodeState::Quarantined => assert!(index > resuming_commit, "{label}"),
            other => panic!("{label}: {other:?}"),
        }
        if row.state() == NodeState::Paused {
            node.engine().resume(id, mutation()).unwrap();
            reads_back(&node, id);
        }
    }
}

#[test]
fn an_expiry_that_pauses_the_disks_alone_takes_a_cold_boot_checkpoint() {
    let node = FakeNode::local();
    let id = crate::testing::sandbox();
    let mut request = node.boot_request(id);
    request.lifecycle.on_expiry = agentrun_node_store::ExpiryAction::Pause;
    request.lifecycle.expiry_pause_kind = Some(FILESYSTEM_ONLY.to_owned());
    request.lifecycle.ttl_secs = Some(1);
    node.engine().create(request).unwrap();
    node.clock.advance(5_000);
    node.engine().sweep();
    let row = node.engine().get(id).unwrap();
    assert_eq!(row.state(), NodeState::Paused);
    assert_eq!(
        row.entry().record.snapshot.as_ref().unwrap().memory_form,
        FILESYSTEM_ONLY
    );
}
