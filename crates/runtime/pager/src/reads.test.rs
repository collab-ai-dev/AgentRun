use std::sync::Arc;

use super::*;

fn run(first_page: u64, pages: u64) -> PageRun {
    PageRun { first_page, pages }
}

#[test]
fn an_empty_record_has_no_run() {
    let record = ReadRecord::new(1024);
    assert_eq!(record.reads(), 0);
    assert!(record.runs().is_empty());
}

#[test]
fn runs_keep_first_read_order_and_each_page_once() {
    let record = ReadRecord::new(1024);
    record.record(100, 4);
    record.record(10, 2);
    // Read again: already in the record.
    record.record(101, 2);
    // Overlaps the first read at both ends: only its new pages count, in two runs.
    record.record(98, 8);
    assert_eq!(record.reads(), 4);
    assert_eq!(
        record.runs(),
        vec![run(100, 4), run(10, 2), run(98, 2), run(104, 2)]
    );
}

#[test]
fn a_run_that_starts_where_the_one_before_ends_joins_it() {
    let record = ReadRecord::new(1024);
    record.record(0, 4);
    record.record(4, 4);
    record.record(20, 1);
    record.record(8, 1);
    assert_eq!(record.runs(), vec![run(0, 8), run(20, 1), run(8, 1)]);
}

#[test]
fn reads_are_clipped_to_the_image() {
    let record = ReadRecord::new(16);
    record.record(14, 8);
    // Starts past the image: not recorded at all.
    record.record(16, 4);
    record.record(0, 0);
    assert_eq!(record.reads(), 1);
    assert_eq!(record.runs(), vec![run(14, 2)]);
}

#[test]
fn a_long_read_is_recorded_as_its_first_pages() {
    let record = ReadRecord::new(1 << 20);
    record.record(0, 100_000);
    assert_eq!(record.runs(), vec![run(0, 65_535)]);
}

#[test]
fn a_full_record_records_no_more_and_keeps_its_runs() {
    let record = ReadRecord::new(1 << 20);
    for slot in 0..RECORD_SLOTS as u64 {
        record.record(slot * 2, 1);
    }
    assert!(record.full());
    record.record(1, 1);
    assert_eq!(record.reads(), RECORD_SLOTS);
    let runs = record.runs();
    assert_eq!(runs.len(), MAX_MEMORY_PREFETCH);
    assert_eq!(runs[0], run(0, 1));
    assert!(!runs.contains(&run(1, 1)));
}

#[test]
fn segments_are_allocated_as_reads_reach_them() {
    let record = ReadRecord::new(1 << 20);
    record.record(0, 1);
    assert!(record.segments[0].get().is_some());
    assert!(record.segments[1].get().is_none());
    for page in 1..=SEGMENT_SLOTS as u64 {
        record.record(page * 2, 1);
    }
    assert!(record.segments[1].get().is_some());
    assert!(record.segments[2].get().is_none());
}

#[test]
fn readers_on_many_threads_record_every_read() {
    let record = Arc::new(ReadRecord::new(1 << 20));
    let threads: Vec<_> = (0..8u64)
        .map(|thread| {
            let record = Arc::clone(&record);
            std::thread::spawn(move || {
                for read in 0..500u64 {
                    record.record((thread * 500 + read) * 4, 2);
                }
            })
        })
        .collect();
    for thread in threads {
        thread.join().unwrap();
    }
    assert_eq!(record.reads(), 4_000);
    let pages: u64 = record.runs().iter().map(|r| r.pages).sum();
    assert_eq!(pages, 8_000);
}

#[test]
fn a_record_bound_below_its_runs_keeps_its_first_runs_in_order() {
    let record = ReadRecord::new(1 << 20);
    for first in [40, 10, 20, 41, 30] {
        record.record(first, 1);
    }
    assert_eq!(
        record.runs_at_most(3),
        vec![run(40, 1), run(10, 1), run(20, 1)]
    );
    // A run that joins the one before it takes no slot of its own.
    let joined = ReadRecord::new(64);
    joined.record(0, 1);
    joined.record(1, 1);
    joined.record(5, 1);
    assert_eq!(joined.runs_at_most(1), vec![run(0, 2)]);
}

/// A record behind a plan has the plan first and whole, however far its playback came, and a read
/// of the plan's pages takes no slot.
#[test]
fn a_plan_comes_first_and_its_pages_take_no_slot() {
    let plan = [40..44, 8..12, 12..20, 60..61];
    let record = ReadRecord::behind(64, &plan);
    let planned = vec![run(40, 4), run(8, 12), run(60, 1)];
    assert_eq!(record.runs(), planned);
    for (first, count) in [
        // A run's own reads, one across two runs that touch, the last page and past the image.
        (40, 4),
        (41, 1),
        (10, 8),
        (60, 1),
    ] {
        record.record(first, count);
    }
    assert_eq!(record.reads(), 0);
    // A read that has one page beside the plan counts, before it or behind it.
    record.record(43, 2);
    record.record(7, 2);
    record.record(0, 1);
    assert_eq!(record.reads(), 3);
    let mut all = planned;
    all.extend([run(44, 1), run(7, 1), run(0, 1)]);
    assert_eq!(record.runs(), all);
    // A plan that passes the image is clipped as a read is.
    let past = ReadRecord::behind(4, std::slice::from_ref(&(2..9)));
    assert_eq!(past.runs(), [run(2, 2)]);
    past.record(3, 5);
    assert_eq!(past.reads(), 0);
}

#[test]
fn an_earlier_record_comes_before_the_reads_of_this_one() {
    let record = ReadRecord::new(64);
    record.record(4, 4);
    record.record(20, 2);
    let earlier = [run(30, 2), run(6, 1)];
    assert_eq!(
        record.runs_after(&earlier, 16),
        [run(30, 2), run(6, 1), run(4, 2), run(7, 1), run(20, 2)]
    );
    assert_eq!(record.runs_after(&earlier, 2), earlier);
}
