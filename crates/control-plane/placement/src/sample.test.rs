use agentrun_identity::{OperationId, Uuid};
use agentrun_scheduling::{
    Answer, DomainId, PlacementConstraints, RefusalQuery, ResourceMeaning, ResourceVector,
    ShapeDigest, Unplaced, WorkloadDigest,
};

use super::*;
use crate::testkit::open_view;

fn operation(n: u8) -> OperationId {
    OperationId::from_uuid(Uuid::from_bytes([n; 16]))
}

struct Fixture {
    view: NodeView,
    board: FaultBoard,
    claims: InFlightClaims,
    settings: PlacementSettings,
    domain: DomainId,
    request: ResourceVector,
    meanings: Vec<ResourceMeaning>,
    constraints: PlacementConstraints,
    tried: BTreeSet<NodeKey>,
}

impl Fixture {
    fn new(nodes: usize, committed: u64) -> Self {
        Fixture {
            view: open_view(nodes, committed, UnixMs(0)),
            board: FaultBoard::new(),
            claims: InFlightClaims::new(),
            settings: PlacementSettings::default(),
            domain: DomainId::default_domain(),
            request: ResourceVector::of(&[("memory", 64), ("sandbox", 1)]).unwrap(),
            meanings: Vec::new(),
            constraints: PlacementConstraints::default(),
            tried: BTreeSet::new(),
        }
    }

    fn run(&mut self, op: u8) -> (Selection, usize) {
        let nodes = self.view.nodes();
        let probe = Probe {
            demand: CreateDemand {
                operation: operation(op),
                domain: &self.domain,
                request: &self.request,
                meanings: &self.meanings,
                constraints: &self.constraints,
                template_key: None,
                refusal: RefusalQuery {
                    shape: ShapeDigest([0; 16]),
                    workload: WorkloadDigest([0; 16]),
                    subjects: &[],
                    holds_image: false,
                },
                stock_key: None,
            },
            tried: &self.tried,
            carried: &[],
        };
        let lookup = Lookup {
            view: &self.view,
            board: &self.board,
            claims: &self.claims,
            settings: &self.settings,
            now: UnixMs(1),
        };
        sample(&nodes, &probe, &lookup, AttemptSummary::default())
    }

    fn census(&mut self, op: u8, parked: u64) -> Census {
        let nodes = self.view.nodes();
        let probe = Probe {
            demand: CreateDemand {
                operation: operation(op),
                domain: &self.domain,
                request: &self.request,
                meanings: &self.meanings,
                constraints: &self.constraints,
                template_key: None,
                refusal: RefusalQuery {
                    shape: ShapeDigest([0; 16]),
                    workload: WorkloadDigest([0; 16]),
                    subjects: &[],
                    holds_image: false,
                },
                stock_key: None,
            },
            tried: &self.tried,
            carried: &[],
        };
        let lookup = Lookup {
            view: &self.view,
            board: &self.board,
            claims: &self.claims,
            settings: &self.settings,
            now: UnixMs(1),
        };
        census(
            &nodes,
            &probe,
            &lookup,
            self.view.membership().len(),
            parked,
        )
    }
}

#[test]
fn a_small_list_is_ranked_whole() {
    let mut fixture = Fixture::new(10, 0);
    let (selection, walked) = fixture.run(1);
    assert_eq!(walked, 10);
    let Selection::Candidates {
        immediate,
        feasible,
    } = selection
    else {
        panic!("no candidates");
    };
    assert_eq!(immediate.len(), 8);
    assert_eq!(feasible.len(), 8);
}

#[test]
fn a_large_list_is_sampled_until_four_can_host_now() {
    let mut fixture = Fixture::new(40, 0);
    let (selection, walked) = fixture.run(1);
    assert_eq!(walked, 4);
    let Selection::Candidates { immediate, .. } = selection else {
        panic!("no candidates");
    };
    assert_eq!(immediate.len(), 4);
    // Another operation walks another way, the same one the same way.
    let (again, _) = fixture.run(1);
    let Selection::Candidates {
        immediate: same, ..
    } = again
    else {
        panic!("no candidates");
    };
    assert_eq!(immediate, same);
}

#[test]
fn full_nodes_are_feasible_for_tickets_only() {
    // 250 of 256 committed: a 64 request does not fit now.
    let mut fixture = Fixture::new(40, 250);
    let (selection, walked) = fixture.run(2);
    assert_eq!(walked, 40);
    let Selection::Candidates {
        immediate,
        feasible,
    } = selection
    else {
        panic!("no candidates");
    };
    assert!(immediate.is_empty());
    assert_eq!(feasible.len(), 8);
    let census = fixture.census(2, 3);
    assert_eq!(census.fit_slots, 0);
    assert_eq!(census.feasible, 40);
    assert!(agentrun_scheduling::Signals::of(&census, 0).danger());
}

#[test]
fn tried_and_shut_nodes_end_or_hold_the_create() {
    let mut fixture = Fixture::new(3, 0);
    fixture.tried = fixture.view.membership().iter().cloned().collect();
    let (selection, _) = fixture.run(1);
    assert_eq!(selection, Selection::Unplaced(Unplaced::NoCapacity));
    // Trip one node with its trial out: the create waits for it.
    let shut = fixture.view.membership().iter().next().unwrap().clone();
    fixture.tried.remove(&shut);
    fixture
        .board
        .weigh(&shut, Answer::NoAnswer, &[], 0, UnixMs(0));
    fixture
        .board
        .weigh(&shut, Answer::NoAnswer, &[], 0, UnixMs(0));
    assert!(fixture.board.take_trial(&shut, UnixMs(0)));
    let (selection, _) = fixture.run(1);
    assert_eq!(selection, Selection::AwaitingTrial);
}

#[test]
fn a_census_counts_slots_and_coverage() {
    let mut fixture = Fixture::new(20, 0);
    let census = fixture.census(1, 0);
    // 256 / 64 = 4 copies a node.
    assert_eq!(census.fit_slots, 80);
    assert_eq!(census.immediate, 20);
    assert_eq!(census.listed, 20);
    assert_eq!(census.membership, 20);
    assert!(!agentrun_scheduling::Signals::of(&census, 0).danger());
}
