use std::sync::atomic::Ordering;

use super::super::tests::{Fixture, SMALL, cut_to, path, read_all, settled};
use super::super::{ROOT, VolumeSettings};
use super::*;

const MIB: usize = 1 << 20;

fn bytes(length: usize) -> Vec<u8> {
    (0..length).map(|at| (at % 251) as u8).collect()
}

#[tokio::test]
async fn the_first_bytes_of_a_large_file_cost_one_small_request() {
    let f = Fixture::new();
    let big = bytes(9 * MIB + 5);
    f.s3.put("team/big", &big);
    let volume = f.open_as(f.settings("cache")).await.0;
    let id = path(&volume, "big").unwrap();
    f.s3.take_log();
    let (read, _) = volume.read(id, 0, 4_096).await.unwrap();
    assert_eq!(read, big[..4_096]);
    settled(&volume).await;
    assert_eq!(f.s3.take_log(), ["GET team/big"]);
    assert_eq!(f.s3.sent.load(Ordering::SeqCst), MIB as u64);
    // Its end, and a part again.
    let (read, eof) = volume.read(id, 9 * MIB as u64, 100).await.unwrap();
    assert_eq!((read.as_slice(), eof), (&big[9 * MIB..], true));
    volume.read(id, 100, 100).await.unwrap();
    settled(&volume).await;
    assert_eq!(f.s3.sent.load(Ordering::SeqCst), MIB as u64 + 5);
    volume.check();
}

#[tokio::test]
async fn a_file_read_from_its_start_comes_once_and_ahead_of_its_reader() {
    let f = Fixture::new();
    let big = bytes(40 * MIB);
    f.s3.put("team/big", &big);
    let volume = f.open_as(f.settings("cache")).await.0;
    let id = path(&volume, "big").unwrap();
    f.s3.take_log();
    for at in 0..40 {
        let (read, _) = volume
            .read(id, (at * MIB) as u64, MIB as u32)
            .await
            .unwrap();
        assert!(read == big[at * MIB..(at + 1) * MIB]);
    }
    settled(&volume).await;
    assert_eq!(f.s3.sent.load(Ordering::SeqCst), big.len() as u64);
    let requests = f.s3.take_log().len();
    assert!(requests <= 14, "{requests}");
    volume.check();
}

#[tokio::test]
async fn a_write_fetches_the_parts_it_changes_a_piece_of_and_no_other() {
    let f = Fixture::new();
    let mut want = bytes(50);
    f.s3.put("team/f", &want);
    let volume = f.open_small().await;
    let id = path(&volume, "f").unwrap();
    let fetched = || f.s3.sent.swap(0, Ordering::SeqCst);
    fetched();
    // Whole parts, the end of the file with them.
    volume.write(id, 10, &[1; 10]).await.unwrap();
    volume.write(id, 45, &[2; 9]).await.unwrap();
    want.resize(54, 0);
    want[10..20].fill(1);
    want[45..54].fill(2);
    assert_eq!(fetched(), 0);
    // A piece of two parts: the one between them is replaced.
    volume.write(id, 23, &[3; 9]).await.unwrap();
    want[23..32].fill(3);
    settled(&volume).await;
    assert_eq!(fetched(), 10);
    // Bytes that are written again take no more room.
    for _ in 0..20 {
        volume.write(id, 11, &[1; 7]).await.unwrap();
    }
    assert_eq!(volume.cached_bytes(), 10 + 9 + 15);
    // A cut and a new end need nothing.
    volume.set_attributes(id, cut_to(38), None).await.unwrap();
    volume.set_attributes(id, cut_to(49), None).await.unwrap();
    volume.write(id, 60, &[4; 5]).await.unwrap();
    want.truncate(38);
    want.resize(60, 0);
    want.extend([4; 5]);
    assert_eq!(fetched(), 0);
    volume.check();
    assert_eq!(read_all(&volume, id).await, want);
    assert_eq!(volume.flush(true).await.owed, 0);
    assert_eq!(f.s3.get("team/f").unwrap(), want);
    volume.check();
}

#[tokio::test]
async fn a_file_that_changes_between_two_reads_never_shows_parts_of_two_versions() {
    let f = Fixture::new();
    f.s3.put("team/f", &[1; 50]);
    let volume = f.open_small().await;
    let id = path(&volume, "f").unwrap();
    assert_eq!(volume.read(id, 0, 5).await.unwrap().0, [1; 5]);
    let before = volume.attributes(id).unwrap();
    f.s3.put("team/f", &[2; 40]);
    // The part that it has is of the old version, and the next one of neither but the new one.
    assert_eq!(volume.read(id, 0, 5).await.unwrap().0, [1; 5]);
    assert_eq!(volume.read(id, 0, 10).await.unwrap().0, [2; 10]);
    let after = volume.attributes(id).unwrap();
    assert_eq!(after.size, 40);
    assert!(after.ctime > before.ctime);
    assert_eq!(read_all(&volume, id).await, [2; 40]);
    settled(&volume).await;
    volume.check();
    // It goes.
    f.s3.remove("team/f");
    volume.evict(&mut volume.state.lock(), 0);
    assert_eq!(volume.read(id, 0, 5).await, Err(Status::Stale));
    assert_eq!(path(&volume, "f"), Err(Status::NoEnt));
}

/// A client that was told of a write keeps it, whatever another one does to the rest.
#[tokio::test]
async fn writes_stay_over_the_version_that_another_writer_stored() {
    let f = Fixture::new();
    f.s3.put("team/f", &[1; 50]);
    let volume = f.open_small().await;
    let id = path(&volume, "f").unwrap();
    volume.read(id, 40, 5).await.unwrap();
    volume.write(id, 5, &[7; 5]).await.unwrap();
    f.s3.put("team/f", &[2; 23]);
    let mut want = vec![2; 23];
    want[5..10].fill(7);
    want.resize(50, 0);
    assert_eq!(volume.read(id, 0, 23).await.unwrap().0, want[..23]);
    settled(&volume).await;
    volume.check();
    assert_eq!(read_all(&volume, id).await, want);
    let flushed = volume.flush(true).await;
    assert_eq!((flushed.owed, flushed.conflicts), (0, 1));
    assert_eq!(f.s3.get("team/f").unwrap(), [2; 23]);
    assert_eq!(f.s3.get("team/f.conflict-cache").unwrap(), want);
    volume.check();
}

#[tokio::test]
async fn writes_into_a_file_that_goes_are_over_zeros() {
    let f = Fixture::new();
    f.s3.put("team/f", &[1; 30]);
    let volume = f.open_small().await;
    let id = path(&volume, "f").unwrap();
    volume.read(id, 0, 5).await.unwrap();
    volume.write(id, 10, &[7; 5]).await.unwrap();
    f.s3.remove("team/f");
    let mut want = vec![0; 30];
    want[0..5].fill(1);
    want[10..15].fill(7);
    assert_eq!(read_all(&volume, id).await, want);
    assert_eq!(volume.flush(true).await.owed, 0);
    assert_eq!(f.s3.get("team/f").unwrap(), want);
    volume.check();
}

#[tokio::test]
async fn a_fetch_that_fails_says_so_and_the_next_call_asks_again() {
    let f = Fixture::new();
    f.s3.put("team/f", &[1; 30]);
    let volume = f.open_small().await;
    let id = path(&volume, "f").unwrap();
    f.s3.fail(
        "GET",
        "/f",
        1,
        crate::fake_s3::Failure::Refused(403, "AccessDenied"),
    );
    assert_eq!(volume.read(id, 0, 5).await, Err(Status::Io));
    assert_eq!(volume.read(id, 0, 5).await.unwrap().0, [1; 5]);
    // A connection that ends goes on from the byte that came last.
    f.s3.fail("GET", "/f", 1, crate::fake_s3::Failure::Cut(3));
    assert_eq!(volume.read(id, 20, 5).await.unwrap().0, [1; 5]);
    volume.check();
}

/// Many calls of one file at once have one fetch of each part.
#[tokio::test]
async fn calls_beside_each_other_share_their_fetches() {
    let f = Fixture::new();
    let want = bytes(100);
    f.s3.put("team/f", &want);
    let volume = f.open_small().await;
    let id = path(&volume, "f").unwrap();
    let reads = (0..20u64).map(|at| volume.read(id, at * 5, 5));
    let reads = futures_util::future::join_all(reads).await;
    let read: Vec<u8> = reads.into_iter().flat_map(|read| read.unwrap().0).collect();
    assert_eq!(read, want);
    settled(&volume).await;
    assert_eq!(f.s3.sent.load(Ordering::SeqCst), 100);
    volume.check();
}

/// A file that is larger than the cache is read through it.
#[tokio::test]
async fn a_file_larger_than_the_cache_is_read_to_its_end() {
    let f = Fixture::new();
    let want = bytes(400);
    f.s3.put("team/f", &want);
    let settings = VolumeSettings {
        cache_max_bytes: Some(100),
        sizes: SMALL,
        ..f.settings("cache")
    };
    let volume = f.open_as(settings).await.0;
    let id = path(&volume, "f").unwrap();
    assert_eq!(volume.lookup(ROOT, "f"), Ok(id));
    for at in 0..80 {
        let (read, _) = volume.read(id, at * 5, 5).await.unwrap();
        assert_eq!(read, want[at as usize * 5..][..5]);
        assert!(volume.cached_bytes() <= 130, "{}", volume.cached_bytes());
    }
    settled(&volume).await;
    volume.check();
    let sent = f.s3.sent.load(Ordering::SeqCst);
    assert!(sent < 700, "{sent}");
}
