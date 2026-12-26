use super::*;

fn report() -> Report {
    Report {
        workload: "scheduling".to_owned(),
        seed: 4,
        simulated_ms: 1_000,
        digest: "00000000000000ff".to_owned(),
        steps: 10,
        reports: Reports::OnChange,
        nodes_up_silent_down: (3, 1, 0),
        stats: Stats::default(),
        fairness: FairnessSampler::default(),
        store_calls: (5, 1, 0),
        violations: Vec::new(),
        violation_count: 0,
        quota_excess: BTreeMap::new(),
        quota_excused_max: 0,
        warm_idle: BTreeMap::new(),
        running_at_end: 0,
        tenures: BTreeMap::new(),
    }
}

#[test]
fn a_report_says_whether_every_invariant_held() {
    let mut r = report();
    assert!(r.passed());
    let text = r.to_string();
    assert!(text.contains("seed 4"));
    assert!(text.contains("every one held"));
    r.violation_count = 1;
    r.violations.push(ViolationReport {
        at_ms: 5,
        kind: "orphan".to_owned(),
        detail: "x".to_owned(),
    });
    assert!(!r.passed());
    assert!(r.to_string().contains("[orphan] x"));
    let json = serde_json::to_value(&r).unwrap();
    assert_eq!(json["violation_count"], 1);
}

#[test]
fn answers_are_counted_by_outcome_and_latency() {
    let mut stats = Stats::default();
    let refused = ClientOutcome::Refused {
        answer: agentrun_error::PublicCode::QuotaExceeded.answer(),
        sandboxes: Vec::new(),
    };
    stats.answered(&refused, 3, 1_000);
    stats.answered(&refused, 3, 1_000);
    assert_eq!(stats.outcomes["refused:quota_exceeded"], 2);
    assert!(stats.placed_latency_ms.is_empty());
}

#[test]
fn fairness_means_divide_by_backlogged_samples() {
    let mut f = FairnessSampler::default();
    f.share_sums.insert("a".to_owned(), 300);
    f.backlogged.insert("a".to_owned(), 3);
    assert_eq!(f.means()["a"], 100);
}
