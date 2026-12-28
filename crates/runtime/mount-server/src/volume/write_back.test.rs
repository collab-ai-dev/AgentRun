use super::*;

const MIB: u64 = 1 << 20;

#[test]
fn copies_that_follow_each_other_are_one_part() {
    let size = 600 * MIB + 5;
    let shape = |copies: &dyn Fn(&Range<u64>) -> bool| -> Vec<(u64, u64, bool)> {
        let pieces = pieces_of(size, Sizes::default(), copies);
        let ends: Vec<u64> = pieces.iter().map(|piece| piece.bytes.end).collect();
        let starts = pieces.iter().skip(1).map(|piece| piece.bytes.start);
        assert!(starts.eq(ends.iter().copied().take(ends.len() - 1)));
        assert_eq!(ends.last(), Some(&size));
        let mib = |at: u64| at / MIB;
        let part = |p: &Piece| (mib(p.bytes.start), mib(p.bytes.end), p.is_copy);
        pieces.iter().map(part).collect()
    };
    assert_eq!(
        shape(&|_| true),
        [(0, 256, true), (256, 512, true), (512, 600, true)]
    );
    // A write into the third part.
    let written = |bytes: &Range<u64>| bytes.start != 32 * MIB;
    assert_eq!(
        shape(&written),
        [
            (0, 32, true),
            (32, 48, false),
            (48, 304, true),
            (304, 560, true),
            (560, 600, true)
        ]
    );
    assert_eq!(shape(&|_| false).len(), 38);
}

mod renames {
    use std::sync::atomic::Ordering;

    use super::super::super::tests::{Fixture, SMALL, make, path, read_all, settled};
    use super::super::super::{ROOT, Status, Volume, VolumeSettings};
    use crate::fake_s3::Failure;

    /// The bytes that came to the store and that left it since the last call.
    fn moved(f: &Fixture) -> (u64, u64) {
        let of = |bytes: &std::sync::atomic::AtomicU64| bytes.swap(0, Ordering::SeqCst);
        (of(&f.s3.received), of(&f.s3.sent))
    }

    async fn restarted(f: &Fixture, volume: Volume) -> Volume {
        drop(volume);
        f.open_small().await
    }

    #[tokio::test]
    async fn a_rename_of_a_large_file_moves_no_byte_through_the_node() {
        let f = Fixture::new();
        let large: Vec<u8> = (0..100).collect();
        f.s3.put("team/old", &large);
        let volume = f.open_small().await;
        moved(&f);
        volume.rename(ROOT, "old", ROOT, "new").await.unwrap();
        f.s3.take_log();
        assert_eq!(volume.flush(true).await.owed, 0);
        let log = f.s3.take_log();
        let [first @ .., last] = log.as_slice() else {
            panic!("nothing done")
        };
        assert_eq!(
            first.iter().filter(|done| *done == "COPY team/new").count(),
            3
        );
        assert_eq!(last, "DELETE team/old");
        assert_eq!(moved(&f), (0, 0));
        assert_eq!(f.s3.get("team/new").unwrap(), large);
        assert_eq!(f.s3.keys(), ["team/new"]);
        assert_eq!(volume.cached_bytes(), 0);
        volume.check();
        // The object is the file's from now on.
        let id = path(&volume, "new").unwrap();
        assert_eq!(read_all(&volume, id).await, large);
    }

    #[tokio::test]
    async fn a_store_that_copies_nothing_gets_the_bytes() {
        let f = Fixture::new();
        f.s3.copies.store(false, Ordering::SeqCst);
        f.s3.put("team/old", &[5; 100]);
        let volume = f.open_small().await;
        volume.rename(ROOT, "old", ROOT, "new").await.unwrap();
        assert_eq!(volume.flush(true).await.owed, 0);
        assert_eq!(f.s3.get("team/new").unwrap(), [5; 100]);
        assert_eq!((f.s3.keys().len(), f.s3.open_uploads()), (1, 0));
        // It is asked once.
        volume.rename(ROOT, "new", ROOT, "newer").await.unwrap();
        f.s3.take_log();
        assert_eq!(volume.flush(true).await.owed, 0);
        assert!(!f.s3.take_log().iter().any(|done| done.starts_with("COPY")));
        volume.check();
    }

    #[tokio::test]
    async fn a_directory_larger_than_the_cache_is_moved() {
        let f = Fixture::new();
        for file in 0..20 {
            f.s3.put(&format!("team/dir/{file:02}"), &[file; 15]);
        }
        f.s3.put("team/dir/large", &[9; 300]);
        let settings = VolumeSettings {
            cache_max_bytes: Some(60),
            sizes: SMALL,
            ..f.settings("cache")
        };
        let volume = f.open_as(settings).await.0;
        volume.rename(ROOT, "dir", ROOT, "moved").await.unwrap();
        assert_eq!(volume.cached_bytes(), 0);
        assert_eq!(volume.flush(true).await.owed, 0);
        assert_eq!(f.s3.keys().len(), 21);
        for file in 0..20 {
            let key = format!("team/moved/{file:02}");
            assert_eq!(f.s3.get(&key).unwrap(), [file; 15]);
        }
        assert_eq!(f.s3.get("team/moved/large").unwrap(), [9; 300]);
        assert!(volume.cached_bytes() <= 60, "{}", volume.cached_bytes());
        volume.check();
    }

    /// The answer of an upload and of the look for it are lost, and the file is renamed.
    #[tokio::test]
    async fn a_rename_after_an_upload_in_doubt_leaves_one_name() {
        for (large, restarts) in [(false, false), (true, false), (false, true), (true, true)] {
            let f = Fixture::new();
            let mut volume = f.open_small().await;
            let bytes = vec![3; if large { 90 } else { 10 }];
            make(&volume, "old", &bytes).await;
            let landing = if large { "COMPLETE" } else { "PUT" };
            f.s3.fail(landing, "/old", 1, Failure::AnswerLost);
            f.s3.fail(landing, "/old", 9, Failure::Refused(400, "Nope"));
            f.s3.fail("HEAD", "/old", 1, Failure::Refused(400, "Nope"));
            assert_eq!(volume.flush(true).await.owed, 1);
            assert_eq!(f.s3.get("team/old").unwrap(), bytes, "it landed");
            volume.rename(ROOT, "old", ROOT, "new").await.unwrap();
            if restarts {
                volume = restarted(&f, volume).await;
            }
            assert_eq!(volume.flush(true).await.owed, 0);
            assert_eq!(f.s3.keys(), ["team/new"], "{large} {restarts}");
            assert_eq!(f.s3.get("team/new").unwrap(), bytes);
            volume.check();
        }
    }

    /// The same, where another writer stores the name meanwhile: its object stays.
    #[tokio::test]
    async fn a_name_left_in_doubt_is_not_taken_from_another_writer() {
        let f = Fixture::new();
        let volume = f.open_small().await;
        make(&volume, "old", b"mine").await;
        f.s3.fail("PUT", "/old", 1, Failure::Refused(503, "SlowDown"));
        f.s3.fail("PUT", "/old", 9, Failure::Refused(400, "Nope"));
        assert_eq!(volume.flush(true).await.owed, 1);
        volume.rename(ROOT, "old", ROOT, "new").await.unwrap();
        f.s3.put("team/old", b"theirs");
        assert_eq!(volume.flush(true).await.owed, 0);
        assert_eq!(f.s3.get("team/old").unwrap(), b"theirs");
        assert_eq!(f.s3.get("team/new").unwrap(), b"mine");
    }

    #[tokio::test]
    async fn a_write_into_a_large_file_sends_the_parts_around_it() {
        let f = Fixture::new();
        f.s3.put("team/f", &[1; 200]);
        let volume = f.open_small().await;
        let id = path(&volume, "f").unwrap();
        moved(&f);
        volume.write(id, 63, &[2; 4]).await.unwrap();
        volume.write(id, 200, &[3; 5]).await.unwrap();
        assert_eq!(volume.flush(true).await.owed, 0);
        settled(&volume).await;
        // Two parts of an upload with a changed byte: 60 to 80 and 200 to 205.
        assert_eq!(moved(&f), (25, 20));
        let mut want = vec![1; 200];
        want[63..67].fill(2);
        want.extend([3; 5]);
        assert_eq!(f.s3.get("team/f").unwrap(), want);
        // An append to what was just stored sends its end alone.
        volume.write(id, 205, &[4; 5]).await.unwrap();
        assert_eq!(volume.flush(true).await.owed, 0);
        assert_eq!(moved(&f), (10, 0));
        want.extend([4; 5]);
        assert_eq!(f.s3.get("team/f").unwrap(), want);
        volume.check();
    }

    #[tokio::test]
    async fn large_files_that_swap_their_names_keep_their_bytes() {
        for restarts in [false, true] {
            let f = Fixture::new();
            f.s3.put("team/a", &[1; 90]);
            f.s3.put("team/b", &[2; 70]);
            let mut volume = f.open_small().await;
            for (from, to) in [("a", "c"), ("b", "a"), ("c", "b")] {
                volume.rename(ROOT, from, ROOT, to).await.unwrap();
            }
            volume.check();
            if restarts {
                volume = restarted(&f, volume).await;
            }
            assert_eq!(volume.flush(true).await.owed, 0);
            assert_eq!(f.s3.get("team/a").unwrap(), [2; 70]);
            assert_eq!(f.s3.get("team/b").unwrap(), [1; 90]);
            assert_eq!(f.s3.keys().len(), 2);
            volume.check();
            for (name, want) in [("a", vec![2; 70]), ("b", vec![1; 90])] {
                let id = path(&volume, name).unwrap();
                assert_eq!(read_all(&volume, id).await, want);
            }
        }
    }

    #[tokio::test]
    async fn a_moved_file_takes_the_version_that_another_writer_stored_under_its_old_name() {
        let f = Fixture::new();
        for name in ["whole", "written", "gone"] {
            f.s3.put(&format!("team/{name}"), &[1; 60]);
        }
        let volume = f.open_small().await;
        for name in ["whole", "written", "gone"] {
            let to = format!("{name}.new");
            volume.rename(ROOT, name, ROOT, &to).await.unwrap();
        }
        let written = path(&volume, "written.new").unwrap();
        volume.write(written, 5, &[7; 5]).await.unwrap();
        f.s3.put("team/whole", &[2; 45]);
        f.s3.put("team/written", &[2; 60]);
        f.s3.remove("team/gone");
        assert_eq!(volume.flush(true).await.owed, 0);
        // A file that nobody wrote here moves as it is by now.
        assert_eq!(f.s3.get("team/whole.new").unwrap(), [2; 45]);
        assert_eq!(f.s3.get("team/whole"), None);
        let id = path(&volume, "whole.new").unwrap();
        assert_eq!(read_all(&volume, id).await, [2; 45]);
        // One with writes has them over the other version, which stays.
        let mut want = vec![2; 60];
        want[5..10].fill(7);
        assert_eq!(f.s3.get("team/written.new").unwrap(), want);
        assert_eq!(f.s3.get("team/written").unwrap(), [2; 60]);
        // One that went is gone under both names.
        assert_eq!(f.s3.get("team/gone.new"), None);
        assert_eq!(path(&volume, "gone.new"), Err(Status::NoEnt));
        volume.check();
    }

    #[tokio::test]
    async fn a_file_that_comes_back_to_its_name_is_not_sent() {
        let f = Fixture::new();
        f.s3.put("team/f", &[1; 60]);
        let volume = f.open_small().await;
        volume.rename(ROOT, "f", ROOT, "g").await.unwrap();
        volume.rename(ROOT, "g", ROOT, "f").await.unwrap();
        f.s3.take_log();
        assert_eq!(volume.flush(true).await.owed, 0);
        assert!(f.s3.take_log().is_empty());
        assert_eq!(f.s3.keys(), ["team/f"]);
        volume.check();
    }

    /// A daemon that dies with a renamed file, of which the cache has some parts.
    #[tokio::test]
    async fn the_next_server_goes_on_with_a_file_that_has_parts() {
        let f = Fixture::new();
        let mut want: Vec<u8> = (0..100).collect();
        f.s3.put("team/old", &want);
        f.s3.put("team/untouched", &want);
        let volume = f.open_small().await;
        let id = path(&volume, "old").unwrap();
        volume.read(id, 30, 5).await.unwrap();
        volume.rename(ROOT, "old", ROOT, "new").await.unwrap();
        volume
            .rename(ROOT, "untouched", ROOT, "moved")
            .await
            .unwrap();
        volume.write(id, 41, &[200; 3]).await.unwrap();
        want[41..44].fill(200);
        settled(&volume).await;
        let volume = restarted(&f, volume).await;
        volume.check();
        moved(&f);
        assert_eq!(path(&volume, "new"), Ok(id));
        assert_eq!(volume.read(id, 40, 5).await.unwrap().0, want[40..45]);
        assert_eq!(moved(&f), (0, 0), "the cache had it");
        assert_eq!(read_all(&volume, id).await, want);
        assert_eq!(volume.flush(true).await.owed, 0);
        assert_eq!(f.s3.get("team/new").unwrap(), want);
        assert_eq!(f.s3.keys(), ["team/moved", "team/new"]);
        volume.check();
    }
}
