use agentrun_cp_derived::DeadlineView;

use super::*;
use crate::clock::Clock;
use crate::facts::RosterState;
use crate::testkit::{Rig, node_record, sandbox, view};

#[test]
fn rows_are_bucketed_up_and_only_for_expiring_sandboxes() {
    let mut v = view("n1", 1, 1_000_000);
    v.roster = Some(vec![
        sandbox("s1", "t1", RosterState::Running, Some(1_000_001)),
        sandbox("s2", "t1", RosterState::Paused, None),
    ]);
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
    let now = rig.clock.now_ms();
    let mut record = node_record("n1", 1, true);
    record.last_contact_at = now - 10_000;
    let registry = Registry::from_records(vec![record]);
    let mut v = view("n1", 1, now);
    v.roster = Some(vec![sandbox(
        "s1",
        "t1",
        RosterState::Running,
        Some(now + 60_000),
    )]);
    rig.facts.state.lock().views = vec![v];
    let mut memory = ContactMemory::default();
    run(&rig.ctx, &registry, &mut memory, held).await.unwrap();
    let contacts = rig.store.state.lock().contacts.clone();
    assert_eq!(contacts.len(), 1);
    assert_eq!(contacts[0].fence, held.fence);
    assert_eq!(contacts[0].observed_at, now);
    let read = rig
        .ctx
        .deadlines
        .read(
            "n1",
            &agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1)).to_string(),
        )
        .await;
    let DeadlineView::Known { fence, entries } = read else {
        panic!("the mirror holds the node's deadlines");
    };
    assert_eq!(fence, held.fence);
    assert!(entries.contains_key("s1"));

    // Within the snapshot interval nothing is written again.
    rig.clock.advance(1_000);
    rig.facts.state.lock().views[0].last_frame_ms = Some(rig.clock.now_ms());
    run(&rig.ctx, &registry, &mut memory, held).await.unwrap();
    assert_eq!(rig.store.state.lock().contacts.len(), 1);
}

#[tokio::test]
async fn an_old_holder_s_contact_is_refused_and_its_deadlines_unwritten() {
    let rig = Rig::new();
    let held = rig.hold().await;
    rig.take_over();
    let now = rig.clock.now_ms();
    let mut record = node_record("n1", 1, true);
    record.last_contact_at = now - 10_000;
    let registry = Registry::from_records(vec![record]);
    let mut v = view("n1", 1, now);
    v.roster = Some(vec![sandbox(
        "s1",
        "t1",
        RosterState::Running,
        Some(now + 60_000),
    )]);
    rig.facts.state.lock().views = vec![v];
    run(&rig.ctx, &registry, &mut ContactMemory::default(), held)
        .await
        .unwrap();
    assert!(rig.store.state.lock().contacts.is_empty());
    let read = rig
        .ctx
        .deadlines
        .read(
            "n1",
            &agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1)).to_string(),
        )
        .await;
    assert_eq!(read, DeadlineView::Unknown);
}
