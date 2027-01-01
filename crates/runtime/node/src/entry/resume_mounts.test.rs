#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;
use std::sync::Arc;

use agentrun_error::{Disposition, ErrorExt};
use agentrun_identity::SandboxId;
use agentrun_net::AdmissionPhase;
use agentrun_node_store::NodeState;

use crate::PauseRequest;
use crate::entry::admit::admission_of;
use crate::subsystems::{HookPoint, PlaneMounts, TemplateHooks};
use crate::testing::{
    FakeFault, FakeLiveProvider, FakeNode, host_failure, live_mount, live_mounts, live_mounts_of,
    mounted, mutation, networked, sandbox,
};

const DIGEST: &str = "sha256:0000000000000000000000000000000000000000000000000000000000000001";

fn pause(filesystem_only: bool) -> PauseRequest {
    PauseRequest {
        mutation: mutation(),
        filesystem_only,
        drop_page_cache: false,
        hook_timeout_ms: None,
        archived: false,
    }
}

/// A node whose live provider is `provider`, and a paused sandbox of it with one live mount.
fn paused(dir: &Path, provider: &Arc<FakeLiveProvider>) -> (FakeNode, SandboxId, Arc<PlaneMounts>) {
    let adapter = live_mounts_of(dir, 4, Arc::clone(provider));
    let node = FakeNode::with_mounts(TemplateHooks::default(), adapter.clone() as _);
    let id = sandbox();
    let options = crate::StartOptions {
        network: networked(DIGEST).network,
        ..mounted(vec![live_mount("data", "/data", "vol-a")])
    };
    node.engine()
        .create_with_options(node.boot_request(id), options)
        .unwrap();
    node.engine().pause(id, pause(false)).unwrap();
    node.guest.script.lock().mounted.clear();
    (node, id, adapter)
}

/// What a resume that failed leaves: the sandbox paused on its checkpoint, no VM, no server and
/// no admission.
fn is_paused_again(node: &FakeNode, id: SandboxId, adapter: &PlaneMounts, what: &str) {
    let row = node.engine().get(id).unwrap();
    assert_eq!(row.state(), NodeState::Paused, "{what}");
    assert!(row.checkpoint().is_some(), "{what}");
    assert!(node.host.live_of(id).is_empty(), "{what}");
    assert!(
        adapter.plane().ledger().attachments().unwrap().is_empty(),
        "{what}"
    );
    let admission = admission_of(&node.engine().core, &id).unwrap();
    assert!(
        admission.is_none_or(|(phase, ..)| phase == AdmissionPhase::Retired),
        "{what}"
    );
}

/// A run never starts without the network its row names, whether or not it mounts anything: the
/// sandbox stays paused, and the next resume opens it.
#[test]
fn a_resume_whose_network_is_refused_goes_back_to_its_checkpoint() {
    use std::sync::atomic::Ordering;
    for filesystem_only in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let adapter = live_mounts(dir.path(), 4);
        let node = FakeNode::local_with_mounts(adapter.clone() as _);
        let id = sandbox();
        node.engine()
            .create_with_options(node.boot_request(id), networked(DIGEST))
            .unwrap();
        node.engine().pause(id, pause(filesystem_only)).unwrap();
        node.network.refuse_admit.store(true, Ordering::SeqCst);
        let restores = || {
            let calls = node.host.calls();
            calls.iter().filter(|call| **call == "restore").count()
        };
        let before = restores();
        let error = node.engine().resume(id, mutation()).unwrap_err();
        assert!(error.to_string().contains("was refused"), "{error}");
        is_paused_again(&node, id, &adapter, "the network was refused");
        assert_eq!(restores(), before, "the refusal cost no restore");
        node.network.refuse_admit.store(false, Ordering::SeqCst);
        node.engine().resume(id, mutation()).unwrap();
        assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Running);
        assert_eq!(node.network.open_of(id).len(), 1);
    }
}

/// A resume whose guest cannot have its volume announces nothing: whoever is at fault, the
/// sandbox is paused again, and the next resume finds the volume.
#[test]
fn a_resume_whose_guest_has_not_its_volume_goes_back_to_its_checkpoint() {
    let dir = tempfile::tempdir().unwrap();
    let provider = Arc::new(FakeLiveProvider::default());
    let (node, id, adapter) = paused(dir.path(), &provider);
    type Break<'a> = &'a dyn Fn();
    let cases: [(&str, Break<'_>, Break<'_>); 3] = [
        (
            "the provider fails",
            &|| {
                provider
                    .failures
                    .lock()
                    .push_back(host_failure("the store does not answer"));
            },
            &|| {},
        ),
        (
            "the worker does not serve",
            &|| *node.network.unserved.lock() = Some("the group is full".to_owned()),
            &|| *node.network.unserved.lock() = None,
        ),
        (
            "the guest does not mount",
            &|| {
                node.guest.script.lock().fail_mounts.insert(id, 1);
            },
            &|| {},
        ),
    ];
    for (what, break_it, mend) in cases {
        break_it();
        let error = node.engine().resume(id, mutation()).unwrap_err();
        assert_eq!(error.disposition(), Disposition::NotApplied, "{what}");
        is_paused_again(&node, id, &adapter, what);
        assert!(node.guest.script.lock().mounted.is_empty(), "{what}");
        mend();
        node.engine().resume(id, mutation()).unwrap();
        assert_eq!(
            node.engine().get(id).unwrap().state(),
            NodeState::Running,
            "{what}"
        );
        assert_eq!(node.guest.script.lock().mounted.len(), 1, "{what}");
        node.engine().pause(id, pause(false)).unwrap();
        node.guest.script.lock().mounted.clear();
    }
}

/// The same request answers the same: the failure is recorded under its operation.
#[test]
fn a_resume_that_failed_for_its_volume_replays_its_failure() {
    let dir = tempfile::tempdir().unwrap();
    let provider = Arc::new(FakeLiveProvider::default());
    let (node, id, _adapter) = paused(dir.path(), &provider);
    provider.failures.lock().push_back(host_failure("away"));
    let request = mutation();
    let error = node.engine().resume(id, request).unwrap_err();
    let replayed = node.engine().resume(id, request).unwrap_err();
    assert_eq!(replayed.disposition(), Disposition::NotApplied);
    assert_eq!(replayed.is_retryable(), error.is_retryable());
    assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Paused);
}

/// A VM that does not end after such a failure may still run: the sandbox is quarantined, and
/// its row says why.
#[test]
fn a_resume_whose_vm_does_not_end_after_the_failure_is_quarantined_with_its_cause() {
    let dir = tempfile::tempdir().unwrap();
    let provider = Arc::new(FakeLiveProvider::default());
    let (node, id, _adapter) = paused(dir.path(), &provider);
    node.guest.script.lock().fail_mounts.insert(id, 1);
    node.host.inject(FakeFault::KillSurvives);
    node.engine().resume(id, mutation()).unwrap_err();
    let row = node.engine().get(id).unwrap();
    assert_eq!(row.state(), NodeState::Quarantined);
    let reason = row.end_reason().unwrap();
    assert!(reason.contains("does not answer"), "{reason}");
}

/// A boot over the checkpoint's disks gives the guest its volume before it launches the
/// application, which finds it there.
#[test]
fn a_cold_boot_mounts_the_volumes_before_the_application_starts() {
    let dir = tempfile::tempdir().unwrap();
    let node = FakeNode::local_with_mounts(live_mounts(dir.path(), 4) as _);
    let id = sandbox();
    let options = crate::StartOptions {
        start: Some(serde_json::json!({
            "argv": ["server"],
            "readiness": {
                "probe": {"kind": "exec", "argv": ["/bin/true"]},
                "period_ms": 100,
                "timeout_secs": 5,
            },
        })),
        ..mounted(vec![live_mount("data", "/data", "vol-a")])
    };
    node.engine()
        .create_with_options(node.boot_request(id), options)
        .unwrap();
    node.engine().pause(id, pause(true)).unwrap();
    let launched = {
        let mut script = node.guest.script.lock();
        script.mounted.clear();
        script.launched.len()
    };
    node.engine().resume(id, mutation()).unwrap();
    let script = node.guest.script.lock();
    assert_eq!(script.launched.len(), launched + 1);
    assert_eq!(script.mounted.len(), 1);
    assert_eq!(script.mounted_at_launch.last(), Some(&(id, 1)));
}

/// The hook opens what the application uses: it runs once that is there, in a resume and in a
/// create from a checkpoint alike.
#[test]
fn the_restore_hook_runs_once_the_guest_has_its_volumes() {
    let dir = tempfile::tempdir().unwrap();
    let hooks = TemplateHooks {
        before_checkpoint: false,
        after_restore: true,
    };
    let node = FakeNode::with_mounts(hooks, live_mounts(dir.path(), 4) as _);
    let volume = |name| mounted(vec![live_mount("data", "/data", name)]);
    let id = sandbox();
    node.engine()
        .create_with_options(node.boot_request(id), volume("vol-a"))
        .unwrap();
    let artifact = node
        .engine()
        .snapshot(
            id,
            crate::SnapshotRequest {
                mutation: mutation(),
                hook_timeout_ms: None,
            },
        )
        .unwrap()
        .artifact_id;
    let pause = crate::PauseRequest {
        mutation: mutation(),
        filesystem_only: false,
        drop_page_cache: false,
        hook_timeout_ms: None,
        archived: false,
    };
    node.engine().pause(id, pause).unwrap();
    let mounts_at_hook = || std::mem::take(&mut node.guest.script.lock().mounts_at_hook);
    mounts_at_hook();
    node.engine().resume(id, mutation()).unwrap();
    // The mounts of the create, then those of the resume.
    assert_eq!(mounts_at_hook(), [(HookPoint::AfterRestore, 2)]);

    let child = sandbox();
    let mut request = node.boot_request(child);
    request.source = crate::StartSource::Checkpoint {
        artifact_id: artifact,
    };
    node.engine()
        .create_with_options(request, volume("vol-b"))
        .unwrap();
    assert_eq!(mounts_at_hook(), [(HookPoint::AfterRestore, 3)]);
}

/// Each step of a sandbox's life with a live mount, in the order in which the guest, the network,
/// the VMM and the mount's server saw them. A swap of two of them loses a write or shows an
/// application an empty directory.
#[test]
fn the_steps_of_guest_network_and_servers_keep_their_order() {
    use agentrun_mounts::LiveFsCapture::{DetachOnPause, RemountOnResume};
    const SERVED: [&str; 3] = ["network: admit", "network: served", "guest: mount"];
    const CUT: [&str; 2] = ["network: retire", "network: close"];
    let probe = serde_json::json!({"kind": "exec", "argv": ["/bin/true"]});
    let server = serde_json::json!({
        "argv": ["server"],
        "readiness": {"probe": probe, "period_ms": 100, "timeout_secs": 5},
    });
    for (capture, first) in [
        // A shared mapping's pages go to the server before the network closes.
        (RemountOnResume, "guest: hold"),
        (DetachOnPause, "guest: unmount"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let provider = Arc::new(FakeLiveProvider::default());
        let adapter = live_mounts_of(dir.path(), 4, Arc::clone(&provider));
        let node = FakeNode::local_with_mounts(adapter as _);
        let journal = node.host.journal.clone();
        provider.journal.set(journal.clone()).unwrap();
        let id = sandbox();
        let mut options = crate::StartOptions {
            network: networked(DIGEST).network,
            start: Some(server.clone()),
            ..mounted(vec![live_mount("data", "/data", "vol-a")])
        };
        options.mounts.live_fs = Some(capture);
        let engine = node.engine();
        engine
            .create_with_options(node.boot_request(id), options)
            .unwrap();
        let booted = |start: [&'static str; 2]| [&start[..], &SERVED, &["guest: launch"]].concat();
        assert_eq!(journal.take(), booted(["server: start", "create"]));

        let request = crate::SnapshotRequest {
            mutation: mutation(),
            hook_timeout_ms: None,
        };
        engine.snapshot(id, request).unwrap();
        // New sessions wait while the mounts are away.
        let around = [
            "network: hold sessions",
            "guest: unmount",
            "snapshot",
            "network: served",
            "guest: mount again",
            "network: let sessions",
        ];
        assert_eq!(journal.take(), around);

        engine.pause(id, pause(false)).unwrap();
        let captured = |by: &[&'static str]| [&[first], &CUT[..], by, &["server: stop"]].concat();
        assert_eq!(journal.take(), captured(&["checkpoint", "kill"]));
        engine.resume(id, mutation()).unwrap();
        // A restored guest runs on at once: its network is there before its VM is.
        let restored = [
            "server: start",
            "network: admit",
            "restore",
            "resume_restored",
            "network: served",
            "guest: mount",
        ];
        assert_eq!(journal.take(), restored);

        // The disks alone: the guest boots again, and its application starts last.
        engine.pause(id, pause(true)).unwrap();
        assert_eq!(journal.take(), captured(&["checkpoint_disks", "kill"]));
        engine.resume(id, mutation()).unwrap();
        assert_eq!(journal.take(), booted(["create", "server: start"]));

        engine.kill(id, mutation()).unwrap();
        assert_eq!(
            journal.take(),
            ["network: close", "kill", "network: retire", "server: stop"]
        );
    }
}

/// A move of a running sandbox, on the node it leaves: the stores hold everything before the
/// guest is captured, and the servers stay until the commit is known, for a move that is refused
/// runs on against them.
#[test]
fn a_move_leaves_its_servers_until_its_commit_is_known() {
    use crate::subsystems::ArchiveAnswer;
    let runs_on = [
        "resume_held",
        "network: open",
        "network: admit",
        "network: served",
        "guest: mount again",
        "guest: run on",
    ];
    for (answer, state, steps) in [
        (
            ArchiveAnswer::Committed,
            NodeState::Ended,
            &["kill", "server: stop"][..],
        ),
        (ArchiveAnswer::Refused, NodeState::Running, &runs_on),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let provider = Arc::new(FakeLiveProvider::default());
        let adapter = live_mounts_of(dir.path(), 4, Arc::clone(&provider));
        let node = FakeNode::with_mounts(TemplateHooks::default(), adapter as _);
        let journal = node.host.journal.clone();
        provider.journal.set(journal.clone()).unwrap();
        let id = sandbox();
        let mut options = crate::StartOptions {
            network: networked(DIGEST).network,
            ..mounted(vec![live_mount("data", "/data", "vol-a")])
        };
        options.mounts.live_fs = Some(agentrun_mounts::LiveFsCapture::RemountOnResume);
        let engine = node.engine();
        engine
            .create_with_options(node.boot_request(id), options)
            .unwrap();
        journal.take();
        let plan = crate::HandoffRecord {
            plan: serde_json::json!({}),
            migration: agentrun_identity::Uuid::now_v7(),
            running: true,
            stop_timeout_secs: 20,
            stopped_at_ms: 0,
            running_deadline_ms: None,
        };
        engine.handoff_pause(id, mutation(), plan).unwrap();
        assert_eq!(
            journal.take(),
            [
                "server: flush",
                "guest: hold",
                "server: flush",
                "network: retire",
                "network: close",
                "checkpoint_held",
            ]
        );
        *node.archives.answers.lock() = vec![Some(answer.clone()), Some(ArchiveAnswer::Abandoned)];
        for _ in 0..8 {
            engine.run_archives();
            for status in engine.owed_publications().unwrap() {
                engine.turn_publication(status.artifact_id).unwrap();
            }
            node.clock.advance(1_100);
        }
        assert_eq!(engine.get(id).unwrap().state(), state);
        assert_eq!(journal.take(), steps, "{answer:?}");
    }
}

/// Whichever step of a create fails, the answer says that nothing was applied, and the mount's
/// row, its session, its server and its place at the provider are gone.
#[test]
fn a_create_that_fails_at_any_step_keeps_nothing_of_its_live_mount() {
    use std::sync::atomic::Ordering::SeqCst;
    let dir = tempfile::tempdir().unwrap();
    let provider = Arc::new(FakeLiveProvider::default());
    let adapter = live_mounts_of(dir.path(), 1, Arc::clone(&provider));
    let node = FakeNode::with_mounts(TemplateHooks::default(), adapter.clone() as _);
    let probe = serde_json::json!({"kind": "exec", "argv": ["/bin/true"]});
    let server = serde_json::json!({
        "argv": ["server"],
        "readiness": {"probe": probe, "period_ms": 100, "timeout_secs": 5},
    });
    let options = crate::StartOptions {
        network: networked(DIGEST).network,
        start: Some(server),
        ..mounted(vec![live_mount("data", "/data", "vol-a")])
    };
    let network = &node.network;
    let guest =
        |change: &dyn Fn(&mut crate::testing::Script)| change(&mut node.guest.script.lock());
    type Break<'a> = &'a dyn Fn(SandboxId);
    let cases: [(&str, Break<'_>, Break<'_>); 8] = [
        (
            "the provider fails",
            &|_| provider.failures.lock().push_back(host_failure("no store")),
            &|_| {},
        ),
        (
            "the VM does not start",
            &|_| {
                node.host
                    .inject(FakeFault::CreateFails(Disposition::NotApplied))
            },
            &|_| {},
        ),
        (
            "the network is not handed over",
            &|_| network.refuse_hand_over.store(true, SeqCst),
            &|_| network.refuse_hand_over.store(false, SeqCst),
        ),
        (
            "the network is refused",
            &|_| network.refuse_admit.store(true, SeqCst),
            &|_| network.refuse_admit.store(false, SeqCst),
        ),
        (
            "the worker does not serve",
            &|_| *network.unserved.lock() = Some("the group is full".to_owned()),
            &|_| *network.unserved.lock() = None,
        ),
        (
            "the guest never answers",
            &|_| node.host.inject(FakeFault::GuestSilent),
            &|_| {},
        ),
        (
            "the guest does not mount",
            &|id| guest(&|script| script.fail_mounts.extend([(id, 1)])),
            &|_| {},
        ),
        (
            "the application is never ready",
            &|_| guest(&|script| script.never_ready.push("server".to_owned())),
            &|_| guest(&|script| script.never_ready.clear()),
        ),
    ];
    for (what, break_it, mend) in cases {
        let id = sandbox();
        break_it(id);
        let create = || {
            let mut request = node.boot_request(id);
            request.budget = std::time::Duration::from_secs(1);
            node.engine().create_with_options(request, options.clone())
        };
        let error = create().expect_err(what);
        assert_eq!(
            error.disposition(),
            Disposition::NotApplied,
            "{what}: {error}"
        );
        assert!(node.host.live_of(id).is_empty(), "{what}");
        let ledger = adapter.plane().ledger();
        assert!(ledger.attachments().unwrap().is_empty(), "{what}");
        assert!(ledger.sessions().unwrap().is_empty(), "{what}");
        assert!(provider.serving.lock().is_empty(), "{what}");
        assert!(!adapter.plane().room().holds(&id), "{what}");
        mend(id);
    }
    let id = sandbox();
    let request = node.boot_request(id);
    node.engine()
        .create_with_options(request, options.clone())
        .unwrap();
    assert_eq!(provider.serving.lock().len(), 1);
}
