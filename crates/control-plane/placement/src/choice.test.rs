#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_identity::{ArtifactId, NodeTag, TenantId};
use agentrun_scheduling::{
    Answer, DomainId, Holding, HoldingFlags, HostMemory, MountDemand, MountProvider, NodeSnapshot,
    NodeTraits, PlacementConstraints, PressureLevel, Refusal, ResourceVector, StockKey, Subject,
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
        self.ask(n, kind, size(memory), PlacementConstraints::default(), now)
    }

    /// What the create `n` that asks for `request` under `constraints` comes to at `now`.
    fn ask(
        &self,
        n: u64,
        kind: CreateKind,
        request: ResourceVector,
        constraints: PlacementConstraints,
        now: UnixMs,
    ) -> Choice {
        let request = PlaceRequest {
            kind,
            request,
            operation: operation(n),
            tenant: tenant(),
            arrival: now,
            not_after: now.plus(60_000),
            queue_until: UnixMs(u64::MAX),
            meanings: Vec::new(),
            constraints,
            workload: b"{}".to_vec(),
        };
        let create = Arc::new(Create::new(request, now).unwrap());
        let domain = DomainId::default_domain();
        Order {
            dispatch: n,
            grant: AdmissionGrant::first(operation(n), tenant(), now.plus(60_000), domain),
            create,
            tried: BTreeSet::new(),
            busy: BTreeMap::new(),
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

/// The create ends; the round goes on, and nothing is held for what was not sent.
#[test]
fn a_create_that_cannot_be_put_on_the_wire_ends_alone() {
    let unheard = || vec!["unheard-of".to_owned()];
    let offers = |traits: &mut NodeTraits| traits.memory_backends = unheard();
    let rig = Rig::new([with_traits(node("node-a", 192), offers)]);
    let constraints = PlacementConstraints {
        memory_backends: unheard(),
        ..PlacementConstraints::default()
    };
    let failed = PLACEMENT_METRICS.dispatch_errors_total.get(());
    let choice = rig.ask(1, PLAIN, size(16), constraints, NOW);
    let internal = Reason::Unplaced(Unplaced::Internal);
    assert_eq!(*why(&choice), Unsent::Fail(internal));
    assert!(PLACEMENT_METRICS.dispatch_errors_total.get(()) > failed);
    assert_eq!(rig.claims.count(&testkit::key("node-a", 1)), 0);
    assert_eq!(rig.sent(2, PLAIN, NOW), "node-a");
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
    let first = trial(1, NOW).flatten().expect("the node's trial");
    assert_eq!(trial(2, NOW), None);
    // The trial ended and told nothing: the next is due a second after it was taken.
    rig.board.end_trial(&first, NOW.plus(10));
    assert_eq!(trial(2, NOW.plus(999)), None);
    let second = trial(2, NOW.plus(1_000)).flatten().expect("the next one");
    // It served: the node is open to all.
    rig.board
        .weigh(&at, Answer::Accepted, &[], 0, NOW.plus(1_020));
    rig.board.end_trial(&second, NOW.plus(1_020));
    assert_eq!(trial(3, NOW.plus(1_021)), Some(None));
    assert_eq!(trial(4, NOW.plus(1_021)), Some(None));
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
    assert_eq!(
        trials,
        [Trial {
            node: at,
            taken_at: NOW
        }]
    );
}

/// The node each of 16 creates goes to: one name, whatever the order the tie gives.
fn all_to(rig: &Rig, constraints: &PlacementConstraints) -> String {
    let to: BTreeSet<String> = (0..16)
        .map(|n| {
            let choice = rig.ask(n, PLAIN, size(16), constraints.clone(), NOW);
            let name = name_of(&choice).unwrap_or_else(|| panic!("not sent: {choice:?}"));
            choice.withdraw(Requeue::NoRoom, &rig.claims);
            name
        })
        .collect();
    assert_eq!(to.len(), 1, "{to:?}");
    to.into_iter().next().unwrap()
}

fn with_traits(mut node: NodeSnapshot, change: impl FnOnce(&mut NodeTraits)) -> NodeSnapshot {
    change(Arc::make_mut(&mut node.traits));
    node
}

/// `node`, which stated that it holds `templates`, each realized or only registered.
fn holding(mut node: NodeSnapshot, templates: &[(&str, bool)]) -> NodeSnapshot {
    let held = templates.iter().map(|(name, realized)| {
        let flags = HoldingFlags {
            head: true,
            encoded: *realized,
            realized: *realized,
            ..HoldingFlags::default()
        };
        (Arc::from(*name), Holding { flags, hash: 1 })
    });
    node.holdings = Some(held.collect());
    node
}

fn checkpoint(n: u8) -> ArtifactId {
    ArtifactId::parse(&format!(
        "art1-abcd1234-0190f5a87c3e7d4a9b2c0000000000{n:02}"
    ))
    .unwrap()
}

fn holding_image(mut node: NodeSnapshot, image: &ArtifactId, mapped: bool) -> NodeSnapshot {
    node.images = Arc::new([(*image, mapped)].into());
    node
}

fn restoring(image: &ArtifactId) -> PlacementConstraints {
    PlacementConstraints {
        memory_image: Some(*image),
        ..PlacementConstraints::default()
    }
}

/// What a node presents decides whether a create may go there, however full the node that
/// presents it is.
#[test]
fn a_create_goes_to_the_one_node_that_presents_what_it_needs() {
    let of = PlacementConstraints::default;
    let cases: [(&str, NodeSnapshot, PlacementConstraints); 6] = [
        (
            "a capability",
            with_traits(node("fits", 24), |traits| {
                traits.capabilities = vec!["net.native-ipv6".to_owned()];
            }),
            PlacementConstraints {
                required_capabilities: vec!["net.native-ipv6".to_owned()],
                ..of()
            },
        ),
        (
            "a CPU template",
            with_traits(node("fits", 24), |traits| {
                traits.cpu_templates = vec!["cpu-a".to_owned()];
            }),
            PlacementConstraints {
                cpu_template: Some("cpu-a".to_owned()),
                ..of()
            },
        ),
        (
            "an origin",
            with_traits(node("fits", 24), |traits| {
                traits.origins = vec!["s3-main".to_owned()];
            }),
            PlacementConstraints {
                origin: Some("s3-main".to_owned()),
                ..of()
            },
        ),
        (
            "the node itself",
            node("fits", 24),
            PlacementConstraints {
                pinned_node: Some(testkit::key("fits", 1).node_id),
                ..of()
            },
        ),
        (
            "a template",
            holding(node("fits", 24), &[("tenant01/base@1", true)]),
            PlacementConstraints {
                template: Some("tenant01/base@1".parse().unwrap()),
                ..of()
            },
        ),
        (
            "a mount provider",
            with_traits(node("fits", 24), |traits| {
                traits.mounts = vec![MountProvider {
                    name: "fuse".to_owned(),
                    max_mounts: 4,
                    withdrawn: false,
                }];
            }),
            PlacementConstraints {
                mounts: vec![MountDemand {
                    provider: "fuse".to_owned(),
                    count: 2,
                }],
                ..of()
            },
        ),
    ];
    for (what, fits, constraints) in cases {
        let lacks = with_traits(
            holding(node("lacks", 256), &[("tenant01/other@1", true)]),
            |traits| traits.cpu_templates = vec!["cpu-b".to_owned()],
        );
        let rig = Rig::new([fits, lacks.clone()]);
        assert_eq!(all_to(&rig, &constraints), "fits", "{what}");
        let pinned = constraints.pinned_node.is_some();
        let alone = Rig::new([lacks]).ask(1, PLAIN, size(16), constraints, NOW);
        // A create that names its node waits for it: a node that is not in view may register
        // again, and no other node says anything of whether it can take the create.
        let ends = if pinned {
            Unsent::Requeue(Requeue::NoRoom)
        } else {
            Unsent::Fail(Reason::Unsupported)
        };
        assert_eq!(why(&alone), &ends, "{what}");
    }
}

#[test]
fn a_create_waits_for_a_mount_provider_whose_server_is_away() {
    let served = |withdrawn| {
        with_traits(node("serves", 256), |traits| {
            traits.mounts = vec![MountProvider {
                name: "fuse".to_owned(),
                max_mounts: 4,
                withdrawn,
            }];
        })
    };
    let mounts = || PlacementConstraints {
        mounts: vec![MountDemand {
            provider: "fuse".to_owned(),
            count: 1,
        }],
        ..PlacementConstraints::default()
    };
    let away = Rig::new([served(true), node("lacks", 256)]);
    let asked = away.ask(1, PLAIN, size(16), mounts(), NOW);
    assert_eq!(why(&asked), &Unsent::Requeue(Requeue::NoRoom));
    let back = Rig::new([served(false), node("lacks", 256)]);
    assert_eq!(all_to(&back, &mounts()), "serves");
}

/// A node that stated no holdings may hold the template: it is asked where no holder has room.
#[test]
fn a_node_that_stated_no_holdings_is_still_a_candidate_for_a_template() {
    let base = PlacementConstraints {
        template: Some("tenant01/base@1".parse().unwrap()),
        ..PlacementConstraints::default()
    };
    let other = holding(node("other", 256), &[("tenant01/other@1", true)]);
    let silent = node("silent", 256);
    let holder = |free| holding(node("holder", free), &[("tenant01/base@1", true)]);
    let rig = Rig::new([other.clone(), silent.clone(), holder(128)]);
    assert_eq!(all_to(&rig, &base), "holder");
    let rig = Rig::new([other, silent, holder(8)]);
    assert_eq!(all_to(&rig, &base), "silent");
}

/// Everything a node is ranked by decides between two nodes of a cell, and closes neither: the
/// worse one takes the create where it is alone.
#[test]
fn what_ranks_a_node_behind_never_closes_it() {
    let (mine, other) = (checkpoint(5), checkpoint(6));
    let realized = |name, free| holding(node(name, free), &[("art1", true)]);
    let pressed = |level| {
        let mut pressed = node("worse", 128);
        pressed.pressure = level;
        pressed
    };
    let unserved = || {
        let mut unserved = node("worse", 128);
        unserved.traffic_degraded = true;
        unserved
    };
    let critical = || {
        let mut critical = node("better", 200);
        critical.pressure = PressureLevel::Critical;
        critical
    };
    let host = |name, used_mib| {
        let mut host = node(name, 121);
        host.host_memory = Some(HostMemory {
            total_mib: 1_024,
            used_mib,
        });
        host
    };
    let cases: [(&str, NodeSnapshot, NodeSnapshot, PlacementConstraints); 9] = [
        // Between the fill levels the fuller node is the better one, so each `worse` here would
        // win by its room alone.
        (
            "host pressure",
            node("better", 200),
            pressed(PressureLevel::Elevated),
            PlacementConstraints::default(),
        ),
        (
            "unserved traffic, against a critical node",
            critical(),
            unserved(),
            PlacementConstraints::default(),
        ),
        (
            "an image that is mapped, against one decoded",
            holding_image(node("better", 200), &mine, true),
            holding_image(node("worse", 128), &mine, false),
            restoring(&mine),
        ),
        (
            "an image that is held, against another one",
            holding_image(node("better", 200), &mine, false),
            holding_image(node("worse", 128), &other, true),
            restoring(&mine),
        ),
        (
            "a create that names no image goes by room",
            node("better", 128),
            holding_image(node("worse", 200), &other, true),
            PlacementConstraints::default(),
        ),
        (
            "a held image counts no more past the ceiling",
            node("better", 128),
            holding_image(node("worse", 40), &mine, true),
            restoring(&mine),
        ),
        (
            "nor does a template",
            node("better", 128),
            realized("worse", 40),
            PlacementConstraints::default(),
        ),
        (
            "the memory in use on the host",
            host("better", 100),
            host("worse", 1_000),
            PlacementConstraints::default(),
        ),
        (
            "past the high level the emptier node",
            node("better", 24),
            node("worse", 18),
            PlacementConstraints::default(),
        ),
    ];
    for (what, better, worse, constraints) in cases {
        let rig = Rig::new([better, worse.clone()]);
        assert_eq!(all_to(&rig, &constraints), "better", "{what}");
        assert_eq!(all_to(&Rig::new([worse]), &constraints), "worse", "{what}");
    }
}

/// The busiest resource a create names says how full a node is, whichever that is.
#[test]
fn the_busiest_resource_says_how_full_a_node_is() {
    let all = ResourceVector::of(&[("memory", 256), ("vcpu", 64_000), ("sandbox", 100)]).unwrap();
    let left = |name: &str, memory: u64, vcpu: u64| NodeSnapshot {
        free: ResourceVector::of(&[("memory", memory), ("vcpu", vcpu), ("sandbox", 100)]).unwrap(),
        allocatable: all.clone(),
        ..node(name, 0)
    };
    let mut rig = Rig::new([
        left("memory-bound", 90, 60_000),
        left("cpu-bound", 240, 16_000),
        left("balanced", 128, 32_000),
    ]);
    let ask = ResourceVector::of(&[("memory", 16), ("vcpu", 4_000), ("sandbox", 1)]).unwrap();
    let mut order = Vec::new();
    while !rig.nodes.is_empty() {
        let choice = rig.ask(1, PLAIN, ask.clone(), PlacementConstraints::default(), NOW);
        let first = name_of(&choice).unwrap();
        choice.withdraw(Requeue::NoRoom, &rig.claims);
        let rest = rig
            .nodes
            .iter()
            .filter(|node| node.key.node_id.as_str() != first);
        rig.nodes = rest.cloned().collect();
        order.push(first);
    }
    // 81 % of the vCPUs, 71 % of the memory, 56 % of both.
    assert_eq!(order, ["cpu-bound", "memory-bound", "balanced"]);
}

/// What was just sent to a node counts as its use before its report says so.
#[test]
fn a_create_under_way_changes_which_node_is_the_fuller() {
    let rig = Rig::new([node("node-a", 128), node("node-b", 120)]);
    assert_eq!(all_to(&rig, &PlacementConstraints::default()), "node-b");
    rig.claims.claim(
        &testkit::key("node-a", 1),
        operation(90),
        Arc::new(size(24)),
        None,
        NOW,
    );
    assert_eq!(all_to(&rig, &PlacementConstraints::default()), "node-a");
}

/// A node that refused a create for something it carries is asked for nothing else that carries
/// it, and for everything that does not.
#[test]
fn a_node_that_refused_a_subject_is_spared_its_like() {
    let mut refused = node("node-a", 128);
    Arc::make_mut(&mut refused.refusals).remember(
        &Refusal {
            code: agentrun_scheduling::RejectionCode::NodeInfeasible,
            subject: Some(Subject::Template("tenant01/base@1".to_owned())),
            holdings_revision: 0,
        },
        &agentrun_scheduling::RefusalQuery {
            shape: agentrun_scheduling::shape_digest(
                &size(16),
                &[],
                &PlacementConstraints::default(),
            ),
            workload: agentrun_scheduling::workload_digest(b"{}"),
            subjects: &[],
            holds_image: false,
        },
        agentrun_scheduling::NodeRevisions {
            incarnation: refused.key.incarnation,
            capacity_revision: refused.capacity_revision,
            holdings_revision: 0,
        },
        NOW,
    );
    let rig = Rig::new([refused, node("node-b", 200)]);
    let naming = |template: &str| PlacementConstraints {
        template: Some(template.parse().unwrap()),
        ..PlacementConstraints::default()
    };
    assert_eq!(all_to(&rig, &naming("tenant01/base@1")), "node-b");
    assert_eq!(all_to(&rig, &naming("tenant01/python@1")), "node-a");
}

/// A fault ranks a node behind for a while and closes it for nobody; one an origin is to blame
/// for counts only for the creates that read it.
#[test]
fn a_fault_ranks_behind_and_an_origin_s_only_for_its_readers() {
    let reads = |name, free| {
        with_traits(node(name, free), |traits| {
            traits.origins = vec!["origin-a".to_owned()];
        })
    };
    let rig = Rig::new([reads("node-a", 128), reads("node-b", 200)]);
    let at = testkit::key("node-a", 1);
    let from_origin = PlacementConstraints {
        origin: Some("origin-a".to_owned()),
        ..PlacementConstraints::default()
    };
    let origin = Subject::Origin("origin-a".to_owned());
    let busy = Answer::Rejected {
        code: agentrun_scheduling::RejectionCode::NodeBusy,
        subject: Some(&origin),
        retry_after_ms: 0,
    };
    let subjects = std::slice::from_ref(&origin);
    rig.board.weigh(&at, busy, subjects, 0, NOW);
    assert_eq!(all_to(&rig, &from_origin), "node-b");
    assert_eq!(all_to(&rig, &PlacementConstraints::default()), "node-a");

    let faulted = Rig::new([node("node-a", 128), node("node-b", 200)]);
    faulted.board.weigh(&at, Answer::NoAnswer, &[], 0, NOW);
    assert_eq!(all_to(&faulted, &PlacementConstraints::default()), "node-b");
    let alone = Rig {
        nodes: [Arc::new(node("node-a", 128))].into_iter().collect(),
        ..faulted
    };
    assert_eq!(all_to(&alone, &PlacementConstraints::default()), "node-a");
}

/// Mounts are counted: the last places of a provider are given, and none past them.
#[test]
fn a_create_with_mounts_goes_where_their_provider_has_places_left() {
    let mounting = |name, held| {
        let mut node = with_traits(node(name, 200), |traits| {
            traits.mounts = vec![MountProvider {
                name: "fuse".to_owned(),
                max_mounts: 4,
                withdrawn: false,
            }];
        });
        node.mounts_held = vec![held];
        node
    };
    let two = PlacementConstraints {
        mounts: vec![MountDemand {
            provider: "fuse".to_owned(),
            count: 2,
        }],
        ..PlacementConstraints::default()
    };
    let rig = Rig::new([
        node("none", 128),
        mounting("two-left", 2),
        mounting("one-left", 3),
    ]);
    assert_eq!(all_to(&rig, &two), "two-left");
    // Its places may come back: the create waits for them.
    let mut rig = Rig::new([node("none", 128), mounting("one-left", 3)]);
    rig.settings.offers_enabled = false;
    let choice = rig.ask(1, PLAIN, size(16), two, NOW);
    assert_eq!(why(&choice), &Unsent::Requeue(Requeue::NoRoom));
}

/// The levels say which node of an emptier, a half full and a nearly full one is filled first,
/// and close none.
#[test]
fn the_fill_levels_rank_and_never_refuse() {
    // Used to 6, 50 and 94 % once the create is placed.
    let cell = || [node("empty", 256), node("half", 144), node("near-full", 32)];
    for ((low, high), first) in [
        ((100, 100), "empty"),
        ((20, 90), "empty"),
        ((5, 90), "half"),
        ((0, 100), "near-full"),
        ((0, 50), "half"),
    ] {
        let mut rig = Rig::new(cell());
        rig.settings.fill_low_percent = low;
        rig.settings.fill_high_percent = high;
        let none = PlacementConstraints::default();
        assert_eq!(all_to(&rig, &none), first, "{low}, {high}");
        // The other nodes are past a level, and each takes the create alone.
        for alone in cell() {
            let name = alone.key.node_id.to_string();
            rig.nodes = [Arc::new(alone)].into_iter().collect();
            assert_eq!(all_to(&rig, &none), name, "{low}, {high}");
        }
        // The state of a node's traffic leads its fill.
        let unserved = cell().map(|mut node| {
            node.traffic_degraded = node.key.node_id.as_str() == first;
            Arc::new(node)
        });
        rig.nodes = unserved.into_iter().collect();
        assert_ne!(all_to(&rig, &none), first, "{low}, {high}");
    }
}
