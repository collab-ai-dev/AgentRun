use std::collections::BTreeMap;

use agentrun_identity::{InstanceId, NodeId, NodeTag, TenantId};
use agentrun_scheduling::{DomainId, NodeKey, ResourceVector};

use super::*;

fn admitted(name: &str) -> Arc<NodeEntry> {
    Arc::new(NodeEntry {
        node_id: NodeId::parse(name).unwrap(),
        instance: Uuid::now_v7(),
        tag: NodeTag::parse("node0001").unwrap(),
        control_origin: format!("https://{name}.test"),
        data_plane_address: format!("https://{name}.data.test:443"),
        fact_address: None,
        peer: None,
        restore_format: None,
        kind: None,
        cpu_templates: Vec::new(),
        memory_bytes: 64 << 30,
    })
}

/// A size of room: vCPUs, and MiB of memory and disk.
fn room(vcpus: u32, mem_mib: u64, disk_mib: u64) -> Room {
    Room {
        vcpus,
        mem_mib,
        disk_mib,
    }
}

/// The placement step's facts of `node`: `free` of 16 vCPUs, 64 GiB of memory and 1 TiB of
/// disk, at `pressure`, holding the decoded images `images`.
fn stated(
    node: &NodeEntry,
    free: Room,
    pressure: PressureLevel,
    images: &[ArtifactId],
) -> Arc<NodeSnapshot> {
    let vector = |room: Room, slots: u64| {
        let mut entries = room.needs();
        entries[0].1 = slots;
        entries[1].1 = slots;
        ResourceVector::of(&entries).unwrap()
    };
    Arc::new(NodeSnapshot {
        key: NodeKey::new(node.node_id.clone(), InstanceId::from_uuid(node.instance)),
        domain: DomainId::default_domain(),
        kind: None,
        tag: agentrun_identity::NodeTag::from_value(1).unwrap(),
        live: true,
        placeable: true,
        operator_drain: false,
        capabilities: Vec::new(),
        cpu_templates: Vec::new(),
        restore_formats: Vec::new(),
        origins: Vec::new(),
        memory_backends: Vec::new(),
        withdrawn_memory_backends: Vec::new(),
        root_realizations: Vec::new(),
        withdrawn_root_realizations: Vec::new(),
        agent_wire_majors: Vec::new(),
        mounts: Vec::new(),
        catalog: Vec::new(),
        allocatable: vector(room(16, 65_536, 1 << 20), 100),
        free: vector(free, 50),
        pressure,
        traffic_degraded: false,
        holdings: None,
        holdings_revision: 1,
        images: images.iter().map(|image| (*image, false)).collect(),
        capacity_revision: 1,
        host_memory: None,
        warm_stock: BTreeMap::new(),
        refusals: std::sync::Arc::default(),
    })
}

fn placement(room: Room) -> RestorePlacement<'static> {
    RestorePlacement {
        source: None,
        excluded: &[],
        artifact: None,
        room,
        admits: Admits::default(),
    }
}

fn names(targets: &[Arc<NodeEntry>]) -> Vec<String> {
    targets
        .iter()
        .map(|node| node.node_id.to_string())
        .collect()
}

#[test]
fn nodes_with_room_rank_calm_first_then_the_image_then_the_source() {
    use PressureLevel::{Elevated, Normal};
    let artifact = ArtifactId::new_v7(false, TenantId::parse("tenant01").unwrap());
    let [source, imaged, calm, pressed, small] =
        ["node-a", "node-b", "node-c", "node-d", "node-e"].map(admitted);
    let free = room(8, 8_192, 65_536);
    let facts = vec![
        stated(&source, free, Normal, &[]),
        stated(&imaged, free, Normal, &[artifact]),
        stated(&calm, free, Normal, &[]),
        stated(&pressed, free, Elevated, &[artifact]),
        // Room for the paused size, not for the size it is resized to.
        stated(&small, room(2, 1_024, 65_536), Normal, &[artifact]),
    ];
    let nodes = [&small, &pressed, &calm, &imaged, &source].map(Arc::clone);
    let wanted = RestorePlacement {
        source: Some("node-a"),
        artifact: Some(&artifact),
        ..placement(room(2, 2_048, 1_024))
    };
    let targets = restore_targets(nodes.clone(), &facts, &wanted);
    assert_eq!(names(&targets), ["node-b", "node-a", "node-c"]);

    // An incarnation left out is not asked; a node not placeable is passed over.
    let mut unplaceable = (*facts[1]).clone();
    unplaceable.placeable = false;
    let mut facts_now = facts.clone();
    facts_now[1] = Arc::new(unplaceable);
    let excluded = [source.instance];
    let without_source = RestorePlacement {
        excluded: &excluded,
        ..wanted
    };
    let targets = restore_targets(nodes.clone(), &facts_now, &without_source);
    assert_eq!(names(&targets), ["node-c", "node-d"]);

    // A node the facts do not name yet comes after every node they do.
    let mut with_unseen = nodes.to_vec();
    with_unseen.push(admitted("node-f"));
    let targets = restore_targets(with_unseen, &facts[..1], &wanted);
    assert_eq!(names(&targets), ["node-a", "node-b", "node-c"]);
}

#[test]
fn with_no_facts_the_node_the_sandbox_left_is_first() {
    let nodes = ["node-c", "node-b", "node-a"].map(admitted);
    let excluded = [nodes[0].instance];
    let wanted = RestorePlacement {
        source: Some("node-b"),
        excluded: &excluded,
        ..placement(room(64, 1 << 30, 1 << 30))
    };
    assert_eq!(
        names(&restore_targets(nodes, &[], &wanted)),
        ["node-b", "node-a"]
    );
}

#[test]
fn a_node_full_in_any_resource_is_passed_over_and_the_emptiest_is_first() {
    let nodes = ["node-a", "node-b", "node-c", "node-d"].map(admitted);
    let normal = PressureLevel::Normal;
    let mut slotless = (*stated(&nodes[3], room(16, 65_536, 1 << 20), normal, &[])).clone();
    slotless.free = ResourceVector::of(&[
        (VCPU, 16_000),
        (MEMORY, 65_536 * MIB),
        (DISK, (1 << 20) * MIB),
    ])
    .unwrap();
    let facts = vec![
        // The most memory and vCPUs, and no disk left: rooms held for moves took it.
        stated(&nodes[0], room(16, 65_536, 1_000), normal, &[]),
        stated(&nodes[1], room(4, 4_096, 65_536), normal, &[]),
        stated(&nodes[2], room(8, 16_384, 65_536), normal, &[]),
        // No sandbox slot left.
        Arc::new(slotless),
    ];
    let targets = restore_targets(nodes, &facts, &placement(room(2, 512, 2_048)));
    assert_eq!(names(&targets), ["node-c", "node-b"]);
}

#[test]
fn a_memory_restore_passes_over_a_node_of_another_class() {
    let of = |name: &str, templates: &[&str], format: Option<(&str, u64)>| {
        let mut node = (*admitted(name)).clone();
        node.cpu_templates = templates.iter().map(|t| (*t).to_owned()).collect();
        node.restore_format = format.map(|(family, revision)| (family.to_owned(), revision));
        Arc::new(node)
    };
    let nodes = [
        of("node-a", &["T2A"], Some(("firecracker", 3))),
        of("node-b", &["T2CL", "T2"], Some(("firecracker", 3))),
        of("node-c", &["T2"], Some(("firecracker", 1))),
        of("node-d", &["T2"], Some(("cloud-hypervisor", 3))),
        // States no class: it refuses what it cannot restore.
        of("node-e", &[], None),
    ];
    let class = |restore_format| {
        Some(MemoryClass {
            cpu_template: "T2",
            restore_format,
            kind: None,
        })
    };
    let wanted = RestorePlacement {
        admits: Admits {
            class: class(Some(("firecracker", 2))),
            ..Admits::default()
        },
        ..placement(room(1, 512, 512))
    };
    let of_class = restore_targets(nodes.clone(), &[], &wanted);
    assert_eq!(names(&of_class), ["node-b", "node-e"]);
    // A format that is not known bounds nothing; the template still does.
    let wanted = RestorePlacement {
        admits: Admits {
            class: class(None),
            ..Admits::default()
        },
        ..wanted
    };
    let of_template = restore_targets(nodes, &[], &wanted);
    assert_eq!(names(&of_template), ["node-b", "node-c", "node-d"]);
}

#[test]
fn a_node_of_another_kind_than_the_tenant_asks_for_is_no_target() {
    use VirtRequirement::{Any, Hardware, Pvm};
    let of = |name: &str, kind| {
        let mut node = (*admitted(name)).clone();
        node.kind = kind;
        Arc::new(node)
    };
    let nodes = [
        of("node-a", Some(NodeKind::Hardware)),
        of("node-b", Some(NodeKind::Pvm)),
        // Its registration names no kind.
        of("node-c", None),
    ];
    let room = room(1, 512, 512);
    let ask = |virt, facts: &[Arc<NodeSnapshot>]| {
        let wanted = RestorePlacement {
            admits: Admits { virt, class: None },
            ..placement(room)
        };
        names(&restore_targets(nodes.clone(), facts, &wanted))
    };
    assert_eq!(ask(Hardware, &[]), ["node-a"]);
    assert_eq!(ask(Pvm, &[]), ["node-b"]);
    assert_eq!(ask(Any, &[]), ["node-a", "node-b", "node-c"]);

    // What the node's facts state comes before its registration.
    let mut fact = (*stated(&nodes[2], room, PressureLevel::Normal, &[])).clone();
    fact.kind = Some(NodeKind::Pvm);
    assert_eq!(ask(Pvm, &[Arc::new(fact)]), ["node-c", "node-b"]);
}

#[test]
fn a_memory_restore_stays_on_the_kind_it_was_taken_on() {
    let of = |name: &str, kind| {
        let mut node = (*admitted(name)).clone();
        node.kind = kind;
        Arc::new(node)
    };
    let nodes = [
        of("node-a", Some(NodeKind::Hardware)),
        of("node-b", Some(NodeKind::Pvm)),
        of("node-c", None),
    ];
    let wanted = RestorePlacement {
        admits: Admits {
            class: Some(MemoryClass {
                cpu_template: "",
                restore_format: None,
                kind: Some(NodeKind::Pvm),
            }),
            ..Admits::default()
        },
        ..placement(room(1, 512, 512))
    };
    // A node that names no kind refuses what it cannot restore.
    assert_eq!(
        names(&restore_targets(nodes, &[], &wanted)),
        ["node-b", "node-c"]
    );
}
