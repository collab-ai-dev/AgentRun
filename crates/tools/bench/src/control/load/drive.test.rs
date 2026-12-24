use super::*;

fn round(took_ms: &[u64], statements: u64, wall_ms: u64) -> Round {
    let mut round = Round {
        wall: Duration::from_millis(wall_ms),
        contended: 1,
        ..Round::default()
    };
    round.samples.made = took_ms
        .iter()
        .map(|ms| Sample {
            call: "a call",
            took: Duration::from_millis(*ms),
            statements,
        })
        .collect();
    round
}

#[test]
fn the_rounds_of_a_case_are_one_summary_of_each_call() {
    let mut measured = Measured::new("case", 2);
    measured.add(round(&[1, 2, 3], 3, 100));
    measured.add(round(&[9], 5, 100));
    let measured = measured.summed();
    assert_eq!(measured.round_per_second, [30.0, 10.0]);
    assert_eq!((measured.reruns_contended, measured.unsound()), (2, None));
    let [call] = &measured.calls[..] else {
        panic!("{measured:?}");
    };
    assert_eq!((call.count, call.statements), (4, [3, 5]));
    assert!((call.per_second - 20.0).abs() < 1e-9);
    assert_eq!((call.p50_us, call.p99_us, call.max_us), (2e3, 9e3, 9e3));
}

#[test]
fn a_case_with_a_failed_call_or_none_at_all_is_unsound() {
    let none = Measured::new("polls", 2).summed();
    assert_eq!(none.unsound().unwrap(), "polls of 2 callers made no call");
    let mut failed = round(&[1], 3, 100);
    failed.samples.fail("resume", &"refused");
    let mut measured = Measured::new("life", 1);
    measured.add(failed);
    assert_eq!(
        measured.summed().unsound().unwrap(),
        "life of 1 callers: 1 calls failed: resume: refused"
    );
}
