use agentrun_identity::{InstanceId, SchedulerInstanceId, WaitTicketId};
use agentrun_scheduling::{DomainId, ResourceVector, UnixMs, WaitTicketParts, WarmKeyText};
use prost::Message;

use super::*;

fn vector(entries: &[(&str, u64)]) -> ResourceVector {
    ResourceVector::of(entries).unwrap()
}

fn operation() -> OperationId {
    OperationId::parse("0190f1e2d3c47a5b8c6d7e8f90a1b2c3").unwrap()
}

fn vectors(file: &str) -> Vec<serde_json::Value> {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../fixtures/vectors")
        .join(file);
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn constraints_past_a_node_s_limits_are_refused() {
    let of = |capabilities: usize, mounts: usize| wire::PlacementConstraints {
        required_capabilities: (0..capabilities).map(|n| format!("cap.{n}")).collect(),
        mounts: (0..mounts)
            .map(|n| wire::MountDemand {
                provider: format!("p{n:02}"),
                count: 1,
            })
            .collect(),
        ..wire::PlacementConstraints::default()
    };
    let (capabilities, mounts) = (limits::CAPABILITIES, limits::MOUNT_PROVIDERS);
    assert!(constraints(Some(&of(capabilities, mounts))).is_ok());
    assert!(constraints(Some(&of(capabilities + 1, 0))).is_err());
    assert!(constraints(Some(&of(0, mounts + 1))).is_err());
}

#[test]
fn constraints_round_trip() {
    let expected = PlacementConstraints {
        required_capabilities: vec!["virt.hardware".to_owned(), "net.v6".to_owned()],
        pinned_node: Some(NodeId::parse("node-a").unwrap()),
        cpu_template: Some("t2".to_owned()),
        restore_format: Some(RestoreFormat {
            family: "firecracker".to_owned(),
            revision: 3,
        }),
        template: Some("aaaaaaaa/base@3".parse().unwrap()),
        origin: Some("s3-main".to_owned()),
        memory_backends: vec!["device".to_owned()],
        root_realizations: vec!["served".to_owned(), "assembled".to_owned()],
        memory_image: Some(
            ArtifactId::parse("art1-aaaaaaaa-0190f5a87c3e7d4a9b2c1234567890ab").unwrap(),
        ),
        agent_wire_major: Some(1),
        virt: VirtRequirement::Hardware,
        mounts: vec![MountDemand {
            provider: "fuse".to_owned(),
            count: 2,
        }],
        registered_template: None,
        memory_base: None,
    }
    .normalize()
    .unwrap();
    let wire = wire_constraints(&expected).unwrap();
    assert_eq!(constraints(Some(&wire)).unwrap(), expected);
    assert_eq!(constraints(None).unwrap(), PlacementConstraints::default());
    let mut bad = wire.clone();
    bad.virt = "kvm".to_owned();
    assert!(constraints(Some(&bad)).is_err());
    let mut bad = wire.clone();
    bad.memory_backends = vec![0];
    assert!(constraints(Some(&bad)).is_err());
    let mut bad = wire;
    bad.agent_wire_major = "one".to_owned();
    assert!(constraints(Some(&bad)).is_err());
}

#[test]
fn a_ticket_carries_every_field() {
    let parts = WaitTicketParts {
        ticket_id: WaitTicketId::parse("0190f1e2d3c47a5b8c6d7e8f90a1b2c4").unwrap(),
        operation: operation(),
        node: NodeKey::new(
            NodeId::parse("node-a").unwrap(),
            InstanceId::parse("0190f00011117222833304445555aaaa").unwrap(),
        ),
        scheduler: SchedulerInstanceId::parse("0190f000aaaa7bbb8ccc0dddeeeefff0").unwrap(),
        tenant: TenantId::parse("aaaaaaaa").unwrap(),
        domain: DomainId::default_domain(),
        generation: AdmissionGeneration::new(2).unwrap(),
        not_after: UnixMs(9_000),
        arrival: UnixMs(1_000),
        request: vector(&[("vcpu", 1_000)]),
        meanings: Vec::new(),
        constraints: PlacementConstraints::default(),
        warm_key: Some(WarmKeyText::parse("key").unwrap()),
    };
    let ticket = wire_ticket(&WaitTicket::new(parts).unwrap()).unwrap();
    assert_eq!(ticket.operation_id, "0190f1e2d3c47a5b8c6d7e8f90a1b2c3");
    assert_eq!(ticket.instance_uid, "0190f00011117222833304445555aaaa");
    assert_eq!(ticket.generation, 2);
    assert_eq!(ticket.not_after_unix_ms, 9_000);
    assert_eq!(ticket.arrival_unix_ms, 1_000);
    assert_eq!(ticket.warm_key, "key");
    assert_eq!(ticket.domain_id, "default");
    assert_eq!(ticket.constraints.unwrap().virt, "any");
}

#[test]
fn the_rejection_vector_reads_as_a_busy_refusal() {
    let item = vectors("placement/messages.valid.json")
        .into_iter()
        .find(|item| item["name"] == "a rejection")
        .unwrap();
    let bytes = hex::decode(item["bytes_hex"].as_str().unwrap()).unwrap();
    let wire = wire::CreateReply::decode(bytes.as_slice()).unwrap();
    let NodeReply::Rejected(refusal) =
        reply(&wire, operation(), RejectionPhase::DirectCreate).unwrap()
    else {
        panic!("not a rejection");
    };
    assert_eq!(refusal.code(), RejectionCode::NodeBusy);
    assert_eq!(refusal.retry_after_ms(), 250);
    assert_eq!(refusal.subject(), None);
    assert!(refusal.repairs().is_empty());
}

#[test]
fn a_code_illegal_in_its_phase_reads_as_invalid_request() {
    let wire = wire::Rejection {
        code: wire_rejection_code(RejectionCode::CapacityUnavailable),
        phase: wire_phase(RejectionPhase::TicketAdmission),
        detail: "the ledger is full".to_owned(),
        ..wire::Rejection::default()
    };
    let illegal = rejection(&wire, RejectionPhase::TicketAdmission);
    assert_eq!(illegal.code(), RejectionCode::InvalidRequest);
    // The detail names the code the phase replaced, and keeps the node's own.
    assert_eq!(
        illegal.detail(),
        "capacity_unavailable is not legal in ticket_admission: the ledger is full"
    );
    let legal = rejection(&wire, RejectionPhase::DirectCreate);
    assert_eq!(legal.code(), RejectionCode::CapacityUnavailable);
    assert_eq!(legal.detail(), "the ledger is full");
    let unknown = wire::Rejection {
        code: 99,
        detail: "what".to_owned(),
        ..wire::Rejection::default()
    };
    let read = rejection(&unknown, RejectionPhase::DirectCreate);
    assert_eq!(read.code(), RejectionCode::InvalidRequest);
    assert_eq!(read.detail(), "an unknown code 99: what");
    let with_subject = wire::Rejection {
        code: wire_rejection_code(RejectionCode::NodeInfeasible),
        subject: Some(wire::RejectionSubject {
            kind: Some(wire::rejection_subject::Kind::Origin("s3".to_owned())),
        }),
        holdings_revision: 4,
        ..wire::Rejection::default()
    };
    let read = rejection(&with_subject, RejectionPhase::CreateWithOffer);
    assert_eq!(read.subject(), Some(&Subject::Origin("s3".to_owned())));
    assert_eq!(read.holdings_revision(), 4);
    for code in RejectionCode::ALL {
        let wire = wire::Rejection {
            code: wire_rejection_code(code),
            ..wire::Rejection::default()
        };
        assert_eq!(
            rejection(&wire, RejectionPhase::DirectCreate).code(),
            code.in_phase(RejectionPhase::DirectCreate)
        );
    }
}

fn sandbox() -> SandboxId {
    SandboxId::new(
        TenantId::parse("aaaaaaaa").unwrap(),
        42,
        agentrun_identity::NodeTag::parse("node0001").unwrap(),
    )
}

fn accepted_reply(ready: bool, record: &[u8]) -> wire::CreateReply {
    let accepted = wire::CreateAccepted {
        node_operation_id: "n-1".to_owned(),
        capacity_revision: 12,
        served_from: wire::ServedFrom::Template as i32,
        sandbox_id: sandbox().to_string(),
        record: record.to_vec(),
    };
    wire::CreateReply {
        operation_id: operation().to_string(),
        outcome: Some(if ready {
            wire::create_reply::Outcome::Ready(accepted)
        } else {
            wire::create_reply::Outcome::Creating(accepted)
        }),
    }
}

#[test]
fn replies_are_checked() {
    let NodeReply::Ready(ready) = reply(
        &accepted_reply(true, b"{}"),
        operation(),
        RejectionPhase::DirectCreate,
    )
    .unwrap() else {
        panic!("not ready");
    };
    assert_eq!(ready.capacity_revision, 12);
    assert_eq!(ready.sandbox, sandbox());
    assert!(
        reply(
            &accepted_reply(true, b""),
            operation(),
            RejectionPhase::DirectCreate
        )
        .is_err()
    );
    assert!(matches!(
        reply(
            &accepted_reply(false, b""),
            operation(),
            RejectionPhase::DirectCreate
        )
        .unwrap(),
        NodeReply::Creating(_)
    ));
    let other = OperationId::parse("0190f1e2d3c47a5b8c6d7e8f90a1b2c4").unwrap();
    assert!(
        reply(
            &accepted_reply(true, b"{}"),
            other,
            RejectionPhase::DirectCreate
        )
        .is_err()
    );
}

#[test]
fn failures_keep_their_class_and_an_unknown_one_is_ambiguous() {
    let failed = |class: i32| wire::CreateReply {
        operation_id: operation().to_string(),
        outcome: Some(wire::create_reply::Outcome::Failed(wire::CreateFailed {
            class,
            code: wire::NodeErrorCode::VmmFailed as i32,
            ..wire::CreateFailed::default()
        })),
    };
    let read = |class| reply(&failed(class), operation(), RejectionPhase::DirectCreate).unwrap();
    assert_eq!(
        read(wire::FailureClass::HostFault as i32),
        NodeReply::Failed {
            class: FailureClass::HostFault,
            code: NodeErrorCode::VmmFailed,
            detail: String::new(),
            told: String::new(),
            stock: None,
        }
    );
    assert!(matches!(
        read(0),
        NodeReply::Failed {
            class: FailureClass::Ambiguous,
            ..
        }
    ));
    let none = wire::CreateReply {
        operation_id: operation().to_string(),
        outcome: None,
    };
    assert!(reply(&none, operation(), RejectionPhase::DirectCreate).is_err());
}

/// A failed take names the idle sandbox that went with it; a name that is no sandbox's leaves the
/// failure as it is.
#[test]
fn a_failed_take_names_its_lost_stock() {
    let own = SandboxId::new(
        agentrun_identity::TenantId::parse("tenant01").unwrap(),
        1,
        agentrun_identity::NodeTag::parse("node0001").unwrap(),
    );
    let read = |sandbox_id: String, ended| {
        let failed = wire::CreateReply {
            operation_id: operation().to_string(),
            outcome: Some(wire::create_reply::Outcome::Failed(wire::CreateFailed {
                class: wire::FailureClass::GuestFault as i32,
                lost_stock: Some(wire::LostStock { sandbox_id, ended }),
                ..wire::CreateFailed::default()
            })),
        };
        match reply(&failed, operation(), RejectionPhase::CreateWithOffer).unwrap() {
            NodeReply::Failed { class, stock, .. } => (class, stock),
            other => panic!("not a failure: {other:?}"),
        }
    };
    for ended in [true, false] {
        let named = LostStock {
            sandbox: own,
            ended,
        };
        assert_eq!(
            read(own.to_string(), ended),
            (FailureClass::GuestFault, Some(named))
        );
    }
    assert_eq!(
        read("sandbox-1".to_owned(), true),
        (FailureClass::GuestFault, None)
    );
}

/// Each class and each code the wire has a name for is read as the one of the same name; what it
/// has none for may hide a sandbox, or is the node's own fault.
#[test]
fn every_failure_the_wire_names_is_read_by_its_name() {
    let read = |class: i32, code: i32| {
        let failed = wire::CreateReply {
            operation_id: operation().to_string(),
            outcome: Some(wire::create_reply::Outcome::Failed(wire::CreateFailed {
                class,
                code,
                ..wire::CreateFailed::default()
            })),
        };
        match reply(&failed, operation(), RejectionPhase::DirectCreate).unwrap() {
            NodeReply::Failed { class, code, .. } => (class, code),
            other => panic!("not a failure: {other:?}"),
        }
    };
    let (mut classes, mut codes) = (0, 0);
    for number in 1..64 {
        let (class, code) = read(number, number);
        let class = serde_json::to_value(class).unwrap();
        let class = class.as_str().unwrap().to_uppercase();
        if let Ok(wire) = wire::FailureClass::try_from(number) {
            assert_eq!(wire.as_str_name(), format!("FAILURE_CLASS_{class}"));
            classes += 1;
        } else {
            assert_eq!(class, "AMBIGUOUS", "{number}");
        }
        if let Ok(wire) = wire::NodeErrorCode::try_from(number) {
            let code = code.as_str().to_uppercase();
            assert_eq!(wire.as_str_name(), format!("NODE_ERROR_CODE_{code}"));
            codes += 1;
        } else {
            assert_eq!(code, NodeErrorCode::Ambiguous, "{number}");
        }
    }
    assert!(classes == 5 && codes == 16, "{classes} {codes}");
}

#[test]
fn an_offer_is_parsed_and_kept_whole() {
    let wire = wire::ReadyOffer {
        offer_id: "0190f1e2d3c47a5b8c6d7e8f90a1b2c9".to_owned(),
        offer_fence: 4,
        operation_id: operation().to_string(),
        node_id: "node-a".to_owned(),
        instance_uid: "0190f00011117222833304445555aaaa".to_owned(),
        resource_digest: vec![1; 32],
        generation: 1,
        remaining_ttl_ms: 2_000,
        warm_sandbox_id: String::new(),
    };
    let offer = offer(&wire).unwrap();
    assert_eq!(offer.fence, 4);
    assert_eq!(offer.generation.get(), 1);
    assert_eq!(offer.wire, wire);
    let mut bad = wire.clone();
    bad.generation = 0;
    assert!(super::offer(&bad).is_err());
    let mut bad = wire;
    bad.resource_digest = vec![1; 31];
    assert!(super::offer(&bad).is_err());
}

#[test]
fn ticket_reasons_and_tenants_are_checked() {
    assert_eq!(
        ticket_terminal_reason(wire::TicketTerminalReason::GenerationSuperseded as i32).unwrap(),
        TicketTerminalReason::GenerationSuperseded
    );
    assert!(ticket_terminal_reason(0).is_err());
    assert!(tenant("aaaaaaaa").is_ok());
    assert!(tenant("AAAAAAAA").is_err());
}

/// A ready answer names its sandbox and carries a record of at most 64 KiB, and what the tenant
/// wrote into it is printed nowhere.
#[test]
fn a_ready_record_is_bounded_and_not_printed() {
    let read = |reply_: &wire::CreateReply| {
        reply(reply_, operation(), RejectionPhase::DirectCreate).map_err(|error| error.to_string())
    };
    let whole = vec![b'x'; RECORD_BYTES_MAX];
    assert!(read(&accepted_reply(true, &whole)).is_ok());
    let more = vec![b'x'; RECORD_BYTES_MAX + 1];
    assert!(read(&accepted_reply(true, &more)).is_err());
    let mut nameless = accepted_reply(true, b"{}");
    if let Some(wire::create_reply::Outcome::Ready(ready)) = &mut nameless.outcome {
        ready.sandbox_id.clear();
    }
    assert!(read(&nameless).is_err());
    let label = br#"{"labels":{"owner":"a secret"}}"#;
    let printed = format!("{:?}", read(&accepted_reply(true, label)).unwrap());
    assert!(printed.contains(&format!("record_bytes: {}", label.len())));
    assert!(!printed.contains("secret") && !printed.contains(&format!("{}", label[0])));
}

/// Each refusal that contradicts itself is read without the part that does, and says so; what it
/// refuses stays refused.
#[test]
fn a_refusal_is_read_without_what_contradicts_its_code() {
    use wire::rejection_subject::Kind;
    let read = |code: RejectionCode, wait: u64, kind: Option<Kind>| {
        let wire = wire::Rejection {
            code: wire_rejection_code(code),
            retry_after_ms: wait,
            subject: kind.map(|kind| wire::RejectionSubject { kind: Some(kind) }),
            ..wire::Rejection::default()
        };
        let read = rejection(&wire, RejectionPhase::DirectCreate);
        assert_eq!(read.code(), code);
        read
    };
    let busy = read(RejectionCode::NodeBusy, 0, None);
    assert_eq!(busy.retry_after_ms(), 100, "not again in the same round");
    assert_eq!(busy.repairs(), [Repair::BusyWithoutWait]);
    let full = read(RejectionCode::CapacityUnavailable, 500, None);
    assert_eq!(full.retry_after_ms(), 0);
    assert_eq!(full.repairs(), [Repair::WaitOfAnotherCode]);

    let name = || "x".to_owned();
    let fixed = [
        Kind::CpuTemplate(name()),
        Kind::RestoreFormat(name()),
        Kind::Constraint(name()),
        Kind::RootRealization(name()),
    ];
    let used = [
        Kind::Template(name()),
        Kind::TemplateIdentity(name()),
        Kind::Artifact(name()),
        Kind::Origin(name()),
        Kind::MemoryBackend(name()),
        Kind::MountProvider(name()),
    ];
    for (code, wait) in [(RejectionCode::NodeBusy, 5), (RejectionCode::NodeFault, 0)] {
        for kind in &fixed {
            let read = read(code, wait, Some(kind.clone()));
            assert_eq!(read.subject(), None, "{code} {kind:?}");
            assert_eq!(read.repairs(), [Repair::FixedSubject]);
        }
        for kind in &used {
            let read = read(code, wait, Some(kind.clone()));
            assert!(
                read.subject().is_some() && read.repairs().is_empty(),
                "{code} {kind:?}"
            );
        }
    }
    // A node that cannot run the create may name anything it lacks.
    for kind in fixed.into_iter().chain(used) {
        let read = read(RejectionCode::NodeInfeasible, 0, Some(kind));
        assert!(read.subject().is_some() && read.repairs().is_empty());
    }
}

/// Every field at once, with a registered template and a memory base: none is left behind.
#[test]
fn a_restore_of_a_registered_template_states_all_its_constraints() {
    let artifact = |last: &str| {
        ArtifactId::parse(&format!(
            "art1-aaaaaaaa-0190f5a87c3e7d4a9b2c1234567890{last}"
        ))
        .unwrap()
    };
    let expected = PlacementConstraints {
        required_capabilities: vec!["net.v6".to_owned()],
        pinned_node: Some(NodeId::parse("node-a").unwrap()),
        cpu_template: Some("t2".to_owned()),
        restore_format: Some(RestoreFormat {
            family: "firecracker".to_owned(),
            revision: 3,
        }),
        template: None,
        origin: Some("s3-main".to_owned()),
        memory_backends: vec!["device".to_owned()],
        root_realizations: vec!["served".to_owned()],
        memory_image: Some(artifact("ab")),
        agent_wire_major: Some(1),
        virt: VirtRequirement::Hardware,
        mounts: vec![MountDemand {
            provider: "fuse".to_owned(),
            count: 2,
        }],
        registered_template: Some(artifact("ac")),
        memory_base: Some(artifact("ad")),
    };
    let bytes = wire_constraints(&expected).unwrap().encode_to_vec();
    let wire = wire::PlacementConstraints::decode(bytes.as_slice()).unwrap();
    assert_eq!(constraints(Some(&wire)).unwrap(), expected);
    // Nothing set is no constraint, and not a node with an empty value.
    let nothing = wire_constraints(&PlacementConstraints::default()).unwrap();
    let read = constraints(Some(&nothing)).unwrap();
    assert_eq!(read, PlacementConstraints::default());
    assert!(read.pinned_node.is_none() && read.origin.is_none() && read.cpu_template.is_none());
    assert!(read.restore_format.is_none() && read.registered_template.is_none());
}

#[test]
fn a_constraint_named_twice_or_by_no_known_name_is_refused() {
    type Edit = fn(&mut wire::PlacementConstraints);
    let mount = |provider: &str, count| wire::MountDemand {
        provider: provider.to_owned(),
        count,
    };
    let good = wire::PlacementConstraints {
        required_capabilities: vec!["net.v6".to_owned(), "virt.hardware".to_owned()],
        memory_backends: vec![wire_memory_backend("device").unwrap()],
        root_realizations: vec![
            wire_root_realization("served").unwrap(),
            wire_root_realization("assembled").unwrap(),
        ],
        mounts: vec![mount("fuse", 1), mount("s3", 2)],
        ..wire::PlacementConstraints::default()
    };
    assert!(constraints(Some(&good)).is_ok());
    let cases: [(&str, Edit); 11] = [
        ("a capability twice", |wire| {
            wire.required_capabilities.push("net.v6".to_owned());
        }),
        ("a capability without a name", |wire| {
            wire.required_capabilities.push(String::new());
        }),
        ("a backend twice", |wire| {
            wire.memory_backends.push(wire.memory_backends[0]);
        }),
        ("no backend", |wire| wire.memory_backends.push(0)),
        ("an unknown backend", |wire| wire.memory_backends.push(99)),
        ("a realization twice", |wire| {
            wire.root_realizations.push(wire.root_realizations[0]);
        }),
        ("no realization", |wire| wire.root_realizations.push(0)),
        ("an unknown realization", |wire| {
            wire.root_realizations.push(99);
        }),
        ("a provider twice", |wire| {
            wire.mounts[1].provider = "fuse".to_owned()
        }),
        ("a provider with no mount", |wire| wire.mounts[1].count = 0),
        ("a provider without a name", |wire| {
            wire.mounts[1].provider.clear();
        }),
    ];
    for (what, edit) in cases {
        let mut wire = good.clone();
        edit(&mut wire);
        assert!(constraints(Some(&wire)).is_err(), "{what}");
    }
}

#[test]
fn a_refusal_arrives_with_what_is_busy_and_until_when() {
    use wire::rejection_subject::Kind;
    let read = |code, phase, wait, kind: Option<Kind>, revision| {
        let wire = wire::Rejection {
            code: wire_rejection_code(code),
            phase: wire_phase(phase),
            retry_after_ms: wait,
            subject: kind.map(|kind| wire::RejectionSubject { kind: Some(kind) }),
            holdings_revision: revision,
            ..wire::Rejection::default()
        };
        let bytes = wire.encode_to_vec();
        let wire = wire::Rejection::decode(bytes.as_slice()).unwrap();
        let read = rejection(&wire, phase);
        assert!(read.repairs().is_empty());
        (
            read.code(),
            read.phase(),
            read.retry_after_ms(),
            read.subject().cloned(),
            read.holdings_revision(),
        )
    };
    use RejectionCode as Code;
    use RejectionPhase as Phase;
    let origin = "origin-a".to_owned();
    assert_eq!(
        read(
            Code::NodeBusy,
            Phase::DirectCreate,
            1_000,
            Some(Kind::Origin(origin.clone())),
            3
        ),
        (
            Code::NodeBusy,
            Phase::DirectCreate,
            1_000,
            Some(Subject::Origin(origin)),
            3
        )
    );
    assert_eq!(
        read(Code::NodeFault, Phase::CreateWithOffer, 0, None, 0),
        (Code::NodeFault, Phase::CreateWithOffer, 0, None, 0)
    );
    let provider = "s3".to_owned();
    assert_eq!(
        read(
            Code::NodeInfeasible,
            Phase::DirectCreate,
            0,
            Some(Kind::MountProvider(provider.clone())),
            0
        ),
        (
            Code::NodeInfeasible,
            Phase::DirectCreate,
            0,
            Some(Subject::MountProvider(provider)),
            0
        )
    );
}

/// A node and a scheduler of two builds exchange these numbers.
#[test]
fn each_refusal_code_keeps_its_number() {
    use RejectionCode as Code;
    let numbers = [
        (Code::CapacityUnavailable, 1),
        (Code::NodeBusy, 2),
        (Code::NodeDraining, 3),
        (Code::StaticInfeasible, 4),
        (Code::StaleGeneration, 5),
        (Code::SenderMismatch, 6),
        (Code::CatalogIncompatible, 7),
        (Code::InvalidRequest, 8),
        (Code::OfferInvalidOrExpired, 9),
        (Code::DuplicateConflict, 10),
        (Code::NodeIncarnationMismatch, 11),
        (Code::NodeInfeasible, 12),
        (Code::RequestDeadlineExceeded, 13),
        (Code::CreateCancelled, 14),
        (Code::WarmCeiling, 15),
        (Code::SnapshotNotReady, 16),
        (Code::NodeFault, 17),
        (Code::DiskVersionNotFound, 18),
    ];
    assert_eq!(numbers.len(), Code::ALL.len());
    for (code, number) in numbers {
        assert_eq!(wire_rejection_code(code), number, "{code}");
    }
    // A create that came too late says nothing of the room of its node.
    let late = wire::Rejection {
        code: wire_rejection_code(Code::RequestDeadlineExceeded),
        ..wire::Rejection::default()
    };
    let bytes = late.encode_to_vec();
    let back = wire::Rejection::decode(bytes.as_slice()).unwrap();
    let read = rejection(&back, RejectionPhase::DirectCreate);
    assert_eq!(read.code(), Code::RequestDeadlineExceeded);
    assert!(
        read.code().remembered().is_none(),
        "a late create is no full node"
    );
}
