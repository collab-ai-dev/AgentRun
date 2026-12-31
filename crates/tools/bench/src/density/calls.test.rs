use super::*;

const fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

#[test]
fn calls_that_end_alike_are_one_run() {
    let mut runs = Runs::default();
    runs.record("create", "ok", ms(0), ms(20));
    runs.record("ready", "refused", ms(20), ms(21));
    runs.record("ready", "refused", ms(121), ms(151));
    runs.record("ready", "ok", ms(251), ms(253));
    let kept = runs.as_slice();
    assert_eq!(kept.len(), 3);
    assert_eq!(
        kept[1],
        Run {
            step: "ready",
            ended: "refused".to_owned(),
            calls: 2,
            from_us: 20_000,
            to_us: 151_000,
            longest_us: 30_000,
        }
    );
    assert_eq!(runs.calls_by_step()["ready"], 3);
}

#[test]
fn a_create_keeps_a_bounded_number_of_runs() {
    let mut runs = Runs::default();
    for call in 0..1_000 {
        runs.record("ready", &format!("failure {call}"), ms(call), ms(call));
    }
    assert_eq!(runs.as_slice().len(), KEPT);
}
