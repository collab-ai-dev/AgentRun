use super::*;

fn lives() -> Lives {
    Lives::new(930.0, 10_800.0).unwrap()
}

#[test]
fn lives_have_the_median_and_the_99th_percentile_asked_for() {
    let mut draws = Draws::of_lives(0);
    let mut drawn: Vec<f64> = (0..100_000).map(|_| lives().whole(&mut draws)).collect();
    drawn.sort_by(f64::total_cmp);
    let (median, p99) = (drawn[50_000], drawn[99_000]);
    assert!((median / 930.0 - 1.0).abs() < 0.03, "{median}");
    assert!((p99 / 10_800.0 - 1.0).abs() < 0.06, "{p99}");
}

#[test]
fn a_place_has_the_rest_and_then_the_whole_of_the_table() {
    for (place, rest, whole) in [(0, 1_133.8, 2_126.0), (1, 41.0, 1_374.2)] {
        let mut draws = Draws::of_lives(place);
        assert!((lives().rest(&mut draws) - rest).abs() < 0.06);
        assert!((lives().whole(&mut draws) - whole).abs() < 0.06);
    }
}

#[test]
fn the_first_sandboxes_end_as_often_as_those_that_take_their_place() {
    const WINDOWS: usize = 6;
    let mut ends = [0u32; WINDOWS];
    for place in 0..40_000 {
        let mut draws = Draws::of_lives(place);
        let mut at = lives().rest(&mut draws);
        while at < 300.0 * WINDOWS as f64 {
            ends[(at / 300.0) as usize] += 1;
            at += lives().whole(&mut draws);
        }
    }
    let mean = f64::from(ends.iter().sum::<u32>()) / WINDOWS as f64;
    for ended in ends {
        assert!((f64::from(ended) / mean - 1.0).abs() < 0.05, "{ends:?}");
    }
}

#[test]
fn lives_that_make_no_distribution_are_refused() {
    for (median, p99) in [
        (0.0, 10.0),
        (-1.0, 10.0),
        (10.0, 10.0),
        (10.0, 9.0),
        (f64::NAN, 10.0),
        (10.0, f64::INFINITY),
    ] {
        assert!(Lives::new(median, p99).is_err(), "{median} {p99}");
    }
}

#[test]
fn a_turnover_counts_those_replaced_and_what_failed() {
    let whole = |us| Replacement {
        delete_us: Some(us),
        create_us: Some(2 * us),
        ready_us: Some(3 * us),
        usable_us: Some(4 * us),
        failures: Vec::new(),
    };
    let refused = Replacement {
        delete_us: Some(50),
        failures: vec!["create: 503 capacity_unavailable".to_owned()],
        ..Replacement::default()
    };
    let turnover = Turnover::of(&[whole(10), whole(30), refused]);
    assert_eq!((turnover.ended, turnover.replaced), (3, 2));
    assert_eq!(turnover.delete_us.unwrap().count, 3);
    assert_eq!(turnover.usable_us.unwrap().max, 120);
    assert_eq!(turnover.failures["create: 503 capacity_unavailable"], 1);
}
