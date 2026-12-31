#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::time::Duration;

use agentrun_cow::engine::{CowEngine, EngineOptions};
use agentrun_identity::SandboxId;
use agentrun_node_store::NodeState;

use super::{DISK_CHECKPOINT_FILE, DiskCheckpoint, FILESYSTEM_ONLY};
use crate::error::EngineError;
use crate::kp::{Crash, Point, hook};
use crate::testing::{FakeFault, FakeNode, live_mount, live_mounts, mounted, mutation, sandbox};
use crate::{Clock, PauseRequest, ResumeRequest};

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
    assert!(calls.contains(&"checkpoint_disks"), "{calls:?}");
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

/// A new kernel and a new agent know nothing of what the paused guest was told.
#[test]
fn a_cold_boot_tells_its_guest_what_the_row_asks() {
    let node = FakeNode::local();
    let ask = agentrun_domain::IdleReclaimAsk::checked(60, None, None).unwrap();
    for (early_kill, idle_reclaim) in [(None, None), (Some(false), ask)] {
        let id = crate::testing::sandbox();
        let options = crate::StartOptions {
            early_kill,
            idle_reclaim,
            ..crate::StartOptions::default()
        };
        node.engine()
            .create_with_options(node.boot_request(id), options)
            .unwrap();
        node.engine().pause(id, pause_disks()).unwrap();
        node.engine().run_chores();
        node.guest.script.lock().guards.clear();
        node.guest.script.lock().settings.clear();
        let resumed = node.engine().resume(id, mutation()).unwrap();
        assert_eq!(resumed.entry().record.early_kill, early_kill);
        let script = node.guest.script.lock();
        let guards: Vec<_> = early_kill.map(|early| (id, early)).into_iter().collect();
        assert_eq!(script.guards, guards);
        assert_eq!(script.settings.len(), 1);
        let settings = script.settings[0].1;
        assert_eq!(settings.trim_free_lists_secs, Some(10));
        let after = settings.idle_reclaim.map(|idle| idle.after_secs);
        assert_eq!(after, idle_reclaim.map(|ask| ask.after_secs()));
    }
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
fn a_guest_that_does_not_freeze_is_synced() {
    let node = FakeNode::local();
    let id = node.create();
    node.guest.script.lock().no_freeze.push(id);
    node.engine().pause(id, pause_disks()).unwrap();
    let budget = node.engine().core.settings.reclaim_step_budget;
    let sync = agentrun_guest_wire::operations::ReclaimStep::Sync;
    assert_eq!(
        node.guest.script.lock().sheds,
        vec![(id, vec![sync], budget)]
    );
}

#[test]
fn a_pause_with_memory_sheds_with_the_steps_of_the_node_file() {
    use agentrun_guest_wire::operations::ReclaimStep::{CompactMemory, DropCaches, Sync};
    for (named, drops, asked) in [
        (vec![Sync], false, Some(vec![Sync])),
        (vec![Sync], true, Some(vec![Sync, DropCaches])),
        (vec![], true, Some(vec![DropCaches])),
        // The order is the file's, and no step is sent twice.
        (
            vec![DropCaches, CompactMemory],
            true,
            Some(vec![DropCaches, CompactMemory]),
        ),
        (vec![], false, None),
    ] {
        let steps = named.clone();
        let node = FakeNode::local_with(move |settings| settings.reclaim_steps = steps);
        let id = node.create();
        let request = PauseRequest {
            filesystem_only: false,
            drop_page_cache: drops,
            ..pause_disks()
        };
        node.engine().pause(id, request).unwrap();
        let sheds = node.guest.script.lock().sheds.clone();
        let sent: Vec<_> = sheds.into_iter().map(|(_, steps, _)| steps).collect();
        assert_eq!(sent, asked.into_iter().collect::<Vec<_>>(), "{named:?}");
    }
}

/// The VM ends with its memory: a page that only the guest holds is gone for good.
#[test]
fn a_pause_of_the_disks_writes_the_kept_live_mounts_back_first() {
    let dir = tempfile::tempdir().unwrap();
    let node = FakeNode::local_with_mounts(live_mounts(dir.path(), 4) as _);
    let id = sandbox();
    let mut options = mounted(vec![live_mount("data", "/data", "vol-a")]);
    options.mounts.live_fs = Some(agentrun_mounts::LiveFsCapture::RemountOnResume);
    options.mounts.hold_budget_ms = Some(12_345);
    node.engine()
        .create_with_options(node.boot_request(id), options)
        .unwrap();
    node.engine().pause(id, pause_disks()).unwrap();
    let script = node.guest.script.lock();
    let paths = vec!["/data".to_owned()];
    assert_eq!(
        script.holds,
        vec![(id, paths, Duration::from_millis(12_345), true)]
    );
    assert_eq!(script.freezes, vec![(id, true)]);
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
        let id = create_with_env(&node);
        points_of(|| {
            node.engine().pause(id, pause_disks()).unwrap();
        })
    };
    assert!(points.contains(&Point::Named("P2")), "{points:?}");
    assert!(points.contains(&Point::Named("P3")), "{points:?}");
    for (index, point) in points.iter().enumerate() {
        let label = format!("crashed at point {index} ({point:?})");
        let mut node = FakeNode::local();
        let id = create_with_env(&node);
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
        assert_eq!(guest_env(&node, id).2, env(&[("TOKEN", "a")]), "{label}");
        assert_eq!(node.host.live().len(), 1, "{label}: {:?}", node.host.live());
    }
}

#[test]
fn a_crash_at_every_point_of_a_cold_boot_is_recovered() {
    let points = {
        let node = FakeNode::local();
        let id = create_with_env(&node);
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
        let id = create_with_env(&node);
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
                assert_eq!(guest_env(&node, id).2, env(&[("TOKEN", "a")]), "{label}");
            }
            // A boot whose VM started before the crash is never finalized.
            NodeState::Quarantined => assert!(index > resuming_commit, "{label}"),
            other => panic!("{label}: {other:?}"),
        }
        if row.state() == NodeState::Paused {
            node.engine().resume(id, mutation()).unwrap();
            reads_back(&node, id);
            assert_eq!(guest_env(&node, id).2, env(&[("TOKEN", "a")]), "{label}");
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

/// A local node whose guest holds a `before_checkpoint` hook that aborts, and a sandbox that
/// pauses at its expiry.
fn aborting_at_expiry(to_disks_alone: bool) -> (FakeNode, SandboxId) {
    let node = FakeNode::local_hooked(crate::subsystems::TemplateHooks {
        before_checkpoint: true,
        after_restore: false,
    });
    let id = crate::testing::sandbox();
    let mut request = node.boot_request(id);
    request.lifecycle.on_expiry = agentrun_node_store::ExpiryAction::Pause;
    request.lifecycle.ttl_secs = Some(1);
    node.engine().create(request).unwrap();
    {
        let mut script = node.guest.script.lock();
        script.abort_before_checkpoint.push(id);
        script.abort_to_disks_alone = to_disks_alone;
    }
    (node, id)
}

fn checkpoint_hooks(node: &FakeNode, id: SandboxId) -> usize {
    node.guest
        .script
        .lock()
        .hooks
        .iter()
        .filter(|(s, p, _)| *s == id && *p == crate::subsystems::HookPoint::BeforeCheckpoint)
        .count()
}

#[test]
fn an_expiry_whose_hook_aborts_to_the_disks_alone_pauses_them_with_no_hook() {
    let (node, id) = aborting_at_expiry(true);
    node.clock.advance(5_000);
    node.engine().sweep();
    let row = node.engine().get(id).unwrap();
    assert_eq!(row.state(), NodeState::Paused);
    assert_eq!(
        row.entry().record.snapshot.as_ref().unwrap().memory_form,
        FILESYSTEM_ONLY
    );
    // The memory pause asked the hook once; the disk-only pause asked it nothing.
    assert_eq!(checkpoint_hooks(&node, id), 1);
    // It resumes by a cold boot.
    node.engine().resume(id, mutation()).unwrap();
    assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Running);
}

#[test]
fn an_expiry_whose_hook_aborts_to_a_kill_ends_the_sandbox() {
    let (node, id) = aborting_at_expiry(false);
    node.clock.advance(5_000);
    node.engine().sweep();
    let row = node.engine().get(id).unwrap();
    assert_eq!(row.state(), NodeState::Ended);
    assert_eq!(
        row.entry().record.end_reason.as_deref(),
        Some("hook_aborted")
    );
}

#[test]
fn an_expiry_whose_disk_only_fallback_fails_is_killed() {
    let (node, id) = aborting_at_expiry(true);
    node.host.inject(FakeFault::CaptureFails(
        agentrun_vmm_driver::Disposition::StillRunning,
    ));
    node.clock.advance(5_000);
    node.engine().sweep();
    let row = node.engine().get(id).unwrap();
    assert_eq!(row.state(), NodeState::Ended);
    assert_eq!(
        row.entry().record.end_reason.as_deref(),
        Some("hook_aborted")
    );
    assert_eq!(checkpoint_hooks(&node, id), 1);
}

fn env(pairs: &[(&str, &str)]) -> std::collections::BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
        .collect()
}

/// A running sandbox created with an environment.
fn create_with_env(node: &FakeNode) -> SandboxId {
    let id = crate::testing::sandbox();
    node.engine()
        .create_with_options(
            node.boot_request(id),
            crate::StartOptions {
                environment: env(&[("TOKEN", "a")]),
                ..crate::StartOptions::default()
            },
        )
        .unwrap();
    id
}

/// The map the guest of `id` holds now, with its epoch and revision.
fn guest_env(
    node: &FakeNode,
    id: SandboxId,
) -> (String, u64, std::collections::BTreeMap<String, String>) {
    node.guest.script.lock().environments[&id].clone()
}

/// Rewrites the boot record of the row of `id`.
fn rewrite_boot(node: &FakeNode, id: SandboxId, change: impl FnOnce(&mut super::BootRecord)) {
    let core = &node.engine().core;
    let row = core.row(&id).unwrap();
    let mut draft = row.to_draft();
    let mut boot = super::BootRecord::of(&row.record)
        .unwrap()
        .unwrap_or_default();
    change(&mut boot);
    boot.write(&mut draft.record).unwrap();
    core.commit(
        &agentrun_identity::OperationId::new_create(),
        agentrun_node_store::WriterUse::Step,
        id,
        Some(draft),
        &[],
        None,
    )
    .unwrap();
}

fn application(argv0: &str) -> agentrun_guest_wire::operations::StartApplicationRequest {
    serde_json::from_value(serde_json::json!({
        "command": {"argv": [argv0, "serve"]},
        "readiness": {"probe": {"kind": "tcp", "port": 8000}, "period_ms": 10, "timeout_ms": 2000}
    }))
    .unwrap()
}

#[test]
fn a_create_records_its_environment_in_the_boot_record() {
    let node = FakeNode::local();
    let id = create_with_env(&node);
    let row = node.engine().get(id).unwrap();
    let boot = super::BootRecord::of(&row.entry().record).unwrap().unwrap();
    assert_eq!(boot.environment, Some(env(&[("TOKEN", "a")])));
    assert_eq!(boot.application, None);
}

#[test]
fn a_cold_boot_delivers_the_environment_the_guest_ran_with() {
    let node = FakeNode::local();
    let id = create_with_env(&node);
    let (epoch, revision, _) = guest_env(&node, id);
    node.engine()
        .update_environment(
            id,
            crate::EnvironmentUpdate {
                mutation: mutation(),
                expected_epoch: epoch.clone(),
                expected_revision: revision,
                change: crate::EnvironmentChange::Patch,
                entries: env(&[("MODE", "b")]),
                remove: Vec::new(),
                reader_gid: None,
            },
        )
        .unwrap();
    let paused = node.engine().pause(id, pause_disks()).unwrap();
    let boot = super::BootRecord::of(&paused.entry().record)
        .unwrap()
        .unwrap();
    assert_eq!(
        boot.environment,
        Some(env(&[("MODE", "b"), ("TOKEN", "a")]))
    );
    node.engine().run_chores();
    let resumed = node.engine().resume(id, mutation()).unwrap();
    assert_eq!(resumed.state(), NodeState::Running);
    // The booted guest holds the map under its new run's epoch, at its first revision.
    let (booted_epoch, booted_revision, map) = guest_env(&node, id);
    assert_ne!(booted_epoch, epoch);
    assert_eq!(booted_revision, 1);
    assert_eq!(map, env(&[("MODE", "b"), ("TOKEN", "a")]));
    let view = crate::entry::environment::environment_of(resumed.entry())
        .unwrap()
        .unwrap();
    assert_eq!(view.epoch, booted_epoch);
    assert_eq!(view.names, vec!["MODE".to_owned(), "TOKEN".to_owned()]);
}

#[test]
fn a_cold_boot_launches_the_application_of_its_boot_record() {
    let node = FakeNode::local();
    let id = create_with_env(&node);
    node.engine().pause(id, pause_disks()).unwrap();
    rewrite_boot(&node, id, |boot| {
        boot.application = Some(application("server"))
    });
    node.engine().run_chores();
    node.engine().resume(id, mutation()).unwrap();
    let script = node.guest.script.lock();
    assert_eq!(
        script.launched,
        vec![(id, vec!["server".to_owned(), "serve".to_owned()])]
    );
    assert!(script.probes >= 1);
}

#[test]
fn a_cold_boot_hands_over_the_hooks_of_its_boot_record() {
    let node = FakeNode::local();
    let id = create_with_env(&node);
    node.engine().pause(id, pause_disks()).unwrap();
    let hooks: agentrun_guest_wire::operations::SetHooksRequest =
        serde_json::from_value(serde_json::json!({
            "env": {},
            "before_checkpoint": {
                "action": {"kind": "exec", "argv": ["flush"]},
                "mode": "sync",
                "on_failure": "ignore",
                "timeout_ms": 1000,
            },
        }))
        .unwrap();
    let held = hooks.clone();
    rewrite_boot(&node, id, |boot| boot.hooks = Some(held));
    node.engine().run_chores();
    node.engine().resume(id, mutation()).unwrap();
    let script = node.guest.script.lock();
    assert_eq!(script.hooks_set.len(), 1);
    assert_eq!(script.hooks_set[0].0, id);
    assert_eq!(script.hooks_set[0].2, hooks);
}

/// The memory that a restore finds its application in goes with a pause of the disks alone: the
/// boot after it starts the same again, also where the restore ran on another node than the
/// captured guest.
#[test]
fn a_restored_sandbox_boots_over_its_disks_with_what_its_source_was_started_with() {
    let node = FakeNode::local();
    let engine = node.engine();
    let source = create_with_env(&node);
    engine.pause(source, pause_disks()).unwrap();
    let hooks: agentrun_guest_wire::operations::SetHooksRequest =
        serde_json::from_value(serde_json::json!({
            "env": {},
            "after_restore": {
                "action": {"kind": "exec", "argv": ["reload"]},
                "mode": "sync",
                "on_failure": "ignore",
                "timeout_ms": 1000,
            },
        }))
        .unwrap();
    let held = hooks.clone();
    rewrite_boot(&node, source, |boot| {
        boot.application = Some(application("server"));
        boot.hooks = Some(held);
    });
    engine.run_chores();
    engine.resume(source, mutation()).unwrap();
    let remote = node.publish_remote_of(source);
    let name = crate::entry::carried_start::GUEST_START;
    assert!(remote.files.iter().any(|file| file.name == name));
    let mut elsewhere = remote.clone();
    elsewhere.artifact_id = agentrun_identity::ArtifactId::new_v7(false, crate::testing::tenant());

    // The captured guest's checkpoint on its own node, and the same as another node has it.
    let held = crate::SnapshotRequest {
        mutation: mutation(),
        hook_timeout_ms: None,
    };
    let artifact_id = engine.snapshot(source, held).unwrap().artifact_id;
    let here = sandbox();
    let mut of_held = node.boot_request(here);
    of_held.source = crate::StartSource::Checkpoint { artifact_id };
    engine.create(of_held).unwrap();
    let there = sandbox();
    engine
        .create_from_remote(node.remote_request(there, &elsewhere), elsewhere)
        .unwrap();
    for id in [here, there] {
        let started = |node: &FakeNode| {
            let script = node.guest.script.lock();
            let launched = script.launched.iter().filter(|(of, _)| *of == id).count();
            let handed = script.hooks_set.iter().filter(|(of, ..)| *of == id);
            (
                launched,
                handed
                    .map(|(_, _, hooks)| hooks.clone())
                    .collect::<Vec<_>>(),
            )
        };
        assert_eq!(started(&node), (0, Vec::new()), "the memory holds both");
        engine.pause(id, pause_disks()).unwrap();
        engine.run_chores();
        engine.resume(id, mutation()).unwrap();
        assert_eq!(started(&node), (1, vec![hooks.clone()]));
    }
}

#[test]
fn a_cold_boot_whose_application_is_never_ready_stays_paused() {
    let node = FakeNode::local();
    let id = create_with_env(&node);
    node.engine().pause(id, pause_disks()).unwrap();
    rewrite_boot(&node, id, |boot| {
        boot.application = Some(application("stuck"))
    });
    node.guest
        .script
        .lock()
        .never_ready
        .push("stuck".to_owned());
    node.engine().run_chores();
    let error = node.engine().resume(id, mutation()).unwrap_err();
    assert!(matches!(error, EngineError::StartFailed { .. }), "{error}");
    assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Paused);
    assert!(node.host.live().is_empty(), "{:?}", node.host.live());
    // It boots once the application comes up.
    node.guest.script.lock().never_ready.clear();
    node.engine().resume(id, mutation()).unwrap();
    assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Running);
}

#[test]
fn a_cold_boot_asked_to_restart_an_application_it_does_not_declare_is_invalid() {
    let node = FakeNode::local();
    let id = create_with_env(&node);
    node.engine().pause(id, pause_disks()).unwrap();
    node.engine().run_chores();
    let error = node
        .engine()
        .resume_with(
            id,
            ResumeRequest {
                restart_application: true,
                ..ResumeRequest::plain(mutation())
            },
        )
        .unwrap_err();
    assert!(
        matches!(error, EngineError::InvalidRequest { .. }),
        "{error}"
    );
    assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Paused);
    // With a declared start the boot launches it, once.
    rewrite_boot(&node, id, |boot| {
        boot.application = Some(application("server"))
    });
    node.engine()
        .resume_with(
            id,
            ResumeRequest {
                restart_application: true,
                ..ResumeRequest::plain(mutation())
            },
        )
        .unwrap();
    let script = node.guest.script.lock();
    assert_eq!(script.launched.len(), 1);
    assert!(script.restarts.is_empty(), "{:?}", script.restarts);
}

#[test]
fn a_pause_of_the_disks_alone_is_archived_and_its_archived_resume_boots_it() {
    // A disk the guest wrote to is published with what it wrote: a filesystem the node knows.
    let base = tempfile::tempdir().unwrap();
    let node = crate::entry::publish::tests::local_node_over_ext4(base.path());
    let id = create_with_env(&node);
    guest_writes(&node, id);
    let paused = node
        .engine()
        .pause(
            id,
            PauseRequest {
                archived: true,
                ..pause_disks()
            },
        )
        .unwrap();
    let artifact = paused.checkpoint().unwrap();
    // The checkpoint carries its boot record, for whichever node boots it.
    let manifest = DiskCheckpoint::read(&checkpoint_dir(&node, id)).unwrap();
    assert_eq!(
        manifest.boot.as_ref().unwrap().environment,
        Some(env(&[("TOKEN", "a")]))
    );
    for _ in 0..6 {
        node.clock.advance(1_000);
        node.engine().run_chores();
        node.engine().run_archives();
        for status in node.engine().owed_publications().unwrap() {
            node.engine().turn_publication(status.artifact_id).unwrap();
        }
    }
    assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Ended);
    assert_eq!(node.archives.commits.lock().len(), 1);
    // The archived resume boots the disks and applies the boot record the checkpoint carries.
    let mut request = node.boot_request(id);
    request.source = crate::StartSource::Checkpoint {
        artifact_id: artifact,
    };
    request.digest = agentrun_identity::SemanticDigest::of_bytes(b"archived resume");
    let restored = node
        .engine()
        .restore_archived(
            request,
            crate::ArchivedLease {
                tenancy: agentrun_identity::Tenancy(1),
                lease_until_ms: node.clock.now_ms() + 900_000,
                execution: None,
            },
            None,
            crate::StartOptions::default(),
        )
        .unwrap();
    assert_eq!(restored.sandbox.state(), NodeState::Running);
    let calls = node.host.calls();
    assert!(!calls.contains(&"restore"), "{calls:?}");
    reads_back(&node, id);
    assert_eq!(guest_env(&node, id).2, env(&[("TOKEN", "a")]));
    let boot = super::BootRecord::of(&restored.sandbox.entry().record)
        .unwrap()
        .unwrap();
    assert_eq!(boot.environment, Some(env(&[("TOKEN", "a")])));
}

/// A node's file and binaries change between a pause of the disks alone and its resume: the disks
/// depend on none of what the boot brings anew.
#[test]
fn the_disks_bind_a_boot_to_their_template_and_not_to_the_node_s_kernel_or_agent() {
    use agentrun_vmm_ir::{Backend, GuestArch, GuestRuntime, HostPath, Root};

    let node = FakeNode::local();
    let template = node
        .engine()
        .core
        .assembly
        .resolve_template(crate::testing::TEMPLATE)
        .unwrap();
    let of = |template: &crate::subsystems::ResolvedTemplate| {
        super::boot_fingerprint(Backend::Firecracker, template).unwrap()
    };
    let own = of(&template);

    let mut later = template.clone();
    later.kernel = Some(HostPath::new("/pool/another-kernel").unwrap());
    later.boot_args = "console=ttyS0 another=1".to_owned();
    later.agent_wire += 1;
    later.network_adapter_profile_version += 1;
    later.hooks.after_restore = !later.hooks.after_restore;
    later.spec.free_page_hinting = !later.spec.free_page_hinting;
    later.spec.cpu_template = agentrun_identity::ObjectDigest::from_bytes([9; 32]);
    assert_eq!(of(&later), own);

    let on_another = super::boot_fingerprint(Backend::CloudHypervisor, &template).unwrap();
    assert_ne!(on_another, own);
    let mut content = template.clone();
    content.identity = Some(serde_json::json!({ "root": "sha256:another" }));
    assert_ne!(of(&content), own);
    let mut other = template.clone();
    other.reference.push('2');
    assert_ne!(of(&other), own);
    let mut arm = template.clone();
    arm.spec.runtime = GuestRuntime::linux(GuestArch::Aarch64);
    assert_ne!(of(&arm), own);
    let mut sectors = template;
    if let Root::Block { block_size, .. } = &mut sectors.spec.root {
        *block_size = agentrun_vmm_ir::BlockSize::B512;
    }
    assert_ne!(of(&sectors), own);
}
