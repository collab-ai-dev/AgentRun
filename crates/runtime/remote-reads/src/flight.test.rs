use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;

use super::*;
use crate::metrics::EngineMetrics;

fn flight(len: u64) -> Arc<Flight> {
    Arc::new(Flight::new(
        1,
        2..2 + len.div_ceil(CHUNK),
        2 * CHUNK,
        len,
        false,
        None,
    ))
}

fn bytes(from: u64, len: usize) -> Bytes {
    (0..len)
        .map(|i| ((from as usize + i) % 251) as u8)
        .collect::<Vec<_>>()
        .into()
}

#[test]
fn bytes_are_kept_once_by_offset() {
    let f = flight(1000);
    let base = f.start();
    assert_eq!(f.deliver(base, bytes(0, 300)), 300);
    // A second attempt from the start: only what extends the prefix is kept.
    assert_eq!(f.deliver(base, bytes(0, 500)), 200);
    // A gap is never kept.
    assert_eq!(f.deliver(base + 900, bytes(900, 50)), 0);
    // Bytes past the run are cut.
    assert_eq!(f.deliver(base + 500, bytes(500, 900)), 500);
    assert_eq!(f.end(), Some(FlightEnd::Complete));
    assert_eq!(f.deliver(base + 1000, bytes(1000, 10)), 0);
    let mut out = vec![0u8; 1000];
    assert_eq!(f.copy_out(base, &mut out), 1000);
    assert_eq!(out, bytes(0, 1000).to_vec());
    let mut middle = vec![0u8; 100];
    assert_eq!(f.copy_out(base + 250, &mut middle), 100);
    assert_eq!(middle, bytes(250, 100).to_vec());
}

#[test]
fn a_flight_counts_its_response_buffers_until_it_goes() {
    static OWN: EngineMetrics = EngineMetrics::new();
    let f = Flight::new(1, 2..3, 2 * CHUNK, 1000, false, None).counting_into(&OWN);
    let base = f.start();
    f.deliver(base, bytes(0, 300));
    // What the flight already holds is no buffer of its own.
    f.deliver(base, bytes(0, 200));
    assert_eq!(OWN.response_buffers(), (1, 300, 0));
    f.deliver(base + 300, bytes(300, 400));
    assert_eq!(OWN.response_buffers(), (2, 700, 0));
    // The last bytes end the fetch: its buffers outlive it until the flight goes.
    f.deliver(base + 700, bytes(700, 300));
    assert_eq!(OWN.response_buffers(), (3, 0, 1000));
    f.finish(FlightEnd::Failed("late".into()));
    assert_eq!(OWN.response_buffers(), (3, 0, 1000));
    drop(f);
    assert_eq!(OWN.response_buffers(), (0, 0, 0));

    // A flight that fails or is withdrawn midway keeps what arrived until it goes too.
    let failed = Flight::new(2, 2..3, 2 * CHUNK, 1000, false, None).counting_into(&OWN);
    let withdrawn = Flight::new(3, 2..3, 2 * CHUNK, 1000, false, None).counting_into(&OWN);
    failed.deliver(failed.start(), bytes(0, 100));
    withdrawn.deliver(withdrawn.start(), bytes(0, 50));
    assert_eq!(OWN.response_buffers(), (2, 150, 0));
    failed.finish(FlightEnd::Failed("gone".into()));
    assert_eq!(OWN.response_buffers(), (2, 50, 100));
    withdrawn.withdraw();
    assert_eq!(OWN.response_buffers(), (2, 0, 150));
    drop((failed, withdrawn));
    assert_eq!(OWN.response_buffers(), (0, 0, 0));
}

#[test]
fn a_copy_takes_only_what_arrived() {
    let f = flight(1000);
    f.deliver(f.start(), bytes(0, 100));
    let mut out = vec![0u8; 300];
    assert_eq!(f.copy_out(f.start() + 50, &mut out), 50);
    assert_eq!(f.copy_out(f.start() + 200, &mut out), 0);
    assert_eq!(f.copy_out(f.start() - 1, &mut out), 0);
}

#[test]
fn the_resume_offset_is_the_chunk_where_bytes_stop() {
    let f = flight(3 * CHUNK);
    assert_eq!(f.resume_offset(), f.start());
    f.deliver(f.start(), bytes(0, CHUNK as usize + 10));
    assert_eq!(f.resume_offset(), f.start() + CHUNK);
}

#[tokio::test(start_paused = true)]
async fn a_guest_waits_only_for_the_bytes_it_lacks() {
    let f = flight(4 * CHUNK);
    let waiter = {
        let f = Arc::clone(&f);
        tokio::spawn(async move { f.wait_for(f.start() + CHUNK).await })
    };
    tokio::task::yield_now().await;
    assert!(!waiter.is_finished());
    f.deliver(f.start(), bytes(0, CHUNK as usize));
    assert_eq!(waiter.await.unwrap(), None);
    // A failure after the bytes arrived still answers them; before, it answers the failure.
    let late = {
        let f = Arc::clone(&f);
        tokio::spawn(async move { f.wait_for(f.start() + 3 * CHUNK).await })
    };
    tokio::time::sleep(Duration::from_millis(1)).await;
    f.finish(FlightEnd::Failed("gone".into()));
    assert_eq!(late.await.unwrap(), Some(FlightEnd::Failed("gone".into())));
    assert_eq!(f.wait_for(f.start() + CHUNK).await, None);
}

/// 100 guests wait for the last byte of a run of 64 frames: each is woken once, and one that gave
/// up is forgotten.
#[tokio::test(start_paused = true)]
async fn a_waiter_is_woken_once_and_not_for_each_frame() {
    let f = flight(4 << 20);
    let polls = Arc::new(AtomicUsize::new(0));
    let mut waiters = Vec::new();
    for _ in 0..100 {
        let (f, polls) = (Arc::clone(&f), Arc::clone(&polls));
        waiters.push(tokio::spawn(async move {
            let mut wait = Box::pin(f.wait_for(f.start() + f.len()));
            std::future::poll_fn(|cx| {
                polls.fetch_add(1, Ordering::Relaxed);
                wait.as_mut().poll(cx)
            })
            .await
        }));
    }
    let gone = tokio::spawn({
        let f = Arc::clone(&f);
        async move { f.wait_for(f.start() + f.len()).await }
    });
    tokio::time::sleep(Duration::from_millis(1)).await;
    gone.abort();
    assert!(gone.await.unwrap_err().is_cancelled());
    assert_eq!(f.state.lock().waiters.len(), 100);
    let frame = (4 << 20) / 64;
    for i in 0..64u64 {
        let from = i * frame;
        assert_eq!(
            f.deliver(f.start() + from, bytes(from, frame as usize)),
            frame
        );
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    for waiter in waiters {
        assert_eq!(waiter.await.unwrap(), None);
    }
    assert_eq!(polls.load(Ordering::Relaxed), 200);
    assert!(f.state.lock().waiters.is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_promotion_wakes_its_fetch() {
    let f = flight(CHUNK);
    assert!(!f.is_demand());
    let watcher = {
        let f = Arc::clone(&f);
        tokio::spawn(async move { f.promoted().await })
    };
    tokio::task::yield_now().await;
    assert!(!watcher.is_finished());
    f.join_guest();
    f.join_guest();
    watcher.await.unwrap();
    assert!(f.is_demand());
}

#[tokio::test(start_paused = true)]
async fn a_withdrawal_stops_a_write_not_begun_and_waits_for_one_running() {
    let f = flight(CHUNK);
    assert!(!f.withdraw());
    assert!(!f.begin_write(), "a withdrawn run is never written");
    assert_eq!(f.end(), Some(FlightEnd::Withdrawn));
    let g = flight(CHUNK);
    g.deliver(g.start(), bytes(0, CHUNK as usize));
    assert!(g.begin_write());
    assert!(g.withdraw());
    let waiter = {
        let g = Arc::clone(&g);
        tokio::spawn(async move { g.wait_write().await })
    };
    tokio::time::sleep(Duration::from_millis(5)).await;
    assert!(!waiter.is_finished());
    g.end_write(true);
    waiter.await.unwrap();
    assert_eq!(g.wait_end().await, FlightEnd::Withdrawn);
    assert!(!g.stored(), "a withdrawn run is not stored");
}

#[tokio::test(start_paused = true)]
async fn a_run_is_stored_only_once_its_write_wrote_it_whole() {
    let f = flight(CHUNK);
    f.deliver(f.start(), bytes(0, CHUNK as usize));
    assert!(!f.stored());
    assert!(f.begin_write());
    assert!(!f.stored(), "not while its write runs");
    f.end_write(true);
    assert!(f.stored());
    let skipped = flight(CHUNK);
    skipped.deliver(skipped.start(), bytes(0, CHUNK as usize));
    skipped.end_write(false);
    skipped.written().await;
    assert!(
        !skipped.stored(),
        "a write skipped or failed stores nothing"
    );
}

/// The first guest that reaches a window asked ahead asks the next one, however it reaches it.
#[test]
fn a_window_ahead_is_reached_once() {
    let window = Flight::new(1, 0..4, 0, 4 * CHUNK, false, Some(4));
    assert_eq!(window.reach(), Some(4));
    assert_eq!(window.reach(), None);
    // Any other flight is no window.
    assert_eq!(flight(CHUNK).reach(), None);
}

/// A fetch is for nobody once the reads that waited on it left without a byte, or its broker went.
#[test]
fn a_flight_is_for_nobody_once_its_reads_left_without_a_byte() {
    let f = flight(4 * CHUNK);
    assert!(!f.is_for_nobody(false), "nobody came yet");
    assert!(f.is_for_nobody(true), "nor will anyone");
    let (one, other) = (f.read_by(), f.read_by());
    assert!(!f.is_for_nobody(true));
    drop(one);
    assert!(!f.is_for_nobody(false));
    drop(other);
    assert!(f.is_for_nobody(false));
    // Half of it is here: the rest warms the cache.
    f.deliver(f.start(), Bytes::from(vec![0; 2 * CHUNK as usize]));
    assert!(!f.is_for_nobody(true));
    // A read that had its bytes leaves the rest of the run to come.
    let f = flight(4 * CHUNK);
    let read = f.read_by();
    f.deliver(f.start(), Bytes::from(vec![0; CHUNK as usize]));
    read.served();
    drop(read);
    assert!(!f.is_for_nobody(false));
}

/// A sender of tiny frames costs neither an entry for each nor their receive buffers.
#[test]
fn small_frames_are_gathered() {
    let f = flight(CHUNK);
    let bytes: Vec<u8> = (0..CHUNK).map(|n| (n % 251) as u8).collect();
    for (at, byte) in bytes.iter().enumerate().take(4096) {
        f.deliver(f.start() + at as u64, Bytes::copy_from_slice(&[*byte]));
    }
    assert!(f.state.lock().segments.len() <= SMALL_FRAMES);
    f.deliver(f.start() + 4096, Bytes::copy_from_slice(&bytes[4096..]));
    let mut read = vec![0; CHUNK as usize];
    assert_eq!(f.copy_out(f.start(), &mut read), read.len());
    assert_eq!(read, bytes);
}
