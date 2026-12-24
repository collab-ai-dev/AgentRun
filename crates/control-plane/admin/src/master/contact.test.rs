use agentrun_cp_derived::DeadlineView;

use super::*;
use crate::clock::Clock;
use crate::facts::RosterState;
use crate::testkit::{Rig, node_record, sandbox, view};

/// Nodes `n1` to `n{count}`, all admitted and speaking, each with one sandbox.
fn cell(rig: &Rig, count: u128) {
    let now = rig.clock.now_ms();
    let name = |n| format!("n{n}");
    let speaks = |n: u128| {
        let mut v = view(&name(n), n, now);
        let row = sandbox(
            &format!("s{n}"),
            "t1",
            RosterState::Running,
            Some(now + 3_600_000),
        );
        v.roster = Some(Arc::new(vec![row]));
        v
    };
    rig.facts.state.lock().views = (1..=count).map(speaks).collect();
    let records = (1..=count).map(|n| node_record(&name(n), n, true));
    rig.store.state.lock().registry = records.collect();
}

/// Time passes, in which every node goes on speaking and the tenure is renewed.
async fn pass(rig: &Rig, ms: i64) {
    for _ in 0..ms / 10_000 {
        rig.clock.advance(10_000);
        rig.hold().await;
    }
    rig.clock.advance(ms % 10_000);
    rig.backend.advance(ms);
    let now = rig.clock.now_ms();
    for view in &mut rig.facts.state.lock().views {
        view.last_frame_ms = Some(now);
    }
}

async fn mirrored(rig: &Rig, n: u128) -> Option<Vec<String>> {
    let instance = agentrun_identity::Uuid::from_bytes(n.to_be_bytes()).to_string();
    match rig.ctx.deadlines.read(&format!("n{n}"), &instance).await {
        DeadlineView::Known { entries, .. } => Some(entries.into_keys().collect()),
        DeadlineView::Unknown => None,
    }
}

#[test]
fn rows_are_bucketed_up_and_only_for_expiring_sandboxes() {
    let mut v = view("n1", 1, 1_000_000);
    v.roster = Some(Arc::new(vec![
        sandbox("s1", "t1", RosterState::Running, Some(1_000_001)),
        sandbox("s2", "t1", RosterState::Paused, None),
    ]));
    let rows = deadline_rows(&v, 1_000_000, 30_000).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows["s1"].expiry_bucket_ms, 1_020_000);
    assert_eq!(rows["s1"].state, "running");
    let mut stale = v.clone();
    stale.last_frame_ms = Some(0);
    assert!(deadline_rows(&stale, 1_000_000, 30_000).is_none());
}

#[tokio::test]
async fn contact_goes_first_under_the_fence_then_the_deadlines() {
    let rig = Rig::new();
    let held = rig.hold().await;
    cell(&rig, 1);
    let round = ContactRound::new(Arc::clone(&rig.ctx));
    round.round().await.unwrap();
    let contacts = rig.store.state.lock().contacts.clone();
    assert_eq!(contacts.len(), 1);
    assert_eq!(contacts[0].0, held.fence);
    assert_eq!(contacts[0].1.observed_at, rig.clock.now_ms());
    assert_eq!(mirrored(&rig, 1).await, Some(vec!["s1".to_owned()]));

    // Within the snapshot interval nothing is written again.
    pass(&rig, 1_000).await;
    round.round().await.unwrap();
    assert_eq!(rig.store.state.lock().contacts.len(), 1);
}

#[tokio::test]
async fn a_node_whose_contact_was_not_taken_gets_no_deadlines() {
    let rig = Rig::new();
    rig.hold().await;
    cell(&rig, 1);
    // The store knows of a newer holder, and this one does not yet.
    rig.take_over();
    let round = ContactRound::new(Arc::clone(&rig.ctx));
    round.round().await.unwrap();
    assert!(rig.store.state.lock().contacts.is_empty());
    assert_eq!(mirrored(&rig, 1).await, None);
}

#[tokio::test]
async fn an_emptied_store_is_filled_again_and_a_node_that_left_has_no_hash() {
    let rig = Rig::new();
    cell(&rig, 2);
    let round = ContactRound::new(Arc::clone(&rig.ctx));
    let passed = async || {
        round.round().await.unwrap();
        pass(&rig, 30_000).await;
    };
    let hashes = async || {
        [
            mirrored(&rig, 1).await.is_some(),
            mirrored(&rig, 2).await.is_some(),
        ]
    };
    rig.hold().await;
    passed().await;
    assert_eq!(hashes().await, [true, true]);
    rig.backend.flush();
    assert_eq!(hashes().await, [false, false]);
    for _ in 0..TEND_EVERY {
        passed().await;
    }
    assert_eq!(hashes().await, [true, true], "no roster changed");

    rig.store.state.lock().registry[1].admitted = false;
    for _ in 0..TEND_EVERY {
        passed().await;
    }
    assert_eq!(hashes().await, [true, false]);
}

/// The rows of a roster are written once, and a node's next roster is written again.
#[tokio::test]
async fn a_roster_that_did_not_change_costs_redis_nothing() {
    let rig = Rig::new();
    cell(&rig, 50);
    let round = ContactRound::new(Arc::clone(&rig.ctx));
    let writes = async || {
        rig.hold().await;
        let before = rig.backend.calls();
        round.round().await.unwrap();
        let calls = rig.backend.calls() - before;
        pass(&rig, 30_000).await;
        calls
    };
    assert_eq!(writes().await, 50);
    assert_eq!(writes().await, 0);
    let now = rig.clock.now_ms();
    let next = sandbox("s-new", "t1", RosterState::Running, Some(now + 60_000));
    rig.facts.state.lock().views[7].roster = Some(Arc::new(vec![next]));
    assert_eq!(writes().await, 1);
    assert_eq!(mirrored(&rig, 8).await, Some(vec!["s-new".to_owned()]));
    // What the pass before wrote is another tenure's: this one writes everything.
    rig.clock.advance(16_000);
    rig.take_over();
    rig.clock.advance(16_000);
    pass(&rig, 0).await;
    assert_eq!(writes().await, 50);
}

/// Two writes that fail end the pass's part with Redis: the store still has every contact, and
/// the next pass goes on.
#[tokio::test]
async fn a_redis_that_does_not_answer_ends_the_pass_early() {
    let rig = Rig::new();
    cell(&rig, 200);
    rig.hold().await;
    let round = ContactRound::new(Arc::clone(&rig.ctx));
    rig.backend.fail_next(1_000);
    let before = rig.backend.calls();
    round.round().await.unwrap();
    let calls = rig.backend.calls() - before;
    assert!(calls <= STEP_CONCURRENCY + 2, "{calls}");
    assert_eq!(rig.store.state.lock().contacts.len(), 200);
    rig.backend.fail_next(0);
    pass(&rig, 30_000).await;
    round.round().await.unwrap();
    for n in [1, 100, 200] {
        assert!(mirrored(&rig, n).await.is_some(), "{n}");
    }
}
