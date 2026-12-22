#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_identity::{NodeTag, TenantId};
use agentrun_scheduling::{
    Answer, DomainId, NodeSnapshot, PlacementConstraints, PressureLevel, ResourceVector, StockKey,
    WarmKeyText, WarmStock,
};

use super::*;
use crate::create::Create;
use crate::engine::{CreateKind, PlaceRequest, StockTake};
use crate::testkit;

const NOW: UnixMs = UnixMs(10_000);

fn operation(n: u64) -> OperationId {
    let mut bytes = [0u8; 16];
    bytes[..8].copy_from_slice(&n.to_be_bytes());
    OperationId::from_uuid(Uuid::from_bytes(bytes))
}

fn size(memory: u64) -> ResourceVector {
    ResourceVector::of(&[("memory", memory), ("sandbox", 1)]).unwrap()
}

/// A node of 256 memory and 100 sandboxes with `free` of its memory left.
fn node(name: &str, free: u64) -> NodeSnapshot {
    let all = ResourceVector::of(&[("memory", 256), ("sandbox", 100)]).unwrap();
    NodeSnapshot {
        free: ResourceVector::of(&[("memory", free), ("sandbox", 100)]).unwrap(),
        ..NodeSnapshot::open(
            testkit::key(name, 1),
            NodeTag::from_value(1).unwrap(),
            Arc::default(),
            all,
        )
    }
}

fn tenant() -> TenantId {
    testkit::tenant(0)
}

fn of(tenant: TenantId, key: &str) -> StockKey {
    (tenant, WarmKeyText::parse(key).unwrap())
}

/// `node` with stock: each key's idle sandboxes and those being built.
fn with_stock(mut node: NodeSnapshot, held: &[(StockKey, u64, u64)]) -> NodeSnapshot {
    for (key, ready, creating) in held {
        let stock = WarmStock {
            ready: *ready,
            creating: *creating,
            oldest_ready_age_secs: None,
        };
        node.warm_stock.insert(key.clone(), stock);
    }
    node
}

fn builds(key: &str) -> CreateKind {
    CreateKind::Build {
        key: WarmKeyText::parse(key).unwrap(),
    }
}

fn takes(key: &str) -> CreateKind {
    CreateKind::Create {
        stock: Some(StockTake {
            key: WarmKeyText::parse(key).unwrap(),
            take: b"take".to_vec(),
        }),
    }
}

const PLAIN: CreateKind = CreateKind::Create { stock: None };

/// A round's node list beside what a replica keeps of its own dispatches.
struct Rig {
    nodes: NodeList,
    board: FaultBoard,
    claims: InFlightClaims,
    takes: TakeBoard,
    settings: PlacementSettings,
    pressure: Pressure,
}

impl Rig {
    fn new(nodes: impl IntoIterator<Item = NodeSnapshot>) -> Self {
        Rig {
            nodes: nodes.into_iter().map(Arc::new).collect(),
            board: FaultBoard::new(),
            claims: InFlightClaims::new(),
            takes: TakeBoard::new(),
            settings: PlacementSettings::default(),
            pressure: Pressure::Low,
        }
    }

    /// What the create `n` of `kind` and `memory` comes to at `now`.
    fn choose(&self, n: u64, kind: CreateKind, memory: u64, now: UnixMs) -> Choice {
        let request = PlaceRequest {
            kind,
            request: size(memory),
            operation: operation(n),
            tenant: tenant(),
            arrival: now,
            not_after: now.plus(60_000),
            meanings: Vec::new(),
            constraints: PlacementConstraints::default(),
            workload: b"{}".to_vec(),
        };
        let create = Arc::new(Create::new(request, now).unwrap());
        let domain = DomainId::default_domain();
        Order {
            dispatch: n,
            grant: AdmissionGrant::first(operation(n), tenant(), now.plus(60_000), domain),
            create,
            tried: BTreeSet::new(),
            summary: AttemptSummary::default(),
            nodes: self.nodes.clone(),
            pressure: self.pressure,
            calm: self.pressure == Pressure::Low,
            settings: self.settings,
            scheduler: SchedulerInstanceId::from_uuid(Uuid::from_bytes([3; 16])),
        }
        .choose(&self.board, &self.claims, &self.takes, now)
    }

    /// The node the create `n` of 16 memory is sent to.
    fn sent(&self, n: u64, kind: CreateKind, now: UnixMs) -> String {
        let choice = self.choose(n, kind, 16, now);
        name_of(&choice).unwrap_or_else(|| panic!("not sent: {choice:?}"))
    }
}

fn name_of(choice: &Choice) -> Option<String> {
    match &choice.told {
        DispatchResult::Sending { node, .. } => Some(node.node_id.to_string()),
        _ => None,
    }
}

fn why(choice: &Choice) -> &Unsent {
    match &choice.told {
        DispatchResult::Unsent { why, .. } => {
            assert!(choice.then.is_none(), "{choice:?}");
            why
        }
        told => panic!("something was sent: {told:?}"),
    }
}

#[test]
fn stock_moves_no_create_but_the_one_that_builds_it() {
    let bare = || [node("node-tight", 96), node("node-wide", 224)];
    let [tight, wide] = bare();
    let held = [(of(tenant(), "k1"), 3, 0)];
    let stocked = [
        [with_stock(tight.clone(), &held), wide.clone()],
        [tight, with_stock(wide, &held)],
    ];
    let expected = |kind: &CreateKind| {
        (0..20)
            .map(|n| Rig::new(bare()).sent(n, kind.clone(), NOW))
            .collect::<Vec<_>>()
    };
    for kind in [PLAIN, takes("k1")] {
        let expected = expected(&kind);
        for nodes in &stocked {
            let rig = || Rig::new(nodes.clone());
            let sent: Vec<String> = (0..20).map(|n| rig().sent(n, kind.clone(), NOW)).collect();
            assert_eq!(sent, expected);
        }
    }
    // A build goes where its key is short.
    let [on_tight, on_wide] = stocked;
    for n in 0..20 {
        assert_eq!(
            Rig::new(on_tight.clone()).sent(n, builds("k1"), NOW),
            "node-wide"
        );
        assert_eq!(
            Rig::new(on_wide.clone()).sent(n, builds("k1"), NOW),
            "node-tight"
        );
    }
}

#[test]
fn a_build_goes_to_the_calm_node_with_the_least_of_its_key() {
    let k1 = || of(tenant(), "k1");
    let cell = |a: &[(StockKey, u64, u64)], b: &[(StockKey, u64, u64)], c: NodeSnapshot| {
        Rig::new([
            with_stock(node("node-a", 192), a),
            with_stock(node("node-b", 192), b),
            c,
        ])
    };
    let c = |held: &[(StockKey, u64, u64)]| with_stock(node("node-c", 192), held);
    let (three, one) = ([(k1(), 3, 0)], [(k1(), 1, 0)]);
    assert_eq!(
        cell(&three, &one, c(&[])).sent(1, builds("k1"), NOW),
        "node-c"
    );
    // What is being built counts.
    let building = [(k1(), 0, 2)];
    assert_eq!(
        cell(&three, &one, c(&building)).sent(1, builds("k1"), NOW),
        "node-b"
    );
    // Another tenant's stock of the same key does not.
    let theirs = [(of(testkit::tenant(1), "k1"), 9, 0)];
    assert_eq!(
        cell(&three, &one, c(&theirs)).sent(1, builds("k1"), NOW),
        "node-c"
    );
    // A calm node comes before a pressed one, whatever each holds.
    let pressed = NodeSnapshot {
        pressure: PressureLevel::Elevated,
        ..c(&[])
    };
    let five = [(k1(), 5, 0)];
    let sent = cell(&five, &five, pressed).sent(1, builds("k1"), NOW);
    assert_ne!(sent, "node-c");
}

#[test]
fn builds_of_each_key_spread_on_their_own_and_are_forgotten_after_a_beat() {
    let rig = Rig::new(["node-a", "node-b", "node-c"].map(|name| node(name, 192)));
    let mut n = 0;
    let mut round_of = |key: &str| {
        let mut nodes: Vec<String> = (0..3)
            .map(|_| {
                n += 1;
                rig.sent(n, builds(key), NOW)
            })
            .collect();
        nodes.sort();
        nodes
    };
    for key in ["k1", "k2", "k1"] {
        assert_eq!(round_of(key), ["node-a", "node-b", "node-c"], "{key}");
    }

    // The first node of a build is the first again once a report or a beat ended what was sent.
    let rig = Rig::new([node("node-a", 192), node("node-b", 128)]);
    let first = rig.sent(1, builds("k1"), NOW);
    let second = rig.sent(2, builds("k1"), NOW);
    assert_ne!(first, second);
    for node in rig.nodes.iter() {
        for n in 1..=2 {
            rig.claims.release(&node.key, operation(n));
        }
    }
    assert_eq!(rig.sent(1, builds("k1"), NOW.plus(5_001)), first);
}

#[test]
fn a_build_is_direct_while_its_shape_is_calm_and_declined_otherwise() {
    let roomy = || (0..4).map(|n| node(&format!("node-{n}"), 192));
    for count in [1, 4] {
        let mut rig = Rig::new(roomy().take(count));
        assert!(name_of(&rig.choose(1, builds("k1"), 16, NOW)).is_some());
        for pressure in [Pressure::Suspect, Pressure::High] {
            rig.pressure = pressure;
            let held: usize = rig
                .nodes
                .iter()
                .map(|node| rig.claims.count(&node.key))
                .sum();
            assert_eq!(
                *why(&rig.choose(2, builds("k1"), 16, NOW)),
                Unsent::Declined,
                "{count} nodes at {pressure:?}"
            );
            // It holds no room and no place anywhere.
            let after: usize = rig
                .nodes
                .iter()
                .map(|node| rig.claims.count(&node.key))
                .sum();
            assert_eq!(held, after);
        }
    }
    let full = Rig::new((0..4).map(|n| node(&format!("node-{n}"), 8)));
    assert_eq!(
        *why(&full.choose(1, builds("k1"), 16, NOW)),
        Unsent::Declined
    );
    // No node can ever hold it.
    let rig = Rig::new(roomy());
    assert_eq!(
        *why(&rig.choose(1, builds("k1"), 512, NOW)),
        Unsent::Fail(Reason::Unsupported)
    );
    // A tenant's create waits where a build is declined.
    let waits = full.choose(1, PLAIN, 16, NOW);
    assert!(
        matches!(waits.told, DispatchResult::Waiting { .. }),
        "{waits:?}"
    );
}

#[test]
fn a_tripped_node_takes_one_trial_a_second_and_a_create_waits_for_it() {
    let rig = Rig::new([node("node-a", 192)]);
    let at = testkit::key("node-a", 1);
    for _ in 0..2 {
        rig.board.weigh(&at, Answer::NoAnswer, &[], 0, NOW);
    }
    let trial = |n, now| {
        let choice = rig.choose(n, PLAIN, 16, now);
        match choice.told {
            DispatchResult::Sending { trial, .. } => Some(trial),
            DispatchResult::Unsent { why, .. } => {
                assert_eq!(why, Unsent::Requeue(Requeue::Trial));
                None
            }
            told => panic!("{told:?}"),
        }
    };
    assert_eq!(trial(1, NOW), Some(true));
    assert_eq!(trial(2, NOW), None);
    // The trial ended and told nothing: the next is due a second after it was taken.
    rig.board.end_trial(&at, NOW.plus(10));
    assert_eq!(trial(2, NOW.plus(999)), None);
    assert_eq!(trial(2, NOW.plus(1_000)), Some(true));
    // It served: the node is open to all.
    rig.board
        .weigh(&at, Answer::Accepted, &[], 0, NOW.plus(1_020));
    rig.board.end_trial(&at, NOW.plus(1_020));
    assert_eq!(trial(3, NOW.plus(1_021)), Some(false));
    assert_eq!(trial(4, NOW.plus(1_021)), Some(false));
}

#[test]
fn a_choice_taken_back_leaves_its_room_and_its_trial_free() {
    let rig = Rig::new([node("node-a", 192)]);
    let at = testkit::key("node-a", 1);
    for _ in 0..2 {
        rig.board.weigh(&at, Answer::NoAnswer, &[], 0, NOW);
    }
    let choice = rig.choose(1, PLAIN, 16, NOW);
    assert_eq!(rig.claims.count(&at), 1);
    let told = choice.withdraw(Requeue::NoRoom, &rig.claims);
    assert_eq!(rig.claims.count(&at), 0);
    let DispatchResult::Unsent { why, trials, .. } = told else {
        panic!("{told:?}");
    };
    assert_eq!(why, Unsent::Requeue(Requeue::NoRoom));
    assert_eq!(trials, [at]);
}
