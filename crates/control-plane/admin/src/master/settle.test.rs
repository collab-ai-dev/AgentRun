use agentrun_internal_api::models::{
    AnchorCommand, NodeRestoreFenceOutcome, NodeRestoreState, PendingRestore,
};

use super::*;
use crate::clock::Clock;
use crate::facts::RosterState;
use crate::testkit::{Rig, identity, node_record, sandbox, view};

#[test]
fn a_status_asks_its_action() {
    assert_eq!(on_status(NodeRestoreState::Running, 0, 1), Action::Confirm);
    assert_eq!(on_status(NodeRestoreState::Restoring, 0, 1), Action::Wait);
    assert_eq!(on_status(NodeRestoreState::Failed, 0, 1), Action::Revert);
    assert_eq!(on_status(NodeRestoreState::Unknown, 10, 5), Action::Wait);
    assert_eq!(on_status(NodeRestoreState::Unknown, 10, 11), Action::Fence);
    assert_eq!(on_fence(NodeRestoreFenceOutcome::Fenced), Action::Revert);
    assert_eq!(on_fence(NodeRestoreFenceOutcome::Running), Action::Confirm);
    assert_eq!(on_fence(NodeRestoreFenceOutcome::Restoring), Action::Wait);
}

fn pending(
    id: &str,
    node: &str,
    instance: u128,
    assigned_at: i64,
    lease_until: i64,
) -> SandboxAnchor {
    SandboxAnchor::ActiveAnchor(ActiveAnchor {
        sandbox_id: id.to_owned(),
        tenancy: "2".to_owned(),
        owner: node_record(node, instance, true).instance,
        pending: Some(PendingRestore {
            operation_id: agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(77)),
            assigned_at,
            lease_until,
            ..PendingRestore::default()
        }),
        ..ActiveAnchor::default()
    })
}

fn kinds(rig: &Rig) -> Vec<(String, &'static str)> {
    rig.store
        .state
        .lock()
        .anchor_writes
        .iter()
        .map(|(id, c)| {
            let kind = match c {
                AnchorCommand::ConfirmAnchorCommand(_) => "confirm",
                AnchorCommand::RevertAnchorCommand(_) => "revert",
                _ => "other",
            };
            (id.clone(), kind)
        })
        .collect()
}

#[tokio::test]
async fn pending_resumes_settle_by_their_target_s_answer() {
    let rig = Rig::new();
    let held = rig.hold().await;
    let now = rig.clock.now_ms();
    let old = now - 60_000;
    rig.store.state.lock().pending_anchors = vec![
        pending("a-young", "n1", 1, now - 1_000, now + 60_000),
        pending("b-running", "n1", 1, old, now + 60_000),
        pending("c-failed", "n1", 1, old, now + 60_000),
        pending("d-unknown-leased", "n1", 1, old, now + 60_000),
        pending("e-unknown-expired", "n1", 1, old, now - 1),
        pending("f-withdrawn", "n2", 2, old, now + 60_000),
        pending("g-unreachable", "n3", 3, old, now + 60_000),
        pending("h-no-answer", "n1", 1, old, now + 60_000),
    ];
    {
        let mut n = rig.nodes.state.lock();
        n.restore_status
            .insert("b-running".to_owned(), NodeRestoreState::Running);
        n.restore_status
            .insert("c-failed".to_owned(), NodeRestoreState::Failed);
        n.restore_status
            .insert("d-unknown-leased".to_owned(), NodeRestoreState::Unknown);
        n.restore_status
            .insert("e-unknown-expired".to_owned(), NodeRestoreState::Unknown);
    }
    let registry = Registry::from_records(vec![
        node_record("n1", 1, true),
        node_record("n2", 2, false),
        node_record("n3", 3, true),
    ]);
    let mut facts = RoundFacts::default();
    facts.unreachable.insert(identity("n3", 3));
    assert_eq!(run(&rig.ctx, &registry, &facts, held).await.unwrap(), 5);
    assert_eq!(
        kinds(&rig),
        vec![
            ("b-running".to_owned(), "confirm"),
            ("c-failed".to_owned(), "revert"),
            ("e-unknown-expired".to_owned(), "revert"),
            ("f-withdrawn".to_owned(), "revert"),
            ("g-unreachable".to_owned(), "revert"),
        ]
    );
    assert_eq!(
        rig.nodes.state.lock().fences,
        vec!["e-unknown-expired".to_owned()]
    );
}

#[tokio::test]
async fn a_run_its_target_s_roster_shows_finished_is_confirmed_and_never_reverted() {
    let rig = Rig::new();
    let held = rig.hold().await;
    let now = rig.clock.now_ms();
    let (old, spent) = (now - 60_000, now - 1);
    rig.store.state.lock().pending_anchors = vec![
        // The status call fails for ever; the guest is being paused.
        pending("a-pausing", "n1", 1, old, spent),
        // The probe of its node failed.
        pending("b-unreachable", "n2", 2, old, spent),
        // Its node is gone with its VMs, whatever the roster said last.
        pending("c-withdrawn", "n3", 3, old, spent),
        // The roster shows an earlier tenancy, or a start that has not finished: no evidence.
        pending("d-other-tenancy", "n1", 1, old, spent),
        pending("e-starting", "n1", 1, old, spent),
        // Another node's run says nothing of this target.
        pending("f-elsewhere", "n1", 1, old, spent),
    ];
    let row = |id: &str, tenancy, state| {
        let mut row = sandbox(id, "t1", state, None);
        row.tenancy = tenancy;
        row
    };
    let node = |name: &str, instance, rows| {
        let mut v = view(name, instance, now);
        v.roster = Some(rows);
        // How old the roster is does not matter for what it proves.
        v.last_frame_ms = Some(now - 600_000);
        v
    };
    rig.facts.state.lock().views = vec![
        node(
            "n1",
            1,
            vec![
                row("a-pausing", 2, RosterState::Pausing),
                row("d-other-tenancy", 1, RosterState::Running),
                row("e-starting", 2, RosterState::Restoring),
            ],
        ),
        node(
            "n2",
            2,
            vec![
                row("b-unreachable", 2, RosterState::Running),
                row("f-elsewhere", 2, RosterState::Running),
            ],
        ),
        node("n3", 3, vec![row("c-withdrawn", 2, RosterState::Running)]),
    ];
    let registry = Registry::from_records(vec![
        node_record("n1", 1, true),
        node_record("n2", 2, true),
        node_record("n3", 3, false),
    ]);
    let mut facts = RoundFacts::default();
    facts.unreachable.insert(identity("n2", 2));
    assert_eq!(run(&rig.ctx, &registry, &facts, held).await.unwrap(), 3);
    assert_eq!(
        kinds(&rig),
        vec![
            ("a-pausing".to_owned(), "confirm"),
            ("b-unreachable".to_owned(), "confirm"),
            ("c-withdrawn".to_owned(), "revert"),
        ]
    );
    assert!(rig.nodes.state.lock().fences.is_empty());
}

#[test]
fn the_states_of_a_finished_restore_are_the_roster_s() {
    for number in 0..=u8::MAX {
        assert_eq!(
            RosterState::of(number).shows_finished_restore(),
            agentrun_fact_wire::shows_finished_restore(number),
            "{number}"
        );
    }
}
