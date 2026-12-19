use super::*;

fn bucket(i: usize) -> u64 {
    counts().0[i]
}

#[test]
fn an_arrival_lands_in_the_bucket_of_its_time() {
    let (b0, b1) = (bucket(0), bucket(1));
    caught(0);
    caught(WIDTH_NS - 1);
    caught(WIDTH_NS);
    assert_eq!(bucket(0), b0 + 2);
    assert_eq!(bucket(1), b1 + 1);
}

#[test]
fn an_arrival_past_the_last_bucket_is_counted_apart() {
    let (_, over, _) = counts();
    caught(WIDTH_NS * BUCKETS as u64);
    caught(u64::MAX);
    assert_eq!(counts().1, over + 2);
}

#[test]
fn a_look_that_ended_unwoken_is_counted_apart() {
    let (_, _, missed_before) = counts();
    missed();
    assert_eq!(counts().2, missed_before + 1);
}

#[test]
fn the_report_names_the_look_and_every_bucket_that_holds_something() {
    set_look(5_000);
    caught(WIDTH_NS * 3);
    let r = report();
    assert!(r.contains("look_ns=5000"), "{r}");
    let low = WIDTH_NS * 3;
    assert!(
        r.contains(&format!("FUTEXWAKE bucket {low} {} ", low + WIDTH_NS)),
        "{r}"
    );
    for mark in MARKS {
        assert_eq!(r.matches(&format!("by_{mark}ns ")).count(), 1, "{r}");
    }
    assert!(
        r.contains("by_16000ns") && r.contains("(past the look)"),
        "{r}"
    );
}
