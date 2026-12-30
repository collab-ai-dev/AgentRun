use super::*;

const RULES: WindowRules = WindowRules {
    first: 16,
    max: 256,
    streams: 8,
    slack: 4,
};

/// Plays a sequential reader that misses at the end of each claimed run.
fn sequential(streams: &mut Streams, from: u64, runs: usize) -> Vec<u64> {
    let mut windows = Vec::new();
    let mut miss = from;
    for _ in 0..runs {
        let plan = streams.plan(miss, miss + 1, RULES);
        streams.record(&plan, miss, plan.end, RULES);
        windows.push(plan.end - miss);
        miss = plan.end;
    }
    windows
}

#[test]
fn a_first_miss_widens_to_the_end_of_its_aligned_window() {
    let streams = Streams::default();
    assert_eq!(streams.plan(0, 1, RULES).end, 16);
    assert_eq!(streams.plan(5, 6, RULES).end, 16);
    assert_eq!(streams.plan(15, 16, RULES).end, 16);
    assert_eq!(streams.plan(16, 17, RULES).end, 32);
    // A read that lacks more than the window keeps what it lacks.
    assert_eq!(streams.plan(3, 40, RULES).end, 40);
    assert!(!streams.plan(3, 4, RULES).doubled);
}

#[test]
fn a_sequential_reader_doubles_its_window_up_to_the_maximum() {
    let mut streams = Streams::default();
    let windows = sequential(&mut streams, 0, 8);
    // The aligned first window, the first window once, then doubling to 256 chunks (4 MiB).
    assert_eq!(windows, vec![16, 16, 32, 64, 128, 256, 256, 256]);
    assert_eq!(streams.len(), 1);
}

#[test]
fn a_miss_within_four_chunks_of_a_stream_continues_it() {
    let mut streams = Streams::default();
    sequential(&mut streams, 0, 3);
    // The stream ends at chunk 64 with a window of 32.
    let plan = streams.plan(68, 69, RULES);
    assert!(plan.stream.is_some());
    assert_eq!(plan.end, 68 + 64);
    assert_eq!(plan.base_end, 68 + 16);
    assert!(plan.doubled);
    let far = streams.plan(69, 70, RULES);
    assert!(far.stream.is_none());
    let behind = streams.plan(63, 64, RULES);
    assert!(behind.stream.is_none());
}

#[test]
fn a_cut_window_restarts_the_doubling_from_what_was_claimed() {
    let mut streams = Streams::default();
    sequential(&mut streams, 0, 3);
    // The doubled window had no budget: the claim stopped at the first window.
    let plan = streams.plan(64, 65, RULES);
    streams.record(&plan, 64, plan.base_end, RULES);
    let next = streams.plan(80, 81, RULES);
    assert_eq!(next.end - 80, 32);
}

#[test]
fn eight_streams_are_kept_the_least_recent_going() {
    let mut streams = Streams::default();
    for i in 0..9u64 {
        let miss = i * 10_000;
        let plan = streams.plan(miss, miss + 1, RULES);
        streams.record(&plan, miss, plan.end, RULES);
    }
    assert_eq!(streams.len(), 8);
    // The first stream (ending at 16) went.
    assert!(streams.plan(16, 17, RULES).stream.is_none());
    assert!(streams.plan(80_016, 80_017, RULES).stream.is_some());
}

#[test]
fn a_window_asked_ahead_is_its_stream_s_last() {
    let mut streams = Streams::default();
    assert_eq!(streams.next_window(0, RULES), None);
    // The stream ends at chunk 64 with a window of 32.
    sequential(&mut streams, 0, 3);
    let mut end = 64;
    let mut windows = Vec::new();
    for _ in 0..4 {
        let (index, window) = streams.next_window(end, RULES).unwrap();
        end += window;
        streams.record_ahead(index, end, window);
        windows.push(window);
    }
    assert_eq!(windows, [64, 128, 256, 256]);
    // Who asks again from where the stream was gets nothing.
    assert_eq!(streams.next_window(64, RULES), None);
    // A miss past the last window goes on as long as that was.
    let plan = streams.plan(end, end + 1, RULES);
    assert_eq!((plan.stream, plan.end - end), (Some(0), 256));
}
