use super::*;

fn incarnation() -> InstanceId {
    InstanceId::parse("0190f5a87c3e7d4a9b2c1234567890ab").unwrap()
}

fn at(ms: u64) -> UnixMs {
    UnixMs(ms)
}

fn origin(name: &str) -> Subject {
    Subject::Origin(name.to_owned())
}

fn rejected(code: RejectionCode, subject: Option<&Subject>) -> Answer<'_> {
    Answer::Rejected {
        code,
        subject,
        retry_after_ms: 500,
    }
}

#[test]
fn a_fault_with_a_scored_subject_weighs_against_the_subject() {
    let mut entry = FaultEntry::new(incarnation());
    let subject = origin("s3-main");
    entry.weigh(
        rejected(RejectionCode::NodeFault, Some(&subject)),
        &[],
        0,
        at(0),
    );
    assert_eq!(entry.node_score().level_at(at(0)), 0);
    assert_eq!(entry.band(&[], 0, at(0)), FaultBand::CLEAR);
    assert_eq!(
        entry.band(std::slice::from_ref(&subject), 0, at(0)).get(),
        4
    );
    // A subject without a score of its own weighs against the node.
    let cpu = Subject::CpuTemplate("t2".to_owned());
    entry.weigh(
        rejected(RejectionCode::NodeFault, Some(&cpu)),
        &[],
        0,
        at(0),
    );
    assert_eq!(entry.band(&[], 0, at(0)).get(), 4);
}

#[test]
fn busy_answers_hold_a_band_and_four_trip() {
    let mut entry = FaultEntry::new(incarnation());
    for _ in 0..3 {
        entry.weigh(rejected(RejectionCode::NodeBusy, None), &[], 0, at(0));
        assert_eq!(entry.gate(at(0)), Gate::Open);
    }
    entry.weigh(rejected(RejectionCode::NodeBusy, None), &[], 0, at(0));
    assert!(entry.node_score().is_tripped_at(at(0)));
    // Shut while the busy hold lasts, then a trial.
    assert_eq!(entry.gate(at(100)), Gate::Shut);
    assert_eq!(entry.gate(at(600)), Gate::Trial);
}

#[test]
fn failures_weigh_only_host_faults_and_ambiguity() {
    let mut entry = FaultEntry::new(incarnation());
    for class in [
        FailureClass::Refused,
        FailureClass::GuestFault,
        FailureClass::Invalid,
    ] {
        entry.weigh(Answer::Failed { class }, &[], 0, at(0));
    }
    entry.weigh(
        rejected(RejectionCode::CapacityUnavailable, None),
        &[],
        0,
        at(0),
    );
    assert!(entry.is_clear(at(0)));
    entry.weigh(
        Answer::Failed {
            class: FailureClass::HostFault,
        },
        &[],
        0,
        at(0),
    );
    assert_eq!(entry.band(&[], 0, at(0)).get(), 4);
    entry.weigh(
        Answer::Failed {
            class: FailureClass::Ambiguous,
        },
        &[],
        0,
        at(0),
    );
    assert_eq!(entry.gate(at(0)), Gate::Trial);
}

#[test]
fn a_success_clears_the_node_and_the_carried_subjects() {
    let mut entry = FaultEntry::new(incarnation());
    let subject = origin("s3-main");
    let other = origin("s3-other");
    entry.weigh(Answer::NoAnswer, &[], 0, at(0));
    entry.weigh(Answer::NoAnswer, &[], 0, at(0));
    entry.weigh(
        rejected(RejectionCode::NodeFault, Some(&subject)),
        &[],
        0,
        at(0),
    );
    entry.weigh(
        rejected(RejectionCode::NodeFault, Some(&other)),
        &[],
        0,
        at(0),
    );
    assert!(entry.node_score().is_tripped_at(at(0)));
    entry.weigh(Answer::Accepted, std::slice::from_ref(&subject), 0, at(0));
    assert!(!entry.node_score().is_tripped_at(at(0)));
    assert!(entry.band(std::slice::from_ref(&subject), 0, at(0)).get() < 1);
    assert_eq!(entry.band(std::slice::from_ref(&other), 0, at(0)).get(), 4);
}

#[test]
fn a_template_score_counts_until_holdings_advance() {
    let mut entry = FaultEntry::new(incarnation());
    let template = Subject::Template("aaaaaaaa/base@1".to_owned());
    entry.weigh(
        rejected(RejectionCode::NodeFault, Some(&template)),
        &[],
        3,
        at(0),
    );
    let carried = std::slice::from_ref(&template);
    assert_eq!(entry.band(carried, 3, at(0)).get(), 4);
    assert_eq!(entry.band(carried, 4, at(0)), FaultBand::CLEAR);
}

#[test]
fn a_ninth_subject_replaces_the_lowest() {
    let mut entry = FaultEntry::new(incarnation());
    for n in 0..MAX_SUBJECT_SCORES {
        let subject = origin(&format!("o{n}"));
        // The first is weighed earliest, so it has decayed lowest.
        entry.weigh(
            rejected(RejectionCode::NodeFault, Some(&subject)),
            &[],
            0,
            at(n as u64 * 1_000),
        );
    }
    let ninth = origin("late");
    entry.weigh(
        rejected(RejectionCode::NodeFault, Some(&ninth)),
        &[],
        0,
        at(9_000),
    );
    let subjects: Vec<&Subject> = entry.subjects().collect();
    assert_eq!(subjects.len(), MAX_SUBJECT_SCORES);
    assert!(subjects.contains(&&ninth));
    assert!(!subjects.contains(&&origin("o0")));
}

#[test]
fn a_trial_is_one_at_a_time_and_spaced() {
    let mut entry = FaultEntry::new(incarnation());
    entry.weigh(Answer::NoAnswer, &[], 0, at(0));
    entry.weigh(Answer::NoAnswer, &[], 0, at(0));
    assert!(entry.take_trial(at(0)));
    assert!(entry.trial_out());
    assert_eq!(entry.gate(at(10)), Gate::Shut);
    assert!(!entry.take_trial(at(10)));
    // The end of an earlier trial is not this one's.
    assert!(!entry.end_trial(at(5)));
    assert!(entry.trial_out());
    assert!(entry.end_trial(at(0)));
    // A second has not passed since the last trial.
    assert!(!entry.take_trial(at(500)));
    assert!(entry.take_trial(at(1_000)));
}

#[test]
fn takes_weigh_against_the_node() {
    let mut entry = FaultEntry::new(incarnation());
    entry.weigh(Answer::TakeBusy, &[], 0, at(0));
    assert_eq!(entry.band(&[], 0, at(0)).get(), 2);
    entry.weigh(Answer::TakeFault, &[], 0, at(0));
    assert!(entry.band(&[], 0, at(0)).get() >= 5);
    entry.weigh(Answer::Taken, &[], 0, at(0));
    assert!(!entry.node_score().is_tripped_at(at(0)));
    assert!(entry.is_clear(at(200_000)));
}
