use super::*;

fn incarnation(last: u8) -> InstanceId {
    InstanceId::parse(&format!("0190f5a87c3e7d4a9b2c1234567890{last:02x}")).unwrap()
}

fn revisions(capacity: u64, holdings: u64) -> NodeRevisions {
    NodeRevisions {
        incarnation: incarnation(1),
        capacity_revision: capacity,
        holdings_revision: holdings,
    }
}

const SHAPE: ShapeDigest = ShapeDigest([1; 16]);
const OTHER_SHAPE: ShapeDigest = ShapeDigest([2; 16]);
const WORKLOAD: WorkloadDigest = WorkloadDigest([3; 16]);

fn refusal(code: RejectionCode, subject: Option<Subject>) -> Refusal {
    Refusal {
        code,
        subject,
        holdings_revision: 0,
    }
}

fn query(subjects: &[Subject]) -> RefusalQuery<'_> {
    RefusalQuery {
        shape: SHAPE,
        workload: WORKLOAD,
        subjects,
        holds_image: false,
    }
}

#[test]
fn codes_are_legal_only_in_their_phases() {
    use RejectionCode as C;
    use RejectionPhase as P;
    assert!(C::CapacityUnavailable.legal_in(P::DirectCreate));
    assert!(!C::CapacityUnavailable.legal_in(P::TicketAdmission));
    assert_eq!(
        C::CapacityUnavailable.in_phase(P::CreateWithOffer),
        C::InvalidRequest
    );
    assert!(C::OfferInvalidOrExpired.legal_in(P::CreateWithOffer));
    assert!(!C::OfferInvalidOrExpired.legal_in(P::DirectCreate));
    assert!(!C::NodeFault.legal_in(P::TicketAdmission));
    assert!(!C::StaticInfeasible.legal_in(P::CreateWithOffer));
    for phase in [P::DirectCreate, P::TicketAdmission, P::CreateWithOffer] {
        assert!(C::NodeBusy.legal_in(phase));
        assert!(C::InvalidRequest.legal_in(phase));
        // Every code reads as a legal one in every phase.
        for code in C::ALL {
            assert!(code.in_phase(phase).legal_in(phase));
        }
    }
}

#[test]
fn only_four_codes_are_remembered() {
    let kept: Vec<RejectionCode> = RejectionCode::ALL
        .into_iter()
        .filter(|code| code.remembered().is_some())
        .collect();
    assert_eq!(
        kept,
        vec![
            RejectionCode::CapacityUnavailable,
            RejectionCode::StaticInfeasible,
            RejectionCode::CatalogIncompatible,
            RejectionCode::NodeInfeasible,
        ]
    );
    let mut memory = RefusalMemory::new();
    assert!(!memory.remember(
        &refusal(RejectionCode::NodeBusy, None),
        &query(&[]),
        revisions(1, 1),
        UnixMs(0)
    ));
    assert!(memory.is_empty());
}

#[test]
fn a_capacity_refusal_lasts_until_the_capacity_revision_moves() {
    let mut memory = RefusalMemory::new();
    memory.remember(
        &refusal(RejectionCode::CapacityUnavailable, None),
        &query(&[]),
        revisions(5, 0),
        UnixMs(1_000),
    );
    let now = UnixMs(2_000);
    assert!(memory.capacity_refused(SHAPE, &revisions(5, 0), now));
    assert!(!memory.capacity_refused(OTHER_SHAPE, &revisions(5, 0), now));
    // It never takes the node out.
    assert!(!memory.excludes(&query(&[]), &revisions(5, 0), now));
    assert!(!memory.capacity_refused(SHAPE, &revisions(6, 0), now));
    assert!(!memory.capacity_refused(SHAPE, &revisions(5, 0), UnixMs(61_000)));
}

#[test]
fn a_shape_verdict_takes_the_node_out_for_its_incarnation() {
    let mut memory = RefusalMemory::new();
    memory.remember(
        &refusal(RejectionCode::StaticInfeasible, None),
        &query(&[]),
        revisions(5, 0),
        UnixMs(0),
    );
    assert!(memory.excludes(&query(&[]), &revisions(9, 9), UnixMs(59_999)));
    assert!(!memory.excludes(&query(&[]), &revisions(9, 9), UnixMs(60_000)));
    let other = NodeRevisions {
        incarnation: incarnation(2),
        ..revisions(5, 0)
    };
    assert!(!memory.excludes(&query(&[]), &other, UnixMs(1)));
}

#[test]
fn a_subject_refusal_applies_to_creates_carrying_it_until_holdings_move() {
    let mut memory = RefusalMemory::new();
    let template = Subject::Template("aaaaaaaa/base@1".to_owned());
    let origin = Subject::Origin("s3-main".to_owned());
    memory.remember(
        &Refusal {
            code: RejectionCode::NodeInfeasible,
            subject: Some(template.clone()),
            holdings_revision: 4,
        },
        &query(&[]),
        revisions(1, 2),
        UnixMs(0),
    );
    memory.remember(
        &refusal(RejectionCode::NodeInfeasible, Some(origin.clone())),
        &query(&[]),
        revisions(1, 2),
        UnixMs(0),
    );
    let now = UnixMs(10);
    assert!(memory.excludes(
        &query(std::slice::from_ref(&template)),
        &revisions(1, 4),
        now
    ));
    assert!(!memory.excludes(
        &query(std::slice::from_ref(&template)),
        &revisions(1, 5),
        now
    ));
    // An origin's never expires by holdings.
    assert!(memory.excludes(
        &query(std::slice::from_ref(&origin)),
        &revisions(9, 99),
        now
    ));
    assert!(!memory.excludes(&query(&[]), &revisions(1, 4), now));
}

#[test]
fn a_memory_backend_refusal_ends_once_the_image_is_held() {
    let mut memory = RefusalMemory::new();
    let backend = Subject::MemoryBackend("device".to_owned());
    memory.remember(
        &refusal(RejectionCode::NodeInfeasible, Some(backend.clone())),
        &query(&[]),
        revisions(1, 1),
        UnixMs(0),
    );
    let subjects = [backend];
    let mut carried = query(&subjects);
    assert!(memory.excludes(&carried, &revisions(1, 1), UnixMs(1)));
    carried.holds_image = true;
    assert!(!memory.excludes(&carried, &revisions(1, 1), UnixMs(1)));
}

#[test]
fn a_mount_provider_refusal_ends_when_capacity_moves() {
    let mut memory = RefusalMemory::new();
    let provider = Subject::MountProvider("fuse".to_owned());
    memory.remember(
        &refusal(RejectionCode::NodeInfeasible, Some(provider.clone())),
        &query(&[]),
        revisions(3, 1),
        UnixMs(0),
    );
    let subjects = [provider];
    assert!(memory.excludes(&query(&subjects), &revisions(3, 1), UnixMs(1)));
    assert!(!memory.excludes(&query(&subjects), &revisions(4, 1), UnixMs(1)));
}

#[test]
fn a_workload_refusal_with_no_subject_is_kept_by_workload() {
    let mut memory = RefusalMemory::new();
    memory.remember(
        &refusal(RejectionCode::NodeInfeasible, None),
        &query(&[]),
        revisions(1, 1),
        UnixMs(0),
    );
    assert!(memory.excludes(&query(&[]), &revisions(1, 1), UnixMs(1)));
    let other = RefusalQuery {
        workload: WorkloadDigest([9; 16]),
        ..query(&[])
    };
    assert!(!memory.excludes(&other, &revisions(1, 1), UnixMs(1)));
}

#[test]
fn prune_and_clear_forget() {
    let mut memory = RefusalMemory::new();
    memory.remember(
        &refusal(RejectionCode::CatalogIncompatible, None),
        &query(&[]),
        revisions(1, 1),
        UnixMs(0),
    );
    memory.remember(
        &refusal(RejectionCode::NodeInfeasible, None),
        &query(&[]),
        revisions(1, 1),
        UnixMs(30_000),
    );
    assert_eq!(memory.len(), 2);
    memory.prune(UnixMs(60_000));
    assert_eq!(memory.len(), 1);
    memory.clear();
    assert!(memory.is_empty());
}

/// The mark ranks the node last for a stock build; it is no entry, and excludes no create.
#[test]
fn a_warm_ceiling_marks_the_node_for_five_seconds_or_until_its_next_inventory() {
    let mut memory = RefusalMemory::new();
    assert!(!memory.at_warm_ceiling(UnixMs(0)));
    let refuse = |memory: &mut RefusalMemory, at: u64| {
        memory.remember(
            &refusal(RejectionCode::WarmCeiling, None),
            &query(&[]),
            revisions(1, 1),
            UnixMs(at),
        )
    };
    assert!(refuse(&mut memory, 1_000));
    assert!(memory.is_empty());
    assert!(!memory.excludes(&query(&[]), &revisions(1, 1), UnixMs(1_001)));
    assert!(memory.at_warm_ceiling(UnixMs(5_999)));
    assert!(!memory.at_warm_ceiling(UnixMs(6_000)));
    refuse(&mut memory, 7_000);
    memory.clear();
    assert!(!memory.at_warm_ceiling(UnixMs(7_001)));
}

#[test]
fn subjects_with_scores_of_their_own() {
    assert!(Subject::Origin(String::new()).keeps_fault_score());
    assert!(Subject::Artifact(String::new()).keeps_fault_score());
    assert!(Subject::NetworkPolicy(String::new()).keeps_fault_score());
    assert!(!Subject::CpuTemplate(String::new()).keeps_fault_score());
    assert!(!Subject::Origin(String::new()).follows_holdings());
    assert!(Subject::Template(String::new()).follows_holdings());
}

/// A verdict about one workload leaves the node open to every other, and room that comes free
/// does not end it: only time does.
#[test]
fn a_workload_verdict_ends_with_time_and_with_nothing_else() {
    let mut memory = RefusalMemory::new();
    let asked = query(&[]);
    memory.remember(
        &refusal(RejectionCode::NodeInfeasible, None),
        &asked,
        revisions(1, 1),
        UnixMs(0),
    );
    let other = RefusalQuery {
        workload: WorkloadDigest([9; 16]),
        ..asked
    };
    let last = UnixMs(REFUSAL_MEMORY_MS - 1);
    assert!(memory.excludes(&asked, &revisions(9, 9), last));
    assert!(!memory.excludes(&other, &revisions(1, 1), last));
    assert!(!memory.excludes(&asked, &revisions(1, 1), UnixMs(REFUSAL_MEMORY_MS)));
}

/// A node that reads a resource differently goes on doing so whatever it reports.
#[test]
fn a_catalog_verdict_outlasts_a_report() {
    let mut memory = RefusalMemory::new();
    let asked = query(&[]);
    memory.remember(
        &refusal(RejectionCode::CatalogIncompatible, None),
        &asked,
        revisions(1, 1),
        UnixMs(0),
    );
    assert!(memory.excludes(&asked, &revisions(2, 2), UnixMs(10)));
}

/// What a node cannot present for its own reasons is not about its holdings.
#[test]
fn a_cpu_template_s_refusal_outlasts_the_holdings() {
    let mut memory = RefusalMemory::new();
    let cpu = [Subject::CpuTemplate("t3".to_owned())];
    let base = [Subject::Template("aaaaaaaa/base@1".to_owned())];
    for subject in [&cpu[0], &base[0]] {
        let refused = refusal(RejectionCode::NodeInfeasible, Some(subject.clone()));
        let asked = query(&[]);
        memory.remember(&refused, &asked, revisions(1, 1), UnixMs(0));
    }
    assert!(memory.excludes(&query(&base), &revisions(1, 1), UnixMs(10)));
    assert!(!memory.excludes(&query(&base), &revisions(1, 9), UnixMs(10)));
    assert!(memory.excludes(&query(&cpu), &revisions(1, 9), UnixMs(10)));
}

/// The refusals that say nothing of the room of a node, and those that must reach it again.
#[test]
fn codes_say_no_more_than_they_mean() {
    use RejectionPhase::{CreateWithOffer, DirectCreate, TicketAdmission};
    // A verdict about one workload is legal wherever a node judges one.
    for phase in [DirectCreate, CreateWithOffer, TicketAdmission] {
        assert!(RejectionCode::NodeInfeasible.legal_in(phase));
        assert!(RejectionCode::NodeBusy.legal_in(phase));
        assert!(RejectionCode::RequestDeadlineExceeded.legal_in(phase));
    }
    for code in [
        RejectionCode::WarmCeiling,
        RejectionCode::SnapshotNotReady,
        RejectionCode::CreateCancelled,
    ] {
        assert!(!code.legal_in(TicketAdmission), "{code}");
    }
    for code in [RejectionCode::NodeBusy, RejectionCode::SnapshotNotReady] {
        assert_eq!(code.remembered(), None, "{code}");
        assert!(!refusal(code, None).is_remembered());
    }
}

/// A node that refuses a create for its root names one realization, and has none of those the
/// create allows. A create that allows another too may still go there.
#[test]
fn a_wider_create_does_not_inherit_a_narrower_refusal() {
    let root = |name: &str| Subject::RootRealization(name.to_owned());
    let (served, assembled) = ([root("served")], [root("assembled")]);
    let both = [root("served"), root("assembled")];
    let after = |asked: &[Subject]| {
        let mut memory = RefusalMemory::new();
        memory.remember(
            &refusal(RejectionCode::NodeInfeasible, Some(root("served"))),
            &query(asked),
            revisions(1, 1),
            UnixMs(0),
        );
        [&served[..], &assembled[..], &both[..]]
            .map(|asked| memory.excludes(&query(asked), &revisions(1, 1), UnixMs(1)))
    };
    assert_eq!(after(&served), [true, false, false]);
    assert_eq!(after(&both), [true, true, true]);
    // Another kind of subject is no alternative to these.
    let mut memory = RefusalMemory::new();
    memory.remember(
        &refusal(RejectionCode::NodeInfeasible, Some(root("served"))),
        &query(&served),
        revisions(1, 1),
        UnixMs(0),
    );
    let mixed = [root("served"), Subject::MemoryBackend("device".to_owned())];
    assert!(memory.excludes(&query(&mixed), &revisions(1, 1), UnixMs(1)));
}

#[test]
fn a_refused_template_spares_the_creates_of_another() {
    let mut memory = RefusalMemory::new();
    let template = |name: &str| Subject::Template(format!("aaaaaaaa/{name}@1"));
    memory.remember(
        &refusal(RejectionCode::NodeInfeasible, Some(template("base"))),
        &query(&[]),
        revisions(1, 1),
        UnixMs(0),
    );
    let on = |name: &str, cpu: &str| [template(name), Subject::CpuTemplate(cpu.to_owned())];
    let now = UnixMs(1);
    assert!(memory.excludes(&query(&on("base", "t9")), &revisions(1, 1), now));
    assert!(!memory.excludes(&query(&on("other", "t2")), &revisions(1, 1), now));
}

/// A disk version that is not where the create was sent for it is said in any phase, ends the
/// create as a request that no node runs does, and is nothing a scheduler remembers of the node.
#[test]
fn a_version_that_is_not_there_is_legal_in_every_phase_and_ends_the_create() {
    let code = RejectionCode::DiskVersionNotFound;
    assert_eq!(code.as_str(), "disk_version_not_found");
    for phase in [
        RejectionPhase::DirectCreate,
        RejectionPhase::TicketAdmission,
        RejectionPhase::CreateWithOffer,
    ] {
        assert_eq!(code.in_phase(phase), code, "{phase:?}");
    }
    assert_eq!(code.remembered(), None);
    let ends: Vec<_> = (RejectionCode::ALL.into_iter())
        .filter(|code| code.ends_create())
        .collect();
    assert_eq!(ends, [RejectionCode::InvalidRequest, code]);
}
