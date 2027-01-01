use super::*;

const BOUND: Duration = Duration::from_secs(300);

#[test]
fn a_mark_that_stands_is_a_stall_and_one_that_moves_is_none() {
    let progress = Progress::new();
    assert_eq!(progress.oldest(), None);
    let start = Instant::now();
    let after = |secs| start + Duration::from_secs(secs);
    progress.moved_at(START, "take inventory", start);
    progress.moved_at(KEEPERS, "a pass", start);
    let stall = |now| {
        progress
            .oldest()
            .and_then(|mark| stall_of(mark, BOUND, now))
    };
    assert_eq!(stall(after(299)), None);

    // What waits on purpose moves at each try, for as long as it takes.
    for minute in 1..60 {
        progress.moved_at(START, "waits for the store", after(minute * 60));
        progress.moved_at(KEEPERS, "a pass", after(minute * 60));
        assert_eq!(stall(after(minute * 60 + 59)), None);
    }

    progress.moved_at(START, "the last step", after(3_600));
    let stalled = stall(after(3_840)).unwrap();
    assert_eq!((stalled.name, stalled.stands.as_secs()), (KEEPERS, 300));
    assert_eq!(
        stalled.to_string(),
        "backing keeper has not moved for 300 s: a pass"
    );
    progress.ended(KEEPERS);
    assert_eq!(stall(after(3_840)), None);
    assert_eq!(progress.at(START).as_deref(), Some("the last step"));
}
