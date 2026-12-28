#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_identity::{ArtifactId, InstanceId, NodeTag, TemplateVersion, TenantId, Uuid};
use agentrun_scheduling::{
    DISK, Holding, HoldingFlags, HostMemory, MountDemand, MountProvider, NodeKind, NodeTraits,
    RestoreFormat, VirtRequirement,
};

use super::*;

const NOW: UnixMs = UnixMs(1_000_000);

/// A node of 64 vCPUs, 1 TiB of memory and of disk and 1,000 slots that sells all of it but what
/// `free_mib` leaves of its memory, with room on both its disks.
fn node(name: &str, free_mib: u64) -> NodeSnapshot {
    NodeSnapshot {
        free: sized(64, free_mib, 1_000),
        free_disk_mib: Some(1 << 20),
        ..NodeSnapshot::open(
            key(name),
            NodeTag::from_value(1).unwrap(),
            Arc::default(),
            sized(64, 1 << 20, 1_000),
        )
    }
}

fn key(name: &str) -> NodeKey {
    NodeKey::new(
        NodeId::parse(name).unwrap(),
        InstanceId::from_uuid(Uuid::from_bytes([7; 16])),
    )
}

fn sized(vcpus: u64, mem_mib: u64, slots: u64) -> ResourceVector {
    ResourceVector::of(&[
        (SANDBOX, slots),
        (VCPU, vcpus * 1_000),
        (MEMORY, mem_mib * MIB),
        (DISK, MIB * MIB),
    ])
    .unwrap()
}

fn with_traits(node: NodeSnapshot, traits: NodeTraits) -> NodeSnapshot {
    NodeSnapshot {
        traits: Arc::new(traits),
        ..node
    }
}

fn texts(of: &[&str]) -> Vec<String> {
    of.iter().map(|text| (*text).to_owned()).collect()
}

fn operation(n: u8) -> OperationId {
    OperationId::mutation(TenantId::parse("tenant01").unwrap(), "test", &n.to_string())
}

fn image() -> ArtifactId {
    ArtifactId::new_v7(false, TenantId::parse("tenant01").unwrap())
}

/// A start of 1 vCPU and `mem_mib` that asks `constraints`.
fn start(mem_mib: u64, constraints: PlacementConstraints) -> Start {
    start_of(1, 1, mem_mib, constraints)
}

fn start_of(n: u8, vcpus: u64, mem_mib: u64, constraints: PlacementConstraints) -> Start {
    let request = ResourceVector::of(&[
        (SANDBOX, 1),
        (VCPU, vcpus * 1_000),
        (MEMORY, mem_mib * MIB),
        (DISK, MIB),
    ])
    .unwrap();
    Start::new(operation(n), request, constraints).unwrap()
}

fn anything() -> PlacementConstraints {
    PlacementConstraints::default()
}

/// A replica's planner of `nodes`.
struct Rig {
    nodes: NodeList,
    board: FaultBoard,
    claims: InFlightClaims,
    settings: PlannerSettings,
}

impl Rig {
    fn new(nodes: impl IntoIterator<Item = NodeSnapshot>) -> Self {
        Rig {
            nodes: nodes.into_iter().map(Arc::new).collect(),
            board: FaultBoard::new(),
            claims: InFlightClaims::new(),
            settings: PlannerSettings::default(),
        }
    }

    fn planner<T>(&self, ask: impl FnOnce(&Planner<'_>) -> T) -> T {
        ask(&Planner {
            nodes: &self.nodes,
            board: &self.board,
            claims: &self.claims,
            settings: &self.settings,
            domain: &DomainId::default_domain(),
            now: NOW,
        })
    }

    fn targets(&self, start: &Start) -> Vec<String> {
        self.planner(|planner| names(&planner.targets(start, &|_| true)))
    }

    fn children(&self, start: &Start, children: Children) -> Vec<Vec<String>> {
        let laid = self.planner(|planner| planner.children(start, children, &|_| true));
        laid.iter().map(|nodes| names(nodes)).collect()
    }
}

fn names(nodes: &[NodeKey]) -> Vec<String> {
    nodes.iter().map(|node| node.node_id.to_string()).collect()
}

/// The names in order: for a choice that only says who is a target.
fn sorted(mut names: Vec<String>) -> Vec<String> {
    names.sort();
    names
}

#[test]
fn a_restore_stays_on_the_kind_of_host_its_tenant_asked_for() {
    let kind = |name, kind| {
        with_traits(
            node(name, 8_192),
            NodeTraits {
                kind: Some(kind),
                ..NodeTraits::default()
            },
        )
    };
    let rig = Rig::new([
        kind("node-hw", NodeKind::Hardware),
        kind("node-pvm", NodeKind::Pvm),
        node("node-unnamed", 8_192),
    ]);
    let of = |virt| sorted(rig.targets(&start(1_024, PlacementConstraints { virt, ..anything() })));
    assert_eq!(of(VirtRequirement::Pvm), ["node-pvm"]);
    assert_eq!(of(VirtRequirement::Hardware), ["node-hw"]);
    assert_eq!(
        of(VirtRequirement::Any),
        ["node-hw", "node-pvm", "node-unnamed"]
    );
}

#[test]
fn a_restore_goes_only_where_the_node_can_do_what_it_needs() {
    let dns = Rig::new([
        node("node-a", 32_768),
        with_traits(
            node("node-b", 4_096),
            NodeTraits {
                capabilities: texts(&["net.dns"]),
                ..NodeTraits::default()
            },
        ),
    ]);
    let needs = PlacementConstraints {
        required_capabilities: texts(&["net.dns"]),
        ..anything()
    };
    assert_eq!(dns.targets(&start(1_024, needs)), ["node-b"]);

    let wires = |name, majors: &[u32]| {
        with_traits(
            node(name, 8_192),
            NodeTraits {
                agent_wire_majors: majors.to_vec(),
                ..NodeTraits::default()
            },
        )
    };
    let rig = Rig::new([
        wires("node-1", &[1]),
        wires("node-1-2", &[1, 2]),
        wires("node-2", &[2]),
        wires("node-none", &[]),
    ]);
    let memory = PlacementConstraints {
        agent_wire_major: Some(1),
        ..anything()
    };
    assert_eq!(
        sorted(rig.targets(&start(1_024, memory))),
        ["node-1", "node-1-2"]
    );
    // A start that reads the disk alone is held to no wire.
    assert_eq!(rig.targets(&start(1_024, anything())).len(), 3);

    let formats = |name, revision: Option<(&str, u64)>| {
        with_traits(
            node(name, 8_192),
            NodeTraits {
                restore_formats: revision
                    .map(|(family, revision)| RestoreFormat {
                        family: family.to_owned(),
                        revision,
                    })
                    .into_iter()
                    .collect(),
                cpu_templates: texts(&[if name == "node-4" { "t2" } else { "t1" }]),
                ..NodeTraits::default()
            },
        )
    };
    let rig = Rig::new([
        formats("node-0", Some(("v12", 0))),
        formats("node-1", Some(("v12", 7))),
        formats("node-2", Some(("v13", 0))),
        formats("node-3", None),
        formats("node-4", Some(("v12", 7))),
    ]);
    let class = PlacementConstraints {
        cpu_template: Some("t1".to_owned()),
        restore_format: Some(RestoreFormat {
            family: "v12".to_owned(),
            revision: 3,
        }),
        ..anything()
    };
    assert_eq!(rig.targets(&start(1_024, class)), ["node-1"]);
}

#[test]
fn a_restore_with_live_mounts_goes_where_their_provider_has_room() {
    let s3 = |name, max_mounts, withdrawn, held| NodeSnapshot {
        mounts_held: vec![held],
        ..with_traits(
            node(name, 8_192),
            NodeTraits {
                mounts: vec![MountProvider {
                    name: "s3".to_owned(),
                    max_mounts,
                    withdrawn,
                }],
                ..NodeTraits::default()
            },
        )
    };
    let nodes = [
        s3("node-room", 2, false, 1),
        s3("node-full", 1, false, 1),
        s3("node-withdrawn", 2, true, 0),
        node("node-without", 8_192),
    ];
    let mounted = PlacementConstraints {
        mounts: vec![MountDemand {
            provider: "s3".to_owned(),
            count: 1,
        }],
        ..anything()
    };
    let rig = Rig::new(nodes.clone());
    assert_eq!(rig.targets(&start(1_024, mounted)), ["node-room"]);
    // With no mount every one of them is a target.
    for only in nodes {
        let name = only.key.node_id.to_string();
        assert_eq!(Rig::new([only]).targets(&start(1_024, anything())), [name]);
    }
}

#[test]
fn a_node_whose_disks_are_full_or_not_stated_is_no_target() {
    let disk = |name, free_disk_mib| NodeSnapshot {
        free_disk_mib,
        ..node(name, 8_192)
    };
    let mut rig = Rig::new([
        disk("node-full", Some(0)),
        disk("node-low", Some(8_000)),
        disk("node-roomy", Some(40_000)),
        disk("node-silent", None),
    ]);
    let one = start(1_024, anything());
    assert_eq!(sorted(rig.targets(&one)), ["node-low", "node-roomy"]);
    rig.settings.min_free_disk_mib = 10_000;
    assert_eq!(rig.targets(&one), ["node-roomy"]);
    // No floor still leaves out the node with none.
    rig.settings.min_free_disk_mib = 0;
    assert_eq!(sorted(rig.targets(&one)), ["node-low", "node-roomy"]);
}

#[test]
fn a_plan_counts_what_is_under_way() {
    let busy = |name, starting| NodeSnapshot {
        starting,
        ..node(name, 8_192)
    };
    let one = start(64, anything());
    let rig = Rig::new([busy("node-16", 16), busy("node-15", 15)]);
    assert_eq!(rig.targets(&one), ["node-15"]);

    // Starts of this replica that no report shows count as those the node reported.
    for (reported, own, is_target) in [(0, 0, true), (0, 15, true), (0, 16, false), (10, 10, false)]
    {
        let rig = Rig::new([busy("node-a", reported)]);
        for n in 0..own {
            let sent = start_of(100 + n, 1, 64, anything());
            rig.planner(|planner| planner.claim(&sent, &key("node-a"), 1));
        }
        assert_eq!(
            rig.targets(&one).len(),
            usize::from(is_target),
            "{reported} reported and {own} sent"
        );
    }

    // Two plans of one beat do not spend the same room.
    let small = NodeSnapshot {
        free: sized(4, 4_096, 10),
        ..node("node-a", 0)
    };
    let rig = Rig::new([small, node("node-b", 3_000)]);
    let first = start_of(1, 2, 2_048, anything());
    assert_eq!(rig.targets(&start_of(2, 3, 3_000, anything())).len(), 2);
    rig.planner(|planner| planner.claim(&first, &key("node-a"), 1));
    assert_eq!(rig.targets(&start_of(2, 3, 3_000, anything())), ["node-b"]);
}

#[test]
fn a_start_with_volumes_leaves_a_node_whose_places_others_were_sent_for() {
    let serves = |name| {
        let node = node(name, 8_192);
        let traits = NodeTraits {
            mounts: vec![MountProvider {
                name: "s3".to_owned(),
                max_mounts: 4,
                withdrawn: false,
            }],
            ..NodeTraits::clone(&node.traits)
        };
        with_traits(node, traits)
    };
    let volumes = |count| PlacementConstraints {
        mounts: vec![MountDemand {
            provider: "s3".to_owned(),
            count,
        }],
        ..PlacementConstraints::default()
    };
    let rig = Rig::new([serves("node-a"), serves("node-b")]);
    let one = start_of(1, 1, 64, volumes(1));
    rig.planner(|planner| planner.claim(&one, &key("node-a"), 3));
    assert_eq!(rig.targets(&start_of(2, 1, 64, volumes(1))).len(), 2);
    assert_eq!(rig.targets(&start_of(2, 1, 64, volumes(2))), ["node-b"]);
    assert_eq!(rig.targets(&start_of(2, 1, 64, anything())).len(), 2);
}

#[test]
fn a_plan_ranks_by_health_before_room() {
    use PressureLevel::{Critical, Elevated};
    let one = start(1_024, anything());
    let unreached = NodeSnapshot {
        traffic_degraded: true,
        ..node("node-a", 32_768)
    };
    let pressed = |name, free, pressure| NodeSnapshot {
        pressure,
        ..node(name, free)
    };
    let rig = Rig::new([unreached.clone(), pressed("node-b", 4_096, Critical)]);
    assert_eq!(rig.targets(&one), ["node-b", "node-a"]);
    assert_eq!(Rig::new([unreached]).targets(&one), ["node-a"]);

    let rig = Rig::new([
        pressed("node-a", 32_768, Critical),
        pressed("node-b", 16_384, Elevated),
        node("node-c", 4_096),
    ]);
    assert_eq!(rig.targets(&one), ["node-c", "node-b", "node-a"]);
    assert_eq!(
        Rig::new([pressed("node-a", 32_768, Critical)]).targets(&one),
        ["node-a"]
    );

    // Equal ledgers: the host that holds more memory is tried last.
    let host = |name, used_mib| NodeSnapshot {
        host_memory: Some(HostMemory {
            total_mib: 1 << 20,
            used_mib,
        }),
        ..node(name, 1 << 20)
    };
    let rig = Rig::new([host("node-a", 1_040_000), host("node-b", 100_000)]);
    assert_eq!(
        rig.targets(&start(16_384, anything())),
        ["node-b", "node-a"]
    );

    // By how many more it holds, not by the most of one resource.
    let narrow = NodeSnapshot {
        free: sized(2, 32_768, 100),
        ..node("node-a", 0)
    };
    let even = NodeSnapshot {
        free: sized(8, 8_192, 100),
        ..node("node-b", 0)
    };
    assert_eq!(
        Rig::new([narrow, even]).targets(&start_of(1, 2, 1_024, anything())),
        ["node-b", "node-a"]
    );
}

#[test]
fn a_node_that_failed_starts_is_tried_after_the_others() {
    let rig = Rig::new([node("node-a", 32_768), node("node-b", 4_096)]);
    let one = start(1_024, anything());
    assert_eq!(rig.targets(&one), ["node-a", "node-b"]);
    for _ in 0..3 {
        rig.planner(|planner| planner.answered(&one, &key("node-a"), StartAnswer::Unanswered));
    }
    assert_eq!(rig.targets(&one), ["node-b", "node-a"]);
}

#[test]
fn an_answer_gives_back_the_room_unless_the_start_may_have_run() {
    use StartAnswer::{Busy, Fault, NotSent, Refused, Started, Unanswered};
    for (answer, held) in [
        (Started, false),
        (Refused, false),
        (Busy, false),
        (NotSent, false),
        (Fault, true),
        (Unanswered, true),
    ] {
        let rig = Rig::new([node("node-a", 8_192)]);
        let (one, at) = (start(1_024, anything()), key("node-a"));
        rig.planner(|planner| {
            planner.claim(&one, &at, 1);
            planner.answered(&one, &at, answer);
        });
        assert_eq!(rig.claims.held(&at).is_some(), held, "{answer:?}");
        // What may have run is on the next report but one second later at most.
        rig.claims.settle(&at, 1, NOW.plus(999));
        assert_eq!(rig.claims.held(&at).is_some(), held, "{answer:?}");
        rig.claims.settle(&at, 1, NOW.plus(1_000));
        assert!(rig.claims.held(&at).is_none(), "{answer:?}");
    }
}

#[test]
fn starts_of_one_size_spread_over_nodes_that_are_alike() {
    let rig = Rig::new((0..8).map(|n| node(&format!("node-{n}"), 8_192)));
    let firsts: std::collections::BTreeSet<String> = (0..32)
        .map(|n| rig.targets(&start_of(n, 1, 1_024, anything()))[0].clone())
        .collect();
    assert!(firsts.len() > 4, "{firsts:?}");
    let one = start(1_024, anything());
    assert_eq!(rig.targets(&one), rig.targets(&one));
}

fn device() -> Vec<String> {
    texts(&["device"])
}

#[test]
fn a_restore_reads_what_a_node_offers_now() {
    let offers = |name, traits| with_traits(node(name, 8_192), traits);
    let checkpoint = image();
    let remote = PlacementConstraints {
        memory_backends: device(),
        memory_image: Some(checkpoint),
        ..anything()
    };
    let withdrawn = || {
        offers(
            "node-withdrew",
            NodeTraits {
                withdrawn_memory_backends: device(),
                ..NodeTraits::default()
            },
        )
    };
    let rig = Rig::new([
        withdrawn(),
        offers(
            "node-serves",
            NodeTraits {
                memory_backends: device(),
                ..NodeTraits::default()
            },
        ),
    ]);
    assert_eq!(rig.targets(&start(1_024, remote.clone())), ["node-serves"]);
    // Where none serves it, one that lays the memory out itself is better than none: not one
    // that never offered it, nor one that lacks something else.
    let of_another_cpu = PlacementConstraints {
        cpu_template: Some("t1".to_owned()),
        ..remote.clone()
    };
    let rig = Rig::new([withdrawn(), node("node-never", 32_768)]);
    assert_eq!(
        rig.targets(&start(1_024, remote.clone())),
        ["node-withdrew"]
    );
    assert_eq!(
        rig.children(&start(1_024, remote.clone()), laid(1, None, false)),
        [["node-withdrew"]]
    );
    assert!(rig.targets(&start(1_024, of_another_cpu)).is_empty());

    // A node that holds the memory decoded needs no backend for it.
    let holds = |name, image, mapped| NodeSnapshot {
        images: Arc::new([(image, mapped)].into()),
        ..node(name, 8_192)
    };
    let rig = Rig::new([
        withdrawn(),
        holds("node-holds", checkpoint, false),
        holds("node-other", image(), false),
    ]);
    assert_eq!(rig.targets(&start(1_024, remote)), ["node-holds"]);

    let roots = |name, now: &[&str], gone: &[&str]| {
        offers(
            name,
            NodeTraits {
                root_realizations: texts(now),
                withdrawn_root_realizations: texts(gone),
                ..NodeTraits::default()
            },
        )
    };
    let rig = Rig::new([
        roots("node-assembles", &["assembled"], &["served"]),
        roots("node-serves", &["assembled", "served"], &[]),
    ]);
    let disk = |wanted: &[&str]| {
        start(
            1_024,
            PlacementConstraints {
                root_realizations: texts(wanted),
                ..anything()
            },
        )
    };
    assert_eq!(rig.targets(&disk(&["served"])), ["node-serves"]);
    assert_eq!(rig.targets(&disk(&["served", "assembled"])).len(), 2);
}

#[test]
fn a_template_is_a_filter_where_the_node_said_what_it_holds() {
    let template = TemplateVersion::parse("tenant01/base@3").unwrap();
    let holds = |name, free, held: Option<Vec<(String, bool)>>| NodeSnapshot {
        holdings: held.map(|held| {
            held.into_iter()
                .map(|(template, realized)| {
                    let flags = HoldingFlags {
                        realized,
                        ..HoldingFlags::default()
                    };
                    (Arc::from(template), Holding { flags, hash: 1 })
                })
                .collect()
        }),
        ..node(name, free)
    };
    let rig = Rig::new([
        holds("node-lacks", 32_768, Some(Vec::new())),
        holds("node-silent", 32_768, None),
    ]);
    let configured = PlacementConstraints {
        template: Some(template),
        ..anything()
    };
    assert_eq!(rig.targets(&start(1_024, configured)), ["node-silent"]);

    // A registered one is pulled where it lacks, so it only ranks; a node that does not say what
    // it holds is not asked for it.
    let registered = image();
    let of = |realized| Some(vec![(registered.to_string(), realized)]);
    let rig = Rig::new([
        holds("node-lacks", 65_536, Some(Vec::new())),
        holds("node-registered", 32_768, of(false)),
        holds("node-realized", 8_192, of(true)),
        holds("node-silent", 65_536, None),
    ]);
    let wanted = PlacementConstraints {
        registered_template: Some(registered),
        ..anything()
    };
    assert_eq!(
        rig.targets(&start(1_024, wanted)),
        ["node-realized", "node-registered", "node-lacks"]
    );
}

#[test]
fn a_resume_goes_to_its_memory_then_to_the_node_it_left() {
    use PressureLevel::Elevated;
    let (checkpoint, base) = (image(), image());
    let holds = |name, free, image: ArtifactId, mapped| NodeSnapshot {
        images: Arc::new([(image, mapped)].into()),
        ..node(name, free)
    };
    let resume =
        |constraints| start(1_024, constraints).from_node(NodeId::parse("node-a").unwrap());
    let own = PlacementConstraints {
        memory_image: Some(checkpoint),
        memory_base: Some(base),
        ..anything()
    };
    let rig = Rig::new([
        node("node-a", 32_768),
        holds("node-decoded", 4_096, checkpoint, false),
        holds("node-mapped", 2_560, checkpoint, true),
        holds("node-other", 16_384, image(), false),
    ]);
    assert_eq!(
        rig.targets(&resume(own.clone())),
        ["node-mapped", "node-decoded", "node-a"]
    );
    // The memory it is based on counts too.
    let rig = Rig::new([
        node("node-a", 32_768),
        holds("node-base", 4_096, base, false),
    ]);
    assert_eq!(rig.targets(&resume(own)), ["node-base", "node-a"]);

    // A calm origin goes before a node with more room, under whatever incarnation it is back.
    let mut origin = node("node-a", 4_096);
    origin.key.incarnation = InstanceId::from_uuid(Uuid::from_bytes([9; 16]));
    let other = node("node-b", 32_768);
    let rig = Rig::new([origin.clone(), other.clone()]);
    assert_eq!(rig.targets(&resume(anything())), ["node-a", "node-b"]);
    // Pressed it is tried last, and draining it is not tried.
    let pressed = NodeSnapshot {
        pressure: Elevated,
        ..origin.clone()
    };
    let rig = Rig::new([pressed, other.clone()]);
    assert_eq!(rig.targets(&resume(anything())), ["node-b", "node-a"]);
    let draining = NodeSnapshot {
        placeable: false,
        ..origin
    };
    let rig = Rig::new([draining, other]);
    assert_eq!(rig.targets(&resume(anything())), ["node-b"]);
}

/// The archives of a template's guests hold what each guest wrote, over the template's memory. Five
/// of twenty nodes have that memory: the resumes go there while they have room, though every other
/// node has more, and are spread over the five.
#[test]
fn the_resumes_of_a_template_s_guests_go_to_the_nodes_that_serve_it() {
    const SERVE: usize = 5;
    let base = image();
    let mut taken = [0_u64; 20];
    for n in 0..240 {
        let rig = Rig::new(taken.iter().enumerate().map(|(at, taken)| {
            let serves = at < SERVE;
            let room = if serves { 40 } else { 60 };
            NodeSnapshot {
                images: Arc::new(serves.then_some((base, false)).into_iter().collect()),
                free: sized(64 - taken, (room - taken) * 1_024, 1_000),
                ..node(&format!("node-{at:02}"), 0)
            }
        }));
        // Each checkpoint is its own, which no node holds.
        let archive = start(
            1_024,
            PlacementConstraints {
                memory_image: Some(image()),
                memory_base: Some(base),
                ..anything()
            },
        );
        let first = rig.targets(&archive)[0].clone();
        let at: usize = first.trim_start_matches("node-").parse().unwrap();
        assert_eq!(at < SERVE, n < 200, "resume {n} goes to {first}: {taken:?}");
        taken[at] += 1;
    }
    assert_eq!(taken[..SERVE], [40; SERVE]);
}

#[test]
fn the_caller_admits_the_nodes_and_three_are_kept() {
    let rig = Rig::new((0..9).map(|n| node(&format!("node-{n}"), 4_096 * (n + 1))));
    let one = start(1_024, anything());
    assert_eq!(rig.targets(&one), ["node-8", "node-7", "node-6"]);
    let odd = |key: &NodeKey| key.node_id.as_str().ends_with(['1', '3', '5']);
    let targets = rig.planner(|planner| planner.targets(&one, &odd));
    assert_eq!(names(&targets), ["node-5", "node-3", "node-1"]);
    // A resource a node does not sell bounds nothing there; a domain of its own does.
    let mut no_disk = node("node-a", 4_096);
    let sold = [(SANDBOX, 10), (VCPU, 64_000), (MEMORY, 4_096 * MIB)];
    no_disk.allocatable = ResourceVector::of(&sold).unwrap();
    no_disk.free = no_disk.allocatable.clone();
    let elsewhere = with_traits(
        node("node-b", 4_096),
        NodeTraits {
            domain: DomainId::parse("elsewhere").unwrap(),
            ..NodeTraits::default()
        },
    );
    assert_eq!(Rig::new([no_disk, elsewhere]).targets(&one), ["node-a"]);
}

/// Three are kept while the nodes are read once: the same three that a sort of all of them begins
/// with.
#[test]
fn the_targets_kept_are_the_first_of_all_nodes_in_order() {
    let mut draw = 7u64;
    let mut below = |bound: u64| {
        draw = draw.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        (draw >> 33) % bound
    };
    for round in 0..50 {
        let rig = Rig::new((0..40).map(|n| NodeSnapshot {
            traffic_degraded: below(4) == 0,
            pressure: [PressureLevel::Normal, PressureLevel::Elevated][below(2) as usize],
            starting: below(20) as u32,
            ..node(&format!("node-{n:02}"), 512 * below(6))
        }));
        let start = start_of(round, 1, 1_024, anything());
        let mut ranks = Vec::new();
        let (kept, first) = rig.planner(|planner| {
            planner.each(&start, |place, node, room| {
                if planner.starting(node) < planner.settings.max_starting_per_node {
                    ranks.push(planner.rank(&start, place, node, room));
                }
            });
            ranks.sort();
            let first: Vec<_> = ranks[..TARGETS]
                .iter()
                .map(|rank| planner.nodes[rank.place].key.clone())
                .collect();
            (planner.targets(&start, &|_| true), first)
        });
        assert_eq!(names(&kept), names(&first), "round {round}");
    }
}

/// A fork of `count` children of 1 vCPU and `mem_mib` whose parent runs on `node-a`.
fn fork(mem_mib: u64) -> Start {
    start(mem_mib, anything()).from_holder(NodeId::parse("node-a").unwrap())
}

const fn laid(count: u32, max_per_node: Option<u32>, relax: bool) -> Children {
    Children {
        count,
        max_per_node,
        relax,
    }
}

#[test]
fn a_fork_s_child_goes_past_a_node_that_offers_no_remote_memory() {
    let of = |name, offered: &[&str], withdrawn: &[&str]| {
        with_traits(
            node(name, 2_048),
            NodeTraits {
                memory_backends: texts(offered),
                withdrawn_memory_backends: texts(withdrawn),
                ..NodeTraits::default()
            },
        )
    };
    let rig = Rig::new([
        of("node-a", &[], &["device"]),
        of("node-b", &["device"], &[]),
        of("node-c", &[], &["device"]),
    ]);
    let remote = PlacementConstraints {
        memory_backends: texts(&["device"]),
        ..anything()
    };
    let fork = start(2_048, remote).from_holder(NodeId::parse("node-a").unwrap());
    assert_eq!(
        rig.children(&fork, laid(3, None, false)),
        [vec!["node-a", "node-b"], vec!["node-b"], vec!["node-c"]]
    );
}

#[test]
fn a_fork_packs_within_room_spread_and_pressure() {
    let none: [&str; 0] = [];
    let rig = Rig::new([node("node-a", 4_096), node("node-b", 32_768)]);
    assert_eq!(
        rig.children(&fork(2_048), laid(4, None, false)),
        [
            vec!["node-a", "node-b"],
            vec!["node-a", "node-b"],
            vec!["node-b"],
            vec!["node-b"],
        ]
    );
    // At most one each: the third has no node, or goes where the first went.
    let rig = Rig::new([node("node-a", 32_768), node("node-b", 32_768)]);
    assert_eq!(
        rig.children(&fork(2_048), laid(3, Some(1), false)),
        [vec!["node-a"], vec!["node-b"], none.to_vec()]
    );
    let relaxed = rig.children(&fork(2_048), laid(3, Some(1), true));
    let firsts: Vec<&str> = relaxed.iter().map(|nodes| nodes[0].as_str()).collect();
    assert_eq!(firsts, ["node-a", "node-b", "node-a"]);
    assert_eq!(relaxed[1], ["node-b", "node-a"]);

    // Wider than the cell.
    let rig = Rig::new([node("node-a", 4_096)]);
    assert_eq!(
        rig.children(&fork(2_048), laid(3, None, false)),
        [vec!["node-a"], vec!["node-a"], none.to_vec()]
    );

    // A pressed parent's node gives way.
    let pressed = NodeSnapshot {
        pressure: PressureLevel::Elevated,
        ..node("node-a", 32_768)
    };
    let rig = Rig::new([pressed, node("node-b", 4_096)]);
    assert_eq!(
        rig.children(&fork(2_048), laid(1, None, false)),
        [["node-b", "node-a"]]
    );
}

#[test]
fn a_strict_spread_holds_whichever_nodes_refuse() {
    let cell = ["node-a", "node-b", "node-c", "node-d", "node-e"];
    for (count, bound) in [(4, 1), (7, 2), (10, 2), (12, 2), (9, 3)] {
        let rig = Rig::new(cell.map(|name| node(name, 65_536)));
        let children = rig.children(&fork(2_048), laid(count, Some(bound), false));
        let placed = children.iter().filter(|nodes| !nodes.is_empty()).count();
        assert_eq!(placed, count.min(5 * bound) as usize, "{count} of {bound}");
        // Each child may end at any node it names: all of them may end at the same one.
        for name in cell {
            let may = children
                .iter()
                .filter(|nodes| nodes.iter().any(|n| n == name));
            assert!(may.count() <= bound as usize, "{count} of {bound}: {name}");
        }
    }
    // A place that no first choice needs is somebody's second.
    let rig = Rig::new(cell.map(|name| node(name, 65_536)));
    let children = rig.children(&fork(2_048), laid(3, Some(1), false));
    assert_eq!(children.iter().map(Vec::len).sum::<usize>(), 5);
}

#[test]
fn a_fork_gives_a_node_more_children_than_it_starts_at_once() {
    let rig = Rig::new([node("node-a", 1 << 20), node("node-b", 1 << 20)]);
    let children = rig.children(&fork(64), laid(100, Some(50), false));
    let at = |name: &str| children.iter().filter(|nodes| nodes[0] == name).count();
    assert_eq!((at("node-a"), at("node-b")), (50, 50));

    // One already busy ranks last, and is still given what the others cannot hold.
    let busy = NodeSnapshot {
        starting: 16,
        ..node("node-a", 32_768)
    };
    let rig = Rig::new([busy, node("node-b", 2_048)]);
    assert_eq!(
        rig.children(&fork(2_048), laid(2, None, false)),
        [vec!["node-b", "node-a"], vec!["node-a"]]
    );
}

#[test]
fn the_parent_s_node_needs_no_remote_memory_for_its_children() {
    let rig = Rig::new([node("node-a", 32_768), node("node-b", 32_768)]);
    let remote = PlacementConstraints {
        memory_backends: texts(&["device"]),
        ..anything()
    };
    let fork = start(1_024, remote).from_holder(NodeId::parse("node-a").unwrap());
    assert_eq!(rig.children(&fork, laid(1, None, false)), [["node-a"]]);
}

#[test]
fn the_children_s_room_is_taken_together() {
    let rig = Rig::new([node("node-a", 8_192)]);
    let (fork, at) = (fork(2_048), key("node-a"));
    rig.planner(|planner| planner.claim(&fork, &at, 3));
    let held = rig.claims.held(&at).unwrap();
    assert_eq!((held.get(MEMORY) / MIB, held.get(SANDBOX)), (6_144, 3));
    assert_eq!(rig.claims.count(&at), 1);
}

#[test]
fn a_named_node_is_judged_by_what_it_is_and_not_by_its_room() {
    let asked = PlacementConstraints {
        cpu_template: Some("t1".to_owned()),
        memory_backends: device(),
        ..anything()
    };
    let start = start(1_024, asked);
    let of = |cpu: &str, serves: &[&str], withdrew: &[&str]| {
        with_traits(
            node("node-a", 0),
            NodeTraits {
                cpu_templates: texts(&[cpu]),
                memory_backends: texts(serves),
                withdrawn_memory_backends: texts(withdrew),
                ..NodeTraits::default()
            },
        )
    };
    let backend = device();
    let backend: Vec<&str> = backend.iter().map(String::as_str).collect();
    // It has no room now, which its own ledger says; one that withdrew its backend lays out.
    assert!(start.is_met_by(&of("t1", &backend, &[])));
    assert!(start.is_met_by(&of("t1", &[], &backend)));
    assert!(!start.is_met_by(&of("t2", &backend, &[])));
    assert!(!start.is_met_by(&of("t1", &[], &[])));
    let drains = NodeSnapshot {
        placeable: false,
        ..of("t1", &backend, &[])
    };
    assert!(!start.is_met_by(&drains));
}
