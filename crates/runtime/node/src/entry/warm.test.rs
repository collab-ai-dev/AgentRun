#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::Duration;

use agentrun_error::{Disposition, ErrorExt, InternalCode, StatusCode};
use agentrun_identity::{OperationId, Uuid};
use agentrun_node_store::{NodeState, ServedFrom};

use super::{TakeRequest, WarmKillOutcome, warm_request};
use crate::kp::{Point, hook};
use crate::subsystems::{HookPoint, MountPlane as _, TemplateHooks};
use crate::testing::{FakeFault, FakeNode, mutation, sandbox, tenant};
use crate::{EngineError, LifecyclePolicy, SnapshotRequest, StockClaim};

const KEY: &str = "boot:t0a1b2c3:none:2x2048:none.1:latency_sensitive:unlimited";

/// The end of a probe round that has all the time it needs.
fn soon() -> std::time::Instant {
    std::time::Instant::now() + Duration::from_secs(60)
}

fn take(key: &str) -> TakeRequest {
    TakeRequest {
        operation_id: OperationId::from_uuid(Uuid::now_v7()),
        target_instance: None,
        tenant: tenant(),
        key: key.to_owned(),
        offered: None,
        budget: Duration::from_secs(5),
        lifecycle: LifecyclePolicy {
            ttl_secs: Some(600),
            ..LifecyclePolicy::default()
        },
        labels: BTreeMap::from([("team".to_owned(), "a".to_owned())]),
        metadata: BTreeMap::new(),
        restart_application: false,
    }
}

fn build(node: &FakeNode) -> agentrun_identity::SandboxId {
    let id = sandbox();
    let built = node
        .engine()
        .build_warm(warm_request(node.boot_request(id), KEY))
        .unwrap();
    assert_eq!(built.sandbox.state(), NodeState::Warm);
    id
}

#[test]
fn a_build_commits_warm_stock_with_no_deadline_and_a_take_hands_it_over() {
    let node = FakeNode::new();
    let id = build(&node);
    let engine = node.engine();
    let row = engine.get(id).unwrap();
    assert_eq!(
        row.deadline_ms(),
        i64::MAX,
        "stock has no business deadline"
    );
    assert!(row.entry().record.warm.is_some());
    assert_eq!(engine.warm_index().list().len(), 1);

    node.clock.advance(5_000);
    let request = take(KEY);
    let taken = engine.take(request.clone()).unwrap();
    assert_eq!(
        taken.sandbox.entry().record.created_at_ms,
        crate::testing::START_MS + 5_000,
        "the sandbox is as old as its take"
    );
    assert_eq!(taken.sandbox.sandbox_id(), id);
    assert_eq!(taken.sandbox.state(), NodeState::Running);
    assert_eq!(taken.served_from, ServedFrom::Warm);
    assert!(!taken.replayed);
    let entry = taken.sandbox.entry();
    assert_eq!(entry.take_operation_id, Some(request.operation_id));
    assert_eq!(
        entry.record.labels.get("team").map(String::as_str),
        Some("a")
    );
    assert_eq!(
        taken.sandbox.deadline_ms(),
        crate::testing::START_MS + 605_000,
        "the TTL counts from the take"
    );
    assert!(engine.warm_index().list().is_empty());

    // A replay answers the sandbox it took; the next take finds no stock.
    let replay = engine.take(request).unwrap();
    assert!(replay.replayed);
    assert_eq!(replay.sandbox.sandbox_id(), id);
    let none = engine.take(take(KEY)).unwrap_err();
    assert!(
        matches!(
            none,
            EngineError::NoWarm {
                stock_held: false,
                ..
            }
        ),
        "{none}"
    );
    // The taken sandbox is an ordinary running sandbox.
    engine
        .pause(
            id,
            crate::PauseRequest {
                mutation: mutation(),
                filesystem_only: false,
                drop_page_cache: false,
                hook_timeout_ms: None,
                archived: false,
            },
        )
        .unwrap();
}

fn attempt_of(node: &FakeNode, operation: OperationId) -> agentrun_identity::SandboxId {
    let identity = node.engine().identity();
    agentrun_identity::SandboxId::create_attempt(
        tenant(),
        operation,
        identity.instance(),
        identity.node_tag(),
    )
}

#[test]
fn a_take_s_operation_names_the_sandbox_it_took_and_its_cancel_answers_ready() {
    let node = FakeNode::new();
    let id = build(&node);
    let engine = node.engine();
    let request = take(KEY);
    let operation = request.operation_id;
    assert_eq!(engine.placed(&operation), None);
    engine.take(request).unwrap();
    assert_eq!(engine.placed(&operation), Some(id));
    assert_eq!(engine.taking(&operation), None, "it ended");
    let crate::CancelOutcome::Ready(taken) = engine
        .cancel_create(attempt_of(&node, operation), Some(operation))
        .unwrap()
    else {
        panic!("the sandbox is the caller's: ending it is a kill");
    };
    assert_eq!(taken.sandbox_id(), id);
    assert_eq!(engine.get(id).unwrap().state(), NodeState::Running);
}

#[test]
fn a_take_whose_operation_was_cancelled_leaves_the_stock_idle() {
    let node = FakeNode::new();
    let id = build(&node);
    let engine = node.engine();
    let request = take(KEY);
    let operation = request.operation_id;
    assert!(matches!(
        engine
            .cancel_create(attempt_of(&node, operation), Some(operation))
            .unwrap(),
        crate::CancelOutcome::Ended
    ));
    assert!(matches!(
        engine.take(request).unwrap_err(),
        EngineError::Cancelled { .. }
    ));
    assert_eq!(engine.placed(&operation), None);
    // Another caller gets it.
    assert_eq!(engine.take(take(KEY)).unwrap().sandbox.sandbox_id(), id);
}

#[test]
fn a_take_of_another_key_or_tenant_costs_nothing() {
    let node = FakeNode::new();
    let id = build(&node);
    let engine = node.engine();
    assert!(matches!(
        engine.take(take("restore:other:none.1:latency_sensitive:unlimited")),
        Err(EngineError::NoWarm { .. })
    ));
    let mut other = take(KEY);
    other.tenant = agentrun_identity::TenantId::from_value(7).unwrap();
    assert!(matches!(
        engine.take(other),
        Err(EngineError::NoWarm { .. })
    ));
    assert_eq!(engine.get(id).unwrap().state(), NodeState::Warm);
}

#[test]
fn a_take_for_another_incarnation_is_refused() {
    let node = FakeNode::new();
    build(&node);
    let mut request = take(KEY);
    request.target_instance = Some(agentrun_identity::InstanceId::from_uuid(Uuid::now_v7()));
    assert!(matches!(
        node.engine().take(request),
        Err(EngineError::StaleInstance { .. })
    ));
}

#[test]
fn a_warm_kill_ends_only_idle_stock_of_its_tenant() {
    let node = FakeNode::new();
    let engine = node.engine();
    let id = build(&node);
    let held = build(&node);
    let offer = OperationId::from_uuid(Uuid::now_v7());
    assert_eq!(
        engine.warm_index().hold_for_offer(tenant(), KEY, offer),
        Some(id)
    );
    assert_eq!(
        engine.kill_warm(tenant(), id).unwrap(),
        WarmKillOutcome::HeldForOffer
    );
    let stranger = agentrun_identity::TenantId::from_value(7).unwrap();
    assert_eq!(
        engine.kill_warm(stranger, held).unwrap(),
        WarmKillOutcome::NotFound
    );
    assert_eq!(
        engine.kill_warm(tenant(), held).unwrap(),
        WarmKillOutcome::Ended
    );
    assert_eq!(engine.get(held).unwrap().state(), NodeState::Ended);
    assert_eq!(
        engine.kill_warm(tenant(), held).unwrap(),
        WarmKillOutcome::NotFound
    );
    // An offer's take names its sandbox and considers only it.
    let mut redeem = take(KEY);
    redeem.operation_id = offer;
    redeem.offered = Some(id);
    assert_eq!(engine.take(redeem).unwrap().sandbox.sandbox_id(), id);
}

#[test]
fn the_warm_ceiling_refuses_a_build_past_it() {
    // The test ceiling sells 1,000 vCPUs: 0.7 % of them holds three guests of 2 vCPUs.
    let node = FakeNode::with(TemplateHooks::default(), |settings| {
        settings.warm_max_fraction = 0.007;
    });
    let engine = node.engine();
    for _ in 0..3 {
        build(&node);
    }
    let refused = engine
        .build_warm(warm_request(node.boot_request(sandbox()), KEY))
        .unwrap_err();
    assert_eq!(
        refused.refusal().map(agentrun_launch::Refusal::code),
        Some(agentrun_launch::RefusalCode::WarmCeiling),
        "{refused}"
    );
    // A take frees its room.
    engine.take(take(KEY)).unwrap();
    build(&node);
}

#[test]
fn a_failed_probe_destroys_stock_and_a_silent_vmm_is_never_taken() {
    let node = FakeNode::with(TemplateHooks::default(), |settings| {
        settings.warm_probe_period = Duration::ZERO;
    });
    let engine = node.engine();
    let healthy = build(&node);
    let silent = build(&node);
    let backend = engine.get(silent).unwrap().backend_id().unwrap();
    node.host.set_silent(backend, true);
    let report = engine.probe_warm(16, soon());
    assert_eq!(report.answered, 1);
    assert_eq!(report.destroyed, 1);
    assert_eq!(engine.get(silent).unwrap().state(), NodeState::Ended);
    assert_eq!(engine.get(healthy).unwrap().state(), NodeState::Warm);
    assert_eq!(
        engine.take(take(KEY)).unwrap().sandbox.sandbox_id(),
        healthy
    );
}

#[test]
fn a_restart_keeps_stock_and_rebuilds_the_index() {
    let mut node = FakeNode::new();
    let id = build(&node);
    node.restart();
    let engine = node.engine();
    assert_eq!(engine.get(id).unwrap().state(), NodeState::Warm);
    assert_eq!(engine.warm_index().list().len(), 1);
    assert_eq!(engine.take(take(KEY)).unwrap().sandbox.sandbox_id(), id);
}

#[test]
fn stock_restored_from_a_checkpoint_owes_its_hook_to_the_take() {
    let node = FakeNode::with(
        TemplateHooks {
            before_checkpoint: false,
            after_restore: true,
        },
        |_| {},
    );
    let engine = node.engine();
    let source = node.create();
    let artifact = engine
        .snapshot(
            source,
            SnapshotRequest {
                mutation: mutation(),
                hook_timeout_ms: None,
            },
        )
        .unwrap()
        .artifact_id;
    let id = sandbox();
    let mut create = node.boot_request(id);
    create.source = crate::StartSource::Checkpoint {
        artifact_id: artifact,
    };
    engine.build_warm(warm_request(create, KEY)).unwrap();
    let ran = |node: &FakeNode| {
        node.guest
            .script
            .lock()
            .hooks
            .iter()
            .filter(|(sandbox, point, _)| *sandbox == id && *point == HookPoint::AfterRestore)
            .count()
    };
    assert_eq!(ran(&node), 0, "a build owes the hook");
    assert!(engine.get(id).unwrap().entry().record.after_restore_owed);
    let taken = engine.take(take(KEY)).unwrap();
    assert_eq!(ran(&node), 1, "the take runs it");
    assert!(!taken.sandbox.entry().record.after_restore_owed);
}

#[test]
fn restored_stock_from_a_published_checkpoint_is_taken_and_runs_its_owed_hook() {
    let node = FakeNode::with(
        TemplateHooks {
            before_checkpoint: false,
            after_restore: true,
        },
        |_| {},
    );
    let engine = node.engine();
    let remote = node.publish_remote();
    assert!(remote.after_restore);
    let key = "restore:published:none.1:latency_sensitive:unlimited";
    let build = super::StockBuild {
        key: key.to_owned(),
        network_open: false,
        frozen: false,
    };
    let id = sandbox();
    let built = engine
        .build_stock_from_published(
            node.remote_request(id, &remote),
            build.clone(),
            remote.clone(),
            Vec::new(),
            crate::StartOptions::default(),
        )
        .unwrap();
    assert_eq!(built.sandbox.state(), NodeState::Warm);
    assert_eq!(built.served_from, ServedFrom::Snapshot);
    assert_eq!(
        node.remote
            .fetches
            .load(std::sync::atomic::Ordering::SeqCst),
        1,
        "the closure is fetched once"
    );
    let ran = |node: &FakeNode| {
        node.guest
            .script
            .lock()
            .hooks
            .iter()
            .filter(|(sandbox, point, _)| *sandbox == id && *point == HookPoint::AfterRestore)
            .count()
    };
    assert_eq!(ran(&node), 0, "a build owes the hook");
    assert!(engine.get(id).unwrap().entry().record.after_restore_owed);
    // A second build on the node that now holds the checkpoint fetches nothing.
    let second = sandbox();
    engine
        .build_stock_from_published(
            node.remote_request(second, &remote),
            build,
            remote.clone(),
            Vec::new(),
            crate::StartOptions::default(),
        )
        .unwrap();
    assert_eq!(
        node.remote
            .fetches
            .load(std::sync::atomic::Ordering::SeqCst),
        1
    );
    assert_eq!(engine.warm_index().list().len(), 2);
    let taken = engine.take(take(key)).unwrap();
    let taken_id = taken.sandbox.sandbox_id();
    let hooks = node
        .guest
        .script
        .lock()
        .hooks
        .iter()
        .filter(|(sandbox, point, _)| *sandbox == taken_id && *point == HookPoint::AfterRestore)
        .count();
    assert_eq!(hooks, 1, "the take runs it once");
    assert!(!taken.sandbox.entry().record.after_restore_owed);
    // Stock is never built with a request mount, nor resizable.
    let mut resizable = node.remote_request(sandbox(), &remote);
    resizable.vcpus_resize = Some(agentrun_domain::VcpusResize::new(4).unwrap());
    assert!(matches!(
        engine.build_stock_from_published(
            resizable,
            super::StockBuild {
                key: key.to_owned(),
                network_open: false,
                frozen: false,
            },
            remote,
            Vec::new(),
            crate::StartOptions::default(),
        ),
        Err(EngineError::InvalidRequest { .. })
    ));
}

#[test]
fn a_profile_refills_its_stock() {
    let node = FakeNode::new();
    let engine = node.engine();
    engine.set_warm_profiles(vec![profile(&node, 2, 0)]);
    let built = engine.refill_warm();
    assert_eq!(built.len(), 2);
    assert!(built.iter().all(Result::is_ok));
    assert!(engine.refill_warm().is_empty(), "the profile is full");
    engine.take(take(KEY)).unwrap();
    assert_eq!(engine.refill_warm().len(), 1, "a take is replaced");
}

#[test]
fn a_refill_builds_nothing_beside_stock_that_a_probe_asks() {
    let node = FakeNode::new();
    let engine = node.engine();
    engine.set_warm_profiles(vec![profile(&node, 1, 0)]);
    let built = engine.refill_warm().remove(0).unwrap();
    let stock = engine.warm_index();
    stock.claim(&built, StockClaim::Probe).unwrap();
    assert!(engine.refill_warm().is_empty(), "the probe gives it back");
    stock.probed(&built, 1);
    assert!(engine.refill_warm().is_empty(), "the profile is full");
    stock.claim(&built, StockClaim::Kill).unwrap();
    assert_eq!(engine.refill_warm().len(), 1, "what a kill ends is missed");
}

/// A profile deleted while its refill builds: the deletion finds no stock to end, so the build
/// that completes after it is retired by the refill, not left idle with no profile.
#[test]
fn stock_whose_profile_went_during_its_build_is_retired() {
    let node = FakeNode::new();
    let engine = node.engine();
    engine.set_warm_profiles(vec![profile(&node, 1, 0)]);
    node.host.inject(crate::testing::FakeFault::GuestSilent);
    let built = std::thread::scope(|scope| {
        let refill = scope.spawn(|| engine.refill_warm());
        // The build waits on its silent guest; the profile goes meanwhile.
        let until = std::time::Instant::now() + Duration::from_secs(10);
        let backend = loop {
            if let Some(backend) = node.host.live().first().copied() {
                break backend;
            }
            assert!(
                std::time::Instant::now() < until,
                "the build spawned no VMM"
            );
            std::thread::sleep(Duration::from_millis(5));
        };
        engine.set_warm_profiles(Vec::new());
        node.host.set_silent(backend, false);
        refill.join().unwrap()
    });
    assert_eq!(built.len(), 1);
    let id = *built[0].as_ref().unwrap();
    assert_eq!(engine.get(id).unwrap().state(), NodeState::Ended);
    assert!(engine.warm_index().list().is_empty());
    assert!(engine.refill_warm().is_empty(), "no profile wants stock");
}

fn profile(node: &FakeNode, count: usize, frozen_count: usize) -> crate::WarmProfile {
    crate::WarmProfile {
        key: KEY.to_owned(),
        count,
        frozen_key: FROZEN.to_owned(),
        frozen_count,
        create: node.boot_request(sandbox()),
        network_open: false,
        options: crate::StartOptions::default(),
        last_failure: None,
    }
}

#[test]
fn a_profile_keeps_its_frozen_stock_beside_its_running_stock() {
    let node = FakeNode::new();
    let engine = node.engine();
    engine.set_warm_profiles(vec![profile(&node, 1, 1)]);
    let built = engine.refill_warm();
    assert_eq!(built.len(), 2);
    assert!(built.iter().all(Result::is_ok));
    node.engine().run_chores();
    let stock = engine.warm_index().list();
    assert_eq!(stock.iter().filter(|s| s.frozen).count(), 1);
    assert_eq!(stock.iter().filter(|s| !s.frozen).count(), 1);
    assert!(engine.refill_warm().is_empty(), "both tiers are full");
    engine.take(take(FROZEN)).unwrap();
    assert_eq!(engine.refill_warm().len(), 1, "a frozen take is replaced");
}

#[test]
fn a_profile_whose_build_fails_keeps_the_failure() {
    let node = FakeNode::new();
    let engine = node.engine();
    let mut failing = profile(&node, 1, 0);
    failing.create.source = crate::StartSource::Template {
        reference: "missing".to_owned(),
    };
    engine.set_warm_profiles(vec![failing]);
    let built = engine.refill_warm();
    assert_eq!(built.len(), 1);
    assert!(built[0].is_err());
    let failure = engine.warm_profiles()[0].last_failure.clone().unwrap();
    assert!(!failure.code.is_empty());
    assert!(failure.message.contains("not held"), "{}", failure.message);
    // A profile set again under the same key keeps it.
    engine.set_warm_profiles(vec![profile(&node, 1, 0)]);
    assert!(engine.warm_profiles()[0].last_failure.is_some());
}

#[test]
fn stock_is_built_with_no_mount_and_is_never_resizable() {
    let node = FakeNode::new();
    let engine = node.engine();
    let mut create = node.boot_request(sandbox());
    create.vcpus_resize = Some(agentrun_domain::VcpusResize::new(4).unwrap());
    let build = super::StockBuild {
        key: KEY.to_owned(),
        network_open: false,
        frozen: false,
    };
    assert!(matches!(
        engine.build_stock(create, build.clone(), None, crate::StartOptions::default()),
        Err(EngineError::InvalidRequest { .. })
    ));
    let built = engine
        .build_stock(
            node.boot_request(sandbox()),
            build,
            None,
            crate::StartOptions::default(),
        )
        .unwrap();
    assert_eq!(built.sandbox.state(), NodeState::Warm);
}

// ---------------------------------------------------------------- frozen stock and restarts

const FROZEN: &str =
    "frozen:sha256:0000000000000000000000000000000000000000000000000000000000000009";

fn build_frozen(node: &FakeNode) -> agentrun_identity::SandboxId {
    let id = sandbox();
    let built = node
        .engine()
        .build_frozen(warm_request(node.boot_request(id), FROZEN))
        .unwrap();
    assert_eq!(built.sandbox.state(), NodeState::Paused);
    node.engine().run_chores();
    id
}

#[test]
fn a_frozen_build_enters_the_index_paused_and_charges_no_running_shape() {
    let node = FakeNode::with(
        TemplateHooks {
            after_restore: true,
            ..TemplateHooks::default()
        },
        |_| {},
    );
    let id = build_frozen(&node);
    let engine = node.engine();
    let row = engine.get(id).unwrap();
    assert!(row.checkpoint().is_some(), "its local checkpoint");
    assert!(
        row.entry().record.after_restore_owed,
        "the take owes the hook"
    );
    assert!(node.host.live().is_empty(), "no VMM runs frozen stock");
    let stock = engine.warm_index().list();
    assert_eq!(stock.len(), 1);
    assert!(stock[0].frozen);
    // Frozen stock is never probed and serves no offer.
    assert_eq!(
        engine.probe_warm(16, soon()),
        super::WarmProbeReport::default()
    );
    assert!(
        engine
            .warm_index()
            .hold_for_offer(tenant(), FROZEN, OperationId::new_create())
            .is_none()
    );
    let view = engine.ledger_view();
    assert_eq!(
        view.committed.get(agentrun_launch::Resource::Vcpu),
        0,
        "the paused row keeps its disk alone"
    );
}

#[test]
fn a_frozen_build_whose_checkpoint_is_not_kept_ends_with_nothing_left() {
    let node = FakeNode::local();
    let id = sandbox();
    // No hold can be made: a file is where their directory stands.
    let holds = node.local.as_ref().unwrap().delta_root().holds();
    std::fs::remove_dir_all(&holds).unwrap();
    std::fs::write(&holds, b"in the way").unwrap();
    node.engine()
        .build_frozen(warm_request(node.boot_request(id), FROZEN))
        .unwrap_err();
    assert!(node.host.calls().contains(&"checkpoint"));
    assert!(node.engine().warm_index().list().is_empty());
    assert!(node.host.live().is_empty(), "the build's VM ended");
    let left: Vec<_> = std::fs::read_dir(node.engine().core.settings.snapshots_dir())
        .map(|found| found.flatten().map(|entry| entry.path()).collect())
        .unwrap_or_default();
    assert!(left.is_empty(), "{left:?}");
}

#[test]
fn a_take_of_frozen_stock_restores_it_and_runs_the_owed_hook() {
    let node = FakeNode::with(
        TemplateHooks {
            after_restore: true,
            ..TemplateHooks::default()
        },
        |_| {},
    );
    let id = build_frozen(&node);
    let engine = node.engine();
    let request = take(FROZEN);
    let taken = engine.take(request.clone()).unwrap();
    assert_eq!(taken.sandbox.sandbox_id(), id);
    assert_eq!(taken.sandbox.state(), NodeState::Running);
    assert_eq!(taken.served_from, ServedFrom::Warm);
    assert!(!taken.replayed);
    let row = engine.get(id).unwrap();
    assert!(!row.entry().record.after_restore_owed);
    assert_eq!(row.entry().take_operation_id, Some(request.operation_id));
    assert_eq!(
        row.entry().record.labels.get("team").map(String::as_str),
        Some("a")
    );
    let hooks = node.guest.script.lock().hooks.clone();
    let key = format!("{}:after_restore", request.operation_id);
    assert_eq!(
        hooks
            .iter()
            .filter(|(sandbox, point, at)| *sandbox == id
                && *point == HookPoint::AfterRestore
                && *at == key)
            .count(),
        1,
        "the owed hook ran once, under the take's key: {hooks:?}"
    );
    assert!(engine.warm_index().list().is_empty());
    // A second delivery answers the sandbox it took.
    let again = engine.take(request).unwrap();
    assert!(again.replayed);
    assert_eq!(again.sandbox.sandbox_id(), id);
}

#[test]
fn a_frozen_build_s_guest_prepares_before_its_capture() {
    let hooks = TemplateHooks {
        before_checkpoint: true,
        ..TemplateHooks::default()
    };
    let node = FakeNode::with(hooks, |_| {});
    let id = build_frozen(&node);
    let asked = |id| {
        let script = node.guest.script.lock();
        let of = script.hooks.iter().filter(|(sandbox, ..)| *sandbox == id);
        of.map(|(_, point, _)| *point).collect::<Vec<_>>()
    };
    assert_eq!(
        asked(id),
        [HookPoint::BeforeCheckpoint],
        "once, and nothing runs on"
    );
    let steps = node.host.journal.take();
    let hook = (steps.iter()).position(|step| *step == "guest: before_checkpoint");
    let captured = steps.iter().position(|step| *step == "checkpoint");
    assert!(hook.is_some() && hook < captured, "{steps:?}");

    // A hook that aborts ends the build, with no checkpoint and no stock.
    let id = sandbox();
    node.guest.script.lock().abort_before_checkpoint.push(id);
    let error = (node.engine())
        .build_frozen(warm_request(node.boot_request(id), FROZEN))
        .unwrap_err();
    assert!(matches!(error, EngineError::HookAborted { .. }), "{error}");
    assert_eq!(asked(id), [HookPoint::BeforeCheckpoint]);
    assert!(node.host.live_of(id).is_empty());
    assert_eq!(node.engine().warm_index().list().len(), 1);
}

#[test]
fn stock_whose_guest_fails_is_built_again_later_each_time() {
    let node = FakeNode::new();
    let engine = node.engine();
    engine.set_warm_profiles(vec![profile(&node, 0, 1)]);
    let builds = |fails: bool| {
        if fails {
            node.host.inject(FakeFault::GuestSilent);
        }
        let built = engine.refill_warm();
        assert!(
            built.iter().all(|built| built.is_err() == fails),
            "{built:?}"
        );
        engine.run_chores();
        built.len()
    };
    let mut wait = 10_000;
    for _ in 0..8 {
        assert_eq!(builds(true), 1);
        node.clock.advance(wait - 1);
        assert!(engine.refill_warm().is_empty(), "{wait} ms are not over");
        node.clock.advance(1);
        wait = (wait * 2).min(600_000);
    }
    // One that comes up ends the row of failures.
    assert_eq!(builds(false), 1);
    engine.take(take(FROZEN)).unwrap();
    assert_eq!(builds(true), 1);
    node.clock.advance(10_000);
    assert_eq!(builds(false), 1);
}

#[test]
fn a_frozen_take_the_host_refuses_leaves_the_checkpoint_takeable() {
    let node = FakeNode::new();
    let id = build_frozen(&node);
    node.host.inject(crate::testing::FakeFault::RestoreFails(
        agentrun_error::Disposition::NotApplied,
    ));
    assert!(node.engine().take(take(FROZEN)).is_err());
    let row = node.engine().get(id).unwrap();
    assert_eq!(row.state(), NodeState::Paused);
    let stock = node.engine().warm_index().list();
    assert_eq!(stock.len(), 1);
    assert!(stock[0].claim.is_none(), "the stock is idle again");
    node.engine().run_chores();
    let taken = node.engine().take(take(FROZEN)).unwrap();
    assert_eq!(taken.sandbox.sandbox_id(), id);
}

#[test]
fn a_restart_keeps_completed_frozen_stock() {
    let mut node = FakeNode::new();
    let id = build_frozen(&node);
    node.restart();
    let stock = node.engine().warm_index().list();
    assert_eq!(stock.len(), 1);
    assert!(stock[0].frozen);
    assert_eq!(stock[0].sandbox_id, id);
    node.engine().take(take(FROZEN)).unwrap();
}

#[test]
fn a_warm_kill_ends_frozen_stock() {
    let node = FakeNode::new();
    let id = build_frozen(&node);
    assert_eq!(
        node.engine().kill_warm(tenant(), id).unwrap(),
        WarmKillOutcome::Ended
    );
    assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Ended);
}

#[test]
fn a_take_that_restarts_the_application_delivers_the_environment() {
    let node = FakeNode::new();
    let id = build(&node);
    let mut request = take(KEY);
    request.restart_application = true;
    let mut options = crate::StartOptions::default();
    options
        .environment
        .insert("MODE".to_owned(), "taken".to_owned());
    let taken = node
        .engine()
        .take_with(request.clone(), options.clone())
        .unwrap();
    assert_eq!(taken.sandbox.sandbox_id(), id);
    assert!(
        taken.sandbox.entry().record.application.is_none(),
        "the intent ends with the commit"
    );
    let restarts = node.guest.script.lock().restarts.clone();
    assert_eq!(restarts.len(), 1);
    assert_eq!(
        restarts[0].1,
        format!("{}:application", request.operation_id)
    );
    assert_eq!(restarts[0].2.get("MODE").map(String::as_str), Some("taken"));
    // A repeated delivery answers the completed take and restarts nothing again.
    assert!(node.engine().take_with(request, options).unwrap().replayed);
    assert_eq!(node.guest.script.lock().restarts.len(), 1);
}

/// A start that runs a command under its own environment, one value of several lines.
fn start_with_environment() -> serde_json::Value {
    serde_json::json!({
        "argv": ["/bin/sh", "-c", "exec interpreter -c \"$PROGRAM\""],
        "env": {"PROGRAM": "first line\nsecond line", "PORT": "8080"},
        "readiness": {
            "probe": {"kind": "exec", "argv": ["/bin/true"]},
            "period_ms": 100,
            "timeout_secs": 5,
        },
    })
}

fn build_with_start(node: &FakeNode) -> agentrun_identity::SandboxId {
    let id = sandbox();
    let options = crate::StartOptions {
        start: Some(start_with_environment()),
        ..crate::StartOptions::default()
    };
    let built = node
        .engine()
        .build_warm_with(warm_request(node.boot_request(id), KEY), options)
        .unwrap();
    assert_eq!(built.sandbox.state(), NodeState::Warm);
    id
}

#[test]
fn a_boot_asked_to_restart_its_application_starts_it_once_and_one_with_none_is_refused() {
    let node = FakeNode::new();
    let id = sandbox();
    let options = |start: Option<serde_json::Value>| crate::StartOptions {
        start,
        restart_application: true,
        environment: BTreeMap::from([("PORT".to_owned(), "9090".to_owned())]),
        ..crate::StartOptions::default()
    };
    node.engine()
        .create_with_options(
            node.boot_request(id),
            options(Some(start_with_environment())),
        )
        .unwrap();
    {
        let script = node.guest.script.lock();
        assert_eq!(script.launch_environments.len(), 1);
        assert_eq!(
            script.launch_environments[0]
                .1
                .get("PORT")
                .map(String::as_str),
            Some("9090"),
            "under the create's environment"
        );
        assert!(script.restarts.is_empty());
    }
    let none = sandbox();
    let error = node
        .engine()
        .create_with_options(node.boot_request(none), options(None))
        .unwrap_err();
    assert!(
        matches!(error, EngineError::InvalidRequest { .. }),
        "{error}"
    );
    assert!(node.engine().get(none).is_err(), "it leaves no row");
}

#[test]
fn booted_stock_launches_its_application_under_the_start_s_environment() {
    let node = FakeNode::new();
    let id = build_with_start(&node);
    let start: BTreeMap<String, String> = BTreeMap::from([
        ("PORT".to_owned(), "8080".to_owned()),
        ("PROGRAM".to_owned(), "first line\nsecond line".to_owned()),
    ]);
    {
        let script = node.guest.script.lock();
        assert_eq!(
            script.launch_environments,
            vec![(id, start.clone())],
            "the application is launched once, under the map its start names"
        );
        assert_eq!(
            script.environments.get(&id).map(|held| (held.1, &held.2)),
            Some((1, &start)),
            "the start's map is the run's first revision"
        );
    }
    // The version is the guest's own: the row of stock records none, so the taken sandbox
    // answers what its guest holds, whatever its take delivers.
    let row = node.engine().get(id).unwrap();
    assert!(row.entry().record.environment.is_none());

    // A take that restarts nothing leaves the map as the stock runs under it.
    let taken = node.engine().take(take(KEY)).unwrap();
    assert_eq!(taken.sandbox.sandbox_id(), id);
    let script = node.guest.script.lock();
    assert_eq!(
        script.environments.get(&id).map(|held| &held.2),
        Some(&start)
    );
    assert_eq!(script.launch_environments.len(), 1);
    assert!(script.restarts.is_empty());
}

#[test]
fn stock_takes_no_environment_but_its_start_s() {
    let node = FakeNode::new();
    let id = sandbox();
    let mut options = crate::StartOptions {
        start: Some(start_with_environment()),
        ..crate::StartOptions::default()
    };
    options
        .environment
        .insert("TENANT".to_owned(), "caller".to_owned());
    node.engine()
        .build_warm_with(warm_request(node.boot_request(id), KEY), options)
        .unwrap();
    let script = node.guest.script.lock();
    let held = &script.environments.get(&id).unwrap().2;
    assert_eq!(
        held.keys().map(String::as_str).collect::<Vec<_>>(),
        ["PORT", "PROGRAM"]
    );

    // Stock of a start that names no environment is delivered none.
    drop(script);
    let plain = build(&node);
    assert!(!node.guest.script.lock().environments.contains_key(&plain));
}

#[test]
fn a_take_that_restarts_the_application_of_booted_stock_keeps_the_start_s_environment() {
    let node = FakeNode::new();
    let id = build_with_start(&node);
    let mut request = take(KEY);
    request.restart_application = true;
    let mut options = crate::StartOptions::default();
    options
        .environment
        .insert("MODE".to_owned(), "taken".to_owned());
    options
        .environment
        .insert("PORT".to_owned(), "9090".to_owned());
    let taken = node.engine().take_with(request, options).unwrap();
    assert_eq!(taken.sandbox.sandbox_id(), id);
    let script = node.guest.script.lock();
    assert_eq!(script.restarts.len(), 1);
    // The start's map beneath the caller's, as a boot of the template delivers them.
    let delivered = &script.restarts[0].2;
    assert_eq!(
        delivered.get("PROGRAM").map(String::as_str),
        Some("first line\nsecond line")
    );
    assert_eq!(delivered.get("PORT").map(String::as_str), Some("9090"));
    assert_eq!(delivered.get("MODE").map(String::as_str), Some("taken"));
    assert_eq!(delivered.len(), 3);
}

#[test]
fn a_take_that_restarts_the_application_reads_the_guest_s_map_only_for_a_ready_sdk_daemon() {
    let node = FakeNode::new();
    // Stock of a template that runs no SDK daemon: the restart is the take's one exchange more.
    let plain = build(&node);
    let mut request = take(KEY);
    request.restart_application = true;
    node.engine().take(request).unwrap();
    {
        let script = node.guest.script.lock();
        assert_eq!(script.restarts.len(), 1);
        assert!(
            script
                .environment_reads
                .iter()
                .all(|(sandbox, _)| *sandbox != plain),
            "{:?}",
            script.environment_reads
        );
    }

    // Stock whose ready daemon takes the caller's environment as the guest then holds it.
    let served = sandbox();
    let options = crate::StartOptions {
        start: Some(serde_json::json!({"envd": true})),
        ..crate::StartOptions::default()
    };
    node.engine()
        .build_warm_with(warm_request(node.boot_request(served), KEY), options)
        .unwrap();
    let inits = node.guest.script.lock().envd_inits.len();
    let mut request = take(KEY);
    request.restart_application = true;
    let taken = node.engine().take(request).unwrap();
    assert_eq!(taken.sandbox.sandbox_id(), served);
    let script = node.guest.script.lock();
    assert_eq!(
        script
            .environment_reads
            .iter()
            .filter(|(sandbox, _)| *sandbox == served)
            .count(),
        1
    );
    assert_eq!(script.envd_inits.len(), inits + 1);
}

#[test]
fn a_take_delivers_its_environment_over_the_stock_s_and_restarts_nothing() {
    let node = FakeNode::new();
    let stock = [build_with_start(&node), build_with_start(&node)];
    let mut held = BTreeMap::new();
    for mode in ["first", "second"] {
        let options = crate::StartOptions {
            environment: BTreeMap::from([
                ("MODE".to_owned(), mode.to_owned()),
                ("PORT".to_owned(), "9090".to_owned()),
            ]),
            ..crate::StartOptions::default()
        };
        let request = take(KEY);
        let taken = node
            .engine()
            .take_with(request.clone(), options.clone())
            .unwrap();
        let id = taken.sandbox.sandbox_id();
        assert!(stock.contains(&id));
        assert!(
            taken.sandbox.entry().record.application.is_none(),
            "the intent ends with the commit"
        );
        let map = node.guest.script.lock().environments[&id].2.clone();
        assert_eq!(map["PROGRAM"], "first line\nsecond line", "the start's");
        assert_eq!(
            (map["MODE"].as_str(), map["PORT"].as_str(), map.len()),
            (mode, "9090", 3)
        );
        // A repeated delivery answers the completed take.
        assert!(node.engine().take_with(request, options).unwrap().replayed);
        held.insert(id, map);
    }
    assert_eq!(held.len(), 2, "each take sees its own");
    let script = node.guest.script.lock();
    assert_eq!(script.launch_environments.len(), 2, "one launch for each");
    assert!(script.restarts.is_empty());
}

#[test]
fn the_ready_sdk_daemon_of_a_take_hears_the_guest_s_whole_map_at_once() {
    let node = FakeNode::new();
    let served = sandbox();
    let options = crate::StartOptions {
        start: Some(serde_json::json!({"envd": true, "env": {"PORT": "8080"}})),
        ..crate::StartOptions::default()
    };
    node.engine()
        .build_warm_with(warm_request(node.boot_request(served), KEY), options)
        .unwrap();
    let inits = node.guest.script.lock().envd_inits.len();
    let options = crate::StartOptions {
        environment: BTreeMap::from([("MODE".to_owned(), "taken".to_owned())]),
        ..crate::StartOptions::default()
    };
    let taken = node.engine().take_with(take(KEY), options).unwrap();
    assert_eq!(taken.sandbox.sandbox_id(), served);
    let script = node.guest.script.lock();
    assert_eq!(script.envd_inits.len(), inits + 1);
    let said = &script.envd_inits[inits].1;
    assert!(
        said.contains(r#""MODE":"taken""#) && said.contains(r#""PORT":"8080""#),
        "{said}"
    );
    assert!(
        (script.environment_reads.iter()).all(|(sandbox, _)| *sandbox != served),
        "the delivery answered the map: {:?}",
        script.environment_reads
    );
}

#[test]
fn a_take_whose_application_does_not_restart_destroys_the_stock() {
    let node = FakeNode::new();
    let id = build(&node);
    node.guest.script.lock().fail_restart.push(id);
    let mut request = take(KEY);
    request.restart_application = true;
    assert!(node.engine().take(request).is_err());
    assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Ended);
}

/// The stock a failed take says it lost, and whether it ended.
fn lost(error: &EngineError) -> (agentrun_identity::SandboxId, bool) {
    match error {
        EngineError::TakeFailed { sandbox, ended, .. } => (*sandbox, *ended),
        other => panic!("{other}"),
    }
}

/// A take that failed spends one sandbox, however often it is delivered: the repeat, by this
/// process or the next, answers the same and picks no other stock.
#[test]
fn a_failed_take_delivered_again_answers_the_same_and_spends_no_other_stock() {
    for frozen in [false, true] {
        let mut node = FakeNode::new();
        let (key, stock) = match frozen {
            false => (KEY, [build(&node), build(&node)]),
            true => (FROZEN, [build_frozen(&node), build_frozen(&node)]),
        };
        node.guest.script.lock().fail_restart.extend(stock);
        let mut request = take(key);
        request.restart_application = true;
        let error = node.engine().take(request.clone()).unwrap_err();
        let (gone, ended) = lost(&error);
        assert!(ended && stock.contains(&gone), "{error}");
        assert_eq!(node.engine().get(gone).unwrap().state(), NodeState::Ended);
        node.guest.script.lock().fail_restart.clear();
        for restarted in [false, true] {
            if restarted {
                node.crash();
                node.restart();
            }
            let again = node.engine().take(request.clone()).unwrap_err();
            assert_eq!(lost(&again), (gone, true));
            assert_eq!(again.status_code(), error.status_code());
            assert_eq!(again.is_retryable(), error.is_retryable());
        }
        // Another take has the other sandbox.
        let taken = node.engine().take(take(key)).unwrap();
        assert_ne!(taken.sandbox.sandbox_id(), gone);
    }
}

/// Stock whose VM does not end holds the node's memory still: it is quarantined, whoever ends
/// it, and a take says that it did not end.
#[test]
fn stock_whose_end_is_not_proven_is_quarantined_and_a_take_says_so() {
    let node = FakeNode::new();
    let id = build(&node);
    node.guest.script.lock().fail_restart.push(id);
    node.host.inject(FakeFault::KillSurvives);
    let mut request = take(KEY);
    request.restart_application = true;
    for _ in 0..2 {
        let error = node.engine().take(request.clone()).unwrap_err();
        assert_eq!(lost(&error), (id, false));
        let row = node.engine().get(id).unwrap();
        assert_eq!(row.state(), NodeState::Quarantined);
        let reason = row.end_reason().unwrap();
        assert!(reason.starts_with("take_failed, and its end"), "{reason}");
        assert_eq!(node.host.live_of(id).len(), 1);
    }
    assert!(node.engine().warm_index().list().is_empty());

    // So do a warm kill and the probe.
    let killed = build(&node);
    node.host.inject(FakeFault::KillSurvives);
    node.engine().kill_warm(tenant(), killed).unwrap_err();
    let probed = build(&node);
    let backend = node.engine().get(probed).unwrap().backend_id().unwrap();
    node.host.set_silent(backend, true);
    node.host.inject(FakeFault::KillSurvives);
    node.clock.advance(3_600_000);
    assert_eq!(node.engine().probe_warm(8, soon()).destroyed, 0);
    for stock in [killed, probed] {
        assert_eq!(
            node.engine().get(stock).unwrap().state(),
            NodeState::Quarantined
        );
    }
}

/// A restore of frozen stock in doubt left its VM, perhaps: the take says that the stock did not
/// end, and so does its repeat, which picks no other.
#[test]
fn a_take_of_frozen_stock_whose_restore_is_in_doubt_has_lost_it() {
    let node = FakeNode::new();
    let stock = [build_frozen(&node), build_frozen(&node)];
    node.host
        .inject(FakeFault::RestoreFails(Disposition::Indeterminate));
    let request = take(FROZEN);
    let (gone, ended) = lost(&node.engine().take(request.clone()).unwrap_err());
    assert!(!ended && stock.contains(&gone));
    assert_eq!(
        node.engine().get(gone).unwrap().state(),
        NodeState::Quarantined
    );
    assert_eq!(
        lost(&node.engine().take(request).unwrap_err()),
        (gone, false)
    );
    // One that certainly started no VM gives its stock back: the same take may have it.
    node.host
        .inject(FakeFault::RestoreFails(Disposition::NotApplied));
    let request = take(FROZEN);
    let error = node.engine().take(request.clone()).unwrap_err();
    assert!(!matches!(error, EngineError::TakeFailed { .. }), "{error}");
    let taken = node.engine().take(request).unwrap();
    assert_ne!(taken.sandbox.sandbox_id(), gone);
}

#[test]
fn a_take_ready_after_its_time_is_destroyed_and_not_handed_over() {
    let node = FakeNode::new();
    for (key, id) in [(KEY, build(&node)), (FROZEN, build_frozen(&node))] {
        node.guest.script.lock().restart_takes = Duration::from_millis(400);
        let mut request = take(key);
        request.restart_application = true;
        request.budget = Duration::from_millis(300);
        let error = node.engine().take(request.clone()).unwrap_err();
        assert_eq!(lost(&error), (id, true));
        assert_eq!(
            error.status_code(),
            StatusCode::Internal(InternalCode::BudgetExhausted)
        );
        assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Ended);
        // Nobody finds a sandbox of the take later.
        node.guest.script.lock().restart_takes = Duration::ZERO;
        assert_eq!(lost(&node.engine().take(request).unwrap_err()), (id, true));
    }
}

#[test]
fn a_frozen_take_restarts_the_application_after_its_restore() {
    let node = FakeNode::new();
    let id = build_frozen(&node);
    let mut request = take(FROZEN);
    request.restart_application = true;
    let taken = node.engine().take(request).unwrap();
    assert_eq!(taken.sandbox.sandbox_id(), id);
    assert_eq!(node.guest.script.lock().restarts.len(), 1);
}

#[test]
fn a_take_binds_live_mounts_and_one_with_no_room_gives_the_stock_back() {
    let dir = tempfile::tempdir().unwrap();
    let node = FakeNode::with_mounts(
        TemplateHooks::default(),
        crate::testing::live_mounts(dir.path(), 1),
    );
    let first = build(&node);
    let second = build(&node);
    let options =
        crate::testing::mounted(vec![crate::testing::live_mount("data", "/data", "vol-a")]);
    let taken = node.engine().take_with(take(KEY), options.clone()).unwrap();
    let id = taken.sandbox.sandbox_id();
    assert!([first, second].contains(&id));
    assert_eq!(node.guest.script.lock().mounted.len(), 1);
    // The provider serves its one mount: the next take gives its stock back, idle.
    let error = node.engine().take_with(take(KEY), options).unwrap_err();
    assert!(error.refusal().is_some(), "{error}");
    let left = if id == first { second } else { first };
    assert_eq!(node.engine().get(left).unwrap().state(), NodeState::Warm);
    let stock = node.engine().warm_index().list();
    assert_eq!(stock.len(), 1);
    assert!(stock[0].claim.is_none());
}

/// The stock's guest runs already: it is asked for the take's mounts only once the take's network
/// is served, and a take that is not served says so of the host.
#[test]
fn a_take_s_guest_mounts_only_once_its_network_is_served() {
    const DIGEST: &str = "sha256:0000000000000000000000000000000000000000000000000000000000000001";
    let dir = tempfile::tempdir().unwrap();
    let node = FakeNode::with_mounts(
        TemplateHooks::default(),
        crate::testing::live_mounts(dir.path(), 2),
    );
    node.network
        .watched
        .set(std::sync::Arc::clone(&node.guest))
        .unwrap();
    build(&node);
    build(&node);
    let options = crate::StartOptions {
        network: crate::testing::networked(DIGEST).network,
        ..crate::testing::mounted(vec![crate::testing::live_mount("data", "/data", "vol-a")])
    };
    let taken = node.engine().take_with(take(KEY), options.clone()).unwrap();
    let id = taken.sandbox.sandbox_id();
    assert_eq!(*node.network.awaited.lock(), vec![(id, 0)]);
    assert_eq!(node.guest.mounts_asked(), 1);
    *node.network.unserved.lock() = Some("the group is full".to_owned());
    let error = node.engine().take_with(take(KEY), options).unwrap_err();
    assert!(error.to_string().contains("the group is full"), "{error}");
    assert_eq!(node.guest.mounts_asked(), 1);
}

/// Each step of a take with a live mount, as the guest, the network, the VMM and the mount's
/// server saw them, for stock that runs and for stock that is restored first.
#[test]
fn the_steps_of_a_take_with_a_live_mount_keep_their_order() {
    const DIGEST: &str = "sha256:0000000000000000000000000000000000000000000000000000000000000001";
    let dir = tempfile::tempdir().unwrap();
    let provider = std::sync::Arc::new(crate::testing::FakeLiveProvider::default());
    let adapter = crate::testing::live_mounts_of(dir.path(), 2, provider.clone());
    let node = FakeNode::with_mounts(TemplateHooks::default(), adapter);
    let journal = node.host.journal.clone();
    provider.journal.set(journal.clone()).unwrap();
    build(&node);
    build_frozen(&node);
    // The network of restored stock is there before its VM: its guest runs on at once.
    for (key, volume, restored, after) in [
        (KEY, "vol-a", &[][..], &[][..]),
        (
            FROZEN,
            "vol-b",
            &["restore", "resume_restored"],
            &["guest: restart the application"],
        ),
    ] {
        let mut request = take(key);
        request.restart_application = key == FROZEN;
        let options = crate::StartOptions {
            network: crate::testing::networked(DIGEST).network,
            ..crate::testing::mounted(vec![crate::testing::live_mount("data", "/data", volume)])
        };
        journal.take();
        node.engine().take_with(request, options).unwrap();
        let admitted = ["server: start", "network: admit"];
        let bound = ["network: open", "network: served", "guest: mount"];
        let steps = [&admitted[..], restored, &bound, after].concat();
        assert_eq!(journal.take(), steps, "{key}");
    }
}

#[test]
fn a_take_binds_its_guard_replicas_and_recording() {
    let node = FakeNode::new();
    let id = build(&node);
    let options = crate::StartOptions {
        early_kill: Some(false),
        replica_period_secs: Some(60),
        diagnostics: Some(crate::DiagnosticsAsk {
            period_secs: Some(5),
            ..crate::DiagnosticsAsk::default()
        }),
        ..crate::StartOptions::default()
    };
    let taken = node.engine().take_with(take(KEY), options).unwrap();
    assert_eq!(taken.sandbox.sandbox_id(), id);
    let record = &taken.sandbox.entry().record;
    assert_eq!(record.replica_period_secs, Some(60));
    let diagnostics = serde_json::to_value(record.diagnostics.as_ref().unwrap()).unwrap();
    assert_eq!(diagnostics["period_secs"], 5);
    assert_eq!(node.guest.script.lock().guards, vec![(id, false)]);
}

#[test]
fn a_take_that_names_none_of_them_leaves_the_stock_as_built() {
    let node = FakeNode::new();
    let id = build(&node);
    let taken = node
        .engine()
        .take_with(take(KEY), crate::StartOptions::default())
        .unwrap();
    let record = &taken.sandbox.entry().record;
    assert_eq!(record.replica_period_secs, None);
    assert!(record.diagnostics.is_none());
    assert!(
        !node
            .guest
            .script
            .lock()
            .guards
            .iter()
            .any(|(guarded, _)| *guarded == id)
    );
}

fn resting(after_secs: u32) -> crate::StartOptions {
    crate::StartOptions {
        idle_reclaim: agentrun_domain::IdleReclaimAsk::checked(after_secs, None, None).unwrap(),
        ..crate::StartOptions::default()
    }
}

#[test]
fn a_take_tells_the_guest_when_to_give_its_caches_back_only_where_it_asks() {
    let node = FakeNode::new();
    build(&node);
    build(&node);
    let plain = (node.engine())
        .take_with(take(KEY), crate::StartOptions::default())
        .unwrap();
    assert_eq!(plain.sandbox.entry().record.idle_reclaim, None);
    assert!(node.guest.script.lock().told.is_empty());
    let request = take(KEY);
    let asked = node
        .engine()
        .take_with(request.clone(), resting(60))
        .unwrap();
    let id = asked.sandbox.sandbox_id();
    assert_eq!(
        asked.sandbox.entry().record.idle_reclaim,
        resting(60).idle_reclaim
    );
    assert!(
        node.engine()
            .take_with(request, resting(60))
            .unwrap()
            .replayed
    );
    let script = node.guest.script.lock();
    let [(told, settings)] = script.told[..] else {
        panic!("{:?}", script.told);
    };
    assert_eq!(told, id);
    // Its interval it has since it was built.
    assert_eq!(settings.trim_free_lists_secs, None);
    let idle = settings.idle_reclaim.unwrap();
    assert_eq!(
        [
            idle.after_secs,
            idle.min_growth_mib,
            idle.max_cpu_millicores
        ],
        [60, 32, 50]
    );
}

#[test]
fn a_take_whose_guest_cannot_give_its_caches_back_hands_nothing_over() {
    let node = FakeNode::new();
    let id = build(&node);
    node.guest.script.lock().refuses_settings = true;
    let error = node.engine().take_with(take(KEY), resting(60)).unwrap_err();
    assert!(
        error.to_string().contains("reclaims from no cgroup"),
        "{error}"
    );
    assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Ended);
}

/// The restore of the stock says it: the guest of a take is asked nothing more.
#[test]
fn frozen_stock_is_told_by_the_restore_of_its_take() {
    let node = FakeNode::new();
    build_frozen(&node);
    let taken = node.engine().take_with(take(FROZEN), resting(60)).unwrap();
    let id = taken.sandbox.sandbox_id();
    let script = node.guest.script.lock();
    assert!(script.told.is_empty(), "{:?}", script.told);
    let (_, settings) = (script.settings.iter().rev())
        .find(|(told, _)| *told == id)
        .unwrap();
    assert_eq!(settings.idle_reclaim.unwrap().after_secs, 60);
    assert_eq!(
        taken.sandbox.entry().record.idle_reclaim,
        resting(60).idle_reclaim
    );
}

#[test]
fn a_take_logs_one_line_of_its_phases() {
    let node = FakeNode::new();
    build(&node);
    let line = crate::testing::perf_line("warm_take", || {
        let _ = node.engine().take(take(KEY));
    });
    assert_eq!(
        crate::testing::perf_parts(&line),
        ["take_pick", "mount", "create_guest_setup", "running_commit"]
    );
}

#[test]
fn stock_names_its_key_until_it_is_taken() {
    let node = FakeNode::new();
    let id = build(&node);
    let engine = node.engine();
    assert_eq!(engine.get(id).unwrap().warm_key().as_deref(), Some(KEY));
    let taken = engine.take(take(KEY)).unwrap();
    assert_eq!(taken.sandbox.warm_key(), None);
    assert_eq!(engine.get(id).unwrap().warm_key(), None);
}

/// The count of takes that found no warm stock for `reason`.
fn no_warm(reason: crate::metrics::NoWarmReason) -> u64 {
    crate::metrics::METRICS.warm_no_warm_total.get(reason)
}

#[test]
fn takes_builds_and_shortfalls_are_counted() {
    use crate::metrics::{METRICS, NoWarmReason};
    // The families are the process's: other tests move them too, so each is read as a floor.
    let node = FakeNode::new();
    let (built, taken, no_stock) = (
        METRICS.warm_stock_built_total.value(),
        METRICS.warm_takes_total.value(),
        no_warm(NoWarmReason::NoStock),
    );
    let id = build(&node);
    assert!(METRICS.warm_stock_built_total.value() > built);
    node.engine().note_warm_stock();
    assert!(METRICS.warm_ready.value() >= 1);
    assert!(METRICS.warm_keys.value() >= 1);
    node.engine().take(take(KEY)).unwrap();
    assert!(METRICS.warm_takes_total.value() > taken);
    assert!(METRICS.warm_takes_in_flight_peak.value() >= 1);
    assert_eq!(node.engine().warm_index().takes_in_flight(), 0);
    assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Running);
    assert!(matches!(
        node.engine().take(take(KEY)),
        Err(EngineError::NoWarm { .. })
    ));
    assert!(no_warm(NoWarmReason::NoStock) > no_stock);
}

#[test]
fn a_take_whose_live_mounts_find_no_room_is_a_shortfall_of_mounts() {
    use crate::metrics::NoWarmReason;
    let dir = tempfile::tempdir().unwrap();
    let node = FakeNode::with_mounts(
        TemplateHooks::default(),
        crate::testing::live_mounts(dir.path(), 1),
    );
    build(&node);
    build(&node);
    let options =
        crate::testing::mounted(vec![crate::testing::live_mount("data", "/data", "vol-a")]);
    node.engine().take_with(take(KEY), options.clone()).unwrap();
    let mounts = no_warm(NoWarmReason::Mounts);
    node.engine().take_with(take(KEY), options).unwrap_err();
    assert!(no_warm(NoWarmReason::Mounts) > mounts);
}

/// The room is asked for before the stock moves: nothing was restored for a take that finds none.
#[test]
fn a_take_of_frozen_stock_with_no_room_for_its_mounts_leaves_it_frozen() {
    let dir = tempfile::tempdir().unwrap();
    let adapter = crate::testing::live_mounts(dir.path(), 1);
    let node = FakeNode::with_mounts(TemplateHooks::default(), adapter.clone() as _);
    build(&node);
    let frozen = build_frozen(&node);
    let options =
        crate::testing::mounted(vec![crate::testing::live_mount("data", "/data", "vol-a")]);
    let holder = node.engine().take_with(take(KEY), options.clone()).unwrap();
    let error = node
        .engine()
        .take_with(take(FROZEN), options.clone())
        .unwrap_err();
    assert!(error.refusal().is_some(), "{error}");
    assert_eq!(
        node.engine().get(frozen).unwrap().state(),
        NodeState::Paused
    );
    assert!(node.host.live_of(frozen).is_empty(), "no VM was started");
    // One that finds the room, and that the host refuses, gives the room back with the stock.
    let holder = holder.sandbox.sandbox_id();
    node.engine().kill(holder, mutation()).unwrap();
    node.engine().run_chores();
    node.host
        .inject(FakeFault::RestoreFails(Disposition::NotApplied));
    node.engine()
        .take_with(take(FROZEN), options.clone())
        .unwrap_err();
    assert!(adapter.holders().is_empty(), "{:?}", adapter.holders());
    let taken = node.engine().take_with(take(FROZEN), options).unwrap();
    assert_eq!(taken.sandbox.sandbox_id(), frozen);
}

/// The take's network is there before the stock's VM: one that is refused costs neither a VM nor
/// the stock.
#[test]
fn a_frozen_take_whose_network_is_refused_starts_no_vm_and_gives_the_stock_back() {
    use std::sync::atomic::Ordering;
    const DIGEST: &str = "sha256:0000000000000000000000000000000000000000000000000000000000000001";
    let dir = tempfile::tempdir().unwrap();
    let adapter = crate::testing::live_mounts(dir.path(), 2);
    let node = FakeNode::with_mounts(TemplateHooks::default(), adapter.clone() as _);
    let frozen = build_frozen(&node);
    let options = crate::StartOptions {
        network: crate::testing::networked(DIGEST).network,
        ..crate::testing::mounted(vec![crate::testing::live_mount("data", "/data", "vol-a")])
    };
    node.network.refuse_admit.store(true, Ordering::SeqCst);
    let error = node
        .engine()
        .take_with(take(FROZEN), options.clone())
        .unwrap_err();
    assert!(error.to_string().contains("was refused"), "{error}");
    assert!(!node.host.calls().contains(&"restore"), "no VM was started");
    assert_eq!(
        node.engine().get(frozen).unwrap().state(),
        NodeState::Paused
    );
    assert!(node.network.open_of(frozen).is_empty());
    assert!(adapter.holders().is_empty(), "{:?}", adapter.holders());
    node.network.refuse_admit.store(false, Ordering::SeqCst);
    let taken = node.engine().take_with(take(FROZEN), options).unwrap();
    assert_eq!(taken.sandbox.sandbox_id(), frozen);
    assert_eq!(node.network.open_of(frozen).len(), 1);
}

/// Its guest may hold the volume of whoever asked, and the next take is another's.
#[test]
fn stock_whose_take_died_with_its_mounts_acquired_is_not_kept() {
    let dir = tempfile::tempdir().unwrap();
    let adapter = crate::testing::live_mounts(dir.path(), 2);
    let mut node = FakeNode::with_mounts(TemplateHooks::default(), adapter as _);
    let id = build(&node);
    let options =
        crate::testing::mounted(vec![crate::testing::live_mount("data", "/data", "vol-a")]);
    hook::arm(|point, _| point == Point::Named("T1"));
    let crashed = catch_unwind(AssertUnwindSafe(|| {
        node.engine().take_with(take(KEY), options)
    }));
    hook::disarm();
    assert!(crashed.is_err());
    assert_eq!(node.guest.script.lock().mounted.len(), 1);
    node.restart();
    assert!(node.engine().warm_index().list().is_empty());
    let row = node.engine().core.store.row_any(&id).unwrap();
    assert!(row.is_none_or(|row| row.state == NodeState::Ended), "ended");
}

/// Whatever point of a take the node dies at, a server runs for the sandbox that runs, and none
/// for stock or for one that ended.
#[test]
fn a_crash_at_every_point_of_a_take_leaves_no_server_without_its_sandbox() {
    use std::sync::Arc;

    use crate::kp::Crash;
    use crate::testing::{FakeLiveProvider, live_mount, live_mounts_of, mounted};
    let mut left = std::collections::BTreeSet::new();
    let mut index = 0;
    loop {
        let dir = tempfile::tempdir().unwrap();
        let provider: Arc<FakeLiveProvider> = Arc::default();
        let adapter = live_mounts_of(dir.path(), 4, Arc::clone(&provider));
        let mut node = FakeNode::with_mounts(TemplateHooks::default(), adapter.clone() as _);
        let id = build(&node);
        let mut seen = 0;
        hook::arm(move |_, _| {
            seen += 1;
            seen == index + 1
        });
        let options = mounted(vec![live_mount("data", "/data", "vol-a")]);
        let take = || node.engine().take_with(take(KEY), options);
        let outcome = catch_unwind(AssertUnwindSafe(take));
        hook::disarm();
        let Err(payload) = outcome else {
            break;
        };
        assert!(payload.downcast_ref::<Crash>().is_some());
        node.crash();
        node.boot();
        let label = format!("died at point {index}");
        let engine = node.engine();
        let live: Vec<_> = engine.live_vms().into_iter().map(|(id, ..)| id).collect();
        adapter
            .plane()
            .reconcile(&|sandbox| live.contains(sandbox))
            .unwrap();
        engine.run_chores();
        let state = engine.get(id).ok().map(|row| row.state());
        let count = usize::from(state == Some(NodeState::Running));
        let ledger = adapter.plane().ledger();
        assert_eq!(
            ledger.attachments().unwrap().len(),
            count,
            "{label}: {state:?}"
        );
        assert_eq!(ledger.sessions().unwrap().len(), count, "{label}");
        assert_eq!(provider.serving.lock().len(), count, "{label}");
        left.insert(format!("{state:?}"));
        index += 1;
    }
    assert!(index > 3 && left.len() > 1, "{index} points: {left:?}");
}

#[test]
fn stock_that_an_offer_holds_is_neither_asked_nor_ended() {
    let node = FakeNode::with(TemplateHooks::default(), |settings| {
        settings.warm_probe_period = Duration::ZERO;
    });
    let engine = node.engine();
    let id = build(&node);
    let backend = engine.get(id).unwrap().backend_id().unwrap();
    node.host.set_silent(backend, true);
    let offer = OperationId::new_create();
    assert_eq!(
        engine.warm_index().hold_for_offer(tenant(), KEY, offer),
        Some(id)
    );
    assert_eq!(
        engine.probe_warm(16, soon()),
        super::WarmProbeReport::default(),
        "it is promised"
    );
    assert_eq!(engine.get(id).unwrap().state(), NodeState::Warm);
    // The offer lapsed: the silent guest is found.
    engine.warm_index().release_offer(&offer);
    assert_eq!(engine.probe_warm(16, soon()).destroyed, 1);
}

#[test]
fn a_round_whose_time_is_over_asks_one_guest_and_leaves_the_rest() {
    let node = FakeNode::with(TemplateHooks::default(), |settings| {
        settings.warm_probe_period = Duration::ZERO;
    });
    for _ in 0..3 {
        build(&node);
    }
    let report = node
        .engine()
        .probe_warm(16, std::time::Instant::now() - Duration::from_secs(1));
    assert_eq!(report.asked, 1);
}

#[test]
fn only_a_take_that_waits_for_a_guest_counts_as_a_start() {
    let node = FakeNode::new();
    build(&node);
    let engine = node.engine();
    assert!(!engine.take_starts_a_guest(&take(KEY)));
    assert!(!engine.take_starts_a_guest(&take("no stock of it")));
    let mut again = take(KEY);
    again.restart_application = true;
    assert!(engine.take_starts_a_guest(&again));
    build_frozen(&node);
    assert!(engine.take_starts_a_guest(&take(FROZEN)));
}

const HOOK: &str = "guest: after_restore";
const RESTART: &str = "guest: restart the application";
/// The guest's hook runs once, under what the caller of the take gave: the take's intent is
/// recorded before anything of the guest changes, and its own application starts last.
#[test]
fn a_take_changes_its_guest_in_one_order_behind_its_intent() {
    let hooks = TemplateHooks {
        after_restore: true,
        ..TemplateHooks::default()
    };
    for (restart, environment, steps) in [
        (true, true, &["guest: environment", HOOK, RESTART][..]),
        (false, true, &["guest: environment", HOOK][..]),
        (true, false, &[HOOK, RESTART][..]),
        (false, false, &[HOOK][..]),
    ] {
        let node = FakeNode::with(hooks, |_| {});
        let id = build_frozen(&node);
        let core = std::sync::Arc::clone(&node.engine().core);
        let intended = std::sync::Arc::new(parking_lot::Mutex::new(Vec::new()));
        let seen = std::sync::Arc::clone(&intended);
        node.guest.script.lock().during_hook =
            Some(crate::testing::GuestStep(std::sync::Arc::new(move || {
                let row = core.row(&id).unwrap();
                seen.lock().push(row.record.application.is_some());
            })));
        node.host.journal.take();
        let mut request = take(FROZEN);
        request.restart_application = restart;
        let mut options = crate::StartOptions {
            early_kill: Some(true),
            ..crate::StartOptions::default()
        };
        if environment {
            let token = ("TOKEN".to_owned(), "new".to_owned());
            options.environment.extend([token]);
        }
        let taken = node.engine().take_with(request, options).unwrap();
        assert!(taken.sandbox.entry().record.application.is_none());
        let label = format!("restart {restart}, environment {environment}");
        let asked: Vec<_> = (node.host.journal.take().into_iter())
            .filter(|step| step.starts_with("guest: "))
            .collect();
        assert_eq!(
            asked,
            [&["guest: memory guard"][..], steps].concat(),
            "{label}"
        );
        assert_eq!(*intended.lock(), [true], "{label}");
    }
}

/// The node dies while the guest runs its hook: the guest ran it once, and no other take gets it.
#[test]
fn stock_whose_node_died_during_its_hook_is_ended() {
    let hooks = TemplateHooks {
        after_restore: true,
        ..TemplateHooks::default()
    };
    let mut node = FakeNode::with(hooks, |_| {});
    let remote = node.publish_remote();
    let stock = sandbox();
    let build = super::StockBuild {
        key: KEY.to_owned(),
        network_open: false,
        frozen: false,
    };
    node.engine()
        .build_stock_from_published(
            node.remote_request(stock, &remote),
            build,
            remote.clone(),
            Vec::new(),
            crate::StartOptions::default(),
        )
        .unwrap();
    node.guest.script.lock().during_hook =
        Some(crate::testing::GuestStep(std::sync::Arc::new(|| {
            std::panic::panic_any(crate::kp::Crash)
        })));
    let died = catch_unwind(AssertUnwindSafe(|| node.engine().take(take(KEY))));
    assert!(died.is_err());
    node.guest.script.lock().during_hook = None;
    node.crash();
    node.boot();
    let row = node.engine().core.row_any(&stock).unwrap().unwrap();
    assert_eq!(row.state, NodeState::Ended);
    assert_eq!(row.record.end_reason.as_deref(), Some("take_interrupted"));
    assert!(node.engine().warm_index().list().is_empty());
}
