use std::collections::BTreeMap;
use std::time::Duration;

use agentrun_cp_derived::DeadlineEntry;
use agentrun_internal_api::models::{ActiveAnchor, AnchorCommand, PendingRestore};
use ahash::AHashMap;

use super::*;
use crate::clock::Clock;
use crate::config::Settings;
use crate::facts::NodeView;
use crate::testkit::{Rig, T0, identity, node_record, pass_time, view};

const HOUR: i64 = 3_600_000;

#[test]
fn silence_counts_from_the_later_of_contact_and_the_observer() {
    let registry = Registry::from_records(vec![
        node_record("n1", 1, true),
        node_record("n2", 2, false),
    ]);
    let quiet = |views: &[NodeView], resumed| {
        let facts = RoundFacts {
            views: views.to_vec(),
            ..RoundFacts::default()
        };
        silent(&registry, &facts, resumed, T0 + HOUR, HOUR)
    };
    assert_eq!(quiet(&[], T0).len(), 1, "a withdrawn node is never judged");
    assert!(
        quiet(&[], T0 + 10).is_empty(),
        "a new observer heard nothing yet"
    );
    let mut v = view("n1", 1, T0 + 10);
    v.last_frame_ms = Some(T0 + 10);
    assert!(quiet(&[v], T0).is_empty(), "a frame is contact");
    // What this worker did not hear, another one may have: the store says.
    let suspects = |state: Option<(bool, i64)>| {
        let states: Vec<_> = state
            .map(|(admitted, last_contact_at)| NodeContactState {
                instance: identity("n1", 1).key(),
                admitted,
                last_contact_at,
            })
            .into_iter()
            .collect();
        confirmed(quiet(&[], T0), &states, T0 + HOUR, HOUR)
    };
    let suspect = suspects(Some((true, T0 - 5)));
    assert_eq!(suspect[0].last_contact_at, T0 - 5);
    for no_evidence in [None, Some((true, T0 + 1)), Some((false, T0 - 5))] {
        assert!(suspects(no_evidence).is_empty(), "{no_evidence:?}");
    }
}

#[test]
fn the_breaker_needs_the_floor_and_the_share() {
    assert!(
        !halted(3, 4, 0.30, 4),
        "below the floor one dead node is still reaped"
    );
    assert!(halted(4, 10, 0.30, 4));
    assert!(!halted(4, 14, 0.30, 4));
    assert!(!halted(0, 0, 0.30, 4));
}

fn entry(tenancy: u64, bucket: i64) -> DeadlineEntry {
    DeadlineEntry {
        tenancy,
        execution: String::new(),
        state: "running".to_owned(),
        expiry_bucket_ms: bucket,
    }
}

#[test]
fn a_sandbox_is_due_once_its_bucket_and_the_interval_passed() {
    let mut entries = AHashMap::new();
    entries.insert("b".to_owned(), entry(1, 1_000));
    entries.insert("a".to_owned(), entry(1, 1_000));
    entries.insert("c".to_owned(), entry(1, 5_000));
    let due = due(&entries, 31_000, 30_000);
    assert_eq!(
        due.iter().map(|d| d.0.as_str()).collect::<Vec<_>>(),
        vec!["a", "b"]
    );
}

#[test]
fn only_no_anchor_or_a_confirmed_active_anchor_at_the_node_is_expected() {
    let node = node_record("n1", 1, true).instance;
    assert!(matches!(
        expectation(None, &node, 1),
        Some(AnchorExpectation::AbsentAnchorExpectation(_))
    ));
    let mut active = ActiveAnchor {
        owner: node.clone(),
        tenancy: "1".to_owned(),
        ..ActiveAnchor::default()
    };
    let anchor = SandboxAnchor::ActiveAnchor(active.clone());
    assert!(matches!(
        expectation(Some(&anchor), &node, 1),
        Some(AnchorExpectation::ActiveAnchorExpectation(_))
    ));
    assert!(
        expectation(Some(&anchor), &node, 2).is_none(),
        "another tenancy"
    );
    active.pending = Some(PendingRestore::default());
    assert!(
        expectation(Some(&SandboxAnchor::ActiveAnchor(active)), &node, 1).is_none(),
        "a pending resume"
    );
    let elsewhere = node_record("n2", 2, true).instance;
    assert!(expectation(Some(&anchor), &elsewhere, 1).is_none());
}

async fn silent_node(rig: &Rig) -> (Registry, crate::tenure::Held) {
    let held = rig.hold().await;
    let registry =
        Registry::from_records(vec![node_record("n1", 1, true), node_record("n2", 2, true)]);
    let mut rows = AHashMap::new();
    rows.insert("s-expired".to_owned(), entry(1, T0));
    rows.insert("s-alive".to_owned(), entry(1, T0 + 10 * HOUR));
    rig.ctx
        .deadlines
        .reset(
            "n1",
            &agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1)).to_string(),
            held.fence,
            &rows,
        )
        .await
        .unwrap();
    let held = pass_time(rig, HOUR + 60_000).await;
    let mut alive = view("n2", 2, rig.clock.now_ms());
    alive.last_frame_ms = Some(rig.clock.now_ms());
    rig.facts.state.lock().views = vec![alive];
    (registry, held)
}

/// A round that remembers nothing.
async fn round(rig: &Rig, registry: &Registry, held: Held) -> Result<usize> {
    let (mut facts, mut memory) = Default::default();
    run(&rig.ctx, registry, &mut facts, &mut memory, held).await
}

#[tokio::test]
async fn an_unreachable_silent_node_s_expired_sandboxes_get_fenced_tombstones() {
    let rig = Rig::new();
    let (registry, held) = silent_node(&rig).await;
    let probed_at = rig.clock.now_ms();
    rig.facts
        .state
        .lock()
        .probes
        .insert(identity("n1", 1), Probe::Unreachable);
    let mut facts = RoundFacts::default();
    assert_eq!(
        run(
            &rig.ctx,
            &registry,
            &mut facts,
            &mut ReapMemory::default(),
            held
        )
        .await
        .unwrap(),
        1
    );
    assert!(facts.unreachable.contains(&identity("n1", 1)));
    let writes = rig.store.state.lock().anchor_writes.clone();
    assert_eq!(writes.len(), 1);
    assert_eq!(writes[0].0, "s-expired");
    let AnchorCommand::DeleteAnchorCommand(d) = &writes[0].1 else {
        panic!("a tombstone");
    };
    assert_eq!(d.reason, DeletedReason::Expired);
    let fence = d.node_fence.as_ref().unwrap();
    assert_eq!(fence.reap_fence, held.fence);
    assert_eq!(fence.probe.probed_at, probed_at);
    assert_eq!(fence.last_contact_at, T0);
}

#[tokio::test]
async fn a_node_that_answers_its_probe_is_not_reaped_and_gets_contact() {
    let rig = Rig::new();
    let (registry, held) = silent_node(&rig).await;
    let at = rig.clock.now_ms();
    rig.facts
        .state
        .lock()
        .probes
        .insert(identity("n1", 1), Probe::Answered { at_ms: at });
    assert_eq!(round(&rig, &registry, held).await.unwrap(), 0);
    assert!(rig.store.state.lock().anchor_writes.is_empty());
    assert_eq!(rig.store.state.lock().contacts[0].1.observed_at, at);
}

/// `n1` as silent and lost as a node without a stream can be: nothing answers at its addresses,
/// and three API servers heard it two hours ago or never.
async fn lost_node(rig: &Rig) -> (Registry, Held) {
    let (registry, held) = silent_node(rig).await;
    let mut facts = rig.facts.state.lock();
    (facts.dials).insert(identity("n1", 1), Dialled::Silent);
    let long_ago = BTreeMap::from([("n1".to_owned(), 7_200_000)]);
    rig.api.state.lock().heard = vec![
        Some(long_ago.clone()),
        Some(BTreeMap::new()),
        Some(long_ago),
    ];
    drop(facts);
    (registry, held)
}

#[tokio::test]
async fn a_node_without_a_stream_is_lost_once_two_dials_and_every_api_server_heard_nothing() {
    let rig = Rig::new();
    let (registry, held) = lost_node(&rig).await;
    let mut memory = ReapMemory::default();
    let mut facts = RoundFacts::default();
    let first = run(&rig.ctx, &registry, &mut facts, &mut memory, held).await;
    assert_eq!(first.unwrap(), 0);
    assert_eq!(facts.unreachable, BTreeSet::new());
    assert!(rig.api.state.lock().heard_asked.is_empty(), "not yet");
    let held = pass_time(&rig, 5_000).await;
    let second = run(&rig.ctx, &registry, &mut facts, &mut memory, held).await;
    assert_eq!(second.unwrap(), 1);
    assert_eq!(rig.api.state.lock().heard_asked, [["n1"]], "one question");
    assert!(facts.unreachable.contains(&identity("n1", 1)));
    let writes = rig.store.state.lock().anchor_writes.clone();
    let AnchorCommand::DeleteAnchorCommand(d) = &writes[0].1 else {
        panic!("a tombstone");
    };
    let fence = d.node_fence.as_ref().unwrap();
    assert_eq!(fence.probe.probed_at, rig.clock.now_ms());
}

#[tokio::test]
async fn whatever_speaks_for_a_node_without_a_stream_keeps_its_sandboxes() {
    let heard = |ms: u64| Some(BTreeMap::from([("n1".to_owned(), ms)]));
    let never = || Some(BTreeMap::new());
    for (why, dials, servers) in [
        ("it was not dialled", [None; 2], vec![never()]),
        (
            "something answers",
            [Some(Dialled::Silent), Some(Dialled::Answered)],
            vec![never()],
        ),
        (
            "it answered in between",
            [Some(Dialled::Answered), Some(Dialled::Silent)],
            vec![never()],
        ),
        (
            "one server hears it",
            [Some(Dialled::Silent); 2],
            vec![never(), heard(3_599_999), never()],
        ),
        ("no server is there", [Some(Dialled::Silent); 2], vec![]),
        (
            "too few answer",
            [Some(Dialled::Silent); 2],
            vec![never(), None, None],
        ),
    ] {
        let rig = Rig::new();
        let (registry, mut held) = lost_node(&rig).await;
        rig.api.state.lock().heard = servers;
        let mut memory = ReapMemory::default();
        let mut facts = RoundFacts::default();
        for dial in dials {
            let node = identity("n1", 1);
            match dial {
                Some(found) => rig.facts.state.lock().dials.insert(node, found),
                None => rig.facts.state.lock().dials.remove(&node),
            };
            let reaped = run(&rig.ctx, &registry, &mut facts, &mut memory, held).await;
            assert_eq!(reaped.unwrap(), 0, "{why}");
            held = pass_time(&rig, 5_000).await;
        }
        assert_eq!(facts.unreachable, BTreeSet::new(), "{why}");
        assert!(rig.store.state.lock().anchor_writes.is_empty(), "{why}");
    }
}

#[test]
fn half_of_the_api_servers_must_have_heard_nobody() {
    let node = identity("n1", 1).key();
    let says = |silent_ms: Option<u64>| {
        let instance = node.clone();
        let nodes = vec![agentrun_internal_api::models::NodeHeard {
            instance,
            silent_ms,
        }];
        Some(NodesHeard { nodes })
    };
    let other = Some(NodesHeard { nodes: Vec::new() });
    let ask = |answers: &[Option<NodesHeard>]| nobody_heard(answers, &node, 1_000);
    assert_eq!(ask(&[]), None);
    assert_eq!(ask(&[says(None)]), Some(true));
    assert_eq!(ask(&[says(Some(1_000)), None]), Some(true));
    assert_eq!(ask(&[says(None), None, None]), None);
    assert_eq!(ask(&[says(None), other]), Some(true));
    assert_eq!(ask(&[None, None, says(Some(999))]), Some(false));
}

/// Its frame came between the question and the tombstone.
#[tokio::test]
async fn a_node_that_speaks_after_its_probe_gets_no_tombstone() {
    let rig = Rig::new();
    let (registry, held) = silent_node(&rig).await;
    let node = identity("n1", 1);
    {
        let mut facts = rig.facts.state.lock();
        facts.probes.insert(node.clone(), Probe::Unreachable);
        facts.heard.insert(node, rig.clock.now_ms());
    }
    let (mut facts, mut memory) = <(RoundFacts, ReapMemory)>::default();
    let reaped = run(&rig.ctx, &registry, &mut facts, &mut memory, held).await;
    assert_eq!(reaped.unwrap(), 0);
    assert!(rig.store.state.lock().anchor_writes.is_empty());
    assert_eq!(facts.unreachable, BTreeSet::new(), "nor is it passed over");
}

/// The store takes no evidence older than 5 s at its own time.
#[tokio::test]
async fn no_tombstone_goes_out_once_its_evidence_is_old() {
    let rig = Rig::new();
    let (registry, held) = silent_node(&rig).await;
    let suspect = Suspect {
        record: registry.admitted_records().next().unwrap().clone(),
        last_contact_at: T0,
    };
    let mut left = Left {
        calls: CALLS,
        tombstones: 64,
    };
    for (age_ms, written) in [(4_000, 0), (3_999, 1)] {
        let evidence_ms = rig.clock.now_ms() - age_ms;
        let node = Node {
            ctx: &rig.ctx,
            held,
            identity: identity("n1", 1),
            suspect: &suspect,
            began_ms: evidence_ms,
            evidence_ms,
        };
        node.reap(&mut left).await;
        let writes = rig.store.state.lock().anchor_writes.len();
        assert_eq!(writes, written, "{age_ms}");
    }
}

/// A worker that stops between its evidence and the store's transaction, or whose word is long on
/// its way, ends nothing by what it saw; the next round asks the node again.
#[tokio::test(start_paused = true)]
async fn a_tombstone_that_arrives_after_its_evidence_is_old_ends_nothing() {
    for (takes_ms, written) in [(6_000, 0), (4_900, 1)] {
        let rig = Rig::live(Settings::default());
        let (registry, held) = silent_node(&rig).await;
        let unreachable = (identity("n1", 1), Probe::Unreachable);
        rig.facts.state.lock().probes.extend([unreachable]);
        rig.store.state.lock().anchor_writes_take = Duration::from_millis(takes_ms);
        assert_eq!(round(&rig, &registry, held).await.unwrap(), written);
        assert!(rig.store.state.lock().anchor_calls > 0);
        assert_eq!(rig.store.state.lock().anchor_writes.len(), written);

        rig.store.state.lock().anchor_writes_take = Duration::ZERO;
        round(&rig, &registry, rig.hold().await).await.unwrap();
        assert_eq!(rig.store.state.lock().anchor_writes.len(), 1);
    }
}

#[tokio::test]
async fn an_unreadable_deadline_hash_is_no_authority() {
    let rig = Rig::new();
    let (registry, held) = silent_node(&rig).await;
    rig.facts
        .state
        .lock()
        .probes
        .insert(identity("n1", 1), Probe::Unreachable);
    rig.backend.fail_next(1);
    assert_eq!(round(&rig, &registry, held).await.unwrap(), 0);
}

#[tokio::test]
async fn an_old_holder_s_tombstone_is_refused_by_its_fence() {
    let rig = Rig::new();
    let (registry, held) = silent_node(&rig).await;
    rig.facts
        .state
        .lock()
        .probes
        .insert(identity("n1", 1), Probe::Unreachable);
    rig.take_over();
    assert_eq!(round(&rig, &registry, held).await.unwrap(), 0);
    assert!(rig.store.state.lock().anchor_writes.is_empty());
}

#[tokio::test]
async fn too_many_failed_probes_stop_the_reap() {
    let settings = crate::config::Settings {
        probe_failure_floor: 1,
        probe_failure_fraction_limit: 0.5,
        ..crate::config::Settings::default()
    };
    let rig = Rig::with(settings);
    let (registry, held) = silent_node(&rig).await;
    rig.facts.state.lock().views.clear();
    rig.facts
        .state
        .lock()
        .probes
        .insert(identity("n1", 1), Probe::Unreachable);
    rig.facts
        .state
        .lock()
        .probes
        .insert(identity("n2", 2), Probe::Unreachable);
    let mut facts = RoundFacts::default();
    assert_eq!(
        run(
            &rig.ctx,
            &registry,
            &mut facts,
            &mut ReapMemory::default(),
            held
        )
        .await
        .unwrap(),
        0
    );
    assert!(rig.store.state.lock().anchor_writes.is_empty());
    // It is the worker that is cut off: no later step takes these nodes for lost.
    assert_eq!(facts.unreachable, std::collections::BTreeSet::new());
}

#[tokio::test]
async fn the_rate_limit_bounds_a_round() {
    let settings = crate::config::Settings {
        tombstone_rate_limit: 1,
        ..crate::config::Settings::default()
    };
    let rig = Rig::with(settings);
    let held = rig.hold().await;
    let registry = Registry::from_records(vec![node_record("n1", 1, true)]);
    let mut rows = AHashMap::new();
    for i in 0..3 {
        rows.insert(format!("s{i}"), entry(1, T0));
    }
    rig.ctx
        .deadlines
        .reset(
            "n1",
            &agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1)).to_string(),
            held.fence,
            &rows,
        )
        .await
        .unwrap();
    let held = pass_time(&rig, HOUR + 60_000).await;
    rig.facts
        .state
        .lock()
        .probes
        .insert(identity("n1", 1), Probe::Unreachable);
    assert_eq!(round(&rig, &registry, held).await.unwrap(), 1);
}

/// A dead node's sandboxes cost their store calls once.
#[tokio::test]
async fn what_ended_is_not_read_again_and_a_round_makes_a_bounded_number_of_calls() {
    let rig = Rig::new();
    let registry = Registry::from_records(vec![node_record("n1", 1, true)]);
    let uid = agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1)).to_string();
    let held = rig.hold().await;
    let rows: AHashMap<_, _> = (0..500)
        .map(|i| (format!("s{i:03}"), entry(0, T0)))
        .collect();
    let written = (rig.ctx.deadlines).reset("n1", &uid, held.fence, &rows);
    written.await.unwrap();
    // The first ones are deleted already.
    rig.store.state.lock().anchor_states.ended = (0..100).map(|i| format!("s{i:03}")).collect();
    let mut held = pass_time(&rig, HOUR + 60_000).await;
    let probed = Probe::Unreachable;
    (rig.facts.state.lock().probes).insert(identity("n1", 1), probed);
    let limit = rig.ctx.settings.tombstone_rate_limit;
    assert_eq!(limit, 64);
    let mut rounds = 0;
    loop {
        let before = rig.store.state.lock().anchor_calls;
        let mut facts = RoundFacts::default();
        let reaped = run(
            &rig.ctx,
            &registry,
            &mut facts,
            &mut ReapMemory::default(),
            held,
        )
        .await
        .unwrap();
        let calls = rig.store.state.lock().anchor_calls - before;
        assert!(calls <= CALLS, "{calls}");
        if reaped == 0 {
            assert!(calls <= 1, "nothing is left to ask about: {calls}");
            break;
        }
        rounds += 1;
        held = pass_time(&rig, 5_000).await;
    }
    assert_eq!(rounds, 400_usize.div_ceil(limit));
    let writes = rig.store.state.lock().anchor_writes.clone();
    let names: std::collections::BTreeSet<_> = writes.iter().map(|(id, _)| id).collect();
    assert_eq!((writes.len(), names.len()), (400, 400), "each once");
}

/// `n1` with the deadline rows `rows`, lost to its probe an hour after the last contact.
async fn lost_with(rig: &Rig, rows: &[(&str, DeadlineEntry)]) -> (Registry, Held) {
    let held = rig.hold().await;
    let rows = rows.iter().map(|(id, row)| ((*id).to_owned(), row.clone()));
    let rows: AHashMap<_, _> = rows.collect();
    let uid = identity("n1", 1).instance_uid.to_string();
    let written = (rig.ctx.deadlines).reset("n1", &uid, held.fence, &rows);
    written.await.unwrap();
    let held = pass_time(rig, HOUR + 60_000).await;
    let lost = (identity("n1", 1), Probe::Unreachable);
    rig.facts.state.lock().probes.extend([lost]);
    let registry = Registry::from_records(vec![node_record("n1", 1, true)]);
    (registry, held)
}

/// One without an anchor and one that settled at the lost node end. A resume that is under way,
/// an archive, and a run that moved on are left to whoever drives them.
#[tokio::test]
async fn a_round_ends_what_is_the_lost_nodes_alone_and_names_the_run_it_ends() {
    let rig = Rig::new();
    let ids = ["a-plain", "b-settled", "c-resumes", "d-archived", "e-moved"];
    let rows = ids.map(|id| (id, entry(u64::from(id != "a-plain"), T0)));
    let (registry, held) = lost_with(&rig, &rows).await;
    let settled = ActiveAnchor {
        owner: identity("n1", 1).key(),
        tenancy: "1".to_owned(),
        ..ActiveAnchor::default()
    };
    let anchor = |id: &str, anchor: ActiveAnchor| {
        let sandbox_id = id.to_owned();
        let anchor = ActiveAnchor {
            sandbox_id: sandbox_id.clone(),
            ..anchor
        };
        (sandbox_id, SandboxAnchor::ActiveAnchor(anchor))
    };
    let resumes = ActiveAnchor {
        pending: Some(PendingRestore::default()),
        ..settled.clone()
    };
    let moved = ActiveAnchor {
        owner: identity("n2", 2).key(),
        ..settled.clone()
    };
    let archived = SandboxAnchor::ArchivedAnchor(Default::default());
    rig.store.state.lock().anchors = BTreeMap::from([
        anchor("b-settled", settled),
        anchor("c-resumes", resumes),
        ("d-archived".to_owned(), archived),
        anchor("e-moved", moved),
    ]);
    assert_eq!(round(&rig, &registry, held).await.unwrap(), 2);
    let writes = rig.store.state.lock().anchor_writes.clone();
    let expected: BTreeMap<&str, &AnchorExpectation> = (writes.iter())
        .map(|(id, command)| match command {
            AnchorCommand::DeleteAnchorCommand(d) => (id.as_str(), &d.expect),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(
        expected.keys().copied().collect::<Vec<_>>(),
        ["a-plain", "b-settled"]
    );
    assert_eq!(expected["a-plain"], &absent());
    let AnchorExpectation::ActiveAnchorExpectation(run) = expected["b-settled"] else {
        panic!("{expected:?}");
    };
    assert_eq!(
        (&run.owner, run.tenancy.as_str()),
        (&identity("n1", 1).key(), "1")
    );
}

/// A worker that lost its streams dials instead. What stays silent there counts with what stays
/// silent on a stream: four of ten stop the reap, three do not.
#[tokio::test]
async fn silence_at_a_dial_counts_with_silence_on_a_stream_when_the_reap_stops() {
    for (dialled, reaped) in [(2, 1), (3, 0)] {
        let rig = Rig::new();
        let (_, held) = lost_with(&rig, &[("s", entry(0, T0))]).await;
        let name = |n: u128| format!("n{n}");
        let records = (1..=10).map(|n| node_record(&name(n), n, true));
        let registry = Registry::from_records(records.collect());
        {
            let now = rig.clock.now_ms();
            let mut facts = rig.facts.state.lock();
            let silent = (2..2 + dialled).map(|n| (identity(&name(n), n), Dialled::Silent));
            facts.dials = silent.collect();
            facts.views = (2 + dialled..=10).map(|n| view(&name(n), n, now)).collect();
        }
        assert_eq!(round(&rig, &registry, held).await.unwrap(), reaped);
        let halts = rig.ctx.metrics.reap_halts_total.value();
        assert_eq!((halts, reaped), (u64::from(dialled == 3), reaped));
    }
}

/// The node rounds its deadline up to 600 s and the mirror to its interval: the reap acts after
/// the real deadline, and at most both roundings and one interval after it.
#[test]
fn no_rounding_brings_the_reap_before_the_real_deadline() {
    const NODE_BUCKET: i64 = 600_000;
    const INTERVAL: i64 = 30_000;
    for secs in [1_i64, 599, 600, 601, 1_756_203_630] {
        let real = secs * 1_000;
        let stated = real.div_euclid(NODE_BUCKET) * NODE_BUCKET;
        let stated = if stated < real {
            stated + NODE_BUCKET
        } else {
            stated
        };
        let mirrored = agentrun_cp_derived::deadlines::bucket(stated, INTERVAL);
        let rows: AHashMap<_, _> = [("s".to_owned(), entry(0, mirrored))].into();
        let is_due = |now_ms| !due(&rows, now_ms, INTERVAL).is_empty();
        let first = mirrored + INTERVAL;
        assert!(is_due(first) && !is_due(first - 1), "{secs}");
        assert!(
            (real + 1..=real + NODE_BUCKET + INTERVAL).contains(&first),
            "{secs}: {first}"
        );
    }
}
