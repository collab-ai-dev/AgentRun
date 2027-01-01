#![allow(clippy::unwrap_used, clippy::expect_used)]

use prost::Message;

use super::*;

fn entry(name: &str, quantity: u64) -> facts::ResourceEntry {
    facts::ResourceEntry {
        name: name.to_owned(),
        quantity,
    }
}

fn engine(error: EngineError) -> NodeApiError {
    NodeApiError::from(error)
}

fn outcome(reply: &wire::CreateReply) -> &wire::create_reply::Outcome {
    reply.outcome.as_ref().unwrap()
}

fn code(reply: &wire::CreateReply) -> wire::RejectionCode {
    match outcome(reply) {
        wire::create_reply::Outcome::Rejected(rejection) => {
            wire::RejectionCode::try_from(rejection.code).unwrap()
        }
        other => panic!("a rejection, not {other:?}"),
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[test]
fn a_create_asks_one_sandbox_whole_vcpus_and_mib() {
    let vector = |entries: Vec<facts::ResourceEntry>| facts::ResourceVector { entries };
    let asked = shape(Some(&vector(vec![
        entry("disk", 2 << 20),
        entry("memory", 512 << 20),
        entry("sandbox", 1),
        entry("vcpu", 2_000),
    ])))
    .unwrap();
    assert_eq!((asked.vcpus, asked.mem_mib, asked.disk_mib), (2, 512, 2));
    assert!(
        shape(Some(&vector(vec![
            entry("memory", 512 << 20),
            entry("sandbox", 2),
            entry("vcpu", 1_000)
        ])))
        .is_none()
    );
    assert!(
        shape(Some(&vector(vec![
            entry("memory", 512 << 20),
            entry("sandbox", 1),
            entry("vcpu", 1_500)
        ])))
        .is_none()
    );
    assert!(
        shape(Some(&vector(vec![
            entry("memory", 1),
            entry("sandbox", 1),
            entry("vcpu", 1_000)
        ])))
        .is_none()
    );
    assert!(shape(Some(&vector(vec![entry("gpu", 1), entry("sandbox", 1)]))).is_none());
    assert!(shape(None).is_none());
}

#[test]
fn engine_refusals_travel_as_typed_rejections() {
    let phase = RefusalPhase::DirectCreate;
    let capacity = engine(EngineError::Refused {
        refusal: Refusal::capacity("no room"),
        location: snafu::location!(),
    });
    assert_eq!(
        code(&reply_of_error("op", &capacity, phase)),
        wire::RejectionCode::CapacityUnavailable
    );
    let stale = engine(EngineError::StaleInstance {
        location: snafu::location!(),
    });
    assert_eq!(
        code(&reply_of_error("op", &stale, phase)),
        wire::RejectionCode::NodeIncarnationMismatch
    );
    let recovering = engine(EngineError::Recovering {
        what: "inventory".to_owned(),
        after: agentrun_node::RECOVERING_RETRY_AFTER,
        location: snafu::location!(),
    });
    let busy = reply_of_error("op", &recovering, phase);
    assert_eq!(code(&busy), wire::RejectionCode::NodeBusy);
    let wire::create_reply::Outcome::Rejected(rejection) = outcome(&busy) else {
        unreachable!()
    };
    assert_eq!(rejection.retry_after_ms, BUSY_RETRY_AFTER_MS);
    let invalid = NodeApiError::invalid("x");
    assert_eq!(
        code(&reply_of_error("op", &invalid, phase)),
        wire::RejectionCode::InvalidRequest
    );
}

#[test]
fn a_start_from_a_disk_version_that_is_not_here_is_rejected_as_such_in_every_phase() {
    for phase in [
        RefusalPhase::DirectCreate,
        RefusalPhase::TicketAdmission,
        RefusalPhase::CreateWithOffer,
    ] {
        let gone = engine(EngineError::DiskVersions {
            code: InternalCode::DiskVersionNotFound,
            what: "disk version v is not on this node".to_owned(),
            location: snafu::location!(),
        });
        let reply = reply_of_error("op", &gone, phase);
        assert_eq!(code(&reply), wire::RejectionCode::DiskVersionNotFound);
        let wire::create_reply::Outcome::Rejected(rejection) = outcome(&reply) else {
            unreachable!()
        };
        assert_eq!(rejection.retry_after_ms, 0);
        assert!(rejection.subject.is_none());
    }
    // Any other refusal of the disk versions is no such answer.
    let over = engine(EngineError::DiskVersions {
        code: InternalCode::Conflict,
        what: "x".to_owned(),
        location: snafu::location!(),
    });
    let reply = reply_of_error("op", &over, RefusalPhase::DirectCreate);
    assert!(!matches!(
        outcome(&reply),
        wire::create_reply::Outcome::Rejected(rejection)
            if rejection.code == wire::RejectionCode::DiskVersionNotFound as i32
    ));
}

#[test]
fn a_start_from_a_startup_checkpoint_not_built_yet_is_rejected_as_such() {
    // Not a failure of the host after admission: the scheduler answers `snapshot_not_ready`
    // only from a rejection of that code.
    for phase in [RefusalPhase::DirectCreate, RefusalPhase::CreateWithOffer] {
        let unbuilt = engine(EngineError::SnapshotNotReady {
            template: "acme/py".to_owned(),
            location: snafu::location!(),
        });
        let reply = reply_of_error("op", &unbuilt, phase);
        assert_eq!(code(&reply), wire::RejectionCode::SnapshotNotReady);
        let wire::create_reply::Outcome::Rejected(rejection) = outcome(&reply) else {
            unreachable!()
        };
        assert_eq!(
            rejection.subject.clone().unwrap().kind,
            Some(wire::rejection_subject::Kind::Template(
                "acme/py".to_owned()
            ))
        );
        assert!(rejection.detail.contains("acme/py"), "{}", rejection.detail);
    }
}

#[test]
fn failures_after_admission_carry_their_class() {
    let phase = RefusalPhase::DirectCreate;
    let failure = |error: NodeApiError| match reply_of_error("op", &error, phase).outcome.unwrap() {
        wire::create_reply::Outcome::Failed(failed) => (
            wire::FailureClass::try_from(failed.class).unwrap(),
            wire::NodeErrorCode::try_from(failed.code).unwrap(),
        ),
        other => panic!("a failure, not {other:?}"),
    };
    assert_eq!(
        failure(NodeApiError::unsupported("x")),
        (
            wire::FailureClass::Invalid,
            wire::NodeErrorCode::Unsupported
        )
    );
    assert_eq!(
        failure(engine(EngineError::GuestNotReady {
            sandbox: SandboxId::standalone_create(
                TenantId::from_value(1).unwrap(),
                agentrun_identity::NodeTag::from_value(1).unwrap()
            ),
            reason: "silent".to_owned(),
            location: snafu::location!(),
        })),
        (
            wire::FailureClass::GuestFault,
            wire::NodeErrorCode::GuestNotReady
        )
    );
    assert_eq!(
        failure(engine(EngineError::BudgetExhausted {
            what: "x".to_owned(),
            location: snafu::location!(),
        })),
        (
            wire::FailureClass::HostFault,
            wire::NodeErrorCode::BudgetExhausted
        )
    );
    assert_eq!(
        failure(NodeApiError::refused(InternalCode::StartFailed, "x")),
        (
            wire::FailureClass::GuestFault,
            wire::NodeErrorCode::StartFailed
        )
    );
    // A step that failed with nothing left behind answers its cause's code.
    let undone = |cause: EngineError| {
        engine(EngineError::Undone {
            source: agentrun_error::BoxError::new(cause),
            location: snafu::location!(),
        })
    };
    let step = |code: InternalCode| {
        undone(EngineError::Subsystem {
            subsystem: "mount plane",
            what: "set up live mounts",
            error: agentrun_error::BoxError::new(NodeApiError::refused(code, "the bucket")),
            location: snafu::location!(),
        })
    };
    assert_eq!(
        failure(step(InternalCode::BackingFailed)),
        (
            wire::FailureClass::HostFault,
            wire::NodeErrorCode::BackingFailed
        )
    );
    assert_eq!(
        failure(step(InternalCode::InvalidRequest)),
        (
            wire::FailureClass::Invalid,
            wire::NodeErrorCode::InvalidRequest
        )
    );
    // The cause itself could not say what it did; the row that is gone does.
    assert_eq!(
        failure(undone(EngineError::Ambiguous {
            what: "a kill's answer".to_owned(),
            create: false,
            location: snafu::location!(),
        })),
        (
            wire::FailureClass::HostFault,
            wire::NodeErrorCode::VmmFailed
        )
    );
    let ambiguous = engine(EngineError::Ambiguous {
        what: "x".to_owned(),
        create: true,
        location: snafu::location!(),
    });
    assert!(matches!(
        reply_of_error("op", &ambiguous, phase).outcome,
        Some(wire::create_reply::Outcome::Indeterminate(_))
    ));
}

#[test]
fn a_code_illegal_in_its_phase_is_read_as_invalid_request() {
    let offer = Refusal::new(RefusalCode::OfferInvalidOrExpired, "x");
    let legal = rejection("op", &offer, RefusalPhase::CreateWithOffer);
    assert_eq!(
        legal.code,
        wire::RejectionCode::OfferInvalidOrExpired as i32
    );
    let illegal = rejection("op", &offer, RefusalPhase::DirectCreate);
    assert_eq!(illegal.code, wire::RejectionCode::InvalidRequest as i32);
    assert!(
        illegal
            .detail
            .starts_with("offer_invalid_or_expired is not legal in direct_create"),
        "{}",
        illegal.detail
    );
    // A live offer's create refused for room is the node's fault, not the request's.
    let room = Refusal::capacity("the ledger is full");
    let faulted = rejection("op", &room, RefusalPhase::CreateWithOffer);
    assert_eq!(faulted.code, wire::RejectionCode::NodeFault as i32);
    assert!(
        faulted.detail.contains("the ledger is full"),
        "{}",
        faulted.detail
    );
    assert_eq!(
        rejection("op", &room, RefusalPhase::DirectCreate).code,
        wire::RejectionCode::CapacityUnavailable as i32
    );
    let subject = Refusal::new(RefusalCode::NodeInfeasible, "x")
        .with_subject(RefusalSubject::Template("t".to_owned()));
    let named = rejection("op", &subject, RefusalPhase::TicketAdmission);
    assert_eq!(
        named.subject.unwrap().kind,
        Some(wire::rejection_subject::Kind::Template("t".to_owned()))
    );
}

/// The creates refused as `code` so far.
fn refused_creates(code: CreateRefusal) -> u64 {
    METRICS.create_refusals_total.get(code)
}

#[test]
fn a_refused_create_is_counted_by_its_code_and_a_failed_one_is_not() {
    // Other tests refuse creates too: each count is read as a floor.
    let phase = RefusalPhase::DirectCreate;
    let refused = |refusal: Refusal| {
        engine(EngineError::Refused {
            refusal,
            location: snafu::location!(),
        })
    };
    let before = refused_creates(CreateRefusal::WarmCeiling);
    let ceiling = refused(Refusal::new(RefusalCode::WarmCeiling, "x"));
    reply_of_error("op", &ceiling, phase);
    count_refused(&ceiling);
    assert!(refused_creates(CreateRefusal::WarmCeiling) >= before + 2);
    // A create refused after its admission for want of room answers failed, and is counted.
    let before = refused_creates(CreateRefusal::CapacityUnavailable);
    reply_of_error(
        "op",
        &NodeApiError::refused(InternalCode::DiskFull, "the disk is full"),
        phase,
    );
    assert!(refused_creates(CreateRefusal::CapacityUnavailable) > before);
    // What the host or the guest failed is no refusal, nor is an unknown end.
    for code in [
        InternalCode::VmmFailed,
        InternalCode::GuestNotReady,
        InternalCode::Ambiguous,
    ] {
        let (class, code) = failure_of(code);
        assert_eq!(refused_as(class, code), None, "{code:?}");
    }
}

#[test]
fn a_busy_rejection_encodes_as_the_vector() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../fixtures/vectors/placement/messages.valid.json"
    );
    let vectors: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let vector = vectors
        .as_array()
        .unwrap()
        .iter()
        .find(|vector| vector["name"] == "a rejection")
        .unwrap();
    let operation = vector["value"]["operation_id"].as_str().unwrap();
    let reply = rejected(
        operation,
        Refusal::busy("", 250),
        RefusalPhase::DirectCreate,
    );
    assert_eq!(
        hex(&reply.encode_to_vec()),
        vector["bytes_hex"].as_str().unwrap()
    );
}

fn asked(generation: u64, workload: &[u8]) -> Asked {
    Asked::of(generation, None, &[], None, workload)
}

/// Records that hold the create of a new operation, which then ends as `reply`.
fn ended(reply: impl Fn(&str) -> wire::CreateReply) -> (Records, OperationId, wire::CreateReply) {
    let operation = OperationId::from_uuid(agentrun_identity::Uuid::now_v7());
    let mut records = Records::default();
    records.holding.insert(
        operation,
        Holding {
            asked: asked(1, b"x"),
            accepted: wire::CreateAccepted::default(),
            restarts: true,
            cancelled: Arc::default(),
        },
    );
    let held = records.find(&operation).unwrap().reply.unwrap();
    assert!(matches!(
        outcome(&held),
        wire::create_reply::Outcome::Creating(_)
    ));
    let reply = reply(&operation.to_string());
    records.end(operation, &reply, Instant::now());
    assert!(records.holding.is_empty());
    (records, operation, reply)
}

#[test]
fn kept_ends_omit_capacity_busy_and_warm_ceiling_refusals() {
    let phase = RefusalPhase::DirectCreate;
    for refusal in [
        Refusal::busy("x", 1),
        Refusal::capacity("x"),
        Refusal::new(RefusalCode::WarmCeiling, "x"),
    ] {
        let (records, operation, _) = ended(|op| rejected(op, refusal.clone(), phase));
        assert!(records.find(&operation).is_none(), "{refusal}");
    }
    let (records, operation, reply) = ended(|op| {
        rejected(
            op,
            Refusal::new(RefusalCode::InvalidRequest, "x"),
            RefusalPhase::DirectCreate,
        )
    });
    assert_eq!(records.find(&operation).unwrap().reply, Some(reply));
    let (records, operation, reply) = ended(|op| {
        failed(
            op,
            wire::FailureClass::HostFault,
            wire::NodeErrorCode::VmmFailed,
            "x".to_owned(),
        )
    });
    assert_eq!(records.find(&operation).unwrap().reply, Some(reply));
}

#[test]
fn a_ready_end_is_told_by_its_row_and_an_end_goes_after_its_time() {
    let (mut records, operation, _) = ended(|op| wire::CreateReply {
        operation_id: op.to_owned(),
        outcome: Some(wire::create_reply::Outcome::Ready(
            wire::CreateAccepted::default(),
        )),
    });
    let known = records.find(&operation).unwrap();
    assert_eq!((known.reply, known.restarted), (None, true));
    records.expire(Instant::now());
    assert!(records.find(&operation).is_some());
    records.expire(Instant::now() + COMMIT_REPLAY_TTL);
    assert!(records.find(&operation).is_none());
    assert!(records.order.is_empty());
}

#[test]
fn a_later_delivery_asks_the_same_at_the_same_or_a_later_generation() {
    let held = asked(2, b"x");
    let code = |now: Asked| now.differs_from(&held).map(|refusal| refusal.code());
    assert_eq!(code(asked(2, b"x")), None);
    assert_eq!(code(asked(3, b"x")), None);
    assert_eq!(code(asked(1, b"x")), Some(RefusalCode::StaleGeneration));
    assert_eq!(code(asked(2, b"y")), Some(RefusalCode::DuplicateConflict));
    let pinned = wire::PlacementConstraints {
        pinned_node_id: "node2".to_owned(),
        ..wire::PlacementConstraints::default()
    };
    assert_eq!(
        code(Asked::of(2, None, &[], Some(&pinned), b"x")),
        Some(RefusalCode::DuplicateConflict)
    );
}

#[test]
fn a_place_among_the_creates_comes_back_when_it_is_dropped() {
    let held = Arc::new(AtomicUsize::new(0));
    let first = CreatePlace::take(&held, 2).unwrap();
    let _second = CreatePlace::take(&held, 2).unwrap();
    assert!(CreatePlace::take(&held, 2).is_none());
    drop(first);
    assert!(CreatePlace::take(&held, 2).is_some());
}

#[test]
fn a_full_frames_queue_ends_the_channel() {
    let (frames, _receiver) = mpsc::channel(1);
    let attached = Attached {
        epoch: 1,
        frames,
        full: Arc::new(AtomicBool::new(false)),
        ended: Arc::new(AtomicBool::new(false)),
        woken: Arc::new(Notify::new()),
    };
    let payload = || wire::node_frame::Payload::TicketAck(wire::TicketAck::default());
    let frame = || Queued {
        payload: payload(),
        ended: None,
    };
    assert!(attached.push(frame()));
    assert!(!attached.push(frame()));
    assert!(attached.ended.load(Ordering::SeqCst));
}

#[test]
fn a_create_a_restart_ended_answers_failed_as_its_cancel_record_says() {
    use agentrun_node_store::CancelEnd;
    let failed = |outcome: wire::create_reply::Outcome| match outcome {
        wire::create_reply::Outcome::Failed(failed) => (
            wire::FailureClass::try_from(failed.class).unwrap(),
            wire::NodeErrorCode::try_from(failed.code).unwrap(),
        ),
        other => panic!("failed, not {other:?}"),
    };
    // No VM of the attempt was ever recorded: a host fault, cancelled.
    assert_eq!(
        failed(ended_outcome(
            "op",
            Some("cancelled"),
            Some(CancelEnd::Cancelled)
        )),
        (
            wire::FailureClass::HostFault,
            wire::NodeErrorCode::Cancelled
        )
    );
    // One was: tenant code may have run.
    assert_eq!(
        failed(ended_outcome(
            "op",
            Some("cancelled"),
            Some(CancelEnd::Ambiguous)
        )),
        (
            wire::FailureClass::Ambiguous,
            wire::NodeErrorCode::Ambiguous
        )
    );
    // A cancel the scheduler sent: refused cancelled, as its settle was.
    let reply = wire::CreateReply {
        operation_id: "op".to_owned(),
        outcome: Some(ended_outcome("op", Some("cancelled"), None)),
    };
    assert_eq!(code(&reply), wire::RejectionCode::CreateCancelled);
    // Any other end failed at the host.
    assert_eq!(
        failed(ended_outcome("op", Some("vmm_exited"), None)),
        (
            wire::FailureClass::HostFault,
            wire::NodeErrorCode::VmmFailed
        )
    );
}
