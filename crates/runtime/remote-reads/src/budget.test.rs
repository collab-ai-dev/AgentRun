use std::time::Duration;

use super::*;

#[test]
fn a_room_gives_bytes_back_when_dropped() {
    let room = ByteRoom::new(1 << 20);
    assert_eq!(room.free(), 1 << 20);
    let a = room.try_take(700 << 10).unwrap();
    assert_eq!(a.bytes(), 700 << 10);
    assert!(room.try_take(400 << 10).is_none());
    let b = room.try_take(300 << 10).unwrap();
    assert_eq!(room.free(), 24 << 10);
    drop(a);
    drop(b);
    assert_eq!(room.free(), 1 << 20);
}

#[test]
fn bytes_count_in_whole_kib() {
    let room = ByteRoom::new(4096);
    let one = room.try_take(1).unwrap();
    assert_eq!(room.free(), 3072);
    drop(one);
    assert!(room.try_take(4097).is_none());
}

#[tokio::test(start_paused = true)]
async fn a_waiter_wakes_on_the_release_that_makes_room() {
    let room = ByteRoom::new(64 << 10);
    let held = room.try_take(64 << 10).unwrap();
    let waiter = {
        let room = room.clone();
        tokio::spawn(async move { room.take(32 << 10).await })
    };
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert!(!waiter.is_finished());
    drop(held);
    let guard = waiter.await.unwrap();
    assert_eq!(guard.bytes(), 32 << 10);
    // A wait for more than the room holds takes the whole room.
    drop(guard);
    let whole = room.take(1 << 30).await;
    assert_eq!(room.free(), 0);
    drop(whole);
}
