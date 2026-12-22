use std::collections::BTreeSet;

use agentrun_identity::{InstanceId, NodeId, TenantId, Uuid};
use proptest::prelude::*;

use super::*;
use crate::catalog::standard_catalog;
use crate::refusal::{Refusal, RejectionCode, Subject};
use crate::ticket::MountDemand;

fn vector(entries: &[(&str, u64)]) -> ResourceVector {
    ResourceVector::of(entries).unwrap()
}

fn catalog() -> Vec<ResourceMeaning> {
    let mut meanings: Vec<ResourceMeaning> = standard_catalog()
        .unwrap()
        .iter()
        .map(|descriptor| descriptor.meaning().unwrap())
        .collect();
    meanings.sort();
    meanings
}

fn key(id: &str) -> NodeKey {
    NodeKey::new(
        NodeId::parse(id).unwrap(),
        InstanceId::parse("0190f5a87c3e7d4a9b2c1234567890ab").unwrap(),
    )
}

fn snapshot(id: &str) -> NodeSnapshot {
    NodeSnapshot {
        key: key(id),
        domain: DomainId::default_domain(),
        kind: Some(NodeKind::Hardware),
        tag: agentrun_identity::NodeTag::from_value(1).unwrap(),
        live: true,
        placeable: true,
        operator_drain: false,
        capabilities: vec!["backend.firecracker".to_owned(), "virt.hardware".to_owned()],
        cpu_templates: vec!["t2".to_owned()],
        restore_formats: vec![RestoreFormat {
            family: "firecracker".to_owned(),
            revision: 1,
        }],
        origins: vec!["s3-main".to_owned()],
        memory_backends: vec!["device".to_owned()],
        withdrawn_memory_backends: Vec::new(),
        root_realizations: vec!["assembled".to_owned(), "served".to_owned()],
        withdrawn_root_realizations: Vec::new(),
        agent_wire_majors: vec![1],
        mounts: vec![MountRoom {
            provider: "fuse".to_owned(),
            max_mounts: 4,
            held: 0,
            withdrawn: false,
        }],
        catalog: catalog(),
        allocatable: vector(&[("vcpu", 100_000), ("memory", 1_000), ("sandbox", 100)]),
        free: vector(&[("vcpu", 100_000), ("memory", 1_000), ("sandbox", 100)]),
        pressure: PressureLevel::Normal,
        traffic_degraded: false,
        holdings: None,
        holdings_revision: 0,
        images: BTreeMap::new(),
        capacity_revision: 1,
        host_memory: None,
        warm_stock: BTreeMap::new(),
        refusals: std::sync::Arc::default(),
    }
}

fn operation(n: u8) -> OperationId {
    OperationId::from_uuid(Uuid::from_bytes([n; 16]))
}

struct Demand {
    domain: DomainId,
    request: ResourceVector,
    meanings: Vec<ResourceMeaning>,
    constraints: PlacementConstraints,
    template_key: Option<String>,
    subjects: Vec<Subject>,
}

impl Demand {
    fn new() -> Self {
        Demand {
            domain: DomainId::default_domain(),
            request: vector(&[("vcpu", 2_000), ("memory", 100), ("sandbox", 1)]),
            meanings: catalog(),
            constraints: PlacementConstraints::default(),
            template_key: None,
            subjects: Vec::new(),
        }
    }

    fn view(&self) -> CreateDemand<'_> {
        CreateDemand {
            operation: operation(1),
            domain: &self.domain,
            request: &self.request,
            meanings: &self.meanings,
            constraints: &self.constraints,
            template_key: self.template_key.as_deref(),
            refusal: RefusalQuery {
                shape: shape_digest(&self.request, &self.meanings, &self.constraints),
                workload: workload_digest(b"{}"),
                subjects: &self.subjects,
                holds_image: false,
            },
            stock_key: None,
        }
    }
}

struct Context {
    claims: ResourceVector,
    refusals: RefusalMemory,
    band: FaultBand,
    gate: Gate,
    tried: bool,
}

impl Context {
    fn new() -> Self {
        Context {
            claims: ResourceVector::new(),
            refusals: RefusalMemory::new(),
            band: FaultBand::CLEAR,
            gate: Gate::Open,
            tried: false,
        }
    }

    fn view(&self) -> NodeContext<'_> {
        NodeContext {
            now: UnixMs(1_000),
            claims: &self.claims,
            refusals: &self.refusals,
            band: self.band,
            gate: self.gate,
            tried: self.tried,
            at_warm_ceiling: false,
            stock_sent: 0,
            stock_taken: 0,
        }
    }
}

fn assess_with(node: &NodeSnapshot, context: &Context, demand: &Demand) -> Assessment {
    assess(
        node,
        &context.view(),
        &demand.view(),
        &PlacementSettings::default(),
    )
}

fn standing(assessment: &Assessment) -> Option<Standing> {
    match assessment {
        Assessment::Feasible(candidate) => Some(candidate.standing),
        Assessment::Infeasible(_) => None,
    }
}

fn why(assessment: &Assessment) -> Option<Infeasibility> {
    match assessment {
        Assessment::Infeasible(why) => Some(*why),
        Assessment::Feasible(_) => None,
    }
}

#[test]
fn an_open_node_with_room_is_immediate() {
    let node = snapshot("n1");
    let assessment = assess_with(&node, &Context::new(), &Demand::new());
    assert_eq!(standing(&assessment), Some(Standing::Immediate));
}

type Change = Box<dyn Fn(&mut NodeSnapshot, &mut Demand)>;

#[test]
fn each_static_check_takes_a_node_out() {
    let context = Context::new();
    let cases: Vec<(Change, Infeasibility)> = vec![
        (
            Box::new(|node, _| node.placeable = false),
            Infeasibility::NotPlaceable,
        ),
        (
            Box::new(|_, demand| demand.domain = DomainId::parse("other").unwrap()),
            Infeasibility::OtherDomain,
        ),
        (
            Box::new(|_, demand| {
                demand.constraints.pinned_node = Some(NodeId::parse("n2").unwrap())
            }),
            Infeasibility::Pinned,
        ),
        (
            Box::new(|_, demand| demand.constraints.virt = crate::VirtRequirement::Pvm),
            Infeasibility::Kind,
        ),
        (
            Box::new(|_, demand| demand.constraints.required_capabilities = vec!["gpu".to_owned()]),
            Infeasibility::Constraint,
        ),
        (
            Box::new(|_, demand| demand.constraints.cpu_template = Some("t3".to_owned())),
            Infeasibility::Constraint,
        ),
        (
            Box::new(|_, demand| {
                demand.constraints.restore_format = Some(RestoreFormat {
                    family: "cloud-hypervisor".to_owned(),
                    revision: 1,
                })
            }),
            Infeasibility::Constraint,
        ),
        (
            // The node reads revision 1: a newer checkpoint is not its to restore.
            Box::new(|_, demand| {
                demand.constraints.restore_format = Some(RestoreFormat {
                    family: "firecracker".to_owned(),
                    revision: 2,
                })
            }),
            Infeasibility::Constraint,
        ),
        (
            Box::new(|_, demand| demand.constraints.origin = Some("gcs".to_owned())),
            Infeasibility::Constraint,
        ),
        (
            Box::new(|node, demand| {
                node.withdrawn_memory_backends = vec!["device".to_owned()];
                node.memory_backends.clear();
                demand.constraints.memory_backends = vec!["device".to_owned()];
            }),
            Infeasibility::WithdrawnBackend,
        ),
        (
            Box::new(|node, demand| {
                node.root_realizations.clear();
                demand.constraints.root_realizations = vec!["served".to_owned()];
            }),
            Infeasibility::Constraint,
        ),
        (
            Box::new(|_, demand| demand.constraints.agent_wire_major = Some(2)),
            Infeasibility::Constraint,
        ),
        (
            Box::new(|_, demand| {
                demand.constraints.mounts = vec![MountDemand {
                    provider: "fuse".to_owned(),
                    count: 5,
                }]
            }),
            Infeasibility::Constraint,
        ),
        (
            Box::new(|node, _| node.catalog[0].descriptor_digest[0] ^= 1),
            Infeasibility::Catalog,
        ),
        (
            Box::new(|_, demand| demand.request = vector(&[("vcpu", 200_000)])),
            Infeasibility::TooSmall,
        ),
    ];
    for (index, (change, expected)) in cases.into_iter().enumerate() {
        let mut node = snapshot("n1");
        let mut demand = Demand::new();
        change(&mut node, &mut demand);
        assert_eq!(
            why(&assess_with(&node, &context, &demand)),
            Some(expected),
            "case {index}"
        );
    }
}

#[test]
fn a_named_template_filters_only_a_node_that_published_holdings() {
    let mut demand = Demand::new();
    demand.constraints.template = Some("aaaaaaaa/base@1".parse().unwrap());
    demand.template_key = Some("aaaaaaaa/base@1".to_owned());
    let mut node = snapshot("n1");
    assert!(standing(&assess_with(&node, &Context::new(), &demand)).is_some());
    node.holdings = Some(BTreeMap::new());
    assert_eq!(
        why(&assess_with(&node, &Context::new(), &demand)),
        Some(Infeasibility::Constraint)
    );
    node.holdings.as_mut().unwrap().insert(
        "aaaaaaaa/base@1".to_owned(),
        HoldingFlags {
            realized: true,
            ..HoldingFlags::default()
        },
    );
    let Assessment::Feasible(candidate) = assess_with(&node, &Context::new(), &demand) else {
        panic!("not feasible");
    };
    assert_eq!(candidate.rank.template, TemplateDistance::Realized);
}

#[test]
fn a_held_image_relieves_the_memory_backend_filter() {
    let image: ArtifactId = "art1-aaaaaaaa-0190f5a87c3e7d4a9b2c1234567890ab"
        .parse()
        .unwrap();
    let mut node = snapshot("n1");
    node.memory_backends.clear();
    let mut demand = Demand::new();
    demand.constraints.memory_backends = vec!["device".to_owned()];
    demand.constraints.memory_image = Some(image);
    assert_eq!(
        why(&assess_with(&node, &Context::new(), &demand)),
        Some(Infeasibility::Constraint)
    );
    node.images.insert(image, true);
    let Assessment::Feasible(candidate) = assess_with(&node, &Context::new(), &demand) else {
        panic!("not feasible");
    };
    assert_eq!(candidate.rank.memory, MemoryDistance::Mapped);
}

#[test]
fn tried_shut_and_capacity_refused_nodes_stand_apart() {
    let node = snapshot("n1");
    let demand = Demand::new();
    let mut context = Context::new();
    context.tried = true;
    assert_eq!(
        standing(&assess_with(&node, &context, &demand)),
        Some(Standing::Tried)
    );
    let mut context = Context::new();
    context.gate = Gate::Shut;
    assert_eq!(
        standing(&assess_with(&node, &context, &demand)),
        Some(Standing::Shut)
    );
    let mut context = Context::new();
    context.gate = Gate::Trial;
    assert_eq!(
        standing(&assess_with(&node, &context, &demand)),
        Some(Standing::Immediate)
    );
    let mut context = Context::new();
    context.refusals.remember(
        &Refusal {
            code: RejectionCode::CapacityUnavailable,
            subject: None,
            holdings_revision: 0,
        },
        demand.view().refusal.shape,
        demand.view().refusal.workload,
        node.revisions(),
        UnixMs(500),
    );
    assert_eq!(
        standing(&assess_with(&node, &context, &demand)),
        Some(Standing::Feasible)
    );
    // Claims in flight take room too.
    let mut context = Context::new();
    context.claims = vector(&[("memory", 950)]);
    assert_eq!(
        standing(&assess_with(&node, &context, &demand)),
        Some(Standing::Feasible)
    );
    // A full mount provider makes the node not immediate.
    let mut node = snapshot("n1");
    node.mounts[0].held = 4;
    let mut demand = Demand::new();
    demand.constraints.mounts = vec![MountDemand {
        provider: "fuse".to_owned(),
        count: 1,
    }];
    assert_eq!(
        standing(&assess_with(&node, &Context::new(), &demand)),
        Some(Standing::Feasible)
    );
}

#[test]
fn a_refused_subject_takes_the_node_out() {
    let node = snapshot("n1");
    let mut demand = Demand::new();
    demand.subjects = vec![Subject::Origin("s3-main".to_owned())];
    let mut context = Context::new();
    context.refusals.remember(
        &Refusal {
            code: RejectionCode::NodeInfeasible,
            subject: Some(Subject::Origin("s3-main".to_owned())),
            holdings_revision: 0,
        },
        ShapeDigest([0; 16]),
        WorkloadDigest([0; 16]),
        node.revisions(),
        UnixMs(500),
    );
    assert_eq!(
        why(&assess_with(&node, &context, &demand)),
        Some(Infeasibility::Refused)
    );
}

#[test]
fn the_fill_rank_fills_every_node_to_the_low_level_first() {
    let settings = PlacementSettings::default();
    let rank = |percent: u64| fill_rank(percent * 10_000, true, &settings);
    let order = [5, 10, 80, 30, 95].map(rank);
    assert!(order.is_sorted(), "{order:?}");
    assert!(rank(19) < rank(90));
    assert!(rank(90) < rank(20));
    assert!(rank(91) < rank(99));
    assert!(rank(100) < fill_rank(0, false, &settings));
}

#[test]
fn nodes_within_one_bucket_of_use_tie() {
    let settings = PlacementSettings::default();
    let rank = |ppm: u64| fill_rank(ppm, true, &settings);
    assert_eq!(rank(410_000), rank(410_001));
    assert_eq!(rank(406_250), rank(421_874));
    assert_ne!(rank(421_874), rank(421_875));
}

#[test]
fn distances_count_as_furthest_past_bucket_48() {
    let image: ArtifactId = "art1-aaaaaaaa-0190f5a87c3e7d4a9b2c1234567890ab"
        .parse()
        .unwrap();
    let mut node = snapshot("n1");
    node.images.insert(image, false);
    node.free = vector(&[("vcpu", 100_000), ("memory", 200), ("sandbox", 100)]);
    let mut demand = Demand::new();
    demand.constraints.memory_image = Some(image);
    let Assessment::Feasible(candidate) = assess_with(&node, &Context::new(), &demand) else {
        panic!("not feasible");
    };
    // 900 of 1,000 memory in use after placement: bucket 57.
    assert_eq!(candidate.rank.memory, MemoryDistance::None);
    node.free = vector(&[("vcpu", 100_000), ("memory", 900), ("sandbox", 100)]);
    let Assessment::Feasible(candidate) = assess_with(&node, &Context::new(), &demand) else {
        panic!("not feasible");
    };
    assert_eq!(candidate.rank.memory, MemoryDistance::Decoded);
}

#[test]
fn use_counts_claims_and_host_memory() {
    let mut node = snapshot("n1");
    let request = vector(&[("memory", 100)]);
    assert_eq!(
        node.use_after_ppm(&ResourceVector::new(), &request),
        100_000
    );
    assert_eq!(
        node.use_after_ppm(&vector(&[("memory", 100)]), &request),
        200_000
    );
    node.host_memory = Some(HostMemory {
        total_mib: 64,
        used_mib: 48,
    });
    assert_eq!(
        node.use_after_ppm(&ResourceVector::new(), &request),
        750_000
    );
}

#[test]
fn a_resource_the_create_does_not_name_is_no_use_of_the_node() {
    let mut node = snapshot("n1");
    node.allocatable = vector(&[("memory", 1_000), ("native_network_slots", 4)]);
    node.free = vector(&[("memory", 500)]);
    let none = ResourceVector::new();
    let plain = vector(&[("memory", 100)]);
    assert_eq!(node.use_after_ppm(&none, &plain), 600_000);
    let networked = vector(&[("memory", 100), ("native_network_slots", 1)]);
    assert_eq!(node.use_after_ppm(&none, &networked), 1_000_000);
    // A resource the node has none of counts as full.
    assert_eq!(node.use_after_ppm(&none, &vector(&[("gpu", 1)])), 1_000_000);
}

#[test]
fn a_checkpoint_restores_at_its_revision_or_a_newer_one() {
    let format = |family: &str, revision| RestoreFormat {
        family: family.to_owned(),
        revision,
    };
    let saved = format("firecracker", 5);
    let reads = [4, 5, 6].map(|revision| format("firecracker", revision).reads(&saved));
    assert_eq!(reads, [false, true, true]);
    assert!(!format("cloud-hypervisor", 9).reads(&saved));
}

fn candidate(id: &str, band: u8, standing: Standing) -> Candidate {
    let mut context = Context::new();
    context.band = FaultBand::of_level(u32::from(band) << 13);
    let Assessment::Feasible(mut candidate) = assess_with(&snapshot(id), &context, &Demand::new())
    else {
        panic!("not feasible");
    };
    candidate.standing = standing;
    candidate
}

#[test]
fn the_selector_keeps_the_best_eight_of_each_set() {
    let mut selector = Selector::new();
    for n in 0..20u8 {
        let standing = if n % 2 == 0 {
            Standing::Immediate
        } else {
            Standing::Feasible
        };
        selector.offer(Assessment::Feasible(candidate(
            &format!("n{n}"),
            n % 8,
            standing,
        )));
    }
    assert_eq!(selector.immediate_found(), 10);
    let Selection::Candidates {
        immediate,
        feasible,
    } = selector.finish(AttemptSummary::default())
    else {
        panic!("no candidates");
    };
    assert_eq!(immediate.len(), SELECTOR_KEEP);
    assert_eq!(feasible.len(), SELECTOR_KEEP);
    assert!(
        immediate
            .windows(2)
            .all(|pair| pair[0].rank <= pair[1].rank)
    );
    assert!(feasible.windows(2).all(|pair| pair[0].rank <= pair[1].rank));
    assert!(immediate.iter().all(|c| c.standing == Standing::Immediate));
    assert_eq!(feasible[0].rank.fault_band, FaultBand::CLEAR);
}

#[test]
fn a_walk_with_no_candidate_decides_what_the_create_does() {
    let finish = |assessments: Vec<Assessment>, summary| {
        let mut selector = Selector::new();
        for assessment in assessments {
            selector.offer(assessment);
        }
        selector.finish(summary)
    };
    assert_eq!(
        finish(Vec::new(), AttemptSummary::default()),
        Selection::Requeue
    );
    assert_eq!(
        finish(
            vec![Assessment::Infeasible(Infeasibility::NotPlaceable)],
            AttemptSummary::default()
        ),
        Selection::Requeue
    );
    assert_eq!(
        finish(
            vec![Assessment::Infeasible(Infeasibility::Constraint)],
            AttemptSummary::default()
        ),
        Selection::Unsupported
    );
    assert_eq!(
        finish(
            vec![
                Assessment::Infeasible(Infeasibility::Constraint),
                Assessment::Infeasible(Infeasibility::WithdrawnBackend)
            ],
            AttemptSummary::default()
        ),
        Selection::Requeue
    );
    assert_eq!(
        finish(
            vec![
                Assessment::Feasible(candidate("n1", 0, Standing::Tried)),
                Assessment::Feasible(candidate("n2", 0, Standing::Shut)),
            ],
            AttemptSummary::default()
        ),
        Selection::AwaitingTrial
    );
    assert_eq!(
        finish(
            vec![Assessment::Feasible(candidate("n1", 0, Standing::Tried))],
            AttemptSummary {
                unanswered: true,
                ..AttemptSummary::default()
            }
        ),
        Selection::Unplaced(Unplaced::OutcomeAmbiguous)
    );
}

#[test]
fn digests_tell_shapes_and_workloads_apart() {
    let demand = Demand::new();
    let base = shape_digest(&demand.request, &demand.meanings, &demand.constraints);
    assert_eq!(
        base,
        shape_digest(&demand.request, &demand.meanings, &demand.constraints)
    );
    let mut constraints = demand.constraints.clone();
    constraints.origin = Some("s3-main".to_owned());
    assert_ne!(
        base,
        shape_digest(&demand.request, &demand.meanings, &constraints)
    );
    assert_ne!(
        base,
        shape_digest(
            &vector(&[("vcpu", 1)]),
            &demand.meanings,
            &demand.constraints
        )
    );
    assert_ne!(workload_digest(b"a"), workload_digest(b"b"));
    let _ = TenantId::parse("aaaaaaaa").unwrap();
}

#[test]
fn the_whole_list_is_ranked_when_small_or_special() {
    assert!(ranks_whole_list(16, false, false));
    assert!(!ranks_whole_list(17, false, false));
    assert!(ranks_whole_list(1_000, true, false));
    assert!(ranks_whole_list(1_000, false, true));
}

#[test]
fn a_walk_is_a_permutation_of_lists_of_every_size() {
    for len in (0..70).chain([97, 127, 128, 129, 210, 1_000, 4_095, 4_096, 4_097, 5_000]) {
        for seed in 0..8 {
            let mut visited: Vec<usize> = SampleWalk::new(&operation(seed), 0, len).collect();
            visited.sort_unstable();
            assert!(visited.into_iter().eq(0..len), "{len} nodes, seed {seed}");
        }
    }
}

#[test]
fn a_walk_keeps_no_distance_between_its_steps() {
    // The list in runs of 16, as nodes named by their rack: the first nodes looked at stand at
    // many places of a run.
    for seed in 0..16 {
        let places: BTreeSet<usize> = SampleWalk::new(&operation(seed), 0, 4_096)
            .take(64)
            .map(|index| index % 16)
            .collect();
        assert!(places.len() >= 12, "seed {seed}: {places:?}");
        let steps: BTreeSet<isize> = SampleWalk::new(&operation(seed), 0, 4_096)
            .take(64)
            .map(|index| index as isize)
            .collect::<Vec<_>>()
            .windows(2)
            .map(|pair| pair[1] - pair[0])
            .collect();
        assert!(steps.len() >= 60, "seed {seed}");
    }
    let samples: BTreeSet<Vec<usize>> = (0..200)
        .map(|seed| {
            let mut first: Vec<usize> = SampleWalk::new(&operation(seed), 0, 5_000)
                .take(8)
                .collect();
            first.sort_unstable();
            first
        })
        .collect();
    assert!(samples.len() > 190);
}

#[test]
fn equal_nodes_share_a_burst_of_creates() {
    // Many operations over equal nodes: the tie alone chooses, and spreads them.
    let nodes: Vec<_> = (0..16)
        .map(|n| NodeId::parse(&format!("node-{n:02}")).unwrap())
        .collect();
    let mut taken = [0usize; 16];
    for n in 0..1_000u64 {
        let mut bytes = [0u8; 16];
        bytes[8..].copy_from_slice(&n.to_be_bytes());
        let operation = OperationId::from_uuid(Uuid::from_bytes(bytes));
        let best = (0..16)
            .min_by_key(|index| stable_tie(&operation, &nodes[*index]))
            .unwrap();
        taken[best] += 1;
    }
    // At most 1.5 times the mean.
    assert!(taken.iter().all(|count| *count <= 93), "{taken:?}");
}

proptest! {
    #[test]
    fn a_walk_visits_every_node_once(n in 0..300usize, seed in any::<u8>(), salt in any::<u64>()) {
        let walk = SampleWalk::new(&operation(seed), salt, n);
        prop_assert_eq!(walk.size_hint(), (n, Some(n)));
        let visited: Vec<usize> = walk.collect();
        prop_assert_eq!(visited.len(), n);
        let unique: BTreeSet<usize> = visited.iter().copied().collect();
        prop_assert_eq!(unique.len(), n);
        prop_assert!(visited.iter().all(|index| *index < n));
        // The same operation walks the same way.
        prop_assert_eq!(visited, SampleWalk::new(&operation(seed), salt, n).collect::<Vec<_>>());
    }

    #[test]
    fn an_assessment_is_a_pure_function_of_its_inputs(
        free_memory in 0..1_000u64,
        claims in 0..500u64,
        band in 0..8u8,
    ) {
        let mut node = snapshot("n1");
        node.free = vector(&[("vcpu", 100_000), ("memory", free_memory), ("sandbox", 100)]);
        let mut context = Context::new();
        context.claims = vector(&[("memory", claims)]);
        context.band = FaultBand::of_level(u32::from(band) << 13);
        let demand = Demand::new();
        let first = assess_with(&node, &context, &demand);
        prop_assert_eq!(&first, &assess_with(&node.clone(), &context, &demand));
        let immediate = free_memory.saturating_sub(claims) >= 100;
        prop_assert_eq!(standing(&first) == Some(Standing::Immediate), immediate);
    }
}
