#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::{Duration, Instant};

use agentrun_error::ErrorExt;
use agentrun_node_store::NodeState;

use crate::subsystems::TemplateHooks;
use crate::testing::{FakeNode, mutation};
use crate::{EngineError, FenceReason, PauseRequest, Phase};

/// More than any wait of a sandbox tried once.
const LATER: Duration = Duration::from_secs(2);

fn pause() -> PauseRequest {
    PauseRequest {
        mutation: mutation(),
        filesystem_only: false,
        drop_page_cache: true,
        hook_timeout_ms: None,
        archived: false,
    }
}

#[test]
fn a_silent_guest_holds_up_no_other_and_not_the_node() {
    let mut node = FakeNode::with(TemplateHooks::default(), |settings| {
        settings.agent_probe_check_bound = Duration::from_millis(200);
        settings.settle_deadline = Duration::from_secs(30);
        settings.settle_concurrency = 2;
    });
    let ids: Vec<_> = (0..6).map(|_| node.create()).collect();
    let silent = node.engine().get(ids[2]).unwrap().backend_id().unwrap();
    node.crash();
    node.host.set_silent(silent, true);
    let began = Instant::now();
    node.boot();
    assert!(
        began.elapsed() < Duration::from_secs(10),
        "the node serves once each guest was asked once: {:?}",
        began.elapsed()
    );
    let engine = node.engine();
    assert_eq!(engine.phase(), Phase::Serving);
    assert!(!engine.fence().has(FenceReason::Recovering));
    for id in &ids {
        let paused = engine.pause(*id, pause());
        if *id == ids[2] {
            let refused = paused.unwrap_err();
            assert!(matches!(refused, EngineError::Recovering { .. }));
            assert!(refused.retry_after().unwrap() >= Duration::from_secs(1));
        } else {
            assert_eq!(paused.unwrap().state(), NodeState::Paused);
        }
    }

    // It is not asked before it is due, and its answer opens its gate.
    node.host.set_silent(silent, false);
    let until = Instant::now() + Duration::from_secs(5);
    assert_eq!(engine.settle_pass(until).answered, 0);
    let report = engine.settle_pass_at(Instant::now() + LATER, until);
    assert_eq!((report.answered, report.unanswered), (1, 0));
    engine.pause(ids[2], pause()).unwrap();
}

#[test]
fn the_node_serves_at_its_deadline_where_an_ask_hangs() {
    let mut node = FakeNode::with(TemplateHooks::default(), |settings| {
        settings.agent_probe_check_bound = Duration::from_secs(3);
        settings.settle_deadline = Duration::from_millis(100);
        settings.progress_stall = Duration::from_secs(60);
    });
    let id = node.create();
    let backend = node.engine().get(id).unwrap().backend_id().unwrap();
    node.crash();
    node.host.set_silent(backend, true);
    let began = Instant::now();
    node.boot();
    let engine = node.engine();
    assert!(began.elapsed() < Duration::from_millis(2_500));
    assert_eq!(engine.phase(), Phase::Serving);
    // The ask goes on, and nobody asks beside it.
    let until = Instant::now() + Duration::from_millis(10);
    assert_eq!(
        engine.settle_pass_at(Instant::now() + LATER, until),
        crate::SettleReport::default()
    );
    // An ask that ends by itself is no stall; one that stands for the process's bound is.
    assert_eq!(engine.stalled(), None);
    let stall = engine
        .stalled_at(Instant::now() + Duration::from_secs(61))
        .unwrap();
    assert_eq!(stall.name, crate::progress::SETTLING);
    // Its answer opens the gate as any other.
    node.host.set_silent(backend, false);
    let give_up = Instant::now() + Duration::from_secs(10);
    while engine.pause(id, pause()).is_err() {
        assert!(Instant::now() < give_up, "the guest answered");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(
        engine.stalled_at(Instant::now() + Duration::from_secs(61)),
        None
    );
}

/// A mechanism that an operator turns off for a fault of it must end in the guests that run.
#[test]
fn an_adopted_guest_is_told_the_interval_in_force_and_keeps_what_its_sandbox_asked() {
    let mut node = FakeNode::new();
    let id = crate::testing::sandbox();
    let options = crate::StartOptions {
        idle_reclaim: agentrun_domain::IdleReclaimAsk::checked(60, None, None).unwrap(),
        ..crate::StartOptions::default()
    };
    node.engine()
        .create_with_options(node.boot_request(id), options)
        .unwrap();
    node.guest.script.lock().settings.clear();
    node.settings.trim_free_lists_secs = 0;
    node.restart();
    let told = crate::GuestSettings {
        trim_free_lists_secs: Some(0),
        idle_reclaim: None,
    };
    assert_eq!(node.guest.script.lock().settings, [(id, told)]);
}

/// The threads that ask are few: one that waited out its bound at a guest without a VMM would hold
/// up the guests behind it.
#[test]
fn an_ask_ends_when_the_vmm_of_its_guest_exits() {
    let mut node = FakeNode::with(TemplateHooks::default(), |settings| {
        settings.agent_probe_check_bound = Duration::from_secs(60);
        settings.settle_deadline = Duration::from_millis(100);
    });
    let id = node.create();
    let backend = node.engine().get(id).unwrap().backend_id().unwrap();
    node.crash();
    node.host.set_silent(backend, true);
    node.boot();
    let engine = node.engine();
    assert_eq!(engine.phase(), Phase::Serving);
    let asked = |now| engine.stalled_at(now).map(|stall| stall.name);
    let later = Instant::now() + Duration::from_secs(3_600);
    assert_eq!(asked(later), Some(crate::progress::SETTLING));
    node.host.crash(backend, false);
    let give_up = Instant::now() + Duration::from_secs(20);
    while asked(later).is_some() {
        assert!(Instant::now() < give_up, "the ask ended with the VMM");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_disqualified_guest_whose_row_cannot_be_written_stays_gated() {
    let mut node = FakeNode::new();
    let id = node.create();
    node.crash();
    node.guest.script.lock().disqualify.push(id);
    let engine = node.open();
    engine.recover().unwrap();
    engine.store().refuse_writes(true);
    assert_eq!(engine.settle(Duration::from_secs(5)).disqualified, 1);
    assert_eq!(engine.get(id).unwrap().state(), NodeState::Running);
    assert!(engine.pause(id, pause()).is_err(), "it stays gated");
    engine.store().refuse_writes(false);
    let until = Instant::now() + Duration::from_secs(5);
    engine.settle_pass_at(Instant::now() + LATER, until);
    assert_eq!(engine.get(id).unwrap().state(), NodeState::Quarantined);
    engine.kill(id, mutation()).unwrap();
    engine.halt();
}
