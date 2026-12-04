use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;

use super::*;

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
    assert!(f.join_guest());
    assert!(!f.join_guest());
    watcher.await.unwrap();
    assert!(f.is_demand());
    assert_eq!(f.guests(), 2);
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
    g.end_write();
    waiter.await.unwrap();
    assert_eq!(g.wait_end().await, FlightEnd::Withdrawn);
}
