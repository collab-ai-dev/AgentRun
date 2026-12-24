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

#[test]
fn a_node_is_of_the_kind_its_facts_state_and_else_its_registration() {
    use VirtRequirement::{Any, Hardware, Pvm};
    let entry = |kind| NodeEntry {
        node_id: NodeId::parse("node-a").unwrap(),
        instance: Uuid::from_bytes([1; 16]),
        tag: NodeTag::parse("node0001").unwrap(),
        control_origin: "https://node-a.test".to_owned(),
        data_plane_address: "https://node-a.data.test:443".to_owned(),
        fact_address: None,
        peer: None,
        restore_format: None,
        kind,
        cpu_templates: Vec::new(),
        memory_bytes: 64 << 30,
    };
    let stated: NodeList = [fact("node-a", Some(NodeKind::Pvm))].into_iter().collect();
    let none = NodeList::default();
    let registered = entry(Some(NodeKind::Hardware));
    let of = |facts, virt| is_of_kind(&registered, facts, virt);
    assert!(of(&stated, Pvm) && !of(&stated, Hardware) && of(&stated, Any));
    assert!(of(&none, Hardware) && !of(&none, Pvm) && of(&none, Any));
    // One that names no kind is of none.
    let unnamed = entry(None);
    assert!(is_of_kind(&unnamed, &none, Any) && !is_of_kind(&unnamed, &none, Hardware));
}
