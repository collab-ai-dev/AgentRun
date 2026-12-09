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

#[test]
fn kept_ends_omit_capacity_busy_and_warm_ceiling_refusals() {
    let state = PlacementState::new(PlacementBounds::default());
    let operation = || OperationId::from_uuid(agentrun_identity::Uuid::now_v7());
    let busy = operation();
    state.keep(
        busy,
        &rejected("b", Refusal::busy("x", 1), RefusalPhase::DirectCreate),
    );
    assert!(state.kept(&busy).is_none());
    let capacity = operation();
    state.keep(
        capacity,
        &rejected("c", Refusal::capacity("x"), RefusalPhase::DirectCreate),
    );
    assert!(state.kept(&capacity).is_none());
    let invalid = operation();
    let reply = rejected(
        "i",
        Refusal::new(RefusalCode::InvalidRequest, "x"),
        RefusalPhase::DirectCreate,
    );
    state.keep(invalid, &reply);
    assert_eq!(state.kept(&invalid), Some(reply));
    let failure = operation();
    let reply = failed(
        "f",
        wire::FailureClass::HostFault,
        wire::NodeErrorCode::VmmFailed,
        "x".to_owned(),
    );
    state.keep(failure, &reply);
    assert_eq!(state.kept(&failure), Some(reply));
}

#[test]
fn the_state_queue_holds_one_report_and_remembers_a_full_one() {
    let slot = StateSlot::default();
    assert_eq!(slot.take(), None);
    slot.request(false);
    slot.request(true);
    slot.request(false);
    assert_eq!(slot.take(), Some(true));
    assert_eq!(slot.take(), None);
}

#[test]
fn a_full_frames_queue_ends_the_channel() {
    let (frames, _receiver) = mpsc::channel(1);
    let attached = Attached {
        epoch: 1,
        frames,
        state: Arc::new(StateSlot::default()),
        ended: Arc::new(AtomicBool::new(false)),
    };
    let payload = || wire::node_frame::Payload::TicketAck(wire::TicketAck::default());
    assert!(attached.push(payload()));
    assert!(!attached.push(payload()));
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
