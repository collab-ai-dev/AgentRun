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
    assert_eq!(
        rig.store.state.lock().contact_calls,
        1,
        "it is not sent again"
    );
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

/// A write names the latest frame of each node that sent one since the last write.
#[tokio::test]
async fn a_contact_is_written_once_and_a_node_that_said_nothing_has_none() {
    let rig = Rig::new();
    cell(&rig, 3);
    let round = ContactRound::new(Arc::clone(&rig.ctx));
    let heard = |n: usize, at| rig.facts.state.lock().views[n].last_frame_ms = at;
    let written = async || {
        rig.hold().await;
        round.round().await.unwrap();
        let contacts = std::mem::take(&mut rig.store.state.lock().contacts);
        let of = |(_, c): (_, NodeContact)| (c.instance.node_id, c.observed_at);
        contacts.into_iter().map(of).collect::<Vec<_>>()
    };
    let first = rig.clock.now_ms();
    heard(2, None);
    let spoke = |n: &str, at| (n.to_owned(), at);
    assert_eq!(written().await, [spoke("n1", first), spoke("n2", first)]);
    pass(&rig, 30_000).await;
    // One speaks twice in between, one not at all.
    heard(0, Some(first));
    heard(1, Some(first + 100));
    heard(1, Some(first + 140));
    heard(2, None);
    assert_eq!(written().await, [spoke("n2", first + 140)]);
}

/// What a roster held only between two passes costs nothing, and what it holds at a pass is what
/// the mirror has after it.
#[tokio::test]
async fn a_pass_compares_the_roster_of_its_own_moment() {
    let rig = Rig::new();
    cell(&rig, 1);
    let round = ContactRound::new(Arc::clone(&rig.ctx));
    let now = rig.clock.now_ms();
    let states = |ids: &[&str]| {
        let expires = Some(now + 3_600_000);
        let row = |id: &&str| sandbox(id, "t1", RosterState::Running, expires);
        let rows = ids.iter().map(row).collect();
        rig.facts.state.lock().views[0].roster = Some(Arc::new(rows));
    };
    let writes = async || {
        pass(&rig, 30_000).await;
        rig.hold().await;
        let before = rig.backend.calls();
        round.round().await.unwrap();
        rig.backend.calls() - before
    };
    states(&[]);
    assert_eq!(writes().await, 1, "the first write of a tenure is whole");
    // It lives for less than an interval.
    states(&["short"]);
    states(&[]);
    assert_eq!(writes().await, 0);
    states(&["long"]);
    assert_eq!(writes().await, 1);
    assert_eq!(mirrored(&rig, 1).await, Some(vec!["long".to_owned()]));
    states(&[]);
    assert_eq!(writes().await, 1);
    assert_eq!(mirrored(&rig, 1).await, None, "no row is left");
}

/// A node may state another roster while its rows are written: the mirror then holds the older
/// one, and the next pass compares again.
#[tokio::test]
async fn a_roster_that_arrives_during_a_write_is_written_by_the_next_pass() {
    let rig = Rig::new();
    cell(&rig, 1);
    rig.hold().await;
    let round = ContactRound::new(Arc::clone(&rig.ctx));
    let (before, answers) = (rig.backend.calls(), rig.backend.hold_rounds());
    let states_another = async {
        while rig.backend.calls() == before {
            tokio::task::yield_now().await;
        }
        rig.facts.state.lock().views[0].roster = Some(Arc::default());
        answers.add_permits(2);
    };
    let (ended, ()) = tokio::join!(round.round(), states_another);
    ended.unwrap();
    assert_eq!(mirrored(&rig, 1).await, Some(vec!["s1".to_owned()]));
    pass(&rig, 30_000).await;
    round.round().await.unwrap();
    assert_eq!(mirrored(&rig, 1).await, None, "no row is left");
}

/// The node decides which of its sandboxes have a deadline, whatever they do at that moment: none
/// for idle warm stock and for one that is paused.
#[test]
fn a_row_stands_for_each_stated_expiry_in_every_state() {
    let states: Vec<RosterState> = (0..=u8::MAX).map(RosterState::of).collect();
    let mut v = view("n1", 1, 1_000_000);
    let id = |n: usize, has: bool| format!("s{n}-{has}");
    let rows = states.iter().enumerate().flat_map(|(n, state)| {
        [true, false].map(|has| sandbox(&id(n, has), "t1", *state, has.then_some(2_000_000)))
    });
    v.roster = Some(Arc::new(rows.collect()));
    let rows = deadline_rows(&v, 1_000_000, 30_000).unwrap();
    assert_eq!(rows.len(), states.len());
    for (n, state) in states.iter().enumerate() {
        assert_eq!(rows[&id(n, true)].state, state.as_str());
    }
}

/// Idle stock that is handed over gets its row with the next pass.
#[tokio::test]
async fn a_warm_sandbox_that_was_taken_gets_its_row() {
    let rig = Rig::new();
    cell(&rig, 1);
    let round = ContactRound::new(Arc::clone(&rig.ctx));
    let states = |state, expires| {
        let row = sandbox("s1", "t1", state, expires);
        rig.facts.state.lock().views[0].roster = Some(Arc::new(vec![row]));
    };
    states(RosterState::Warm, None);
    rig.hold().await;
    round.round().await.unwrap();
    assert_eq!(mirrored(&rig, 1).await, None);
    pass(&rig, 30_000).await;
    states(RosterState::Running, Some(rig.clock.now_ms() + 600_000));
    round.round().await.unwrap();
    assert_eq!(mirrored(&rig, 1).await, Some(vec!["s1".to_owned()]));
}

/// What was not written stays owed, and by then it is the latest frame.
#[tokio::test]
async fn a_contact_whose_write_failed_goes_out_again_with_the_later_frame() {
    let rig = Rig::new();
    cell(&rig, 1);
    let round = ContactRound::new(Arc::clone(&rig.ctx));
    let fails = |fails: bool| {
        let mut store = rig.store.state.lock();
        store.unavailable.clear();
        store.unavailable.extend(fails.then_some("record_contacts"));
    };
    fails(true);
    rig.hold().await;
    round.round().await.unwrap();
    let state = |rig: &Rig| {
        let store = rig.store.state.lock();
        let at = |(_, c): &(u64, NodeContact)| c.observed_at;
        (
            store.contact_calls,
            store.contacts.iter().map(at).collect::<Vec<_>>(),
        )
    };
    assert_eq!(state(&rig), (1, vec![]));
    assert_eq!(mirrored(&rig, 1).await, None);
    fails(false);
    pass(&rig, 30_000).await;
    round.round().await.unwrap();
    assert_eq!(state(&rig), (2, vec![rig.clock.now_ms()]));
    // Nothing is owed any more.
    let heard = rig.facts.state.lock().views[0].last_frame_ms;
    pass(&rig, 30_000).await;
    rig.facts.state.lock().views[0].last_frame_ms = heard;
    round.round().await.unwrap();
    assert_eq!(state(&rig).0, 2);
}
