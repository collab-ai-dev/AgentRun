#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_identity::{NodeId, NodeTag, TenantId, Uuid};
use agentrun_scheduling::NodeTraits;

use super::*;
use crate::error::Peer;

fn tenant() -> TenantId {
    TenantId::parse("tenant01").unwrap()
}

/// A restore of 2 vCPUs, 2,048 MiB of memory and 4,096 MiB of disk that asks nothing more.
fn restore<'a>() -> Restore<'a> {
    Restore {
        operation: OperationId::mutation(tenant(), "resume", "one"),
        room: Room {
            vcpus: 2,
            mem_mib: 2_048,
            disk_mib: 4_096,
        },
        virt: VirtRequirement::Any,
        template_ref: "base",
        mounts: &[],
        network: &[],
        rootfs: &[],
        remote_memory: &[],
        memory: None,
    }
}

fn mount(name: &str, provider: Option<&str>) -> internal::NodeMountDeclaration {
    internal::NodeMountDeclaration {
        name: name.to_owned(),
        source: internal::NodeMountSource {
            provider: provider.map(ToOwned::to_owned),
            ..internal::NodeMountSource::default()
        },
        ..internal::NodeMountDeclaration::default()
    }
}

#[test]
fn a_memory_restore_asks_what_its_record_states() {
    let (image, base) = (
        ArtifactId::new_v7(false, tenant()),
        ArtifactId::new_v7(false, tenant()),
    );
    let record = internal::InternalArtifactRecord {
        artifact_id: image.to_string(),
        memory_base: Some(base.to_string()),
        agent_wire: Some("2.4".to_owned()),
        restore_format: Some(internal::RestoreFormat {
            family: "firecracker".to_owned(),
            revision: 3,
            virt: Some(internal::Virt::Pvm),
            guest_link: None,
        }),
        ..internal::InternalArtifactRecord::default()
    };
    let start = Restore {
        remote_memory: &[internal::RemoteMemoryBackend::Device],
        memory: Some(Memory::of_checkpoint("T2", &record)),
        ..restore()
    }
    .start()
    .unwrap();
    assert_eq!(
        *start.constraints(),
        PlacementConstraints {
            // Only the kind of node it was taken on reads it.
            virt: VirtRequirement::Pvm,
            cpu_template: Some("T2".to_owned()),
            restore_format: Some(RestoreFormat {
                family: "firecracker".to_owned(),
                revision: 3,
            }),
            agent_wire_major: Some(2),
            memory_backends: vec!["device".to_owned()],
            memory_image: Some(image),
            memory_base: Some(base),
            ..PlacementConstraints::default()
        }
    );
    let request = start.request();
    assert_eq!(
        [SANDBOX, VCPU, MEMORY, DISK].map(|resource| request.get(resource)),
        [1, 2_000, 2_048 * MIB, 4_096 * MIB]
    );
    // What a record does not state is not asked.
    let silent = Memory::of_checkpoint("", &internal::InternalArtifactRecord::default());
    let start = Restore {
        memory: Some(silent),
        ..restore()
    };
    assert_eq!(
        *start.start().unwrap().constraints(),
        PlacementConstraints::default()
    );
}

#[test]
fn a_start_from_the_disk_alone_is_held_to_the_disk_alone() {
    let template = ArtifactId::new_v7(false, tenant());
    let mounts = [
        mount("data", Some("s3")),
        mount("cache", Some("nfs")),
        mount("models", Some("s3")),
        mount("scratch", None),
    ];
    let start = Restore {
        template_ref: &template.to_string(),
        mounts: &mounts,
        rootfs: &[
            internal::RootfsRealization::Served,
            internal::RootfsRealization::Assembled,
        ],
        remote_memory: &[internal::RemoteMemoryBackend::Device],
        network: &[internal::NodeNetworkRequirement::EgressConnectV6],
        ..restore()
    }
    .start()
    .unwrap();
    let demand = |provider: &str, count| MountDemand {
        provider: provider.to_owned(),
        count,
    };
    assert_eq!(
        *start.constraints(),
        PlacementConstraints {
            registered_template: Some(template),
            root_realizations: vec!["assembled".to_owned(), "served".to_owned()],
            mounts: vec![demand("nfs", 1), demand("s3", 2)],
            required_capabilities: vec!["egress_connect_v6".to_owned()],
            ..PlacementConstraints::default()
        }
    );
}

#[test]
fn memory_of_the_other_kind_of_node_is_refused_with_both_named() {
    use VirtRequirement::{Any, Hardware, Pvm};
    let of = |virt, kind| {
        Restore {
            virt,
            memory: Some(Memory {
                kind,
                ..Memory::default()
            }),
            ..restore()
        }
        .start()
        .map(|start| start.constraints().virt)
    };
    assert_eq!(of(Any, Some(NodeKind::Hardware)).unwrap(), Hardware);
    assert_eq!(of(Pvm, Some(NodeKind::Pvm)).unwrap(), Pvm);
    // Memory that names no kind goes where the tenant's sandboxes do.
    assert_eq!(of(Pvm, None).unwrap(), Pvm);
    assert_eq!(of(Any, None).unwrap(), Any);
    let refused = of(Hardware, Some(NodeKind::Pvm)).unwrap_err();
    let ApiError::Refused {
        answer, message, ..
    } = &refused
    else {
        panic!("{refused}");
    };
    assert_eq!(answer.code, PublicCode::UnsupportedCombination);
    assert!(
        message.contains("pvm") && message.contains("hardware"),
        "{message}"
    );
}

fn answered(code: internal::InternalErrorCode, retryable: bool) -> ApiError {
    ApiError::Answered {
        peer: Peer::Node("node-a".to_owned()),
        code,
        message: "refused".to_owned(),
        detail: None,
        retryable,
        retry_after: None,
        location: snafu::location!(),
    }
}

#[test]
fn an_answer_says_whether_the_start_may_have_run_and_what_the_node_is_worth() {
    use internal::InternalErrorCode as Code;
    let unreached = |sent| ApiError::Unreachable {
        peer: Peer::Node("node-a".to_owned()),
        reason: "timed out".to_owned(),
        sent,
        location: snafu::location!(),
    };
    for (error, expected) in [
        (unreached(false), StartAnswer::NotSent),
        (unreached(true), StartAnswer::Unanswered),
        (answered(Code::OwnerUnavailable, true), StartAnswer::NotSent),
        (answered(Code::CapacityUnavailable, true), StartAnswer::Busy),
        (answered(Code::Internal, false), StartAnswer::Fault),
        (
            answered(Code::OperationOutcomeAmbiguous, true),
            StartAnswer::Fault,
        ),
        (answered(Code::Forbidden, false), StartAnswer::Refused),
    ] {
        let text = error.to_string();
        assert_eq!(said::<()>(&Err(error)), expected, "{text}");
    }
    assert_eq!(said(&Ok(())), StartAnswer::Started);
}

/// The placement step's fact of a node of `kind`.
fn fact(name: &str, kind: Option<NodeKind>) -> Arc<NodeSnapshot> {
    Arc::new(NodeSnapshot {
        traits: Arc::new(NodeTraits {
            kind,
            ..NodeTraits::default()
        }),
        ..NodeSnapshot::open(
            NodeKey::new(
                NodeId::parse(name).unwrap(),
                InstanceId::from_uuid(Uuid::from_bytes([1; 16])),
            ),
            NodeTag::from_value(1).unwrap(),
            Arc::default(),
            ResourceVector::default(),
        )
    })
}

#[test]
fn a_cell_with_no_node_of_the_kind_never_takes_the_restore() {
    use VirtRequirement::{Any, Hardware, Pvm};
    let cell: NodeList = [
        fact("node-a", Some(NodeKind::Hardware)),
        fact("node-b", None),
    ]
    .into_iter()
    .collect();
    let code = |facts: &NodeList, virt| {
        let ApiError::Refused { answer, .. } = no_target(facts, virt) else {
            panic!("a refusal");
        };
        answer.code
    };
    assert_eq!(code(&cell, Pvm), PublicCode::UnsupportedCombination);
    assert_eq!(code(&cell, Hardware), PublicCode::CapacityUnavailable);
    assert_eq!(code(&cell, Any), PublicCode::CapacityUnavailable);
    // Nothing is known yet of the cell.
    let unknown = NodeList::default();
    assert_eq!(code(&unknown, Pvm), PublicCode::CapacityUnavailable);
}

/// A registration of `node-a` that names `kind`.
fn entry(kind: Option<NodeKind>) -> NodeEntry {
    NodeEntry {
        node_id: NodeId::parse("node-a").unwrap(),
        instance: Uuid::from_bytes([1; 16]),
        tag: NodeTag::parse("node0001").unwrap(),
        control_origin: "https://node-a.test".to_owned(),
        data_plane_address: "https://node-a.data.test:443".to_owned(),
        fact_address: None,
        peer: None,
        restore_format: Some(("firecracker".to_owned(), 3)),
        guest_link: None,
        kind,
        cpu_templates: Vec::new(),
        memory_bytes: 64 << 30,
        captures_disks: true,
        guests: &agentrun_artifact_format::profile::LINUX,
        builds_toolkits: true,
    }
}

#[test]
fn a_running_sandbox_moves_to_a_node_that_reads_what_its_own_saves() {
    let base = ArtifactId::new_v7(false, tenant());
    let source = entry(Some(NodeKind::Hardware));
    let running = internal::NodeSandboxRecord {
        memory_base: Some(base.to_string()),
        ..crate::testkit::record("sandbox", "node-a", source.instance)
    };
    let start = Restore {
        memory: Some(Memory::of_running(&running, &source)),
        ..restore()
    };
    let start = start.start().unwrap();
    assert_eq!(
        *start.constraints(),
        PlacementConstraints {
            virt: VirtRequirement::Hardware,
            cpu_template: Some("t2".to_owned()),
            restore_format: Some(RestoreFormat {
                family: "firecracker".to_owned(),
                revision: 3,
            }),
            memory_base: Some(base),
            ..PlacementConstraints::default()
        }
    );
    // A node the caller names is judged by its facts; one that has sent none, by its kind.
    let of_kind = |kind| {
        let facts: NodeList = [fact("node-a", kind)].into_iter().collect();
        can_take(&source, &facts, VirtRequirement::Hardware, &start)
    };
    assert!(!of_kind(Some(NodeKind::Pvm)), "another kind of node");
    assert!(!of_kind(Some(NodeKind::Hardware)), "another CPU template");
    let silent = NodeList::default();
    assert!(can_take(
        &source,
        &silent,
        VirtRequirement::Hardware,
        &start
    ));
    assert!(!can_take(&source, &silent, VirtRequirement::Pvm, &start));
    // What it registered with is known without its facts: one that does not read the state would
    // fail the restore of a guest that has stopped by then.
    for format in [
        Some(("firecracker".to_owned(), 2)),
        Some(("cloud-hypervisor".to_owned(), 3)),
        None,
    ] {
        let other = NodeEntry {
            restore_format: format,
            ..entry(Some(NodeKind::Hardware))
        };
        assert!(
            !can_take(&other, &silent, VirtRequirement::Any, &start),
            "{other:?}"
        );
    }
}

/// The source of a handoff is lost, and the best nodes are of another class: the checkpoint's own
/// format, which its commit states, leads past them.
#[test]
fn a_lost_guest_is_restored_past_the_nodes_that_do_not_read_its_format() {
    let format = |family: &str| RestoreFormat {
        family: family.to_owned(),
        revision: 3,
    };
    let nodes = cell_of(
        4,
        |n| if n == 3 { 4_096 } else { 1 << 20 },
        |n, node| {
            let (family, kind) = match n {
                3 => ("fc/linux-6.12-pvm", NodeKind::Pvm),
                _ => ("fc/linux-6.18", NodeKind::Hardware),
            };
            node.traits = Arc::new(NodeTraits {
                kind: Some(kind),
                restore_formats: vec![format(family)],
                capabilities: vec!["guest-link.0123456789abcdef".to_owned()],
                ..NodeTraits::default()
            });
        },
    );
    let saved = internal::RestoreFormat {
        virt: Some(internal::Virt::Pvm),
        guest_link: Some("0123456789abcdef".to_owned()),
        ..internal::RestoreFormat::new("fc/linux-6.12-pvm".to_owned(), 3)
    };
    let start = Restore {
        memory: Some(Memory::of_format("", &saved)),
        ..restore()
    };
    let asked = start.start().unwrap().constraints().clone();
    assert_eq!(planned(&nodes, 1, asked), ["node-03"]);
}

#[test]
fn a_node_is_of_the_kind_its_facts_state_and_else_its_registration() {
    use VirtRequirement::{Any, Hardware, Pvm};
    let stated: NodeList = [fact("node-a", Some(NodeKind::Pvm))].into_iter().collect();
    let none = NodeList::default();
    let registered = entry(Some(NodeKind::Hardware));
    let of = |facts, virt| is_of_kind(&registered, facts, virt);
    assert!(of(&stated, Pvm) && !of(&stated, Hardware) && of(&stated, Any));
    assert!(of(&none, Hardware) && !of(&none, Pvm) && of(&none, Any));
    // One that names no kind is of none.
    let unnamed = entry(None);
    assert!(is_of_kind(&unnamed, &none, Any) && !is_of_kind(&unnamed, &none, Hardware));
    // A build of a tenant that asks for a kind finds the nodes of it, and no other.
    let cell = [registered, unnamed];
    assert_eq!(of_kind(cell.iter(), &none, Any).unwrap().len(), 2);
    assert_eq!(of_kind(cell.iter(), &none, Hardware).unwrap(), [&cell[0]]);
    assert!(of_kind(cell.iter(), &none, Pvm).is_err());
}

/// A ready checkpoint of a guest under `T2`, taken on a hardware node.
fn ready(object_url: &str, base: Option<ArtifactId>) -> internal::ReadyArtifactDescriptor {
    internal::ReadyArtifactDescriptor {
        artifact_id: ArtifactId::new_v7(false, tenant()).to_string(),
        cpu_template: "T2".to_owned(),
        restore_format: internal::RestoreFormat {
            family: "firecracker".to_owned(),
            revision: 3,
            virt: Some(internal::Virt::Hardware),
            guest_link: None,
        },
        agent_wire: "2.4".to_owned(),
        memory_base: base.map(|base| base.to_string()),
        object_url: object_url.to_owned(),
        ..internal::ReadyArtifactDescriptor::default()
    }
}

#[test]
fn a_create_asks_of_its_node_what_it_reads_and_nothing_else() {
    let template = ArtifactId::new_v7(false, tenant());
    let base = ArtifactId::new_v7(false, tenant());
    let version = internal::StoreTemplateRecord {
        origin: "east".to_owned(),
        ..internal::StoreTemplateRecord::default()
    };
    let checkpoint = ready("origin://east/roots/sha256:ab.cd", Some(base));
    let allowed = Allowed {
        virt: VirtRequirement::Any,
        remote_memory: &[internal::RemoteMemoryBackend::Device],
        rootfs: &[internal::RootfsRealization::Served],
    };
    // A boot of a template a node file names: any node that names it.
    assert_eq!(
        Needs::default()
            .constraints(Allowed {
                rootfs: &[],
                ..allowed
            })
            .unwrap(),
        PlacementConstraints::default()
    );
    // A boot of a registered version: its origin, and the wire of the agent it pins.
    let boot = Needs {
        template: Some(template),
        origin: one_origin(None, Some(&version)).unwrap(),
        agent_wire_major: Some(1),
        ..Needs::default()
    };
    assert_eq!(
        boot.constraints(Allowed {
            rootfs: &[],
            ..allowed
        })
        .unwrap(),
        PlacementConstraints {
            registered_template: Some(template),
            origin: Some("east".to_owned()),
            agent_wire_major: Some(1),
            ..PlacementConstraints::default()
        }
    );
    // A restore: also all that its checkpoint's memory needs, and where that memory is.
    // A boot runs where its version has a kernel, and nowhere else.
    let booted = |virt, kinds: &[NodeKind]| {
        let boot = Needs {
            kernels: Some(kinds.to_vec()),
            ..Needs::default()
        };
        boot.constraints(Allowed { virt, ..allowed })
            .map(|asked| asked.virt)
    };
    use NodeKind::{Hardware, Pvm};
    for (virt, kinds, asked) in [
        (
            VirtRequirement::Any,
            &[Hardware, Pvm][..],
            VirtRequirement::Any,
        ),
        (VirtRequirement::Any, &[Hardware], VirtRequirement::Hardware),
        (VirtRequirement::Any, &[Pvm], VirtRequirement::Pvm),
        (VirtRequirement::Pvm, &[Hardware, Pvm], VirtRequirement::Pvm),
    ] {
        assert_eq!(booted(virt, kinds).unwrap(), asked, "{virt:?} of {kinds:?}");
    }
    let refusal = booted(VirtRequirement::Pvm, &[Hardware]).unwrap_err();
    assert!(refusal.to_string().contains("no kernel"), "{refusal}");

    let restore = Needs {
        template: Some(template),
        origin: one_origin(Some(&checkpoint), Some(&version)).unwrap(),
        memory: Some(Memory::of_ready(&checkpoint)),
        ..Needs::default()
    };
    assert_eq!(
        restore.constraints(allowed).unwrap(),
        PlacementConstraints {
            virt: VirtRequirement::Hardware,
            registered_template: Some(template),
            origin: Some("east".to_owned()),
            cpu_template: Some("T2".to_owned()),
            restore_format: Some(RestoreFormat {
                family: "firecracker".to_owned(),
                revision: 3,
            }),
            agent_wire_major: Some(2),
            memory_backends: vec!["device".to_owned()],
            root_realizations: vec!["served".to_owned()],
            memory_image: Some(ArtifactId::parse(&checkpoint.artifact_id).unwrap()),
            memory_base: Some(base),
            ..PlacementConstraints::default()
        }
    );
}

#[test]
fn a_checkpoint_and_a_template_at_two_origins_start_on_no_node() {
    let version = internal::StoreTemplateRecord {
        origin: "west".to_owned(),
        ..internal::StoreTemplateRecord::default()
    };
    let here = ready("origin://east/roots/sha256:ab.cd", None);
    let ApiError::Refused { answer, .. } = one_origin(Some(&here), Some(&version)).unwrap_err()
    else {
        panic!("a refusal");
    };
    assert_eq!(answer.code, PublicCode::InvalidRequest);
    // A snapshot over a template its node names, and a location that names no origin.
    assert_eq!(
        one_origin(Some(&here), None).unwrap().as_deref(),
        Some("east")
    );
    let unnamed = ready("s3://bucket/x", None);
    let origin = one_origin(Some(&unnamed), Some(&version)).unwrap();
    assert_eq!(origin.as_deref(), Some("west"));
}

#[test]
fn a_start_no_node_takes_is_refused_before_it_is_charged() {
    use VirtRequirement::{Any, Hardware, Pvm};
    let of = |name: &str, kind, placeable| {
        let node = fact(name, kind);
        Arc::new(NodeSnapshot {
            placeable,
            traits: Arc::new(NodeTraits {
                kind,
                cpu_templates: vec!["T2".to_owned()],
                restore_formats: vec![RestoreFormat {
                    family: "firecracker".to_owned(),
                    revision: 3,
                }],
                agent_wire_majors: vec![2],
                ..NodeTraits::default()
            }),
            ..NodeSnapshot::clone(&node)
        })
    };
    let hardware = |placeable| of("node-a", Some(NodeKind::Hardware), placeable);
    let pvm = |placeable| of("node-b", Some(NodeKind::Pvm), placeable);
    let none = NodeView::default();
    let boot = |virt| PlacementConstraints {
        virt,
        ..PlacementConstraints::default()
    };
    let code = |constraints: &PlacementConstraints, facts: &[Arc<NodeSnapshot>]| {
        let facts: NodeList = facts.iter().cloned().collect();
        check_nodes(constraints, &none, &facts)
            .err()
            .map(|error| error.public_answer(agentrun_error::OperationKind::Create))
            .map(|answer| (answer.code, answer.retryable))
    };
    let never = Some((PublicCode::UnsupportedCombination, false));
    let later = Some((PublicCode::CapacityUnavailable, true));
    assert_eq!(code(&boot(Pvm), &[hardware(true), pvm(true)]), None);
    assert_eq!(code(&boot(Pvm), &[hardware(true)]), never);
    assert_eq!(code(&boot(Pvm), &[hardware(true), pvm(false)]), later);
    // The placement step says the same of a create that it refuses.
    let early = check_nodes(&boot(Pvm), &none, &[hardware(true)].into_iter().collect());
    let kind = agentrun_error::OperationKind::Create;
    let placed = crate::create::refusal(&agentrun_cp_placement::engine::Reason::Unsupported);
    assert_eq!(
        early.unwrap_err().public_answer(kind),
        placed.public_answer(kind)
    );
    // Nothing takes creates now, so nothing is known: placement waits.
    assert_eq!(code(&boot(Pvm), &[hardware(false)]), None);
    assert_eq!(code(&boot(Pvm), &[]), None);
    // A tenant of any kind is held to none.
    assert_eq!(code(&boot(Any), &[hardware(true)]), None);

    let restore = |cpu: &str, wire| {
        Memory {
            cpu_template: cpu.to_owned(),
            restore_format: Some(RestoreFormat {
                family: "firecracker".to_owned(),
                revision: 2,
            }),
            agent_wire_major: Some(wire),
            ..Memory::default()
        }
        .asks(Hardware)
    };
    let gone = Some((PublicCode::SnapshotNotRestorable, true));
    assert_eq!(code(&restore("T2", 2), &[hardware(true)]), None);
    assert_eq!(code(&restore("T9", 2), &[hardware(true)]), gone);
    assert_eq!(code(&restore("T2", 1), &[hardware(true)]), gone);
    assert_eq!(code(&restore("T2", 2), &[pvm(true)]), never);
    // A guest that holds a network link asks for a node that gives the same one.
    let mut linked = Memory {
        guest_link: Some("0123456789abcdef".to_owned()),
        ..Memory::default()
    }
    .asks(Hardware);
    assert_eq!(code(&linked, &[hardware(true)]), gone);
    linked.required_capabilities = vec!["guest-link.other".to_owned()];
    assert_eq!(code(&linked, &[hardware(true)]), gone);
    let given = |name: &str| {
        let node = hardware(true);
        Arc::new(NodeSnapshot {
            traits: Arc::new(NodeTraits {
                capabilities: vec![name.to_owned()],
                ..NodeTraits::clone(&node.traits)
            }),
            ..NodeSnapshot::clone(&node)
        })
    };
    assert_eq!(code(&linked, &[given("guest-link.other")]), None);
}

#[test]
fn a_location_that_names_no_origin_asks_for_none() {
    let key = format!("roots/sha256:{}.01", "ab".repeat(32));
    assert_eq!(origin_in(&format!("origin://lab/{key}")), Some("lab"));
    for none in [
        format!("/var/lib/node/{key}"),
        format!("https://store.test/{key}"),
        format!("origin:///{key}"),
        "origin://lab".to_owned(),
        "origin://lab/".to_owned(),
        String::new(),
    ] {
        assert_eq!(origin_in(&none), None, "{none:?}");
        let mut checkpoint = ready("origin://east/roots/sha256:ab.cd", None);
        checkpoint.object_url.clone_from(&none);
        assert_eq!(one_origin(Some(&checkpoint), None).unwrap(), None);
    }
}

/// What the planner is given of a cell: equal nodes of 64 vCPUs and 1 TiB that `change` changes.
fn cell_of(
    count: usize,
    free_mib: impl Fn(usize) -> u64,
    change: impl Fn(usize, &mut NodeSnapshot),
) -> NodeList {
    let sized = |mem_mib: u64| {
        let room = [
            (SANDBOX, 1_000),
            (VCPU, 64_000),
            (MEMORY, mem_mib * MIB),
            (DISK, MIB * MIB),
        ];
        ResourceVector::of(&room).unwrap()
    };
    let node = |n: usize| {
        let mut node = NodeSnapshot {
            allocatable: sized(1 << 20),
            free: sized(free_mib(n)),
            free_disk_mib: Some(1 << 20),
            ..NodeSnapshot::clone(&fact(&format!("node-{n:02}"), None))
        };
        change(n, &mut node);
        Arc::new(node)
    };
    (0..count).map(node).collect()
}

/// The nodes that the resume `n`, of 2 GiB with `constraints`, is tried on, in order.
fn planned(nodes: &NodeList, n: usize, constraints: PlacementConstraints) -> Vec<String> {
    use agentrun_cp_placement::board::FaultBoard;
    use agentrun_cp_placement::claims::InFlightClaims;
    use agentrun_cp_placement::planner::{Planner, PlannerSettings};
    use agentrun_scheduling::{DomainId, UnixMs};

    let takes = [
        (SANDBOX, 1),
        (VCPU, 1_000),
        (MEMORY, 2_048 * MIB),
        (DISK, 1),
    ];
    let operation = OperationId::mutation(tenant(), "resume", &n.to_string());
    let start = Start::new(operation, ResourceVector::of(&takes).unwrap(), constraints).unwrap();
    let planner = Planner {
        nodes,
        board: &FaultBoard::new(),
        claims: &InFlightClaims::new(),
        settings: &PlannerSettings::default(),
        domain: &DomainId::default_domain(),
        now: UnixMs(1_000_000),
    };
    let targets = planner.targets(&start, &|_| true);
    targets
        .iter()
        .map(|node| node.node_id.to_string())
        .collect()
}

/// Every replica reads the same facts: ordered by name, equal nodes would all be asked for each
/// resume of the cell in one order, and the first would refuse most of them.
#[test]
fn equal_nodes_share_the_resumes_of_a_cell() {
    let nodes = cell_of(10, |_| 32_768, |_, _| {});
    let mut first = BTreeMap::<String, usize>::new();
    for n in 0..1_000 {
        let targets = planned(&nodes, n, PlacementConstraints::default());
        *first.entry(targets[0].clone()).or_default() += 1;
        let again = planned(&nodes, n, PlacementConstraints::default());
        assert_eq!(again, targets, "every replica asks in one order");
    }
    assert_eq!(first.len(), 10);
    assert!(first.values().all(|times| *times <= 160), "{first:?}");
}

/// A resume reads no idle stock and fills no disk: neither makes a node better for it.
#[test]
fn free_disk_and_idle_stock_make_no_node_better() {
    let free = |n| if n == 0 { 4_096 } else { 32_768 };
    let disk = cell_of(2, free, |n, node| {
        node.free_disk_mib = Some(if n == 0 { 4_000_000 } else { 20_000 });
    });
    let any = PlacementConstraints::default;
    assert_eq!(planned(&disk, 1, any()), ["node-01", "node-00"]);
    let stocked = cell_of(2, free, |n, node| {
        let key = agentrun_scheduling::WarmKeyText::parse("k").unwrap();
        let idle = agentrun_scheduling::WarmStock {
            ready: 10,
            ..Default::default()
        };
        if n == 0 {
            node.warm_stock = [((tenant(), key), idle)].into_iter().collect();
        }
    });
    assert_eq!(planned(&stocked, 1, any()), ["node-01", "node-00"]);
}

/// A drain leaves no node of a full cell a target, and a pressed one is not made calm by what it
/// holds.
#[test]
fn a_drain_is_final_and_pressure_goes_before_an_image() {
    let alone = cell_of(1, |_| 32_768, |_, node| node.placeable = false);
    let any = PlacementConstraints::default;
    assert_eq!(planned(&alone, 1, any()), [""; 0]);

    let image = ArtifactId::new_v7(false, tenant());
    let pressed = cell_of(
        2,
        |_| 32_768,
        |n, node| {
            if n == 0 {
                node.pressure = agentrun_scheduling::PressureLevel::Elevated;
                node.images = Arc::new([(image, true)].into());
            }
        },
    );
    let wanted = PlacementConstraints {
        memory_image: Some(image),
        ..any()
    };
    assert_eq!(planned(&pressed, 1, wanted), ["node-01", "node-00"]);
}
