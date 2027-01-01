use std::collections::BTreeSet;

use agentrun_identity::{InstanceId, NodeId, TenantId, Uuid};
use proptest::prelude::*;

use super::*;
use crate::catalog::standard_catalog;
use crate::refusal::{Refusal, RejectionCode, Subject};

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
    let traits = NodeTraits {
        domain: DomainId::default_domain(),
        kind: Some(NodeKind::Hardware),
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
        mounts: vec![MountProvider {
            name: "fuse".to_owned(),
            max_mounts: 4,
            withdrawn: false,
        }],
        catalog: catalog(),
    };
    NodeSnapshot {
        capacity_revision: 1,
        ..NodeSnapshot::open(
            key(id),
            agentrun_identity::NodeTag::from_value(1).unwrap(),
            Arc::new(traits),
            vector(&[("vcpu", 100_000), ("memory", 1_000), ("sandbox", 100)]),
        )
    }
}

/// The node's own copy of its traits, to change.
fn traits(node: &mut NodeSnapshot) -> &mut NodeTraits {
    Arc::make_mut(&mut node.traits)
}

/// The score `node` has for `demand`.
fn score(node: &NodeSnapshot, demand: &Demand) -> Score {
    match assess_with(node, &Context::new(), demand) {
        Assessment::Feasible(_, score) => score,
        Assessment::Infeasible(why) => panic!("not feasible: {why:?}"),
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
    mounts_claimed: Vec<MountDemand>,
    refusals: RefusalMemory,
    band: FaultBand,
    gate: Gate,
    tried: bool,
}

impl Context {
    fn new() -> Self {
        Context {
            claims: ResourceVector::new(),
            mounts_claimed: Vec::new(),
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
            mounts_claimed: &self.mounts_claimed,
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
        Assessment::Feasible(standing, _) => Some(*standing),
        Assessment::Infeasible(_) => None,
    }
}

fn why(assessment: &Assessment) -> Option<Infeasibility> {
    match assessment {
        Assessment::Infeasible(why) => Some(*why),
        Assessment::Feasible(..) => None,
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
            Box::new(|node, _| (node.live, node.placeable) = (false, false)),
            Infeasibility::NotPlaceable,
        ),
        // One that drains takes creates again, and only those it could take.
        (
            Box::new(|node, _| node.placeable = false),
            Infeasibility::Draining,
        ),
        (
            Box::new(|node, demand| {
                node.placeable = false;
                demand.request = vector(&[("vcpu", 200_000)]);
            }),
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
                traits(node).withdrawn_memory_backends = vec!["device".to_owned()];
                traits(node).memory_backends.clear();
                demand.constraints.memory_backends = vec!["device".to_owned()];
            }),
            Infeasibility::WithdrawnBackend,
        ),
        (
            Box::new(|node, demand| {
                traits(node).root_realizations.clear();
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
            Box::new(|node, _| traits(node).catalog[0].descriptor_digest[0] ^= 1),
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
    node.holdings = Some(SharedMap::new());
    assert_eq!(
        why(&assess_with(&node, &Context::new(), &demand)),
        Some(Infeasibility::Constraint)
    );
    // One that holds more than it may name: the template may be among the rest.
    node.holdings_cut = true;
    assert!(standing(&assess_with(&node, &Context::new(), &demand)).is_some());
    node.holdings_cut = false;
    node.holdings.as_mut().unwrap().insert(
        "aaaaaaaa/base@1".into(),
        Holding {
            flags: HoldingFlags {
                realized: true,
                ..HoldingFlags::default()
            },
            hash: 0,
        },
    );
    assert_eq!(score(&node, &demand).template, TemplateDistance::Realized);
}

#[test]
fn a_held_image_relieves_the_memory_backend_filter() {
    let image: ArtifactId = "art1-aaaaaaaa-0190f5a87c3e7d4a9b2c1234567890ab"
        .parse()
        .unwrap();
    let mut node = snapshot("n1");
    traits(&mut node).memory_backends.clear();
    let mut demand = Demand::new();
    demand.constraints.memory_backends = vec!["device".to_owned()];
    demand.constraints.memory_image = Some(image);
    assert_eq!(
        why(&assess_with(&node, &Context::new(), &demand)),
        Some(Infeasibility::Constraint)
    );
    Arc::make_mut(&mut node.images).insert(image, true);
    assert_eq!(score(&node, &demand).memory, MemoryDistance::Mapped);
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
        &demand.view().refusal,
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
    node.mounts_held = vec![4];
    let mut demand = Demand::new();
    demand.constraints.mounts = vec![MountDemand {
        provider: "fuse".to_owned(),
        count: 1,
    }];
    assert_eq!(
        standing(&assess_with(&node, &Context::new(), &demand)),
        Some(Standing::Feasible)
    );
    // So do the claims in flight on its places; those at another provider do not.
    node.mounts_held = vec![2];
    for (provider, count, room) in [
        ("fuse", 1, Standing::Immediate),
        ("fuse", 2, Standing::Feasible),
        ("other", 9, Standing::Immediate),
    ] {
        let mut context = Context::new();
        context.mounts_claimed = vec![MountDemand {
            provider: provider.to_owned(),
            count,
        }];
        let assessed = assess_with(&node, &context, &demand);
        assert_eq!(standing(&assessed), Some(room), "{provider} {count}");
    }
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
        &demand.view().refusal,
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
    let rank = |percent: u64| fill_rank(percent * 10_000, &settings);
    let order = [5, 10, 80, 30, 95].map(rank);
    assert!(order.is_sorted(), "{order:?}");
    assert!(rank(19) < rank(90));
    assert!(rank(90) < rank(20));
    assert!(rank(91) < rank(99));
    assert!(rank(100) < no_room_rank(0));
}

/// A host whose core runs two threads, `busy` sixty-fourths of them busy.
fn shared_cpu(busy_64ths: u32) -> HostCpu {
    HostCpu {
        busy_64ths,
        threads_per_core: 2,
    }
}

#[test]
fn a_node_past_the_cpu_limit_ranks_after_one_under_it() {
    let demand = Demand::new();
    let with = |id: &str, cpu: HostCpu| {
        let mut node = snapshot(id);
        node.host_cpu = Some(cpu);
        node
    };
    // Equal in all else; and the busy one is the emptier by what it sold.
    let calm = with("n1", shared_cpu(21));
    let mut half = with("n2", shared_cpu(21));
    half.free = vector(&[("vcpu", 100_000), ("memory", 500), ("sandbox", 100)]);
    let busy = with("n3", shared_cpu(22));
    assert!(score(&calm, &demand) < score(&busy, &demand));
    assert!(score(&half, &demand) < score(&busy, &demand));
    // Of two past it the less busy one is first, and one that sold nearly all stands among them.
    let busier = with("n4", shared_cpu(50));
    assert!(score(&busy, &demand) < score(&busier, &demand));
    let mut sold = with("n5", shared_cpu(3));
    sold.free = vector(&[("vcpu", 100_000), ("memory", 130), ("sandbox", 100)]);
    assert!(score(&busy, &demand) < score(&sold, &demand));
    // It ranks and never excludes: a node with no room now is behind it.
    let mut none = with("n6", shared_cpu(0));
    none.free = vector(&[("vcpu", 100_000), ("memory", 50), ("sandbox", 100)]);
    assert!(score(&busier, &demand) < score(&none, &demand));
    // What a busy node holds draws no more creates to it.
    let image: ArtifactId = "art1-aaaaaaaa-0190f5a87c3e7d4a9b2c1234567890ab"
        .parse()
        .unwrap();
    let mut near = Demand::new();
    near.constraints.memory_image = Some(image);
    let mut holder = busy;
    Arc::make_mut(&mut holder.images).insert(image, true);
    assert!(score(&calm, &near) < score(&holder, &near));
    holder.host_cpu = Some(shared_cpu(21));
    assert!(score(&holder, &near) < score(&calm, &near));
}

#[test]
fn of_two_nodes_alike_the_one_with_more_ready_is_first() {
    let demand = Demand::new();
    let with = |id: &str, processes_4ths, slots_4ths| {
        let mut node = snapshot(id);
        node.start_stocks = Some(StartStocks {
            processes_4ths,
            slots_4ths,
        });
        node
    };
    let full = with("n1", Some(4), Some(4));
    let half = with("n2", Some(2), Some(4));
    // A start waits for the emptier of the two.
    let drained = with("n3", Some(4), Some(0));
    assert!(score(&full, &demand) < score(&half, &demand));
    assert!(score(&half, &demand) < score(&drained, &demand));
    // A stock that a node does not keep, and a node that does not tell, count as nothing lacking.
    assert_eq!(
        score(&with("n4", None, Some(4)), &demand),
        score(&full, &demand)
    );
    assert_eq!(score(&snapshot("n5"), &demand), score(&full, &demand));
    // It decides between nodes that are equal in all else: what the node holds and how full it is
    // come before.
    let mut fuller = with("n6", Some(4), Some(4));
    fuller.free = vector(&[("vcpu", 100_000), ("memory", 900), ("sandbox", 100)]);
    assert!(score(&drained, &demand) < score(&fuller, &demand));
}

#[test]
fn a_host_of_whole_cores_reaches_its_cpu_limit_later() {
    let whole = |busy_64ths| HostCpu {
        busy_64ths,
        threads_per_core: 1,
    };
    assert!(!shared_cpu(21).is_past_limit() && shared_cpu(22).is_past_limit());
    assert!(!whole(42).is_past_limit() && whole(43).is_past_limit());
    // A share past the whole is the whole.
    assert_eq!(cpu_full_rank(&whole(64)), cpu_full_rank(&whole(900)));
    assert!(cpu_full_rank(&whole(900)) < no_room_rank(0));
}

#[test]
fn under_the_cpu_limit_and_with_no_word_of_it_the_rank_is_as_without_it() {
    let demand = Demand::new();
    for free in [1_000, 700, 400, 130, 50] {
        let mut node = snapshot("n1");
        node.free = vector(&[("vcpu", 100_000), ("memory", free), ("sandbox", 100)]);
        let without = score(&node, &demand);
        for busy in [0, 10, 21] {
            node.host_cpu = Some(shared_cpu(busy));
            assert_eq!(score(&node, &demand), without, "{free} {busy}");
        }
    }
}

#[test]
fn nodes_within_one_bucket_of_use_tie() {
    let settings = PlacementSettings::default();
    let rank = |ppm: u64| fill_rank(ppm, &settings);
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
    Arc::make_mut(&mut node.images).insert(image, false);
    node.free = vector(&[("vcpu", 100_000), ("memory", 200), ("sandbox", 100)]);
    let mut demand = Demand::new();
    demand.constraints.memory_image = Some(image);
    // 900 of 1,000 memory in use after placement: bucket 57.
    assert_eq!(score(&node, &demand).memory, MemoryDistance::None);
    node.free = vector(&[("vcpu", 100_000), ("memory", 900), ("sandbox", 100)]);
    assert_eq!(score(&node, &demand).memory, MemoryDistance::Decoded);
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

fn standing_at(band: u8, standing: Standing) -> Assessment {
    let mut context = Context::new();
    context.band = FaultBand::of_level(u32::from(band) << 13);
    let Assessment::Feasible(_, score) = assess_with(&snapshot("n1"), &context, &Demand::new())
    else {
        panic!("not feasible");
    };
    Assessment::Feasible(standing, score)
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
        selector.offer(
            &operation(1),
            &key(&format!("n{n}")),
            standing_at(n % 8, standing),
        );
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
    assert_eq!(feasible[0].rank.score.fault_band, FaultBand::CLEAR);
}

#[test]
fn the_selector_keeps_what_sorting_every_candidate_keeps() {
    // Few scores and many ties: the names decide most places.
    for seed in 0..20u8 {
        let mut selector = Selector::new();
        let mut all = Vec::new();
        for n in 0..60u8 {
            let node = key(&format!("n{n:02}"));
            let assessment = standing_at((n % 7 + seed) % 3, Standing::Immediate);
            selector.offer(&operation(seed), &node, assessment);
            let Assessment::Feasible(standing, score) = assessment else {
                panic!("not feasible");
            };
            let tie = stable_tie(&operation(seed), &node.node_id);
            all.push(Candidate {
                standing,
                rank: RankKey { score, tie, node },
            });
        }
        all.sort_by(|left, right| left.rank.cmp(&right.rank));
        all.truncate(SELECTOR_KEEP);
        assert_eq!(
            selector.finish(AttemptSummary::default()),
            Selection::Candidates {
                immediate: all.clone(),
                feasible: all,
            }
        );
    }
}

#[test]
fn only_nodes_a_create_may_still_use_count_as_found() {
    let mut selector = Selector::new();
    for standing in [
        Standing::Tried,
        Standing::Shut,
        Standing::Feasible,
        Standing::Immediate,
    ] {
        selector.offer(&operation(1), &key("n1"), standing_at(0, standing));
    }
    assert_eq!(selector.usable_found(), 2);
    assert_eq!(selector.immediate_found(), 1);
}

#[test]
fn traits_settle_what_neither_a_name_nor_a_holding_decides() {
    let node = snapshot("n1");
    let mut demand = Demand::new();
    assert!(settled_by_traits(&demand.constraints));
    demand.constraints.cpu_template = Some("t9".to_owned());
    assert!(settled_by_traits(&demand.constraints));
    assert_eq!(
        unmet_trait(&node.traits, &demand.constraints),
        unmet_constraint(&node, &demand.constraints, None)
    );
    assert_eq!(
        unmet_trait(&node.traits, &demand.constraints),
        Some(Unmet::CpuTemplate("t9"))
    );
    let mut pinned = Demand::new();
    pinned.constraints.pinned_node = Some(NodeId::parse("n2").unwrap());
    assert!(!settled_by_traits(&pinned.constraints));
    let mut held = Demand::new();
    held.constraints.template = Some("aaaaaaaa/base@1".parse().unwrap());
    assert!(!settled_by_traits(&held.constraints));
}

#[test]
fn a_build_counts_the_stock_of_its_own_tenant_and_key() {
    let mut node = snapshot("n1");
    let of = |tenant: &str, key: &str| {
        (
            TenantId::parse(tenant).unwrap(),
            WarmKeyText::parse(key).unwrap(),
        )
    };
    let stock = |ready, creating| WarmStock {
        ready,
        creating,
        oldest_ready_age_secs: None,
    };
    node.warm_stock = [
        (of("aaaaaaaa", "k1"), stock(3, 2)),
        (of("bbbbbbbb", "k1"), stock(9, 0)),
        (of("aaaaaaaa", "k2"), stock(7, 0)),
    ]
    .into_iter()
    .collect();
    let demand = Demand::new();
    let count = |key: &StockKey, sent, taken| {
        let context = Context::new();
        let context = NodeContext {
            stock_sent: sent,
            stock_taken: taken,
            ..context.view()
        };
        let demand = CreateDemand {
            stock_key: Some(key),
            ..demand.view()
        };
        match assess(&node, &context, &demand, &PlacementSettings::default()) {
            Assessment::Feasible(_, score) => score.stock_of_key,
            Assessment::Infeasible(why) => panic!("not feasible: {why:?}"),
        }
    };
    assert_eq!(count(&of("aaaaaaaa", "k1"), 0, 0), 5);
    assert_eq!(count(&of("aaaaaaaa", "k1"), 4, 1), 8);
    // What was taken leaves the stock that is ready, never what is being built.
    assert_eq!(count(&of("aaaaaaaa", "k1"), 0, 9), 2);
    assert_eq!(count(&of("cccccccc", "k1"), 1, 0), 1);
}

#[test]
fn a_walk_with_no_candidate_decides_what_the_create_does() {
    let finish = |assessments: Vec<Assessment>, summary| {
        let mut selector = Selector::new();
        for assessment in assessments {
            selector.offer(&operation(1), &key("n1"), assessment);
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
    // A create that names its node is not judged by the nodes that it does not name.
    assert_eq!(
        finish(
            vec![Assessment::Infeasible(Infeasibility::Pinned); 3],
            AttemptSummary::default()
        ),
        Selection::Requeue
    );
    for returns in [Infeasibility::WithdrawnBackend, Infeasibility::Draining] {
        assert_eq!(
            finish(
                vec![
                    Assessment::Infeasible(Infeasibility::Constraint),
                    Assessment::Infeasible(returns)
                ],
                AttemptSummary::default()
            ),
            Selection::Requeue
        );
    }
    assert_eq!(
        finish(
            vec![
                standing_at(0, Standing::Tried),
                standing_at(0, Standing::Shut),
            ],
            AttemptSummary::default()
        ),
        Selection::AwaitingTrial
    );
    assert_eq!(
        finish(
            vec![standing_at(0, Standing::Tried)],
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
    assert!(ranks_whole_list(16, false));
    assert!(!ranks_whole_list(17, false));
    assert!(ranks_whole_list(1_000, true));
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
fn spread_places_are_in_order_and_one_in_each_part_of_the_list() {
    for (len, count) in [
        (0, 256),
        (1, 256),
        (255, 256),
        (256, 256),
        (257, 256),
        (5_000, 256),
    ] {
        for seed in 0..8 {
            let places: Vec<usize> = spread_places(&operation(seed), len, count).collect();
            assert_eq!(places.len(), count.min(len), "{len} nodes");
            assert!(places.is_sorted_by(|before, after| before < after));
            assert!(places.iter().all(|place| *place < len));
            let parts = places.iter().enumerate();
            assert!(
                parts
                    .clone()
                    .all(|(part, place)| *place * count.min(len) / len >= part.saturating_sub(1))
            );
        }
    }
    // The list in runs of 16, as nodes named by their rack: each place of a run is drawn about
    // as often as the others, and two operations draw otherwise.
    let mut drawn = [0usize; 16];
    for seed in 0..64 {
        for place in spread_places(&operation(seed), 4_096, 256) {
            drawn[place % 16] += 1;
        }
    }
    assert!(
        drawn.iter().all(|times| (900..1_150).contains(times)),
        "{drawn:?}"
    );
    let first: Vec<usize> = spread_places(&operation(1), 5_000, 256).collect();
    assert!(!spread_places(&operation(2), 5_000, 256).eq(first));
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

/// What a node says it presents lets it take what asks for just that; a node that says nothing
/// presents nothing.
#[test]
fn a_node_takes_what_it_presents() {
    let present: Vec<(&str, Change)> = vec![
        (
            "one of several memory backends",
            Box::new(|_, demand| {
                demand.constraints.memory_backends = vec!["device".to_owned(), "map".to_owned()];
            }),
        ),
        (
            "one of several root realizations",
            Box::new(|_, demand| {
                demand.constraints.root_realizations = vec!["none".to_owned(), "served".to_owned()];
            }),
        ),
        (
            "its agent wire",
            Box::new(|_, demand| demand.constraints.agent_wire_major = Some(1)),
        ),
        (
            "its CPU template",
            Box::new(|_, demand| demand.constraints.cpu_template = Some("t2".to_owned())),
        ),
        (
            "its origin",
            Box::new(|_, demand| demand.constraints.origin = Some("s3-main".to_owned())),
        ),
        (
            "its restore format",
            Box::new(|_, demand| {
                demand.constraints.restore_format = Some(RestoreFormat {
                    family: "firecracker".to_owned(),
                    revision: 1,
                });
            }),
        ),
        (
            "all the mounts of a provider",
            Box::new(|_, demand| {
                demand.constraints.mounts = vec![MountDemand {
                    provider: "fuse".to_owned(),
                    count: 4,
                }];
            }),
        ),
    ];
    for (what, ask) in present {
        let mut node = snapshot("n1");
        let mut demand = Demand::new();
        ask(&mut node, &mut demand);
        assert_eq!(
            standing(&assess_with(&node, &Context::new(), &demand)),
            Some(Standing::Immediate),
            "{what}"
        );
        let own = NodeTraits {
            catalog: catalog(),
            kind: Some(NodeKind::Hardware),
            ..NodeTraits::default()
        };
        node.traits = Arc::new(own);
        assert_eq!(
            why(&assess_with(&node, &Context::new(), &demand)),
            Some(Infeasibility::Constraint),
            "{what}"
        );
    }
}

/// A provider a node withdrew serves no mount, whatever room it has.
#[test]
fn a_withdrawn_provider_serves_no_mount() {
    let mut node = snapshot("n1");
    let mut demand = Demand::new();
    demand.constraints.mounts = vec![MountDemand {
        provider: "fuse".to_owned(),
        count: 1,
    }];
    assert!(standing(&assess_with(&node, &Context::new(), &demand)).is_some());
    traits(&mut node).mounts[0].withdrawn = true;
    // Its server comes back; one the node has none of, or too little of, does not.
    assert_eq!(
        why(&assess_with(&node, &Context::new(), &demand)),
        Some(Infeasibility::WithdrawnBackend)
    );
    let mounts = demand.constraints.mounts.clone();
    let room = traits(&mut node).mounts[0].max_mounts;
    for (provider, count) in [("fuse", room + 1), ("nfs", 1)] {
        demand.constraints.mounts = mounts.clone();
        demand.constraints.mounts.push(MountDemand {
            provider: provider.to_owned(),
            count,
        });
        assert_eq!(
            why(&assess_with(&node, &Context::new(), &demand)),
            Some(Infeasibility::Constraint),
            "{provider}"
        );
    }
}

/// The base of a checkpoint is near its memory and is not its memory: the rest still needs a
/// backend.
#[test]
fn a_held_base_ranks_near_and_still_needs_a_backend() {
    let image = |last: u8| -> ArtifactId {
        format!("art1-aaaaaaaa-0190f5a87c3e7d4a9b2c1234567890{last:02x}")
            .parse()
            .unwrap()
    };
    let mut node = snapshot("n1");
    Arc::make_mut(&mut node.images).insert(image(1), false);
    let mut demand = Demand::new();
    demand.constraints.memory_backends = vec!["device".to_owned()];
    demand.constraints.memory_image = Some(image(2));
    demand.constraints.memory_base = Some(image(1));
    assert_eq!(score(&node, &demand).memory, MemoryDistance::Decoded);
    traits(&mut node).memory_backends.clear();
    assert_eq!(
        why(&assess_with(&node, &Context::new(), &demand)),
        Some(Infeasibility::Constraint)
    );
}

/// The checks go in one order, so a node that lacks several things names the same one to
/// everybody.
#[test]
fn the_first_constraint_a_node_lacks_is_the_one_named() {
    let template = "aaaaaaaa/base@1";
    let mut constraints = PlacementConstraints {
        pinned_node: Some(NodeId::parse("n2").unwrap()),
        virt: VirtRequirement::Pvm,
        required_capabilities: vec!["gpu".to_owned()],
        cpu_template: Some("t9".to_owned()),
        restore_format: Some(RestoreFormat {
            family: "other".to_owned(),
            revision: 1,
        }),
        template: Some(template.parse().unwrap()),
        origin: Some("gcs".to_owned()),
        memory_backends: vec!["map".to_owned()],
        root_realizations: vec!["none".to_owned()],
        agent_wire_major: Some(9),
        mounts: vec![MountDemand {
            provider: "nfs".to_owned(),
            count: 1,
        }],
        ..PlacementConstraints::default()
    };
    let mut node = snapshot("n1");
    node.holdings = Some(SharedMap::new());
    let name = |constraints: &PlacementConstraints| {
        let unmet = unmet_constraint(&node, constraints, Some(template));
        unmet.map(|unmet| {
            let text = format!("{unmet:?}");
            text.split(['(', ' ']).next().unwrap().to_owned()
        })
    };
    type Cure = fn(&mut PlacementConstraints);
    let cures: [(&str, Cure); 11] = [
        ("Pinned", |of| of.pinned_node = None),
        ("Kind", |of| of.virt = VirtRequirement::Any),
        ("Capability", |of| of.required_capabilities.clear()),
        ("CpuTemplate", |of| of.cpu_template = None),
        ("RestoreFormat", |of| of.restore_format = None),
        ("Template", |of| of.template = None),
        ("Origin", |of| of.origin = None),
        ("MemoryBackends", |of| of.memory_backends.clear()),
        ("RootRealizations", |of| of.root_realizations.clear()),
        ("AgentWire", |of| of.agent_wire_major = None),
        ("MountProvider", |of| of.mounts.clear()),
    ];
    for (named, cure) in cures {
        assert_eq!(name(&constraints).as_deref(), Some(named));
        cure(&mut constraints);
    }
    assert_eq!(name(&constraints), None);
}

/// A restore needs a memory backend unless its own memory is decoded at the node, mapped or not.
#[test]
fn only_the_memory_itself_relieves_a_restore_of_its_backend() {
    let image = |last: u8| -> ArtifactId {
        format!("art1-aaaaaaaa-0190f5a87c3e7d4a9b2c1234567890{last:02x}")
            .parse()
            .unwrap()
    };
    let mut demand = Demand::new();
    demand.constraints.memory_backends = vec!["device".to_owned()];
    demand.constraints.memory_image = Some(image(1));
    for (held, takes) in [
        (None, false),
        (Some((image(1), true)), true),
        (Some((image(1), false)), true),
        (Some((image(2), true)), false),
    ] {
        let mut node = snapshot("n1");
        traits(&mut node).memory_backends.clear();
        if let Some((image, mapped)) = held {
            Arc::make_mut(&mut node.images).insert(image, mapped);
        }
        let assessed = assess_with(&node, &Context::new(), &demand);
        assert_eq!(standing(&assessed).is_some(), takes, "{held:?}");
    }
}

/// Of nodes without room the one that lacks least ranks first, whatever resource it lacks: it is
/// the first where enough may end.
#[test]
fn a_node_that_nearly_has_room_ranks_before_one_that_has_none() {
    let asked = vector(&[("memory", 1_000), ("vcpu", 100)]);
    let lacking = |memory: u64, vcpu: u64, claimed: u64| {
        let mut node = snapshot("n1");
        node.free = vector(&[("memory", memory), ("vcpu", vcpu)]);
        node.lacking_ppm(&vector(&[("vcpu", claimed)]), &asked)
    };
    assert_eq!(lacking(1_000, 100, 0), 0);
    assert_eq!(lacking(900, 100, 0), 100_000);
    assert_eq!(lacking(900, 40, 0), 600_000);
    assert_eq!(lacking(900, 100, 50), 500_000);
    assert_eq!(lacking(0, 100, 0), 1_000_000);
    let settings = PlacementSettings::default();
    let ranks = [0, 100_000, 600_000, 1_000_000].map(no_room_rank);
    assert!(ranks.is_sorted_by(|a, b| a < b));
    assert!((0..=100).all(|percent| fill_rank(percent * 10_000, &settings) < ranks[0]));
}
