use std::time::Duration;

use super::*;

const KIB: usize = 1024;

/// A read that fetches with its buffer takes nothing of the room of those whose bytes are here.
#[tokio::test(start_paused = true)]
async fn the_two_rooms_are_apart_and_each_waits_until_the_deadline() {
    let rooms = ReadRooms::of(8 << 10, 4 << 10);
    let by = Instant::now() + Duration::from_secs(30);
    let fetching = rooms.to_fetch(4 * KIB, by).await.unwrap();
    assert_eq!((rooms.free(), rooms.free_to_fetch()), (8 << 10, 0));
    let served = rooms.to_serve(8 * KIB, by).await.unwrap();
    assert!(rooms.to_serve(4 * KIB, by).await.is_none());
    assert_eq!(Instant::now(), by, "it waited until its deadline");
    drop((fetching, served));
    assert_eq!((rooms.free(), rooms.free_to_fetch()), (8 << 10, 4 << 10));
}

/// One larger than the room takes all of it.
#[tokio::test]
async fn a_read_larger_than_the_room_takes_the_whole_room() {
    let rooms = ReadRooms::of(8 << 10, 4 << 10);
    let by = Instant::now() + Duration::from_secs(30);
    let held = rooms.to_serve(64 * KIB, by).await.unwrap();
    assert_eq!(rooms.free(), 0);
    drop(held);
    assert_eq!(rooms.free(), 8 << 10);
}
