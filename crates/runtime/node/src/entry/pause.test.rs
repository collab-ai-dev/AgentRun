#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};

use agentrun_chains::DiskChain;
use agentrun_cow::engine::{CowEngine, EngineOptions};
use agentrun_error::ErrorExt;
use agentrun_identity::{BackendId, ExecutionGeneration, SandboxId};
use agentrun_node_store::NodeState;

use crate::PauseRequest;
use crate::kp::{Crash, Point, hook};
use crate::testing::{FakeFault, FakeNode, mutation};

/// Where the guest writes before a pause, and where after one that failed.
pub(crate) const BEFORE: u64 = 1 << 20;
pub(crate) const AFTER: u64 = 3 << 20;

pub(crate) fn pause_of(filesystem_only: bool) -> PauseRequest {
    PauseRequest {
        mutation: mutation(),
        filesystem_only,
        drop_page_cache: false,
        hook_timeout_ms: None,
        archived: false,
    }
}

/// The chain directory of the run of `sandbox`.
fn run_dir(node: &FakeNode, sandbox: SandboxId) -> PathBuf {
    let generation = node.engine().get(sandbox).unwrap().generation().0;
    let local = node.local.as_ref().unwrap();
    local.run_dir(sandbox, ExecutionGeneration(generation))
}

/// The writers of the run of `sandbox` that take writes: one for each of its disks.
fn writers(node: &FakeNode, sandbox: SandboxId) -> Vec<PathBuf> {
    let dir = run_dir(node, sandbox);
    let names = fs::read_dir(&dir).unwrap().flatten();
    let mut found: Vec<PathBuf> = names
        .filter(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            name.starts_with("drive-") && name.ends_with(".cow")
        })
        .map(|entry| entry.path())
        .filter(|path| !path.is_symlink())
        .filter(|path| !agentrun_chains::writer::is_sealed(path).unwrap())
        .collect();
    found.sort();
    assert!(!found.is_empty(), "no open writer in {}", dir.display());
    found
}

/// The writer at `path` as its VMM's engine has it open. The engine of a running guest has the
/// index of the files below in its memory: a chain that moved off a seal has none in its
/// directory, and has none after this.
fn opened(path: &Path) -> CowEngine {
    let (dir, name) = (path.parent().unwrap(), path.file_name().unwrap());
    let chain = DiskChain::from_writer(dir, &name.to_string_lossy()).unwrap();
    let made = chain.head().and_then(|head| {
        let below = DiskChain::from_head(dir, &head.name).unwrap();
        let made = agentrun_chains::index::ensure_index(&below).unwrap();
        made.then(|| dir.join(format!("{}.index", head.name)))
    });
    let engine = CowEngine::open(path, EngineOptions::default()).unwrap();
    if let Some(made) = made {
        fs::remove_file(made).unwrap();
    }
    engine
}

/// The guest writes `byte` at `at` of each of its disks, as its VMM's engine does.
pub(crate) fn guest_writes(node: &FakeNode, sandbox: SandboxId, at: u64, byte: u8) {
    for writer in writers(node, sandbox) {
        let mut engine = opened(&writer);
        engine.write(at, &[byte; 4096]).unwrap();
        engine.flush().unwrap();
    }
}

/// Each disk of the running sandbox reads `byte` at `at`.
pub(crate) fn assert_reads(node: &FakeNode, sandbox: SandboxId, at: u64, byte: u8, label: &str) {
    for writer in writers(node, sandbox) {
        let mut engine = opened(&writer);
        let mut back = [0u8; 4096];
        engine.read(at, &mut back).unwrap();
        assert!(
            back.iter().all(|&read| read == byte),
            "{label}: {} lost the guest's write at {at}",
            writer.display()
        );
    }
}

/// The names in `vms/` of the node's one delta root.
fn vms(node: &FakeNode, sandbox: SandboxId) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(run_dir(node, sandbox).parent().unwrap())
        .unwrap()
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// The checkpoints in the node's snapshot directory, staged ones included.
fn checkpoints(node: &FakeNode) -> Vec<PathBuf> {
    match fs::read_dir(node.engine().core.settings.snapshots_dir()) {
        Ok(found) => found.flatten().map(|entry| entry.path()).collect(),
        Err(_) => Vec::new(),
    }
}

/// A failed pause of `sandbox` left its guest running, with every disk on a writer that takes its
/// writes, and nothing of the checkpoint.
fn assert_runs_on(node: &FakeNode, sandbox: SandboxId, label: &str) {
    let row = node.engine().get(sandbox).unwrap();
    assert_eq!(row.state(), NodeState::Running, "{label}");
    assert!(
        node.host.stopped().is_empty(),
        "{label}: the guest is stopped"
    );
    assert_reads(node, sandbox, BEFORE, 0x5a, label);
    guest_writes(node, sandbox, AFTER, 0xa5);
    let staged: Vec<PathBuf> = checkpoints(node)
        .into_iter()
        .filter(|path| path.is_dir() && path.to_string_lossy().ends_with(".tmp"))
        .collect();
    assert!(staged.is_empty(), "{label}: {staged:?}");
}

/// The sandbox pauses and resumes with what its guest wrote before and after a failed pause.
fn pauses_and_resumes(node: &FakeNode, sandbox: SandboxId, filesystem_only: bool, label: &str) {
    let paused = node
        .engine()
        .pause(sandbox, pause_of(filesystem_only))
        .unwrap();
    assert_eq!(paused.state(), NodeState::Paused, "{label}");
    node.engine().run_chores();
    node.engine().resume(sandbox, mutation()).unwrap();
    assert_reads(node, sandbox, BEFORE, 0x5a, label);
    assert_reads(node, sandbox, AFTER, 0xa5, label);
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

/// Runs `command` on `node` with a crash at its `index`-th point.
fn crash_at(node: &FakeNode, index: usize, label: &str, command: impl FnOnce(&FakeNode)) {
    let mut seen = 0;
    hook::arm(move |_, _| {
        seen += 1;
        seen == index + 1
    });
    let outcome = catch_unwind(AssertUnwindSafe(|| command(node)));
    hook::disarm();
    let payload = outcome.expect_err(label);
    assert!(payload.downcast_ref::<Crash>().is_some(), "{label}");
}

#[test]
fn a_crash_at_every_point_of_a_pause_keeps_what_the_guest_wrote() {
    for layered in [false, true] {
        let make = || match layered {
            false => FakeNode::local(),
            true => FakeNode::layered(),
        };
        let points = {
            let node = make();
            let id = node.create();
            points_of(|| {
                node.engine().pause(id, pause_of(false)).unwrap();
            })
        };
        for named in ["P2", "P3", "P4"] {
            assert!(points.contains(&Point::Named(named)), "{points:?}");
        }
        for (index, point) in points.iter().enumerate() {
            let label = format!("layered {layered}, crashed at point {index} ({point:?})");
            let mut node = make();
            let id = node.create();
            guest_writes(&node, id, BEFORE, 0x5a);
            crash_at(&node, index, &label, |node| {
                let _ = node.engine().pause(id, pause_of(false));
            });
            node.restart();
            node.engine().run_chores();
            assert!(node.host.stopped().is_empty(), "{label}");
            if node.engine().get(id).unwrap().state() == NodeState::Running {
                // The pause was not journaled yet.
                assert!(!points[..=index].contains(&Point::AfterCommit), "{label}");
                node.engine().pause(id, pause_of(false)).unwrap();
                node.engine().run_chores();
            }
            let row = node.engine().get(id).unwrap();
            assert_eq!(row.state(), NodeState::Paused, "{label}");
            assert!(node.host.live().is_empty(), "{label}");
            // The hold has the files: nothing of a run whose VMM is gone stays.
            assert_eq!(vms(&node, id), Vec::<String>::new(), "{label}");
            node.engine().resume(id, mutation()).unwrap();
            assert_reads(&node, id, BEFORE, 0x5a, &label);
        }
    }
}

/// Gives the run of `sandbox` the layout of a VMM from the stock: the directory is its process's,
/// and the run's name a link to it.
fn lay_out_by_process(node: &FakeNode, sandbox: SandboxId) -> BackendId {
    let backend = node.engine().get(sandbox).unwrap().backend_id().unwrap();
    let run = run_dir(node, sandbox);
    let own = run.with_file_name(backend.to_string());
    // The fake's process may have a link of its own there.
    let _ = fs::remove_file(&own);
    fs::rename(&run, &own).unwrap();
    std::os::unix::fs::symlink(own.file_name().unwrap(), &run).unwrap();
    backend
}

#[test]
fn a_pause_whose_vmm_died_with_its_node_keeps_its_disks() {
    for filesystem_only in [false, true] {
        let points = {
            let node = FakeNode::local();
            let id = node.create();
            points_of(|| {
                node.engine().pause(id, pause_of(filesystem_only)).unwrap();
            })
        };
        let from = points
            .iter()
            .position(|point| *point == Point::Named("P3"))
            .unwrap();
        for (index, point) in points.iter().enumerate().skip(from) {
            let label = format!("disks alone {filesystem_only}, point {index} ({point:?})");
            let mut node = FakeNode::local();
            let id = node.create();
            guest_writes(&node, id, BEFORE, 0x5a);
            let backend = lay_out_by_process(&node, id);
            crash_at(&node, index, &label, |node| {
                let _ = node.engine().pause(id, pause_of(filesystem_only));
            });
            // The checkpoint is whole and no hold has its disks yet, or nothing says that one has.
            node.crash();
            node.host.crash(backend, false);
            node.restart();
            let row = node.engine().get(id).unwrap();
            assert_eq!(row.state(), NodeState::Paused, "{label}");
            assert_eq!(vms(&node, id), Vec::<String>::new(), "{label}");
            node.engine().resume(id, mutation()).unwrap();
            assert_reads(&node, id, BEFORE, 0x5a, &label);
        }
    }
}

#[test]
fn a_pause_whose_checkpoint_is_not_retained_gives_the_guest_back() {
    for filesystem_only in [false, true] {
        for obstacle in ["its name is taken", "its hold cannot be made"] {
            let label = format!("disks alone {filesystem_only}: {obstacle}");
            let node = FakeNode::local();
            let id = node.create();
            guest_writes(&node, id, BEFORE, 0x5a);
            let request = pause_of(filesystem_only);
            let backend = node.engine().get(id).unwrap().backend_id().unwrap();
            let name = format!("{backend}-{}", request.mutation.operation_id);
            let obstacle = match obstacle {
                "its name is taken" => node.engine().core.settings.snapshots_dir().join(&name),
                _ => {
                    let root = run_dir(&node, id);
                    let root = root.parent().and_then(Path::parent).unwrap();
                    root.join("holds").join(&name)
                }
            };
            fs::create_dir_all(obstacle.parent().unwrap()).unwrap();
            fs::write(&obstacle, b"in the way").unwrap();
            let taken_back = crate::metrics::METRICS.pauses_taken_back_total.value();
            let error = node.engine().pause(id, request).unwrap_err();
            assert!(
                crate::metrics::METRICS.pauses_taken_back_total.value() > taken_back,
                "{label}: {error}"
            );
            assert!(node.host.calls().contains(&"resume_held"), "{label}");
            assert_runs_on(&node, id, &label);
            pauses_and_resumes(&node, id, filesystem_only, &label);
        }
    }
}

#[test]
fn a_layered_guest_that_is_given_back_has_its_next_memory_layer_captured() {
    let node = FakeNode::layered();
    let id = node.create();
    guest_writes(&node, id, BEFORE, 0x5a);
    // Its first capture is an image: the layers begin after it.
    node.engine().pause(id, pause_of(false)).unwrap();
    node.engine().run_chores();
    node.engine().resume(id, mutation()).unwrap();
    let request = pause_of(false);
    let backend = node.engine().get(id).unwrap().backend_id().unwrap();
    let name = format!("{backend}-{}", request.mutation.operation_id);
    let taken = node.engine().core.settings.snapshots_dir().join(&name);
    fs::write(&taken, b"in the way").unwrap();
    node.engine().pause(id, request).unwrap_err();
    assert_runs_on(&node, id, "a layered guest");
    let memory = run_dir(&node, id).join("memory.cow");
    assert!(!agentrun_chains::writer::is_sealed(&memory).unwrap());
    pauses_and_resumes(&node, id, false, "a layered guest");
}

#[test]
fn a_guest_that_cannot_be_given_back_is_kept_whole_and_quarantined() {
    let node = FakeNode::local();
    let id = node.create();
    guest_writes(&node, id, BEFORE, 0x5a);
    let request = pause_of(false);
    let backend = node.engine().get(id).unwrap().backend_id().unwrap();
    let name = format!("{backend}-{}", request.mutation.operation_id);
    let taken = node.engine().core.settings.snapshots_dir().join(&name);
    fs::create_dir_all(taken.parent().unwrap()).unwrap();
    fs::write(&taken, b"in the way").unwrap();
    node.host.inject(FakeFault::ResumeFails);
    let error = node.engine().pause(id, request).unwrap_err();
    assert!(error.is_retryable(), "{error}");
    let row = node.engine().get(id).unwrap();
    assert_eq!(row.state(), NodeState::Quarantined);
    assert_eq!(row.backend_id(), Some(backend));
    assert_eq!(node.host.stopped(), [backend], "it does not run");
    // The guest's memory is in the staged capture, its disks in its chains.
    assert!(checkpoints(&node).iter().any(|dir| dir.is_dir()));
    assert!(!vms(&node, id).is_empty());
    node.engine().kill(id, mutation()).unwrap();
}

#[test]
fn a_vmm_that_outlives_a_recorded_pause_does_not_undo_it() {
    for fault in [FakeFault::KillOutlived, FakeFault::KillSurvives] {
        let label = format!("{fault:?}");
        let node = FakeNode::local();
        let id = node.create();
        guest_writes(&node, id, BEFORE, 0x5a);
        let backend = node.engine().get(id).unwrap().backend_id().unwrap();
        node.host.inject(fault);
        let paused = node.engine().pause(id, pause_of(false)).unwrap();
        assert_eq!(paused.state(), NodeState::Paused, "{label}");
        assert_eq!(node.host.live(), [backend], "{label}");
        node.host.crash(backend, false);
        node.engine().run_chores();
        assert_eq!(vms(&node, id), Vec::<String>::new(), "{label}");
        node.engine().resume(id, mutation()).unwrap();
        assert_reads(&node, id, BEFORE, 0x5a, &label);
    }
}

/// A guest that was given back writes while its node is down: the checkpoint it was given back
/// from is older than its disks, and is never what its sandbox stands on.
#[test]
fn a_node_that_dies_as_it_gives_a_guest_back_captures_it_anew() {
    for filesystem_only in [false, true] {
        let label = format!("disks alone {filesystem_only}");
        let mut node = FakeNode::local();
        let id = node.create();
        guest_writes(&node, id, BEFORE, 0x5a);
        let request = pause_of(filesystem_only);
        let backend = node.engine().get(id).unwrap().backend_id().unwrap();
        let name = format!("{backend}-{}", request.mutation.operation_id);
        let holds = node.local.as_ref().unwrap().delta_root().holds();
        let obstacle = holds.join(&name);
        fs::write(&obstacle, b"in the way").unwrap();
        node.host.inject(FakeFault::NodeDiesOnceResumed);
        let died = catch_unwind(AssertUnwindSafe(|| {
            let _ = node.engine().pause(id, request);
        }));
        assert!(died.unwrap_err().downcast_ref::<Crash>().is_some());
        guest_writes(&node, id, AFTER, 0xa5);
        fs::remove_file(&obstacle).unwrap();
        node.restart();
        let row = node.engine().get(id).unwrap();
        assert_eq!(row.state(), NodeState::Paused, "{label}");
        let capture = match filesystem_only {
            false => "checkpoint",
            true => "checkpoint_disks",
        };
        let captures = node
            .host
            .calls()
            .into_iter()
            .filter(|&call| call == capture);
        assert_eq!(captures.count(), 2, "{label}: {:?}", node.host.calls());
        node.engine().run_chores();
        node.engine().resume(id, mutation()).unwrap();
        assert_reads(&node, id, BEFORE, 0x5a, &label);
        assert_reads(&node, id, AFTER, 0xa5, &label);
    }
}

#[test]
fn a_restart_gives_a_stopped_guest_back_before_its_pause_runs_again() {
    let mut node = FakeNode::local();
    let id = node.create();
    guest_writes(&node, id, BEFORE, 0x5a);
    let at = points_of_pause(&node)
        .iter()
        .position(|point| *point == Point::Named("P2"))
        .unwrap();
    crash_at(&node, at, "P2", |node| {
        let _ = node.engine().pause(id, pause_of(false));
    });
    node.restart();
    let calls = node.host.calls();
    let given = calls.iter().position(|call| *call == "resume_stopped");
    let taken = calls.iter().rposition(|call| *call == "checkpoint");
    assert!(given.is_some() && given < taken, "{calls:?}");
    assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Paused);

    // One that cannot be given back is not asked anything more.
    let mut node = FakeNode::local();
    let id = node.create();
    crash_at(&node, at, "P2", |node| {
        let _ = node.engine().pause(id, pause_of(false));
    });
    node.host.inject(FakeFault::ResumeFails);
    node.restart();
    assert!(!node.host.calls().contains(&"checkpoint"));
    let row = node.engine().get(id).unwrap();
    assert_eq!(row.state(), NodeState::Quarantined);
    assert!(row.backend_id().is_some());
}

/// The points of a pause of another sandbox of `node`.
fn points_of_pause(node: &FakeNode) -> Vec<Point> {
    let other = node.create();
    let points = points_of(|| {
        node.engine().pause(other, pause_of(false)).unwrap();
    });
    node.engine().run_chores();
    node.engine().kill(other, mutation()).unwrap();
    points
}

// ---------------------------------------------------------------- the room of a pause

const MIB: u64 = 1 << 20;
const GIB: u64 = 1 << 30;

/// The memory of the test template's guest.
const MEMORY: u64 = 2_048 * MIB;

/// What the node's pauses and jobs hold on the disk of `node`, whose directories are all on one.
fn held(node: &FakeNode) -> u64 {
    node.engine().core.ledger.held(&node.settings.data_dir)
}

/// The bytes held at each named point of a pause of `sandbox`.
fn held_at_points(node: &FakeNode, sandbox: SandboxId, filesystem_only: bool) -> Vec<(Point, u64)> {
    let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let sink = std::rc::Rc::clone(&seen);
    let (engine, dir) = (node.engine().clone(), node.settings.data_dir.clone());
    hook::arm(move |point, _| {
        if matches!(point, Point::Named(_)) {
            sink.borrow_mut()
                .push((point, engine.core.ledger.held(&dir)));
        }
        false
    });
    node.engine()
        .pause(sandbox, pause_of(filesystem_only))
        .unwrap();
    hook::disarm();
    seen.take()
}

#[test]
fn a_pause_holds_its_room_before_its_guest_stops_and_the_memory_once() {
    for (layered, filesystem_only) in [(false, false), (true, false), (false, true)] {
        let label = format!("layered {layered}, disks alone {filesystem_only}");
        let node = match layered {
            false => FakeNode::local(),
            true => FakeNode::layered(),
        };
        let id = node.create();
        if layered {
            // Its first capture is an image: the layers begin after it.
            node.engine().pause(id, pause_of(false)).unwrap();
            node.engine().run_chores();
            node.engine().resume(id, mutation()).unwrap();
        }
        let points = held_at_points(&node, id, filesystem_only);
        let at = |name: &'static str| {
            let found = points
                .iter()
                .find(|(point, _)| *point == Point::Named(name));
            found.unwrap_or_else(|| panic!("{label}: {points:?}")).1
        };
        assert_eq!(at("P1"), 0, "{label}: nothing is held yet");
        let memory = if filesystem_only { 0 } else { MEMORY };
        let besides = at("P2") - memory;
        assert!(
            (super::SMALL_FILES..super::SMALL_FILES + 64 * MIB).contains(&besides),
            "{label}: {besides} beside the memory"
        );
        assert_eq!(at("P3"), at("P2"), "{label}");
        assert_eq!(at("P4"), at("P2"), "{label}: placed, and not recorded");
        assert_eq!(at("P5"), super::SMALL_FILES, "{label}: the rest is written");
        assert_eq!(held(&node), 0, "{label}");
    }
}

#[test]
fn a_pause_that_has_no_room_beside_another_leaves_its_guest_running() {
    for filesystem_only in [false, true] {
        let label = format!("disks alone {filesystem_only}");
        let node = FakeNode::local();
        let id = node.create();
        guest_writes(&node, id, BEFORE, 0x5a);
        // The room up to the refusal watermark is 4.5 GiB, and another pause holds all but 32 MiB
        // of it.
        node.disk.set(10 * GIB, 5 * GIB);
        let another = crate::ledger::Writes {
            dir: node.settings.data_dir.clone(),
            bytes: 4 * GIB + 480 * MIB,
            rest: 0,
        };
        let ledger = &node.engine().core.ledger;
        let another = ledger.reserve(&[another]).unwrap();
        let before = held(&node);
        let request = pause_of(filesystem_only);
        let operation = request.mutation.operation_id;
        let error = node.engine().pause(id, request).unwrap_err();
        assert!(
            matches!(error, crate::EngineError::NoRoom { .. }),
            "{error}"
        );
        assert!(error.is_retryable(), "{label}: {error}");
        assert_eq!(held(&node), before, "{label}: nothing of it stays held");
        assert_runs_on(&node, id, &label);
        let calls = node.host.calls();
        assert!(
            !calls.iter().any(|call| call.starts_with("checkpoint")),
            "{label}: {calls:?}"
        );
        let shard = node.engine().store().shard_for(&id);
        let entry = shard.journal().get(&operation).unwrap().unwrap();
        assert_eq!(
            entry.record.disposition,
            Some(agentrun_error::Disposition::NotApplied),
            "{label}"
        );
        drop(another);
        pauses_and_resumes(&node, id, filesystem_only, &label);
        assert_eq!(held(&node), 0, "{label}");
    }
}

#[test]
fn idle_memory_images_make_way_for_a_pause() {
    use crate::flat::fixture::{chain, image_id, write_image};
    let mut node = FakeNode::local();
    let id = node.create();
    let images = node.settings.data_dir.join("flat-memory");
    let image = write_image(&images, image_id(7), chain("x", 1), 4);
    node.restart();
    node.engine().run_chores();
    assert!(image.exists());
    node.disk.set(10 * GIB, GIB);
    // The disk reads as before without the image, and the pause is refused in the end.
    let error = node.engine().pause(id, pause_of(false)).unwrap_err();
    assert!(
        matches!(error, crate::EngineError::NoRoom { .. }),
        "{error}"
    );
    assert!(!image.exists(), "the image made way first");
    assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Running);
}
