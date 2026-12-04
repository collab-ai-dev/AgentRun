use super::*;

#[test]
fn an_answer_is_an_error_from_minus_4095_to_minus_1() {
    assert!(is_error(-1));
    assert!(is_error(-4095));
    assert!(!is_error(-4096));
    assert!(!is_error(0));
    assert!(!is_error(i64::MIN));
}

#[test]
fn never_ok_lists_made_numbers_with_no_success_30_a_line() {
    let t = Tally::default();
    for nr in 0..40 {
        t.record(nr, -22);
    }
    t.record(5, 0);
    t.record(7, -4096);
    t.record(469, -1);
    t.record(470, 0);
    let never = t.never_ok();
    assert_eq!(never.len(), 39);
    assert!(!never.contains(&5) && !never.contains(&7) && never.contains(&469));
    let lines = t.never_ok_lines();
    assert_eq!(lines.len(), 2);
    assert!(lines[0].starts_with("fuzz-never-ok: 0 1 2 3 4 6 8 "));
    assert_eq!(lines[0].split(' ').count(), 31);
    assert_eq!(t.calls.load(Ordering::Relaxed), 44);
    assert_eq!(t.ok.load(Ordering::Relaxed), 3);
}

#[test]
fn the_summary_line_has_its_five_counts() {
    let t = Tally::default();
    t.record(1, 3);
    let ends = Ends {
        finished: 4,
        timed_out: 2,
        asleep: 1,
    };
    assert_eq!(
        summary(&ends, &t),
        "fuzz: finished=4 timed_out=2 asleep=1 calls=1 ok=1"
    );
}
