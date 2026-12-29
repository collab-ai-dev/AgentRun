use super::*;

#[test]
fn every_code_round_trips_its_text() {
    for code in RefusalCode::ALL {
        assert_eq!(RefusalCode::parse(code.as_str()), Some(code));
        assert_eq!(code.to_string(), code.as_str());
    }
    assert_eq!(RefusalCode::parse("CAPACITY_UNAVAILABLE"), None);
    assert_eq!(RefusalCode::parse(""), None);
}

#[test]
fn a_code_of_the_scheduler_s_vocabulary_is_the_code_of_the_same_text() {
    for code in agentrun_scheduling::RejectionCode::ALL {
        assert_eq!(RefusalCode::from(code).as_str(), code.as_str());
    }
}

#[test]
fn the_legal_phases_follow_the_table() {
    use RefusalPhase::{CreateWithOffer as O, DirectCreate as D, TicketAdmission as T};
    let table: &[(RefusalCode, &[RefusalPhase])] = &[
        (RefusalCode::CapacityUnavailable, &[D]),
        (RefusalCode::NodeBusy, &[D, T, O]),
        (RefusalCode::NodeFault, &[D, O]),
        (RefusalCode::WarmCeiling, &[D, O]),
        (RefusalCode::NodeDraining, &[D, T, O]),
        (RefusalCode::StaticInfeasible, &[D, T]),
        (RefusalCode::CatalogIncompatible, &[D, T, O]),
        (RefusalCode::NodeInfeasible, &[D, T, O]),
        (RefusalCode::SnapshotNotReady, &[D, O]),
        (RefusalCode::CreateCancelled, &[D, O]),
        (RefusalCode::RequestDeadlineExceeded, &[D, T, O]),
        (RefusalCode::SenderMismatch, &[D, T, O]),
        (RefusalCode::StaleGeneration, &[D, T, O]),
        (RefusalCode::DuplicateConflict, &[D, T, O]),
        (RefusalCode::InvalidRequest, &[D, T, O]),
        (RefusalCode::NodeIncarnationMismatch, &[D, T, O]),
        (RefusalCode::OfferInvalidOrExpired, &[O]),
        (RefusalCode::DiskVersionNotFound, &[D, T, O]),
    ];
    assert_eq!(table.len(), RefusalCode::ALL.len());
    for (code, legal) in table {
        for phase in RefusalPhase::ALL {
            assert_eq!(
                code.is_legal_in(phase),
                legal.contains(&phase),
                "{code} in {}",
                phase.as_str()
            );
        }
    }
}

#[test]
fn an_illegal_code_becomes_invalid_request_in_its_phase() {
    let refusal = Refusal::capacity("LEDGER_SHORT: memory").in_phase(RefusalPhase::CreateWithOffer);
    assert_eq!(refusal.code(), RefusalCode::InvalidRequest);
    assert!(
        refusal.detail().contains("capacity_unavailable"),
        "{refusal}"
    );
    assert!(refusal.detail().contains("create_with_offer"), "{refusal}");

    let legal = Refusal::capacity("short").in_phase(RefusalPhase::DirectCreate);
    assert_eq!(legal.code(), RefusalCode::CapacityUnavailable);
    assert_eq!(legal.detail(), "short");

    let subject = Refusal::new(RefusalCode::OfferInvalidOrExpired, "gone")
        .with_subject(RefusalSubject::Origin("o".into()))
        .in_phase(RefusalPhase::TicketAdmission);
    assert_eq!(subject.code(), RefusalCode::InvalidRequest);
    assert_eq!(subject.subject(), None);
}

#[test]
fn scheduler_memory_follows_the_table() {
    assert_eq!(
        RefusalCode::CapacityUnavailable.scheduler_memory(),
        SchedulerMemory::ShapeUntilCapacityRevision
    );
    assert_eq!(
        RefusalCode::NodeBusy.scheduler_memory(),
        SchedulerMemory::BusyScore
    );
    assert_eq!(
        RefusalCode::NodeFault.scheduler_memory(),
        SchedulerMemory::FaultScore
    );
    assert_eq!(
        RefusalCode::StaticInfeasible.scheduler_memory(),
        SchedulerMemory::ShapeForInventory
    );
    assert_eq!(
        RefusalCode::CatalogIncompatible.scheduler_memory(),
        SchedulerMemory::ShapeForInventory
    );
    assert_eq!(
        RefusalCode::NodeInfeasible.scheduler_memory(),
        SchedulerMemory::SubjectOrWorkload
    );
    for code in [
        RefusalCode::WarmCeiling,
        RefusalCode::NodeDraining,
        RefusalCode::SnapshotNotReady,
        RefusalCode::CreateCancelled,
        RefusalCode::RequestDeadlineExceeded,
        RefusalCode::SenderMismatch,
        RefusalCode::StaleGeneration,
        RefusalCode::DuplicateConflict,
        RefusalCode::InvalidRequest,
        RefusalCode::NodeIncarnationMismatch,
        RefusalCode::OfferInvalidOrExpired,
    ] {
        assert_eq!(code.scheduler_memory(), SchedulerMemory::Nothing, "{code}");
    }
}

#[test]
fn capacity_busy_and_warm_ceiling_keep_no_commit_record() {
    for code in RefusalCode::ALL {
        let keeps = !matches!(
            code,
            RefusalCode::CapacityUnavailable | RefusalCode::NodeBusy | RefusalCode::WarmCeiling
        );
        assert_eq!(code.keeps_commit_record(), keeps, "{code}");
    }
}

#[test]
fn only_a_busy_refusal_advises_a_retry() {
    let busy = Refusal::busy("worker queue full", 1_000);
    assert_eq!(busy.code(), RefusalCode::NodeBusy);
    assert_eq!(busy.retry_after_ms(), Some(1_000));
    assert!(busy.code().is_retryable());
    assert_eq!(Refusal::capacity("x").retry_after_ms(), None);
}

#[test]
fn classify_maps_every_class_to_its_code() {
    let cases = [
        (
            PreAdmissionClass::Verdict(RefusalCode::StaticInfeasible),
            RefusalCode::StaticInfeasible,
        ),
        (PreAdmissionClass::Fault, RefusalCode::NodeFault),
        (
            PreAdmissionClass::Busy {
                retry_after_ms: 250,
            },
            RefusalCode::NodeBusy,
        ),
        (
            PreAdmissionClass::Capacity,
            RefusalCode::CapacityUnavailable,
        ),
        (
            PreAdmissionClass::RequestAtFault,
            RefusalCode::InvalidRequest,
        ),
        (PreAdmissionClass::Cancelled, RefusalCode::CreateCancelled),
        (
            PreAdmissionClass::Expired,
            RefusalCode::RequestDeadlineExceeded,
        ),
        (PreAdmissionClass::WarmCeiling, RefusalCode::WarmCeiling),
        (
            PreAdmissionClass::SnapshotNotReady,
            RefusalCode::SnapshotNotReady,
        ),
    ];
    for (class, code) in cases {
        let refusal = Refusal::classify(class, "detail");
        assert_eq!(refusal.code(), code);
        assert_eq!(refusal.detail(), "detail");
    }
    let busy = Refusal::classify(
        PreAdmissionClass::Busy {
            retry_after_ms: 250,
        },
        "origin busy",
    );
    assert_eq!(busy.retry_after_ms(), Some(250));
}

#[test]
fn a_subject_names_its_kind_and_value() {
    let refusal = Refusal::new(RefusalCode::NodeInfeasible, "no plan")
        .with_subject(RefusalSubject::MemoryBackend("device".into()));
    let subject = refusal.subject().unwrap();
    assert_eq!(subject.kind(), "memory_backend");
    assert_eq!(subject.value(), "device");
    assert_eq!(
        refusal.to_string(),
        "node_infeasible: no plan (memory_backend device)"
    );
    let kinds = [
        RefusalSubject::Template(String::new()).kind(),
        RefusalSubject::TemplateIdentity(String::new()).kind(),
        RefusalSubject::Artifact(String::new()).kind(),
        RefusalSubject::Origin(String::new()).kind(),
        RefusalSubject::CpuTemplate(String::new()).kind(),
        RefusalSubject::RestoreFormat(String::new()).kind(),
        RefusalSubject::Constraint(String::new()).kind(),
        RefusalSubject::MemoryBackend(String::new()).kind(),
        RefusalSubject::RootRealization(String::new()).kind(),
        RefusalSubject::MountProvider(String::new()).kind(),
    ];
    let mut unique = kinds.to_vec();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(unique.len(), kinds.len());
}
