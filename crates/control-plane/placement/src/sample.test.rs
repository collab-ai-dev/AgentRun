use std::sync::Arc;

use agentrun_identity::{NodeTag, OperationId, TenantId, Uuid};
use agentrun_scheduling::{
    Answer, Candidate, DomainId, FaultBand, Holding, HoldingFlags, PlacementConstraints, Pressure,
    Refusal, RefusalMemory, RefusalQuery, RejectionCode, ResourceMeaning, ResourceName,
    SAMPLE_IMMEDIATE, ShapeDigest, Signals, StockKey, Unplaced, WarmKeyText, WorkloadDigest, reach,
};

use super::*;
use crate::acquisition::Acquisition;
use crate::testkit::{key, open_view};

fn operation(n: u64) -> OperationId {
    let mut bytes = [0u8; 16];
    bytes[..8].copy_from_slice(&n.to_be_bytes());
    OperationId::from_uuid(Uuid::from_bytes(bytes))
}

fn memory(quantity: u64) -> ResourceVector {
    ResourceVector::of(&[("memory", quantity)]).unwrap()
}

fn place_of(node: &NodeKey) -> usize {
    node.node_id.as_str()[5..].parse().unwrap()
}

/// A cell of nodes `node-0000`.. of one kind, each of 256 memory, and one create of 64.
struct Fixture {
    nodes: Vec<NodeSnapshot>,
    board: FaultBoard,
    claims: InFlightClaims,
    settings: PlacementSettings,
    domain: DomainId,
    request: ResourceVector,
    meanings: Vec<ResourceMeaning>,
    constraints: PlacementConstraints,
    template: Option<String>,
    stock: Option<StockKey>,
    tried: BTreeSet<NodeKey>,
    pressure: Pressure,
    /// The vCPUs asked for: more than 32 are a large create.
    vcpus: u32,
    look: u64,
}

impl Fixture {
    /// `count` nodes with `free` of their memory left.
    fn new(count: usize, free: u64) -> Self {
        let traits = Arc::new(NodeTraits::default());
        let nodes = (0..count)
            .map(|index| NodeSnapshot {
                free: memory(free),
                ..NodeSnapshot::open(
                    key(&format!("node-{index:04}"), 1),
                    NodeTag::from_value(1).unwrap(),
                    Arc::clone(&traits),
                    memory(256),
                )
            })
            .collect();
        Fixture {
            nodes,
            board: FaultBoard::new(),
            claims: InFlightClaims::new(),
            settings: PlacementSettings::default(),
            domain: DomainId::default_domain(),
            request: memory(64),
            meanings: Vec::new(),
            constraints: PlacementConstraints::default(),
            template: None,
            stock: None,
            tried: BTreeSet::new(),
            pressure: Pressure::Low,
            vcpus: 1,
            look: 1,
        }
    }

    /// Has the nodes of `places` be of a kind that `traits` tells.
    fn of_kind(&mut self, places: impl Iterator<Item = usize>, traits: NodeTraits) {
        let traits = Arc::new(traits);
        for place in places {
            self.nodes[place].traits = Arc::clone(&traits);
        }
    }

    /// Has the node at `place` hold `template` realized.
    fn hold(&mut self, place: usize, template: &str) {
        let held = Holding {
            flags: HoldingFlags {
                realized: true,
                ..HoldingFlags::default()
            },
            hash: 1,
        };
        self.nodes[place].holdings = Some([(Arc::from(template), held)].into_iter().collect());
    }

    fn list(&self) -> NodeList {
        self.nodes.iter().cloned().map(Arc::new).collect()
    }

    fn demand(&self, op: u64) -> CreateDemand<'_> {
        CreateDemand {
            operation: operation(op),
            domain: &self.domain,
            request: &self.request,
            meanings: &self.meanings,
            constraints: &self.constraints,
            template_key: self.template.as_deref(),
            refusal: RefusalQuery {
                shape: ShapeDigest([0; 16]),
                workload: WorkloadDigest([0; 16]),
                subjects: &[],
                holds_image: false,
            },
            stock_key: self.stock.as_ref(),
        }
    }

    fn run_on(&self, list: &NodeList, op: u64) -> Sample {
        let probe = Probe {
            look: self.look,
            demand: self.demand(op),
            tried: &self.tried,
            carried: &[],
            taken: None,
        };
        let lookup = Lookup {
            board: &self.board,
            claims: &self.claims,
            settings: &self.settings,
            now: UnixMs(1),
        };
        let reach = reach(self.pressure, self.vcpus, 64, &self.settings);
        sample(list, &probe, &lookup, reach, AttemptSummary::default())
    }

    fn run(&self, op: u64) -> Sample {
        self.run_on(&self.list(), op)
    }

    fn census(&self, op: u64) -> Census {
        census(&self.list(), &self.demand(op), self.nodes.len(), 0)
    }

    /// The census of every node, whatever the list's length.
    fn counted_whole(&self) -> Count {
        let (list, demand) = (self.list(), self.demand(0));
        let ask = list.ask(&self.request);
        Count::of(0..list.len(), &list, &ask, &mut Verdicts::new(&demand))
    }
}

/// The nodes that could host the create now and those that could ever, best first.
fn candidates(sample: &Sample) -> (Vec<usize>, Vec<usize>) {
    let Selection::Candidates {
        immediate,
        feasible,
    } = &sample.selection
    else {
        panic!("no candidates: {:?}", sample.selection);
    };
    let places = |of: &[Candidate]| of.iter().map(|one| place_of(one.node())).collect();
    (places(immediate), places(feasible))
}

fn immediate(sample: &Sample) -> Vec<usize> {
    candidates(sample).0
}

#[test]
fn a_small_list_is_ranked_whole() {
    let sample = Fixture::new(10, 256).run(1);
    assert_eq!((sample.looked, sample.end), (10, WalkEnd::Whole));
    let (immediate, feasible) = candidates(&sample);
    assert_eq!((immediate.len(), feasible.len()), (8, 8));
}

#[test]
fn a_roomy_cell_is_answered_from_a_sample_whatever_its_size() {
    for count in [40, 500, 5_000] {
        let fixture = Fixture::new(count, 256);
        let sample = fixture.run(1);
        assert_eq!((sample.looked, sample.end), (4, WalkEnd::Found), "{count}");
        assert_eq!(immediate(&sample).len(), SAMPLE_IMMEDIATE);
        // One operation walks one way.
        assert_eq!(fixture.run(1), sample);
    }
}

#[test]
fn a_create_that_leaves_tickets_does_not_read_a_full_cell_whole() {
    let mut fixture = Fixture::new(5_000, 0);
    let census = fixture.census(2);
    assert_eq!((census.fit_slots, census.feasible), (0, 5_000));
    assert!(Signals::of(&census, 0).danger());
    fixture.pressure = Pressure::High;
    let sample = fixture.run(2);
    let within = agentrun_scheduling::TICKETS_WITHIN;
    assert_eq!((sample.looked, sample.end), (within, WalkEnd::Found));
    let (now, ever) = candidates(&sample);
    assert_eq!((now.len(), ever.len()), (0, 8));
    // Of the nodes looked at, the few with room are the first a ticket goes to.
    for place in (0..5_000).step_by(16) {
        fixture.nodes[place].free = memory(64);
    }
    let roomy = immediate(&fixture.run(2));
    assert!(!roomy.is_empty() && roomy.iter().all(|place| place % 16 == 0));
    for place in (0..5_000).step_by(16) {
        fixture.nodes[place].free = memory(0);
    }
    // Without tickets only room helps it: whether there is any is worth every node.
    fixture.settings.offers_enabled = false;
    let sample = fixture.run(2);
    assert_eq!((sample.looked, sample.end), (5_000, WalkEnd::Exhausted));
}

/// Room on half of a large cell is found among its first nodes, whichever create asks.
#[test]
fn room_on_every_other_node_is_found_among_a_few() {
    let mut fixture = Fixture::new(5_000, 256);
    for place in (0..5_000).step_by(2) {
        fixture.nodes[place].free = memory(0);
    }
    let list = fixture.list();
    for op in 0..1_000 {
        let sample = fixture.run_on(&list, op);
        assert_eq!(sample.end, WalkEnd::Found);
        assert!(sample.looked <= 40, "{op}: {}", sample.looked);
        assert_eq!(immediate(&sample).len(), SAMPLE_IMMEDIATE);
    }
}

#[test]
fn a_large_create_looks_for_room_and_leaves_tickets_where_a_few_nodes_have_none() {
    let mut fixture = Fixture::new(5_000, 0);
    fixture.settings.large_above_memory_mib = 32;
    let sample = fixture.run(3);
    assert_eq!(sample.end, WalkEnd::Found);
    assert!((256..300).contains(&sample.looked), "{}", sample.looked);
    assert_eq!(candidates(&sample).0.len(), 0);
}

#[test]
fn where_room_is_scarce_the_one_node_that_has_it_is_found() {
    let mut fixture = Fixture::new(500, 0);
    fixture.nodes[100].free = memory(64);
    for op in 0..20 {
        let sample = fixture.run(op);
        assert_eq!((sample.looked, sample.end), (500, WalkEnd::Exhausted));
        assert_eq!(immediate(&sample), [100]);
    }
}

#[test]
fn a_rare_capability_is_found_and_its_lack_told_after_every_node() {
    let mut fixture = Fixture::new(500, 256);
    let capable = NodeTraits {
        capabilities: vec!["net.native-ipv6".to_owned()],
        ..NodeTraits::default()
    };
    fixture.constraints.required_capabilities = capable.capabilities.clone();
    let sample = fixture.run(1);
    assert_eq!((sample.looked, sample.end), (500, WalkEnd::Exhausted));
    assert_eq!(sample.selection, Selection::Unsupported);
    fixture.of_kind([7, 250, 499].into_iter(), capable);
    let sample = fixture.run(1);
    assert_eq!((sample.looked, sample.end), (500, WalkEnd::Exhausted));
    let found: BTreeSet<usize> = immediate(&sample).into_iter().collect();
    assert_eq!(found, [7, 250, 499].into());
}

#[test]
fn a_create_of_a_template_goes_to_a_holder_of_a_large_cell() {
    let mut fixture = Fixture::new(1_000, 256);
    fixture.template = Some("base".to_owned());
    let holders: BTreeSet<usize> = (0..10).map(|n| n * 97 + 3).collect();
    for holder in &holders {
        fixture.hold(*holder, "base");
    }
    let list = fixture.list();
    for op in 0..100 {
        let sample = fixture.run_on(&list, op);
        let ranked = immediate(&sample);
        assert!(holders.contains(&ranked[0]), "{op}: {ranked:?}");
        // Four holders with room, then four nodes of any kind.
        assert!(sample.looked <= 9, "{op}: {}", sample.looked);
    }
    fixture.template = None;
    let by_chance = (0..100)
        .filter(|op| holders.contains(&immediate(&fixture.run_on(&list, *op))[0]))
        .count();
    assert!(by_chance < 20, "{by_chance}");
}

#[test]
fn the_walk_goes_on_past_the_holders_and_looks_at_none_twice() {
    let mut fixture = Fixture::new(500, 256);
    fixture.template = Some("base".to_owned());
    fixture.hold(20, "base");
    fixture.hold(40, "base");
    let ranked = immediate(&fixture.run(1));
    assert_eq!(ranked.len(), 6);
    assert_eq!(
        ranked[..2].iter().copied().collect::<BTreeSet<_>>(),
        [20, 40].into()
    );
    // Holders past the ceiling lead no more.
    for holder in [20, 40] {
        fixture.nodes[holder].free = memory(66);
    }
    fixture.settings.fill_low_percent = 10;
    for op in 0..20 {
        let first = immediate(&fixture.run(op))[0];
        assert!(first != 20 && first != 40, "{op}: {first}");
    }
    // In a cell read whole each node is counted once, the holders too.
    for node in &mut fixture.nodes {
        node.free = memory(0);
    }
    let sample = fixture.run(1);
    assert_eq!((sample.looked, sample.end), (500, WalkEnd::Exhausted));
}

#[test]
fn full_holders_do_not_have_a_create_read_all_of_them() {
    let mut fixture = Fixture::new(2_000, 256);
    fixture.template = Some("base".to_owned());
    for holder in 0..1_000 {
        fixture.hold(holder, "base");
        fixture.nodes[holder].free = memory(0);
    }
    let sample = fixture.run(1);
    assert_eq!(sample.end, WalkEnd::Found);
    assert!((256..300).contains(&sample.looked), "{}", sample.looked);
    assert!(immediate(&sample).iter().all(|place| *place >= 1_000));
}

#[test]
fn a_restore_of_a_memory_image_finds_its_holders_in_any_cell() {
    let mut fixture = Fixture::new(500, 256);
    let image =
        agentrun_identity::ArtifactId::parse("art1-abcd1234-0190f5a87c3e7d4a9b2c000000000005")
            .unwrap();
    for (place, mapped) in [(100, true), (300, false)] {
        fixture.nodes[place].images = Arc::new([(image, mapped)].into());
    }
    fixture.constraints.memory_image = Some(image);
    for op in 0..50 {
        let sample = fixture.run(op);
        assert_eq!(immediate(&sample)[..2], [100, 300]);
        assert!(sample.looked <= 40, "{}", sample.looked);
    }
    // Holders with no room send the restore elsewhere.
    for place in [100, 300] {
        fixture.nodes[place].free = memory(0);
    }
    let sample = fixture.run(1);
    assert_eq!(sample.end, WalkEnd::Found);
    assert_eq!(immediate(&sample).len(), 4);
}

#[test]
fn a_restore_goes_to_its_image_before_its_base_and_to_its_base_before_its_template() {
    let mut fixture = Fixture::new(500, 256);
    let image = |n: u8| {
        let text = format!("art1-abcd1234-0190f5a87c3e7d4a9b2c0000000000{n:02x}");
        agentrun_identity::ArtifactId::parse(&text).unwrap()
    };
    fixture.constraints.memory_image = Some(image(1));
    fixture.constraints.memory_base = Some(image(2));
    fixture.template = Some("base".to_owned());
    fixture.nodes[7].images = Arc::new([(image(1), false)].into());
    // One node holds the image and the base: it is looked at once.
    fixture.nodes[9].images = Arc::new([(image(1), false), (image(2), false)].into());
    fixture.nodes[11].images = Arc::new([(image(2), false)].into());
    fixture.hold(13, "base");
    for op in 0..20 {
        let sample = fixture.run(op);
        let ranked = immediate(&sample);
        let found: BTreeSet<usize> = ranked.iter().copied().collect();
        assert_eq!(found.len(), ranked.len(), "none twice");
        assert!(found.is_superset(&[7, 9, 11, 13].into()), "{ranked:?}");
        assert_eq!(sample.looked, 8);
    }
}

#[test]
fn a_sample_applies_every_filter_a_whole_pass_does() {
    let mut fixture = Fixture::new(500, 256);
    let elsewhere = NodeTraits {
        domain: DomainId::parse("elsewhere").unwrap(),
        ..NodeTraits::default()
    };
    fixture.of_kind((0..500).filter(|place| place % 6 == 1), elsewhere);
    let mut refused = RefusalMemory::new();
    refused.remember(
        &Refusal {
            code: RejectionCode::StaticInfeasible,
            subject: None,
            holdings_revision: 0,
        },
        &agentrun_scheduling::RefusalQuery {
            shape: ShapeDigest([0; 16]),
            workload: WorkloadDigest([0; 16]),
            subjects: &[],
            holds_image: false,
        },
        fixture.nodes[0].revisions(),
        UnixMs(0),
    );
    let refused = Arc::new(refused);
    for (place, node) in fixture.nodes.iter_mut().enumerate() {
        match place % 6 {
            0 => node.placeable = false,
            2 => node.refusals = Arc::clone(&refused),
            _ => {}
        }
    }
    let list = fixture.list();
    for op in 0..100 {
        let sample = fixture.run_on(&list, op);
        assert_eq!(sample.end, WalkEnd::Found);
        let (_, ever) = candidates(&sample);
        assert!(ever.iter().all(|place| place % 6 > 2), "{op}: {ever:?}");
    }
}

#[test]
fn a_sample_prefers_a_node_whose_traffic_is_served() {
    let mut fixture = Fixture::new(200, 256);
    for node in fixture.nodes.iter_mut().step_by(2) {
        node.traffic_degraded = true;
    }
    let list = fixture.list();
    // All four of a sample are degraded one time in sixteen.
    let degraded = (0..200)
        .filter(|op| immediate(&fixture.run_on(&list, *op))[0].is_multiple_of(2))
        .count();
    assert!(degraded <= 24, "{degraded}");
}

#[test]
fn a_sample_chooses_a_better_node_than_chance_does() {
    let mut fixture = Fixture::new(1_000, 256);
    // Every create spreads.
    (
        fixture.settings.fill_low_percent,
        fixture.settings.fill_high_percent,
    ) = (99, 100);
    fixture.request = memory(4);
    for (place, node) in fixture.nodes.iter_mut().enumerate() {
        node.free = memory(32 + (place as u64 * 37) % 224);
    }
    let list = fixture.list();
    let of_cell = list.iter().map(|node| node.free.get("memory")).sum::<u64>() / 1_000;
    let of_chosen = (0..300)
        .map(|op| {
            list[immediate(&fixture.run_on(&list, op))[0]]
                .free
                .get("memory")
        })
        .sum::<u64>()
        / 300;
    // The best of four of an even spread stands four fifths up it.
    assert!(of_chosen > of_cell + 40, "{of_chosen} of {of_cell}");
}

/// Has each of `creates` creates choose its node and claim it, with no report between; answers
/// how many nodes they went to.
fn burst(fixture: &Fixture, creates: u64) -> usize {
    let list = fixture.list();
    let request = Arc::new(fixture.request.clone());
    let mut chosen = BTreeSet::new();
    for op in 0..creates {
        let place = immediate(&fixture.run_on(&list, op))[0];
        let node = &list[place].key;
        fixture
            .claims
            .claim(node, operation(op), Arc::clone(&request), None, UnixMs(1));
        chosen.insert(place);
    }
    chosen.len()
}

#[test]
fn a_burst_over_idle_nodes_spreads_with_no_report_between() {
    let mut spreads = Fixture::new(120, 256);
    (
        spreads.settings.fill_low_percent,
        spreads.settings.fill_high_percent,
    ) = (99, 100);
    let nodes = burst(&spreads, 120);
    assert!(nodes >= 90, "{nodes}");
    // By default small creates fill every node to the low level first.
    let mut small = Fixture::new(120, 256);
    small.request = memory(4);
    let nodes = burst(&small, 120);
    assert!(nodes >= 90, "{nodes}");
}

#[test]
fn a_create_sees_what_the_one_before_it_took() {
    let mut fixture = Fixture::new(3, 0);
    for (node, free) in fixture.nodes.iter_mut().zip([100, 90, 0]) {
        node.free = memory(free);
    }
    let first = immediate(&fixture.run(1))[0];
    let node = fixture.nodes[first].key.clone();
    let request = Arc::new(fixture.request.clone());
    fixture
        .claims
        .claim(&node, operation(1), request, None, UnixMs(1));
    assert_eq!(immediate(&fixture.run(2)), [1 - first]);
}

#[test]
fn tried_and_shut_nodes_end_or_hold_the_create() {
    let mut fixture = Fixture::new(3, 256);
    fixture.tried = fixture.nodes.iter().map(|node| node.key.clone()).collect();
    assert_eq!(
        fixture.run(1).selection,
        Selection::Unplaced(Unplaced::NoCapacity)
    );
    // Trip one node with its trial out: the create waits for it.
    let shut = fixture.nodes[0].key.clone();
    fixture.tried.remove(&shut);
    for _ in 0..2 {
        fixture
            .board
            .weigh(&shut, Answer::NoAnswer, &[], 0, UnixMs(0));
    }
    assert!(fixture.board.take_trial(&shut, UnixMs(0)).is_some());
    assert_eq!(fixture.run(1).selection, Selection::AwaitingTrial);
}

#[test]
fn a_walk_goes_past_nodes_the_create_tried_and_nodes_that_are_shut() {
    let mut fixture = Fixture::new(100, 256);
    fixture.pressure = Pressure::High;
    let (tried, open) = (80, 80..100);
    fixture.tried = (0..tried)
        .map(|place| fixture.nodes[place].key.clone())
        .collect();
    for op in 0..20 {
        let sample = fixture.run(op);
        let (_, ever) = candidates(&sample);
        assert_eq!(ever.len(), 4);
        assert!(ever.iter().all(|place| open.contains(place)));
    }
}

#[test]
fn the_ends_and_lengths_of_walks_are_counted() {
    let count = |end| PLACEMENT_METRICS.walks_total.get(end);
    let before = [WalkEnd::Found, WalkEnd::Exhausted, WalkEnd::Whole].map(count);
    let looked = PLACEMENT_METRICS.nodes_assessed_total.get(());
    let roomy = Fixture::new(40, 256);
    roomy.run(1);
    roomy.run(2);
    Fixture::new(40, 0).run(1);
    Fixture::new(10, 256).run(1);
    // Other tests of the process count beside this one.
    let after = [WalkEnd::Found, WalkEnd::Exhausted, WalkEnd::Whole].map(count);
    for (index, least) in [2, 1, 1].into_iter().enumerate() {
        assert!(after[index] >= before[index] + least, "{index}");
    }
    assert!(PLACEMENT_METRICS.nodes_assessed_total.get(()) >= looked + 4 + 4 + 40 + 10);
}

// ---- the census

#[test]
fn a_census_counts_slots_and_coverage() {
    let census = Fixture::new(20, 256).census(1);
    // 256 / 64 = 4 copies a node.
    assert_eq!(census.fit_slots, 80);
    assert_eq!((census.immediate, census.feasible), (20, 20));
    assert_eq!((census.listed, census.membership), (20, 20));
    assert!(!Signals::of(&census, 0).danger());
}

#[test]
fn a_census_reads_what_the_view_s_facts_say() {
    let mut view = open_view(20, 64, UnixMs(0));
    let fixture = Fixture::new(0, 0);
    let (nodes, members) = (view.nodes(), view.membership().len());
    // What the nodes sell and what they state as sold is read from their reports.
    let census = census(&nodes, &fixture.demand(1), members, 3);
    assert_eq!((census.fit_slots, census.parked), (60, 3));
    assert_eq!((census.listed, census.membership), (20, 20));
}

#[test]
fn a_sampled_count_is_near_the_whole_one_and_a_thin_one_is_thrown_away() {
    let mut fixture = Fixture::new(2_000, 0);
    for node in fixture.nodes.iter_mut().step_by(3) {
        node.free = memory(640);
        node.allocatable = memory(640);
    }
    let whole = fixture.counted_whole();
    assert_eq!(
        (whole.feasible, whole.immediate, whole.copies),
        (2_000, 667, 6_670)
    );
    for op in 0..20 {
        let sampled = fixture.census(op);
        assert_eq!(sampled.feasible, 2_000);
        for (guess, truth) in [(sampled.immediate, 667), (sampled.fit_slots, 6_670)] {
            assert!(
                guess.abs_diff(truth) * 100 <= truth * 35,
                "{op}: {guess} of {truth}"
            );
        }
    }
    // Room on five nodes, a capability on three: no guess.
    for node in &mut fixture.nodes {
        node.free = memory(0);
    }
    for place in [3, 500, 777, 1_200, 1_999] {
        fixture.nodes[place].free = memory(640);
        fixture.nodes[place].allocatable = memory(640);
    }
    let census = fixture.census(1);
    assert_eq!((census.immediate, census.fit_slots), (5, 50));
    let capable = NodeTraits {
        capabilities: vec!["gpu.t4".to_owned()],
        ..NodeTraits::default()
    };
    fixture.constraints.required_capabilities = capable.capabilities.clone();
    fixture.of_kind([1, 2, 3].into_iter(), capable);
    assert_eq!(fixture.census(1).feasible, 3);
}

#[test]
fn a_sampled_census_gives_the_pressure_a_whole_one_does() {
    for (every, expected) in [
        (1, Pressure::Low),
        (25, Pressure::High),
        (0, Pressure::High),
    ] {
        let mut fixture = Fixture::new(2_000, 0);
        if every > 0 {
            for node in fixture.nodes.iter_mut().step_by(every) {
                node.free = memory(256);
            }
        }
        let whole = fixture.counted_whole();
        let (mut sampled, mut exact) = (Acquisition::new(), Acquisition::new());
        for n in 0..12 {
            let now = UnixMs(n * 1_000);
            let census = fixture.census(n);
            sampled.observe(&fixture.request, &census, now);
            let whole = Census {
                fit_slots: whole.copies,
                immediate: whole.immediate,
                feasible: whole.feasible,
                ..census
            };
            exact.observe(&fixture.request, &whole, now);
        }
        assert_eq!(
            sampled.pressure(&fixture.request),
            expected,
            "one in {every}"
        );
        assert_eq!(exact.pressure(&fixture.request), expected, "one in {every}");
    }
}

#[test]
fn a_census_counts_only_nodes_that_can_serve_the_create() {
    let mut fixture = Fixture::new(6, 256);
    let meaning = |digest: u8| ResourceMeaning {
        name: ResourceName::parse("memory").unwrap(),
        descriptor_digest: [digest; 32],
    };
    fixture.meanings = vec![meaning(1)];
    let kind = |digest| NodeTraits {
        catalog: vec![meaning(digest)],
        ..NodeTraits::default()
    };
    fixture.of_kind(0..4, kind(1));
    fixture.of_kind(4..6, kind(2));
    let census = fixture.census(1);
    assert_eq!((census.feasible, census.immediate), (4, 4));
    // One node by name: nothing else is counted, and the share of nodes seen stays the cell's.
    fixture.constraints.pinned_node = Some(fixture.nodes[2].key.node_id.clone());
    let census = fixture.census(1);
    assert_eq!((census.feasible, census.fit_slots), (1, 4));
    assert_eq!((census.listed, census.membership), (6, 6));
}

#[test]
fn a_create_that_names_its_node_looks_at_that_node_alone_and_waits_for_it() {
    let mut fixture = Fixture::new(300, 256);
    let named = fixture.nodes[117].key.clone();
    fixture.constraints.pinned_node = Some(named.node_id.clone());
    let list = fixture.list();
    let sample = fixture.run_on(&list, 1);
    assert_eq!(sample.looked, 1, "no walk over nodes that cannot take it");
    let Selection::Candidates { immediate, .. } = &sample.selection else {
        panic!("{:?}", sample.selection);
    };
    assert_eq!(immediate.len(), 1);
    assert_eq!(immediate[0].rank.node, named);

    // Its node is silent: the create waits for it, whatever the other nodes are.
    fixture.nodes[117].placeable = false;
    fixture.nodes[117].live = false;
    let list = fixture.list();
    assert_eq!(fixture.run_on(&list, 1).selection, Selection::Requeue);

    // Its node is there and can never take it: that is said at once.
    fixture.nodes[117].placeable = true;
    fixture.nodes[117].live = true;
    fixture.request = memory(1 << 20);
    let list = fixture.list();
    assert_eq!(fixture.run_on(&list, 1).selection, Selection::Unsupported);

    // A node that the cell does not list is waited for as a silent one is.
    fixture.constraints.pinned_node = Some(key("node-gone", 1).node_id);
    let sample = fixture.run_on(&list, 1);
    assert_eq!((sample.looked, sample.selection), (0, Selection::Requeue));
}

#[test]
fn a_census_does_not_overflow_on_nodes_without_end() {
    let mut fixture = Fixture::new(1_000, 0);
    for node in &mut fixture.nodes {
        node.free = memory(u64::MAX);
        node.allocatable = memory(u64::MAX);
    }
    fixture.request = memory(1);
    assert_eq!(fixture.census(1).fit_slots, u64::MAX);
}

// ---- builds of stock

#[test]
fn a_build_of_stock_reads_every_node_and_goes_where_its_key_is_shortest() {
    let mut fixture = Fixture::new(100, 256);
    let stock: StockKey = (
        TenantId::parse("aaaaaaaa").unwrap(),
        WarmKeyText::parse("k1").unwrap(),
    );
    let request = Arc::new(fixture.request.clone());
    for (n, node) in fixture.nodes.iter().enumerate().filter(|(n, _)| *n != 42) {
        fixture.claims.claim(
            &node.key,
            operation(1_000 + n as u64),
            Arc::clone(&request),
            Some(stock.clone()),
            UnixMs(1),
        );
    }
    fixture.stock = Some(stock);
    let sample = fixture.run(1);
    assert_eq!((sample.looked, sample.end), (100, WalkEnd::Whole));
    assert_eq!(immediate(&sample)[0], 42);
}

/// A large create that waits again sees other nodes than before, and leaves its tickets with
/// those of them that lack least.
#[test]
fn each_look_of_a_large_create_is_at_other_nodes_and_takes_the_nearest_to_room() {
    let mut fixture = Fixture::new(2_000, 256);
    fixture.vcpus = 64;
    fixture.request = memory(128);
    for (place, node) in fixture.nodes.iter_mut().enumerate() {
        node.free = memory(place as u64 % 64);
    }
    let mut seen = BTreeSet::new();
    for look in 1..=3 {
        fixture.look = look;
        let sample = fixture.run(7);
        assert_eq!(sample.looked, agentrun_scheduling::LARGE_WITHIN);
        let (immediate, feasible) = candidates(&sample);
        assert!(immediate.is_empty());
        assert_eq!(feasible.len(), 8);
        for place in feasible {
            assert!(place % 64 >= 58, "{} free where 63 are", place % 64);
            seen.insert(place);
        }
    }
    // One look names 8; two of them may name a node both, the emptiest ones most of all.
    assert!(seen.len() >= 16, "{} nodes in three looks", seen.len());
}

/// A create goes to a node that speaks while any does, however full it is, and leaves a ticket,
/// which puts nothing in doubt, where none does.
#[test]
fn a_node_whose_beat_is_overdue_gets_no_create_directly() {
    let mut fixture = Fixture::new(40, 256);
    for node in fixture.nodes.iter_mut().skip(1) {
        node.quiet = true;
    }
    fixture.nodes[0].free = memory(64);
    for op in 0..20 {
        let (now, ever) = candidates(&fixture.run(op));
        assert_eq!((now, ever[0]), (vec![0], 0));
    }
    fixture.nodes[0].quiet = true;
    let (now, ever) = candidates(&fixture.run(1));
    assert_eq!((now.len(), ever.len()), (0, 8));
    // A fault weighs no more than the silence does.
    assert_eq!(fixture.nodes[0].band(FaultBand::CLEAR), FaultBand::WORST);
}
