use agentrun_internal_api::models::{AnchorCommand, HandoffRecovery, NodeRestoreState};

use super::*;
use crate::clock::Clock;
use crate::facts::RosterState;
use crate::testkit::{Rig, identity, node_record, sandbox, view};
use std::sync::Arc;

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

/// One round of a worker that remembers nothing.
async fn settled(rig: &Rig, registry: &Registry, facts: &RoundFacts, held: Held) -> usize {
    let memory = SettleMemory::default();
    let facts = RoundFacts {
        unreachable: facts.unreachable.clone(),
        ..RoundFacts::of(&rig.ctx)
    };
    let done = run(&rig.ctx, registry, &facts, &memory, held).await;
    done.unwrap()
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
        pending("d-unknown", "n1", 1, old, now + 60_000),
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
            .insert("d-unknown".to_owned(), NodeRestoreState::Unknown);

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
    assert_eq!(settled(&rig, &registry, &facts, held).await, 6);
    assert_eq!(
        kinds(&rig),
        vec![
            ("b-running".to_owned(), "confirm"),
            ("c-failed".to_owned(), "revert"),
            ("d-unknown".to_owned(), "revert"),
            ("e-unknown-expired".to_owned(), "revert"),
            ("f-withdrawn".to_owned(), "revert"),
            ("g-unreachable".to_owned(), "revert"),
        ]
    );
    assert_eq!(
        rig.nodes.state.lock().fences,
        vec!["d-unknown".to_owned(), "e-unknown-expired".to_owned()]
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
        v.roster = Some(Arc::new(rows));
        // How old the roster is does not matter for what it proves.
        v.last_frame_ms = Some(if name == "n1" { now } else { now - 600_000 });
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
    assert_eq!(settled(&rig, &registry, &facts, held).await, 3);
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

/// A fence is asked for once the target knows nothing of the attempt; what it answers decides, and
/// a fence without an answer proves nothing.
#[tokio::test]
async fn the_answer_to_a_fence_decides_and_none_decides_nothing() {
    use agentrun_internal_api::models::NodeRestoreFenceOutcome as Outcome;

    let rig = Rig::new();
    let held = rig.hold().await;
    let now = rig.clock.now_ms();
    let answers = [
        ("a-running", Some(Outcome::Running)),
        ("b-restoring", Some(Outcome::Restoring)),
        ("c-failed", Some(Outcome::Failed)),
        ("d-fenced", Some(Outcome::Fenced)),
        ("e-no-answer", None),
    ];
    rig.store.state.lock().pending_anchors = answers
        .map(|(id, _)| pending(id, "n1", 1, now - 60_000, now - 1))
        .to_vec();
    {
        let mut nodes = rig.nodes.state.lock();
        for (id, answer) in answers {
            nodes
                .restore_status
                .insert(id.to_owned(), NodeRestoreState::Unknown);
            match answer {
                Some(answer) => drop(nodes.fence_answer.insert(id.to_owned(), answer)),
                None => drop(nodes.fence_fails.insert(id.to_owned())),
            }
        }
    }
    let registry = Registry::from_records(vec![node_record("n1", 1, true)]);
    let facts = RoundFacts::default();
    assert_eq!(settled(&rig, &registry, &facts, held).await, 3);
    let written = [
        ("a-running", "confirm"),
        ("c-failed", "revert"),
        ("d-fenced", "revert"),
    ];
    assert_eq!(kinds(&rig), written.map(|(id, kind)| (id.to_owned(), kind)));
    assert_eq!(
        rig.nodes.state.lock().fences,
        answers.map(|(id, _)| id.to_owned())
    );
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

/// Nodes `n1` to `n{count}`, all admitted, and what the worker last heard of each.
fn cell(rig: &Rig, count: u128, silent: &[u128]) -> Registry {
    let now = rig.clock.now_ms();
    let name = |n| format!("n{n}");
    rig.facts.state.lock().views = (1..=count)
        .map(|n| {
            let quiet = if silent.contains(&n) { 60_000 } else { 0 };
            view(&name(n), n, now - quiet)
        })
        .collect();
    Registry::from_records(
        (1..=count)
            .map(|n| node_record(&name(n), n, true))
            .collect(),
    )
}

#[tokio::test]
async fn a_target_that_fell_silent_is_passed_over_and_one_that_speaks_is_not() {
    let rig = Rig::new();
    let held = rig.hold().await;
    let now = rig.clock.now_ms();
    rig.store.state.lock().pending_anchors = vec![
        pending("a-dead", "n1", 1, now - 20_000, now + 800_000),
        pending("b-speaks", "n2", 2, now - 20_000, now + 800_000),
    ];
    let registry = cell(&rig, 5, &[1]);
    let facts = RoundFacts::default();
    // Both calls have no answer. The host of one is gone; to the other the way is broken.
    assert_eq!(settled(&rig, &registry, &facts, held).await, 1);
    assert_eq!(kinds(&rig), vec![("a-dead".to_owned(), "revert")]);
}

#[tokio::test]
async fn a_target_never_heard_is_asked_for_a_while_before_it_is_passed_over() {
    let rig = Rig::new();
    let now = rig.clock.now_ms();
    let anchors = vec![pending("a", "n6", 6, now - 20_000, now + 800_000)];
    rig.store.state.lock().pending_anchors = anchors;
    let memory = SettleMemory::default();
    let mut rounds = Vec::new();
    for round in 0..7 {
        let held = rig.hold().await;
        cell(&rig, 5, &[]);
        let mut records: Vec<_> = (1..=5)
            .map(|n| node_record(&format!("n{n}"), n, true))
            .collect();
        records.push(node_record("n6", 6, true));
        let registry = Registry::from_records(records);
        // Once in between it answers.
        let word = (round == 1).then_some(NodeRestoreState::Restoring);
        rig.nodes.state.lock().restore_status =
            word.map(|w| ("a".to_owned(), w)).into_iter().collect();
        let facts = RoundFacts::of(&rig.ctx);
        let done = run(&rig.ctx, &registry, &facts, &memory, held).await;
        rounds.push(done.unwrap());
        rig.clock.advance(4_000);
    }
    // Three questions and ten seconds after the answer, and then nothing waits any more.
    assert_eq!(rounds, [0, 0, 0, 0, 0, 1, 0]);
}

#[tokio::test]
async fn a_worker_that_is_cut_off_passes_nobody_over() {
    let rig = Rig::new();
    let held = rig.hold().await;
    let now = rig.clock.now_ms();
    rig.store.state.lock().pending_anchors =
        vec![pending("a", "n1", 1, now - 20_000, now + 800_000)];
    let facts = RoundFacts::default();
    let registry = cell(&rig, 10, &[1, 2, 3, 4]);
    assert_eq!(settled(&rig, &registry, &facts, held).await, 0);
    let registry = cell(&rig, 14, &[1, 2, 3, 4]);
    assert_eq!(settled(&rig, &registry, &facts, held).await, 1);
}

#[tokio::test]
async fn the_restore_of_a_move_is_left_to_its_driver() {
    let rig = Rig::new();
    let held = rig.hold().await;
    let now = rig.clock.now_ms();
    {
        let mut store = rig.store.state.lock();
        store.pending_anchors = vec![
            pending("a-moves", "n1", 1, now - 20_000, now - 1),
            pending("b-resumes", "n1", 1, now - 20_000, now - 1),
        ];
        store.handoffs = vec![HandoffRecovery {
            sandbox_id: "a-moves".to_owned(),
            ..HandoffRecovery::default()
        }];
        store.unavailable.insert("handoffs");
    }
    let unknown = |id: &str| (id.to_owned(), NodeRestoreState::Unknown);
    rig.nodes.state.lock().restore_status = ["a-moves", "b-resumes"].map(unknown).into();
    let registry = cell(&rig, 5, &[]);
    let facts = RoundFacts::default();
    // Which of them moves is not known: neither is touched.
    assert_eq!(settled(&rig, &registry, &facts, held).await, 0);
    rig.store.state.lock().unavailable.clear();
    assert_eq!(settled(&rig, &registry, &facts, held).await, 1);
    assert_eq!(kinds(&rig), vec![("b-resumes".to_owned(), "revert")]);
}

#[tokio::test]
async fn a_run_that_an_earlier_worker_mirrored_is_confirmed_though_its_node_is_silent() {
    for (state, kind) in [("running", "confirm"), ("restoring", "revert")] {
        let rig = Rig::new();
        let held = rig.hold().await;
        let now = rig.clock.now_ms();
        rig.store.state.lock().pending_anchors =
            vec![pending("a", "n1", 1, now - 20_000, now + 800_000)];
        let row = agentrun_cp_derived::DeadlineEntry {
            tenancy: 2,
            execution: String::new(),
            state: state.to_owned(),
            expiry_bucket_ms: now + 3_600_000,
        };
        let instance = identity("n1", 1).instance_uid.to_string();
        let rows = [("a".to_owned(), row)].into_iter().collect();
        let mirror = rig.ctx.deadlines.reset("n1", &instance, held.fence, &rows);
        mirror.await.unwrap();
        let registry = cell(&rig, 5, &[1]);
        let facts = RoundFacts::default();
        assert_eq!(settled(&rig, &registry, &facts, held).await, 1);
        assert_eq!(kinds(&rig), vec![("a".to_owned(), kind)]);
    }
}

#[tokio::test]
async fn a_lost_target_whose_run_was_handed_out_is_waited_for() {
    use agentrun_cp_derived::{Change, DerivedBackend, Entry, HintState, Owner, Version};

    let rig = Rig::new();
    let held = rig.hold().await;
    let now = rig.clock.now_ms();
    let entry = |id: &str, state, tenancy| {
        let entry = Entry {
            sandbox_id: id.to_owned(),
            data_plane_address: "10.0.0.1:7443".to_owned(),
            state,
            warm: None,
            version: Version {
                tenancy,
                owner: Owner {
                    node_id: "n1".to_owned(),
                    instance: identity("n1", 1).instance_uid.to_string(),
                },
                seq: 1,
            },
        };
        let key = agentrun_cp_derived::DerivedConfig::admin_worker("cp").sandbox_key(id);
        (key, Change::Publish(entry))
    };
    let changes = [
        entry("a-served", HintState::Running, 2),
        entry("b-restores", HintState::Restoring, 2),
        entry("c-served-before", HintState::Running, 1),
    ];
    let written = rig.backend.write_directory(&changes, 60).await.unwrap();
    assert!(written.iter().all(Result::is_ok));
    rig.store.state.lock().pending_anchors = ["a-served", "b-restores", "c-served-before"]
        .map(|id| pending(id, "n1", 1, now - 20_000, now + 800_000))
        .to_vec();
    let registry = cell(&rig, 5, &[1]);
    let facts = RoundFacts::default();
    assert_eq!(settled(&rig, &registry, &facts, held).await, 2);
    let reverted = ["b-restores", "c-served-before"].map(|id| (id.to_owned(), "revert"));
    assert_eq!(kinds(&rig), reverted.to_vec());
}

/// A restore whose VM could not be ended is quarantined, and its node says `restoring`: the VM may
/// still run, so the sandbox does not go back to its archive, however long that takes. It is
/// counted, and goes back once its row has ended.
#[tokio::test]
async fn a_restore_in_doubt_is_counted_and_waited_for_until_its_run_has_ended() {
    let rig = Rig::new();
    let held = rig.hold().await;
    let now = rig.clock.now_ms();
    let registry = Registry::from_records(vec![node_record("n1", 1, true)]);
    let anchors = vec![
        pending("a-in-time", "n1", 1, now - 60_000, now + 60_000),
        pending("b-late", "n1", 1, now - 7_200_000, now - 3_600_000),
    ];
    rig.store.state.lock().pending_anchors = anchors;
    let answer = |state| {
        let mut nodes = rig.nodes.state.lock();
        for sandbox in ["a-in-time", "b-late"] {
            nodes.restore_status.insert(sandbox.to_owned(), state);
        }
    };
    let metrics = rig.ctx.metrics;
    answer(NodeRestoreState::Restoring);
    for _ in 0..3 {
        let facts = RoundFacts::default();
        assert_eq!(settled(&rig, &registry, &facts, held).await, 0);
        assert!(kinds(&rig).is_empty());
        assert_eq!(metrics.pending_restores.get(()), 2);
        assert_eq!(metrics.restores_in_doubt.get(()), 1);
    }
    assert!(rig.nodes.state.lock().fences.is_empty());
    answer(NodeRestoreState::Failed);
    let facts = RoundFacts::default();
    assert_eq!(settled(&rig, &registry, &facts, held).await, 2);
    assert!(kinds(&rig).iter().all(|(_, kind)| *kind == "revert"));
    assert_eq!(metrics.restores_in_doubt.get(()), 0);
}

/// Five of a hundred restores went to a node that takes every question and answers none.
#[tokio::test(start_paused = true)]
async fn a_node_that_answers_nothing_does_not_hold_up_the_others() {
    let rig = Rig::live(crate::config::Settings::default());
    let held = rig.hold().await;
    let now = rig.clock.now_ms();
    let registry = cell(&rig, 5, &[]);
    let id = |n: usize| format!("s{n:03}");
    let to = |n: usize| if n < 5 { 1 } else { 2 + n as u128 % 4 };
    let anchor = |n| {
        pending(
            &id(n),
            &format!("n{}", to(n)),
            to(n),
            now - 20_000,
            now + 800_000,
        )
    };
    rig.store.state.lock().pending_anchors = (0..100).map(anchor).collect();
    {
        let mut nodes = rig.nodes.state.lock();
        let runs = |n| (id(n), NodeRestoreState::Running);
        nodes.restore_status = (5..100).map(runs).collect();
        (nodes.answers_take).insert("n1".to_owned(), Duration::from_secs(3_600));
    }
    let start = tokio::time::Instant::now();
    let settled = settled(&rig, &registry, &RoundFacts::default(), held).await;
    assert_eq!(settled, 95);
    assert!(
        start.elapsed() <= Duration::from_secs(3),
        "{:?}",
        start.elapsed()
    );
}

/// Every resume whose node is gone comes before the ones whose nodes answer: nobody waits for it,
/// and the round is over once each lost node had its two seconds.
#[tokio::test(start_paused = true)]
async fn a_resume_at_a_node_that_speaks_waits_for_no_silent_node() {
    let rig = Rig::live(crate::config::Settings::default());
    let held = rig.hold().await;
    let now = rig.clock.now_ms();
    let lost: Vec<u128> = (1..=40).collect();
    let registry = cell(&rig, 200, &lost);
    let id = |n: u128| format!("s{n:03}");
    let anchor = |n| pending(&id(n), &format!("n{n}"), n, now - 20_000, now + 800_000);
    rig.store.state.lock().pending_anchors = (1..=60).map(anchor).collect();
    {
        let mut nodes = rig.nodes.state.lock();
        let never = |n: &u128| (format!("n{n}"), Duration::from_secs(3_600));
        nodes.answers_take = lost.iter().map(never).collect();
        let runs = |n| (id(n), NodeRestoreState::Running);
        nodes.restore_status = (41..=60).map(runs).collect();
    }
    let facts = RoundFacts::of(&rig.ctx);
    let memory = SettleMemory::default();
    let start = tokio::time::Instant::now();
    let mut round = Box::pin(run(&rig.ctx, &registry, &facts, &memory, held));
    let first = tokio::time::timeout(Duration::from_millis(100), &mut round).await;
    assert!(first.is_err());
    assert_eq!(kinds(&rig).len(), 20);
    round.await.unwrap();
    assert!(
        start.elapsed() <= Duration::from_millis(2_500),
        "{:?}",
        start.elapsed()
    );
}

/// A round whose time runs out leaves the rest to the next one, and not the same ones again.
#[tokio::test(start_paused = true)]
async fn a_round_that_is_cut_goes_on_behind_the_last_one_it_came_to() {
    let rig = Rig::live(crate::config::Settings::default());
    let now = rig.clock.now_ms();
    // Each of 64 nodes takes a second and a half to say that the restore runs.
    let registry = cell(&rig, 64, &[]);
    let id = |n: u128| format!("s{n:03}");
    let anchor = |n| pending(&id(n), &format!("n{n}"), n, now - 20_000, now + 800_000);
    rig.store.state.lock().pending_anchors = (1..=64).map(anchor).collect();
    {
        let mut nodes = rig.nodes.state.lock();
        let slow = |n| (format!("n{n}"), Duration::from_millis(1_500));
        nodes.answers_take = (1..=64).map(slow).collect();
        let runs = |n| (id(n), NodeRestoreState::Running);
        nodes.restore_status = (1..=64).map(runs).collect();
    }
    let memory = SettleMemory::default();
    let mut settled = Vec::new();
    for _ in 0..3 {
        let held = rig.hold().await;
        let facts = RoundFacts::of(&rig.ctx);
        let round = run(&rig.ctx, &registry, &facts, &memory, held);
        let _ = tokio::time::timeout(Duration::from_secs(4), round).await;
        settled.push(kinds(&rig).len());
    }
    // The first round settles two times 16 and begins 16 more, which the third comes back to.
    assert_eq!(settled[..2], [32, 48]);
    let asked = rig.nodes.state.lock().asked.clone();
    assert!(
        (1..=64).all(|n| asked.contains_key(&format!("n{n}"))),
        "{asked:?}"
    );
}

/// The server that wrote an attempt drives it for its first ten seconds: nobody is asked before.
#[tokio::test]
async fn an_attempt_is_asked_about_from_its_tenth_second_on() {
    let rig = Rig::new();
    let held = rig.hold().await;
    let now = rig.clock.now_ms();
    rig.store.state.lock().pending_anchors = vec![pending("a", "n1", 1, now - 9_999, now + 60_000)];
    let runs = [("a".to_owned(), NodeRestoreState::Running)];
    rig.nodes.state.lock().restore_status = runs.into();
    let registry = Registry::from_records(vec![node_record("n1", 1, true)]);
    let facts = RoundFacts::default();
    assert_eq!(settled(&rig, &registry, &facts, held).await, 0);
    assert!(rig.nodes.state.lock().asked.is_empty());
    rig.clock.advance(1);
    assert_eq!(settled(&rig, &registry, &facts, held).await, 1);
    assert_eq!(rig.nodes.state.lock().asked["n1"], 1);
}

/// Only the registry says that a target has left. Its restore is taken back without a question,
/// and by its exact attempt: another one that began meanwhile is not touched. A target that the
/// registry has no row of is waited for.
#[tokio::test]
async fn the_restore_of_a_withdrawn_target_is_taken_back_unasked_by_its_exact_attempt() {
    let rig = Rig::new();
    let held = rig.hold().await;
    let now = rig.clock.now_ms();
    let old = now - 60_000;
    let lost = pending("a-withdrawn", "n1", 1, old, now + 60_000);
    let unknown = pending("b-unknown", "n1", 9, old, now + 60_000);
    rig.store.state.lock().pending_anchors = vec![lost.clone(), unknown];
    let registry = Registry::from_records(vec![
        node_record("n1", 1, false),
        node_record("n1", 2, true),
    ]);
    let facts = RoundFacts::default();
    assert_eq!(settled(&rig, &registry, &facts, held).await, 1);
    let nodes = rig.nodes.state.lock();
    assert!(nodes.asked.is_empty() && nodes.fences.is_empty());
    let writes = rig.store.state.lock().anchor_writes.clone();
    let [(id, AnchorCommand::RevertAnchorCommand(revert))] = writes.as_slice() else {
        panic!("{writes:?}");
    };
    let SandboxAnchor::ActiveAnchor(anchor) = lost else {
        panic!("{lost:?}");
    };
    assert_eq!(id, "a-withdrawn");
    assert_eq!(revert.owner, anchor.owner);
    assert_eq!(revert.tenancy, anchor.tenancy);
    assert_eq!(revert.operation_id, anchor.pending.unwrap().operation_id);
}

/// More than one page wait after a whole API server is lost.
#[tokio::test]
async fn a_round_settles_what_stands_behind_the_first_page() {
    let rig = Rig::new();
    let held = rig.hold().await;
    let now = rig.clock.now_ms();
    let id = |n: usize| format!("s{n:03}");
    assert!(300 > PAGE as usize);
    let anchor = |n| pending(&id(n), "n1", 1, now - 60_000, now + 60_000);
    rig.store.state.lock().pending_anchors = (0..300).map(anchor).collect();
    let runs = |n| (id(n), NodeRestoreState::Running);
    rig.nodes.state.lock().restore_status = (0..300).map(runs).collect();
    let registry = Registry::from_records(vec![node_record("n1", 1, true)]);
    let facts = RoundFacts::default();
    assert_eq!(settled(&rig, &registry, &facts, held).await, 300);
    let mut confirmed = kinds(&rig);
    confirmed.sort();
    let all: Vec<_> = (0..300).map(|n| (id(n), "confirm")).collect();
    assert_eq!(confirmed, all, "each once");
}
