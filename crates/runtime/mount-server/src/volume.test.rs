#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::Ordering;

use proptest::prelude::*;

use super::*;
use crate::fake_s3::{Failure, FakeS3};
use crate::journal::FILE as JOURNAL;
use crate::protocol::{Secret, StoreSpec};

#[path = "volume.store.test.rs"]
mod store;

const ROOT_CALLER: Caller = Caller { uid: 0, gid: 0 };

impl Volume {
    /// The bytes that a `READ` answers, and whether the file ends with them.
    pub(super) async fn read(&self, id: u64, offset: u64, count: u32) -> Answer<(Vec<u8>, bool)> {
        let reading = self.reading(id, offset, count).await?;
        let mut bytes = vec![0; reading.length as usize];
        reading.fill(&mut bytes)?;
        Ok((bytes, reading.eof))
    }
}

pub(super) struct Fixture {
    pub(super) s3: FakeS3,
    dir: tempfile::TempDir,
}

impl Fixture {
    pub(super) fn new() -> Fixture {
        Fixture {
            s3: FakeS3::start("bucket", "AKVOLUME"),
            dir: tempfile::tempdir().unwrap(),
        }
    }

    fn store(&self) -> Store {
        Store::open(
            &StoreSpec {
                endpoint: self.s3.endpoint(),
                region: None,
                product: None,
                bucket: "bucket".into(),
                prefix: "team/".into(),
            },
            Some(&Secret::new(self.s3.credential())),
        )
        .unwrap()
    }

    /// The settings of a server of `session`, with a cache of its own.
    pub(super) fn settings(&self, session: &str) -> VolumeSettings {
        VolumeSettings {
            boot: "boot-1".into(),
            cookie: Some(1),
            fsid: 9,
            session: session.into(),
            keep_free_bytes: Some(0),
            uploads: Arc::new(Semaphore::new(16)),
            ..VolumeSettings::new(self.dir.path().join(session), self.dir.path().join("lost"))
        }
    }

    pub(super) async fn open_as(&self, settings: VolumeSettings) -> (Volume, Inherited) {
        Volume::open(self.store(), settings).await.unwrap()
    }

    async fn open_with(&self, cookie: u64, max: Option<u64>, read_only: bool) -> (Volume, bool) {
        let settings = VolumeSettings {
            read_only,
            cache_max_bytes: max,
            cookie: Some(cookie),
            ..self.settings("cache")
        };
        let (volume, inherited) = self.open_as(settings).await;
        (volume, inherited.adopted)
    }

    pub(super) async fn open(&self) -> Volume {
        self.open_with(1, None, false).await.0
    }

    /// Opens a volume that cuts files into parts of a few bytes.
    pub(super) async fn open_small(&self) -> Volume {
        let settings = VolumeSettings {
            sizes: SMALL,
            ..self.settings("cache")
        };
        self.open_as(settings).await.0
    }
}

pub(super) fn set() -> SetAttributes {
    SetAttributes::default()
}

pub(super) async fn read_all(volume: &Volume, id: u64) -> Vec<u8> {
    let mut bytes = Vec::new();
    loop {
        let read = volume.read(id, bytes.len() as u64, 1 << 20).await;
        let (read, eof) = read.unwrap();
        bytes.extend(read);
        if eof {
            return bytes;
        }
    }
}

pub(super) fn path(volume: &Volume, key: &str) -> Answer<u64> {
    let mut at = ROOT;
    for part in key.split('/') {
        at = volume.lookup(at, part)?;
    }
    Ok(at)
}

#[tokio::test]
async fn a_name_that_no_listing_can_say_is_refused_at_once() {
    let f = Fixture::new();
    f.s3.put("team/tab\there.txt", b"another client's");
    let volume = f.open().await;
    let how = CreateHow::Unchecked(set());
    for name in ["bell\u{7}", "two\nlines", "\u{7f}", "\u{ffff}"] {
        let made = volume.create(ROOT, name, how, ROOT_CALLER).await;
        assert_eq!(made, Err(Status::Inval), "{name:?}");
        let made = volume.mkdir(ROOT, name, set(), ROOT_CALLER).await;
        assert_eq!(made, Err(Status::Inval), "{name:?}");
    }
    volume
        .create(ROOT, "plain", how, ROOT_CALLER)
        .await
        .unwrap();
    let moved = volume.rename(ROOT, "plain", ROOT, "bell\u{7}").await;
    assert_eq!(moved, Err(Status::Inval));
    // One that the store did list is read, and can be given another name.
    volume
        .rename(ROOT, "tab\there.txt", ROOT, "tab here.txt")
        .await
        .unwrap();
    assert_eq!(volume.flush(true).await.owed, 0);
    assert_eq!(f.s3.keys(), vec!["team/plain", "team/tab here.txt"]);
}

#[tokio::test]
async fn the_namespace_is_the_listing_of_the_prefix() {
    let f = Fixture::new();
    f.s3.put("team/a.txt", b"alpha");
    f.s3.put("team/notes/b.txt", b"bravo");
    f.s3.put("team/empty/", b"");
    f.s3.put("other/c.txt", b"not ours");
    let volume = f.open().await;
    let a = path(&volume, "a.txt").unwrap();
    assert_eq!(volume.attributes(a).unwrap().size, 5);
    assert_eq!(volume.attributes(a).unwrap().mode, FILE_MODE);
    let notes = path(&volume, "notes").unwrap();
    assert_eq!(volume.attributes(notes).unwrap().kind, Kind::Dir);
    assert!(path(&volume, "empty").is_ok());
    assert_eq!(volume.lookup(ROOT, "c.txt"), Err(Status::NoEnt));
    let (entries, eof) = volume.read_dir(ROOT, 0, 100).await.unwrap();
    assert!(eof);
    let names: Vec<_> = entries.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names[..2], [".", ".."]);
    let own: BTreeSet<_> = names[2..].iter().copied().collect();
    assert_eq!(own, ["a.txt", "empty", "notes"].into());
    // A listing goes on from a cookie.
    let (rest, _) = volume.read_dir(ROOT, entries[2].cookie, 100).await.unwrap();
    assert_eq!(rest, entries[3..]);
    assert_eq!(read_all(&volume, a).await, b"alpha");
    assert_eq!(volume.owed(), 0);
}

#[tokio::test]
async fn a_write_is_held_then_uploaded_after_a_quiet_spell_or_at_the_stop() {
    let f = Fixture::new();
    let volume = f.open().await;
    let id = volume
        .create(
            ROOT,
            "new.txt",
            CreateHow::Guarded(set()),
            Caller {
                uid: 1000,
                gid: 1000,
            },
        )
        .await
        .unwrap();
    volume.write(id, 0, b"hello ").await.unwrap();
    let attributes = volume.write(id, 6, b"world").await.unwrap();
    assert_eq!(attributes.size, 11);
    assert_eq!(attributes.uid, 1000);
    assert_eq!(volume.owed(), 1);
    // Not yet quiet.
    let flushed = volume.flush(false).await;
    assert_eq!(flushed.owed, 1);
    assert_eq!(f.s3.get("team/new.txt"), None);
    let flushed = volume.flush(true).await;
    assert_eq!(
        flushed,
        Flushed {
            sent: 1,
            ..Flushed::default()
        }
    );
    assert_eq!(f.s3.get("team/new.txt").unwrap(), b"hello world");
    assert!(!f.dir.path().join("cache").join(JOURNAL).exists());
}

#[tokio::test]
async fn a_read_fetches_once_and_a_write_over_a_stored_file_keeps_its_bytes() {
    let f = Fixture::new();
    f.s3.put("team/data.bin", &[7u8; 10_000]);
    let volume = f.open().await;
    let id = path(&volume, "data.bin").unwrap();
    let (bytes, eof) = volume.read(id, 9_990, 100).await.unwrap();
    assert_eq!(bytes, vec![7u8; 10]);
    assert!(eof);
    let before = f.s3.requests.load(std::sync::atomic::Ordering::SeqCst);
    volume.read(id, 0, 10).await.unwrap();
    assert_eq!(
        f.s3.requests.load(std::sync::atomic::Ordering::SeqCst),
        before
    );
    volume.write(id, 0, b"xy").await.unwrap();
    volume.flush(true).await;
    let stored = f.s3.get("team/data.bin").unwrap();
    assert_eq!(stored.len(), 10_000);
    assert_eq!(&stored[..3], b"xy\x07");
}

#[tokio::test]
async fn a_truncate_and_attributes_change_the_file() {
    let f = Fixture::new();
    f.s3.put("team/t.txt", b"0123456789");
    let volume = f.open().await;
    let id = path(&volume, "t.txt").unwrap();
    let attributes = volume
        .set_attributes(
            id,
            SetAttributes {
                size: Some(4),
                mode: Some(0o640),
                uid: Some(5),
                ..set()
            },
            None,
        )
        .await
        .unwrap();
    assert_eq!(
        (attributes.size, attributes.mode, attributes.uid),
        (4, 0o640, 5)
    );
    volume.flush(true).await;
    assert_eq!(f.s3.get("team/t.txt").unwrap(), b"0123");
    // To nothing, without fetching.
    volume
        .set_attributes(
            id,
            SetAttributes {
                size: Some(0),
                ..set()
            },
            None,
        )
        .await
        .unwrap();
    volume.flush(true).await;
    assert_eq!(f.s3.get("team/t.txt").unwrap(), b"");
}

#[tokio::test]
async fn a_file_longer_than_the_store_takes_is_refused_and_holds_nothing_up() {
    let f = Fixture::new();
    let volume = f.open().await;
    let how = CreateHow::Unchecked(set());
    let id = (volume.create(ROOT, "sparse", how, ROOT_CALLER).await).unwrap();
    volume.write(id, 0, b"kept").await.unwrap();
    for size in [MAX_FILE_BYTES + 1, u64::MAX] {
        let long = SetAttributes {
            size: Some(size),
            ..set()
        };
        assert_eq!(
            volume.set_attributes(id, long, None).await,
            Err(Status::FBig)
        );
    }
    for offset in [MAX_FILE_BYTES - 1, u64::MAX - 1] {
        assert_eq!(volume.write(id, offset, b"xy").await, Err(Status::FBig));
    }
    assert_eq!(volume.attributes(id).unwrap().size, 4);
    assert_eq!(volume.flush(true).await.owed, 0);
    assert_eq!(f.s3.get("team/sparse").unwrap(), b"kept");
}

#[tokio::test]
async fn removes_and_rmdirs_delete_and_an_emptied_implied_directory_keeps_a_marker() {
    let f = Fixture::new();
    f.s3.put("team/d/only.txt", b"x");
    f.s3.put("team/gone/", b"");
    let volume = f.open().await;
    let d = path(&volume, "d").unwrap();
    volume.remove(d, "only.txt").await.unwrap();
    assert_eq!(volume.remove(d, "only.txt").await, Err(Status::NoEnt));
    volume.rmdir(ROOT, "gone").await.unwrap();
    volume.flush(true).await;
    assert_eq!(f.s3.keys(), vec!["team/d/".to_owned()]);
    // `d` is empty and kept; now it goes.
    let fresh = f.open().await;
    assert!(path(&fresh, "d").is_ok());
    fresh.rmdir(ROOT, "d").await.unwrap();
    fresh.flush(true).await;
    assert!(f.s3.keys().is_empty());
}

#[tokio::test]
async fn a_directory_with_entries_is_not_removed() {
    let f = Fixture::new();
    f.s3.put("team/d/x", b"x");
    let volume = f.open().await;
    assert_eq!(volume.rmdir(ROOT, "d").await, Err(Status::NotEmpty));
    assert_eq!(volume.remove(ROOT, "d").await, Err(Status::IsDir));
    let d = path(&volume, "d").unwrap();
    assert_eq!(volume.rmdir(d, "x").await, Err(Status::NotDir));
}

#[tokio::test]
async fn a_rename_uploads_each_file_under_its_new_key_and_deletes_the_old() {
    let f = Fixture::new();
    f.s3.put("team/src/a.txt", b"aaa");
    f.s3.put("team/src/sub/b.txt", b"bbb");
    f.s3.put("team/f.txt", b"file");
    f.s3.put("team/over.txt", b"old");
    let volume = f.open().await;
    volume.rename(ROOT, "src", ROOT, "dst").await.unwrap();
    volume
        .rename(ROOT, "f.txt", ROOT, "over.txt")
        .await
        .unwrap();
    assert_eq!(volume.lookup(ROOT, "src"), Err(Status::NoEnt));
    let b = path(&volume, "dst/sub/b.txt").unwrap();
    assert_eq!(read_all(&volume, b).await, b"bbb");
    volume.flush(true).await;
    assert_eq!(
        f.s3.keys(),
        vec!["team/dst/a.txt", "team/dst/sub/b.txt", "team/over.txt"]
    );
    assert_eq!(f.s3.get("team/over.txt").unwrap(), b"file");
    // Into itself, and over a directory with entries, is refused.
    let dst = path(&volume, "dst").unwrap();
    assert_eq!(
        volume.rename(ROOT, "dst", dst, "x").await,
        Err(Status::Inval)
    );
    volume
        .mkdir(ROOT, "full", set(), ROOT_CALLER)
        .await
        .unwrap();
    let full = path(&volume, "full").unwrap();
    volume
        .create(full, "x", CreateHow::Unchecked(set()), ROOT_CALLER)
        .await
        .unwrap();
    assert_eq!(
        volume.rename(ROOT, "dst", ROOT, "full").await,
        Err(Status::NotEmpty)
    );
}

#[tokio::test]
async fn the_cache_keeps_its_bound_and_never_drops_an_owed_file() {
    let f = Fixture::new();
    for i in 0..4 {
        f.s3.put(&format!("team/f{i}"), &[i as u8; 1000]);
    }
    let volume = f.open_with(1, Some(2_500), false).await.0;
    for i in 0..4 {
        let id = path(&volume, &format!("f{i}")).unwrap();
        volume.read(id, 0, 10).await.unwrap();
        assert!(volume.cached_bytes() <= 2_500, "{}", volume.cached_bytes());
    }
    // Owed files past the bound stay, and the pass uploads them at once.
    let new = volume
        .create(ROOT, "w", CreateHow::Unchecked(set()), ROOT_CALLER)
        .await
        .unwrap();
    volume.write(new, 0, &[9u8; 3_000]).await.unwrap();
    assert_eq!(read_all(&volume, new).await.len(), 3_000);
    let flushed = volume.flush(false).await;
    assert_eq!(flushed.owed, 0);
    assert_eq!(f.s3.get("team/w").unwrap().len(), 3_000);
    drop(volume);
    // A file larger than the bound is served from the cache past it.
    f.s3.put("team/huge", &[3u8; 6_000]);
    let fresh = f.open_with(2, Some(2_500), false).await.0;
    let huge = path(&fresh, "huge").unwrap();
    assert_eq!(read_all(&fresh, huge).await, vec![3u8; 6_000]);
}

#[tokio::test]
async fn a_restarted_daemon_adopts_what_the_cache_owes_the_store() {
    let f = Fixture::new();
    f.s3.put("team/doomed.txt", b"x");
    {
        let volume = f.open().await;
        let id = volume
            .create(ROOT, "kept.txt", CreateHow::Guarded(set()), ROOT_CALLER)
            .await
            .unwrap();
        volume
            .write(id, 0, b"written before the crash")
            .await
            .unwrap();
        volume
            .mkdir(ROOT, "made", set(), ROOT_CALLER)
            .await
            .unwrap();
        volume.remove(ROOT, "doomed.txt").await.unwrap();
        // The daemon dies here: nothing was sent.
        assert_eq!(volume.owed(), 3);
    }
    assert_eq!(f.s3.keys(), vec!["team/doomed.txt"]);
    let (volume, adopted) = f.open_with(2, None, false).await;
    assert!(adopted);
    let id = path(&volume, "kept.txt").unwrap();
    assert_eq!(read_all(&volume, id).await, b"written before the crash");
    assert!(path(&volume, "made").is_ok());
    assert_eq!(volume.lookup(ROOT, "doomed.txt"), Err(Status::NoEnt));
    let flushed = volume.flush(false).await;
    assert_eq!(flushed.owed, 0, "an adopted file waits no quiet spell");
    assert_eq!(f.s3.keys(), vec!["team/kept.txt", "team/made/"]);
    // A third start finds nothing owed and adopts nothing.
    drop(volume);
    assert!(!f.open_with(3, None, false).await.1);
}

#[tokio::test]
async fn a_store_outage_leaves_the_writes_owed_until_it_answers() {
    let f = Fixture::new();
    let volume = f.open().await;
    let id = volume
        .create(ROOT, "o.txt", CreateHow::Unchecked(set()), ROOT_CALLER)
        .await
        .unwrap();
    volume.write(id, 0, b"during the outage").await.unwrap();
    f.s3.down.store(true, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(volume.flush(true).await.owed, 1);
    f.s3.down.store(false, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(
        volume.flush(true).await,
        Flushed {
            sent: 1,
            ..Flushed::default()
        }
    );
    assert_eq!(f.s3.get("team/o.txt").unwrap(), b"during the outage");
}

#[tokio::test]
async fn a_read_only_volume_refuses_every_write() {
    let f = Fixture::new();
    f.s3.put("team/r.txt", b"r");
    let volume = f.open_with(1, None, true).await.0;
    let id = path(&volume, "r.txt").unwrap();
    assert_eq!(volume.write(id, 0, b"x").await, Err(Status::Rofs));
    assert_eq!(
        volume
            .create(ROOT, "n", CreateHow::Unchecked(set()), ROOT_CALLER)
            .await,
        Err(Status::Rofs)
    );
    assert_eq!(
        volume.mkdir(ROOT, "d", set(), ROOT_CALLER).await,
        Err(Status::Rofs)
    );
    assert_eq!(volume.remove(ROOT, "r.txt").await, Err(Status::Rofs));
    let granted = volume.access(id, ROOT_CALLER, &[], 0x3f).await;
    assert_eq!(granted.unwrap() & 0x1c, 0);
    assert_eq!(read_all(&volume, id).await, b"r");
}

#[tokio::test]
async fn handles_of_another_server_are_stale_and_creates_are_checked() {
    let f = Fixture::new();
    let volume = f.open().await;
    let handle = volume.handle(ROOT);
    assert_eq!(volume.resolve(&handle).await, Ok(ROOT));
    let mut other = handle;
    other[0] ^= 1;
    assert_eq!(volume.resolve(&other).await, Err(Status::Stale));
    assert_eq!(volume.resolve(&handle[..8]).await, Err(Status::BadHandle));
    let id = volume
        .create(ROOT, "e", CreateHow::Exclusive([1; 8]), ROOT_CALLER)
        .await
        .unwrap();
    // The same verifier again is the same create.
    assert_eq!(
        volume
            .create(ROOT, "e", CreateHow::Exclusive([1; 8]), ROOT_CALLER)
            .await,
        Ok(id)
    );
    assert_eq!(
        volume
            .create(ROOT, "e", CreateHow::Exclusive([2; 8]), ROOT_CALLER)
            .await,
        Err(Status::Exist)
    );
    assert_eq!(
        volume
            .create(ROOT, "e", CreateHow::Guarded(set()), ROOT_CALLER)
            .await,
        Err(Status::Exist)
    );
    for bad in ["", ".", "..", "a/b"] {
        assert!(
            volume
                .create(ROOT, bad, CreateHow::Unchecked(set()), ROOT_CALLER)
                .await
                .is_err()
        );
    }
    assert_eq!(
        volume
            .create(
                ROOT,
                &"n".repeat(256),
                CreateHow::Unchecked(set()),
                ROOT_CALLER
            )
            .await,
        Err(Status::NameTooLong)
    );
    let removed = volume.handle(id);
    volume.remove(ROOT, "e").await.unwrap();
    assert_eq!(volume.resolve(&removed).await, Err(Status::Stale));
}

#[tokio::test]
async fn a_refresh_takes_in_what_another_writer_changed_and_keeps_what_is_owed() {
    let f = Fixture::new();
    f.s3.put("team/changed.txt", b"v1");
    f.s3.put("team/removed.txt", b"x");
    f.s3.put("team/dir/inner.txt", b"x");
    let volume = f.open().await;
    let changed = path(&volume, "changed.txt").unwrap();
    assert_eq!(read_all(&volume, changed).await, b"v1");
    let mine = volume
        .create(ROOT, "mine.txt", CreateHow::Unchecked(set()), ROOT_CALLER)
        .await
        .unwrap();
    volume.write(mine, 0, b"owed").await.unwrap();
    // Another node's writer.
    f.s3.put("team/changed.txt", b"version two");
    f.s3.put("team/new/added.txt", b"added");
    f.s3.remove("team/removed.txt");
    f.s3.remove("team/dir/inner.txt");
    assert!(volume.refresh(true).await.unwrap() >= 4);
    assert_eq!(read_all(&volume, changed).await, b"version two");
    let added = path(&volume, "new/added.txt").unwrap();
    assert_eq!(read_all(&volume, added).await, b"added");
    assert_eq!(volume.lookup(ROOT, "removed.txt"), Err(Status::NoEnt));
    assert_eq!(volume.lookup(ROOT, "dir"), Err(Status::NoEnt));
    // What this server owes the store stays.
    assert_eq!(read_all(&volume, mine).await, b"owed");
    assert_eq!(volume.owed(), 1);
}

/// A listing of a large prefix takes a while: an upload does not wait for it, and what is stored
/// or deleted meanwhile is not taken for another writer's doing.
#[tokio::test]
async fn an_upload_does_not_wait_for_a_listing_and_is_not_undone_by_it() {
    let f = Fixture::new();
    f.s3.put("team/old.txt", b"old");
    let volume = f.open().await;
    volume.remove(ROOT, "old.txt").await.unwrap();
    let mine = make(&volume, "mine.txt", b"mine").await;
    // Two pages, and the store holds each answer for a while.
    f.s3.put("team/z1", b"z");
    f.s3.put("team/z2", b"z");
    f.s3.page.store(2, Ordering::SeqCst);
    f.s3.first_byte_ms.store(150, Ordering::SeqCst);
    let (refreshed, flushed) = tokio::join!(volume.refresh(true), volume.flush(true));
    refreshed.unwrap();
    assert_eq!((flushed.sent, flushed.owed), (2, 0));
    assert_eq!(path(&volume, "mine.txt"), Ok(mine));
    assert_eq!(volume.lookup(ROOT, "old.txt"), Err(Status::NoEnt));
    f.s3.first_byte_ms.store(0, Ordering::SeqCst);
    volume.refresh(true).await.unwrap();
    assert_eq!(path(&volume, "mine.txt"), Ok(mine));
    assert!(path(&volume, "z2").is_ok());
}

/// The store is listed again where others may write it, and only while a client asks something.
#[tokio::test]
async fn an_idle_volume_and_an_exclusive_one_are_not_listed_again() {
    let f = Fixture::new();
    let volume = f.open().await;
    assert!(!volume.is_due());
    volume.is_asked();
    assert!(volume.is_due());
    assert!(!volume.is_due(), "nobody asked since");
}

/// Makes file `name` of `bytes` in the root.
pub(super) async fn make(volume: &Volume, name: &str, bytes: &[u8]) -> u64 {
    let how = CreateHow::Unchecked(set());
    let id = volume.create(ROOT, name, how, ROOT_CALLER).await.unwrap();
    volume.write(id, 0, bytes).await.unwrap();
    id
}

pub(super) fn cut_to(size: u64) -> SetAttributes {
    SetAttributes {
        size: Some(size),
        ..set()
    }
}

/// The object under the old key is the one whole copy until the new key has one.
#[tokio::test]
async fn a_rename_stores_the_new_key_before_it_deletes_the_old() {
    let f = Fixture::new();
    f.s3.put("team/a", b"file");
    for i in 0..30 {
        f.s3.put(&format!("team/src/{i}"), format!("{i}").as_bytes());
    }
    let volume = f.open().await;
    volume.rename(ROOT, "a", ROOT, "b").await.unwrap();
    volume.rename(ROOT, "src", ROOT, "dst").await.unwrap();
    f.s3.fail("PUT", "/b", 1, Failure::Refused(400, "Nope"));
    f.s3.take_log();
    assert_eq!(
        volume.flush(true).await.owed,
        2,
        "the upload and its delete"
    );
    assert_eq!(f.s3.get("team/a").unwrap(), b"file", "no other copy yet");
    volume.flush(true).await;
    let log = f.s3.take_log();
    let at = |line: String| log.iter().position(|l| *l == line).unwrap();
    assert!(at("PUT team/b".into()) < at("DELETE team/a".into()));
    for i in 0..30 {
        let (put, delete) = (format!("PUT team/dst/{i}"), format!("DELETE team/src/{i}"));
        assert!(at(put) < at(delete));
        assert_eq!(
            f.s3.get(&format!("team/dst/{i}")).unwrap(),
            format!("{i}").as_bytes()
        );
    }
    assert_eq!(f.s3.keys().len(), 31);
}

/// A log that is rotated: the new file may not replace the object that still holds the old one.
#[tokio::test]
async fn a_file_waits_for_the_one_that_had_its_name() {
    let f = Fixture::new();
    f.s3.put("team/log", b"old lines");
    let volume = f.open().await;
    volume.rename(ROOT, "log", ROOT, "log.1").await.unwrap();
    make(&volume, "log", b"new").await;
    f.s3.fail("PUT", "/log.1", 1, Failure::Refused(400, "Nope"));
    volume.flush(true).await;
    assert_eq!(f.s3.get("team/log").unwrap(), b"old lines");
    assert_eq!(volume.flush(true).await.owed, 0);
    assert_eq!(f.s3.get("team/log").unwrap(), b"new");
    assert_eq!(f.s3.get("team/log.1").unwrap(), b"old lines");
    // Two files that take each other's name wait for no one.
    volume.rename(ROOT, "log", ROOT, "t").await.unwrap();
    volume.rename(ROOT, "log.1", ROOT, "log").await.unwrap();
    volume.rename(ROOT, "t", ROOT, "log.1").await.unwrap();
    assert_eq!(volume.flush(true).await.owed, 0);
    assert_eq!(f.s3.get("team/log").unwrap(), b"old lines");
    assert_eq!(f.s3.get("team/log.1").unwrap(), b"new");
    assert_eq!(f.s3.keys(), ["team/log", "team/log.1"]);
}

/// The daemon dies between a rename and its upload: the next one knows what waits for what.
#[tokio::test]
async fn an_adopted_rename_keeps_its_order() {
    let f = Fixture::new();
    f.s3.put("team/log", b"old lines");
    {
        let volume = f.open().await;
        volume.rename(ROOT, "log", ROOT, "log.1").await.unwrap();
        make(&volume, "log", b"new").await;
    }
    let (volume, adopted) = f.open_with(2, None, false).await;
    assert!(adopted);
    f.s3.fail("PUT", "/log.1", 1, Failure::Refused(400, "Nope"));
    volume.flush(true).await;
    assert_eq!(f.s3.get("team/log").unwrap(), b"old lines");
    assert_eq!(volume.flush(true).await.owed, 0);
    assert_eq!(f.s3.get("team/log").unwrap(), b"new");
    assert_eq!(f.s3.get("team/log.1").unwrap(), b"old lines");
}

#[tokio::test]
async fn a_name_made_again_and_removed_is_gone_from_the_store() {
    let f = Fixture::new();
    f.s3.put("team/f", b"first");
    let volume = f.open().await;
    volume.remove(ROOT, "f").await.unwrap();
    make(&volume, "f", b"second").await;
    volume.remove(ROOT, "f").await.unwrap();
    assert_eq!(volume.flush(true).await.owed, 0);
    assert!(f.s3.keys().is_empty(), "{:?}", f.s3.keys());
}

/// A client renames a file that is removed while a program has it open, and removes it once the
/// program closes it.
#[tokio::test]
async fn a_removed_file_that_is_still_open_goes_from_the_store_at_once() {
    let f = Fixture::new();
    f.s3.put("team/f", b"open");
    f.s3.put("team/unread", b"never read here");
    let volume = f.open().await;
    let id = path(&volume, "f").unwrap();
    read_all(&volume, id).await;
    volume.rename(ROOT, "f", ROOT, ".nfs0001").await.unwrap();
    volume.flush(false).await;
    assert_eq!(f.s3.keys(), ["team/unread"]);
    assert_eq!(read_all(&volume, id).await, b"open");
    // The store has the one copy of a file that the cache lacks a part of, as long as it is open.
    let unread = path(&volume, "unread").unwrap();
    volume
        .rename(ROOT, "unread", ROOT, ".nfs0002")
        .await
        .unwrap();
    volume.flush(false).await;
    assert_eq!(f.s3.keys(), ["team/unread"]);
    assert_eq!(read_all(&volume, unread).await, b"never read here");
    volume.remove(ROOT, ".nfs0002").await.unwrap();
    volume.remove(ROOT, ".nfs0001").await.unwrap();
    assert_eq!(volume.flush(true).await.owed, 0);
    assert!(f.s3.keys().is_empty());
}

/// The server of a sandbox that moved away uploads late, over what the next one stored.
#[tokio::test]
async fn a_late_upload_never_lands_over_another_writers_object() {
    let f = Fixture::new();
    f.s3.put("team/f", b"base");
    let late = f.open_as(f.settings("late")).await.0;
    let f_late = path(&late, "f").unwrap();
    late.write(f_late, 0, b"LATE").await.unwrap();
    make(&late, "fresh", b"late too").await;
    late.remove(ROOT, "f").await.unwrap_or(());
    let next = f.open_as(f.settings("next")).await.0;
    let f_next = path(&next, "f").unwrap();
    next.write(f_next, 0, b"next").await.unwrap();
    make(&next, "fresh", b"next too").await;
    assert_eq!(next.flush(true).await.owed, 0);
    // A delete of what it replaced, and a new file whose name is taken.
    let flushed = late.flush(true).await;
    assert_eq!((flushed.owed, flushed.conflicts), (0, 1));
    assert_eq!(f.s3.get("team/f").unwrap(), b"next");
    assert_eq!(f.s3.get("team/fresh").unwrap(), b"next too");
    assert_eq!(f.s3.get("team/fresh.conflict-late").unwrap(), b"late too");
    // A write over it: the program that wrote it goes on in its own file.
    late.refresh(true).await.unwrap();
    let mine = path(&late, "f").unwrap();
    late.write(mine, 0, b"mine").await.unwrap();
    f.s3.put("team/f", b"theirs, and longer");
    assert_eq!(late.flush(true).await.conflicts, 1);
    late.write(mine, 4, b" on").await.unwrap();
    assert_eq!(late.flush(true).await.owed, 0);
    assert_eq!(f.s3.get("team/f").unwrap(), b"theirs, and longer");
    assert_eq!(f.s3.get("team/f.conflict-late").unwrap(), b"mine on");
    let shown = path(&late, "f").unwrap();
    assert_ne!(shown, mine);
    assert_eq!(read_all(&late, shown).await, b"theirs, and longer");
    // The next one that meets another writer takes the next name.
    late.write(shown, 0, b"again!").await.unwrap();
    f.s3.put("team/f", b"once more");
    assert_eq!(late.flush(true).await.conflicts, 1);
    let again = f.s3.get("team/f.conflict-late-1").unwrap();
    assert_eq!(again, b"again!, and longer");
    assert_eq!(late.conflicts(), 3);
    late.check();
}

#[tokio::test]
async fn an_upload_whose_answer_was_lost_met_no_other_writer() {
    let f = Fixture::new();
    f.s3.put("team/f", b"base");
    let volume = f.open().await;
    let id = path(&volume, "f").unwrap();
    volume.write(id, 0, b"mine").await.unwrap();
    f.s3.fail("PUT", "/f", 1, Failure::AnswerLost);
    let flushed = volume.flush(true).await;
    assert_eq!((flushed.owed, flushed.conflicts), (0, 0));
    assert_eq!(f.s3.get("team/f").unwrap(), b"mine");
    // What another writer removed meanwhile is stored as a new file.
    volume.write(id, 0, b"more").await.unwrap();
    f.s3.remove("team/f");
    let flushed = volume.flush(true).await;
    assert_eq!((flushed.owed, flushed.conflicts), (0, 0));
    assert_eq!(f.s3.get("team/f").unwrap(), b"more");
}

#[tokio::test]
async fn a_name_that_was_left_while_its_upload_was_in_doubt_does_not_come_back() {
    let f = Fixture::new();
    let volume = f.open().await;
    let id = make(&volume, "a", b"bytes").await;
    volume
        .mkdir(ROOT, "made", set(), ROOT_CALLER)
        .await
        .unwrap();
    // The store takes each, and says so to nobody: the client asks again and is refused.
    for name in ["a", "made/"] {
        f.s3.fail("PUT", name, 1, Failure::AnswerLost);
        f.s3.fail("PUT", name, 1, Failure::Refused(400, "Nope"));
    }
    volume.flush(true).await;
    assert_eq!(volume.owed(), 0, "it looked, and the store has them");
    volume.rename(ROOT, "a", ROOT, "b").await.unwrap();
    volume.rmdir(ROOT, "made").await.unwrap();
    volume.flush(true).await;
    assert_eq!(f.s3.keys(), ["team/b"]);
    volume.refresh(true).await.unwrap();
    assert_eq!(path(&volume, "b"), Ok(id));
    assert_eq!(path(&volume, "a"), Err(Status::NoEnt));
    assert_eq!(path(&volume, "made"), Err(Status::NoEnt));
}

#[tokio::test]
async fn a_store_without_conditional_writes_still_takes_every_change() {
    let f = Fixture::new();
    f.s3.conditions.store(false, Ordering::SeqCst);
    f.s3.put("team/old", b"old");
    f.s3.put("team/gone", b"gone");
    let volume = f.open().await;
    let old = path(&volume, "old").unwrap();
    volume.write(old, 0, b"new").await.unwrap();
    make(&volume, "made", b"made").await;
    volume.remove(ROOT, "gone").await.unwrap();
    assert_eq!(volume.flush(true).await.owed, 0);
    assert_eq!(f.s3.keys(), ["team/made", "team/old"]);
    assert_eq!(f.s3.get("team/old").unwrap(), b"new");
}

/// A file of several parts, over another writer's: the parts do not stay in the store.
#[tokio::test]
async fn a_large_file_is_sent_in_parts_and_leaves_none_behind() {
    let f = Fixture::new();
    let volume = f.open().await;
    let how = CreateHow::Unchecked(set());
    let id = volume.create(ROOT, "big", how, ROOT_CALLER).await.unwrap();
    let last = 16 << 20;
    volume.write(id, last, b"end").await.unwrap();
    f.s3.fail("PUT", "/big", 1, Failure::Refused(400, "Nope"));
    assert_eq!(volume.flush(true).await.owed, 1);
    assert_eq!(f.s3.open_uploads(), 0);
    f.s3.put("team/big", b"another's");
    assert_eq!(volume.flush(true).await.conflicts, 1);
    assert_eq!(f.s3.open_uploads(), 0);
    assert_eq!(f.s3.get("team/big").unwrap(), b"another's");
    let stored = f.s3.get("team/big.conflict-cache").unwrap();
    assert_eq!(stored.len() as u64, last + 3);
    assert!(stored.ends_with(b"\0end"));
    // Read back in ranges, one of which breaks in the middle.
    drop(volume);
    let volume = f.open().await;
    let id = path(&volume, "big.conflict-cache").unwrap();
    f.s3.fail("GET", "/big.conflict-cache", 1, Failure::Cut(1_000));
    let (bytes, eof) = volume.read(id, last - 1, 10).await.unwrap();
    assert_eq!((bytes.as_slice(), eof), (&b"\0end"[..], true));
}

#[tokio::test]
async fn a_read_answers_one_version_of_a_file() {
    let f = Fixture::new();
    f.s3.put("team/f", b"version 1");
    f.s3.put("team/gone", b"x");
    let volume = f.open().await;
    let id = path(&volume, "f").unwrap();
    // Replaced after the listing: of the same length, then of another.
    f.s3.put("team/f", b"version 2");
    assert_eq!(read_all(&volume, id).await, b"version 2");
    f.s3.put("team/f", b"the third version");
    assert_eq!(volume.refresh(true).await.unwrap(), 1);
    f.s3.put("team/f", b"4");
    assert_eq!(read_all(&volume, id).await, b"4");
    assert_eq!(volume.attributes(id).unwrap().size, 1);
    let gone = path(&volume, "gone").unwrap();
    f.s3.remove("team/gone");
    assert_eq!(volume.read(gone, 0, 1).await, Err(Status::Stale));
    assert_eq!(volume.lookup(ROOT, "gone"), Err(Status::NoEnt));
}

#[tokio::test]
async fn a_refresh_leaves_what_this_server_stored_as_it_is() {
    let f = Fixture::new();
    f.s3.put("team/d/seen", b"x");
    let volume = f.open().await;
    let id = make(&volume, "mine", b"mine").await;
    let old = Time {
        seconds: 86_400,
        nanos: 5,
    };
    let dated = SetAttributes {
        mtime: SetTime::Client(old),
        ..set()
    };
    volume.set_attributes(id, dated, None).await.unwrap();
    volume.flush(true).await;
    let listed = volume.attributes(ROOT).unwrap();
    for _ in 0..2 {
        assert_eq!(volume.refresh(true).await.unwrap(), 0);
    }
    assert_eq!(volume.attributes(id).unwrap().mtime, old);
    assert_eq!(volume.attributes(ROOT).unwrap(), listed);
    f.s3.take_log();
    assert_eq!(read_all(&volume, id).await, b"mine");
    assert_eq!(f.s3.take_log(), Vec::<String>::new(), "read from the cache");
    // Another writer's file of the same size is taken in.
    f.s3.put("team/mine", b"them");
    assert_eq!(volume.refresh(true).await.unwrap(), 1);
    assert_eq!(read_all(&volume, id).await, b"them");
}

/// A client drops a listing, or a name it knew to be absent, by its directory's time.
#[tokio::test]
async fn a_directory_that_a_refresh_changed_has_a_new_time() {
    let f = Fixture::new();
    f.s3.put("team/d/a", b"x");
    f.s3.put("team/d/b", b"x");
    let volume = f.open().await;
    let d = path(&volume, "d").unwrap();
    let mut last = volume.attributes(d).unwrap().ctime;
    let mut grown = |what: &str| {
        let now = volume.attributes(d).unwrap().ctime;
        assert!(now > last, "{what}");
        last = now;
    };
    f.s3.put("team/d/new", b"x");
    volume.refresh(true).await.unwrap();
    grown("a file came");
    f.s3.remove("team/d/a");
    volume.refresh(true).await.unwrap();
    grown("a file went");
    f.s3.put("team/d/sub/x", b"x");
    volume.refresh(true).await.unwrap();
    grown("a directory came");
    // Two changes inside one tick of the host's clock.
    volume.remove(d, "new").await.unwrap();
    grown("a removal");
    volume.remove(d, "b").await.unwrap();
    grown("another one");
    assert_eq!(volume.attributes(d).unwrap().nlink, 3);
    assert_eq!(volume.attributes(ROOT).unwrap().nlink, 3);
}

#[tokio::test]
async fn a_cache_of_another_boot_or_with_a_damaged_journal_is_set_aside() {
    let f = Fixture::new();
    f.s3.put("team/f", b"stored");
    let lost = f.dir.path().join("lost");
    for damage in [false, true] {
        let volume = f.open().await;
        let id = path(&volume, "f").unwrap();
        volume.write(id, 0, b"OWED").await.unwrap();
        drop(volume);
        let mut settings = f.settings("cache");
        if damage {
            std::fs::write(f.dir.path().join("cache").join(JOURNAL), b"{}\n{\n").unwrap();
        } else {
            settings.boot = "boot-2".into();
        }
        let (volume, inherited) = f.open_as(settings).await;
        assert!(!inherited.adopted);
        let kept = inherited.set_aside.unwrap();
        assert!(kept.starts_with(&lost) && kept.join(JOURNAL).exists());
        assert_eq!(volume.flush(true).await.owed, 0);
        assert_eq!(f.s3.get("team/f").unwrap(), b"stored");
        let id = path(&volume, "f").unwrap();
        assert_eq!(read_all(&volume, id).await, b"stored");
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(std::fs::read_dir(&lost).unwrap().count(), 2);
    crate::manifest::sweep_lost(&lost, Duration::from_secs(60));
    assert_eq!(std::fs::read_dir(&lost).unwrap().count(), 2);
    crate::manifest::sweep_lost(&lost, Duration::ZERO);
    assert_eq!(std::fs::read_dir(&lost).unwrap().count(), 0);
}

#[tokio::test]
async fn a_call_whose_journal_entry_cannot_be_written_fails() {
    let f = Fixture::new();
    f.s3.put("team/f", b"stored");
    let volume = f.open().await;
    let id = path(&volume, "f").unwrap();
    // In the way of the journal's next version.
    let in_the_way = f.dir.path().join("cache/journal.tmp");
    std::fs::create_dir(&in_the_way).unwrap();
    assert_eq!(volume.write(id, 0, b"x").await, Err(Status::Io));
    assert_eq!(volume.remove(ROOT, "f").await, Err(Status::Io));
    std::fs::remove_dir(&in_the_way).unwrap();
    // What the calls did is journaled with the next one that succeeds.
    volume.mkdir(ROOT, "d", set(), ROOT_CALLER).await.unwrap();
    drop(volume);
    let volume = f.open().await;
    assert_eq!(volume.lookup(ROOT, "f"), Err(Status::NoEnt));
}

/// A cache of two files, and calls on four at once: a file is not dropped between its fetch and
/// the call that needs it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_file_stays_cached_while_a_call_works_on_it() {
    let f = Fixture::new();
    for i in 0..4 {
        f.s3.put(&format!("team/f{i}"), &[b'0' + i as u8; 1_000]);
    }
    let volume = Arc::new(f.open_with(1, Some(2_000), false).await.0);
    let mut calls = tokio::task::JoinSet::new();
    for i in 0..4u64 {
        let id = path(&volume, &format!("f{i}")).unwrap();
        for worker in 0..2 {
            let volume = Arc::clone(&volume);
            calls.spawn(async move {
                for round in 0..40u64 {
                    if worker == 0 {
                        let answer = volume.write(id, 10 + round, b"w").await;
                        assert!(answer.is_ok(), "{answer:?}");
                    } else {
                        let size = cut_to(500 + round % 2);
                        let answer = volume.set_attributes(id, size, None).await;
                        assert!(answer.is_ok(), "{answer:?}");
                        volume.flush(true).await;
                    }
                }
            });
        }
    }
    while let Some(ended) = calls.join_next().await {
        ended.unwrap();
    }
    assert_eq!(volume.flush(true).await.owed, 0);
    volume.check();
    for i in 0..4u8 {
        let stored = f.s3.get(&format!("team/f{i}")).unwrap();
        assert!((500..=501).contains(&stored.len()), "{}", stored.len());
        assert_eq!(stored[..10], [b'0' + i; 10]);
        assert_eq!(stored[10..50], [b'w'; 40]);
        assert_eq!(stored[50..500], [b'0' + i; 450]);
    }
}

#[tokio::test]
async fn a_listing_in_parts_misses_nothing_whatever_is_removed() {
    let f = Fixture::new();
    f.s3.page.store(70, Ordering::SeqCst);
    for i in 0..200 {
        f.s3.put(&format!("team/{i:03}"), b"x");
    }
    let volume = f.open().await;
    let (mut at, mut seen) = (0, Vec::new());
    loop {
        let (entries, eof) = volume.read_dir(ROOT, at, 17).await.unwrap();
        at = entries.last().map_or(at, |entry| entry.cookie);
        for entry in entries.iter().filter(|entry| !entry.name.starts_with('.')) {
            volume.remove(ROOT, &entry.name).await.unwrap();
            seen.push(entry.name.clone());
        }
        if seen.len() == 100 {
            make(&volume, "late", b"x").await;
        }
        if eof {
            break;
        }
    }
    assert_eq!(seen.iter().filter(|name| **name != "late").count(), 200);
    // Past the end is the end.
    let (rest, eof) = volume.read_dir(ROOT, at + 100, 10).await.unwrap();
    assert!(rest.is_empty() && eof);
    volume.check();
}

#[tokio::test]
async fn a_writer_waits_while_the_store_is_behind() {
    let f = Fixture::new();
    f.s3.put("team/clean", &[1; 1_000]);
    let volume = f.open_with(1, Some(4_000), false).await.0;
    let clean = path(&volume, "clean").unwrap();
    f.s3.down.store(true, Ordering::SeqCst);
    let id = make(&volume, "w", &[2; 4_000]).await;
    // The client asks again; nothing failed, and nothing past the bound is on the disk.
    assert_eq!(volume.write(id, 4_000, b"x").await, Err(Status::Jukebox));
    assert_eq!(volume.read(clean, 0, 1).await, Err(Status::Jukebox));
    assert_eq!(volume.cached_bytes(), 4_000);
    f.s3.down.store(false, Ordering::SeqCst);
    let (written, _) = tokio::join!(volume.write(id, 4_000, b"x"), volume.flush(true));
    assert_eq!(written.unwrap().size, 4_001);
    assert_eq!(volume.read(clean, 0, 1).await.unwrap().0, [1]);
}

#[tokio::test]
async fn a_disk_that_is_almost_full_holds_only_what_is_owed() {
    let f = Fixture::new();
    f.s3.put("team/clean", &[1; 1_000]);
    let volume = f.open().await;
    let keep_free = |bytes| {
        *volume.disk.lock() = room::Disk {
            keep_free: Some(bytes),
            ..room::Disk::default()
        };
    };
    let clean = path(&volume, "clean").unwrap();
    read_all(&volume, clean).await;
    let id = make(&volume, "w", b"owed").await;
    keep_free(u64::MAX);
    assert_eq!(volume.write(id, 4, b"x").await, Err(Status::Jukebox));
    assert_eq!(volume.cached_bytes(), 4, "the clean file went");
    volume.disk.lock().full_since = Instant::now().checked_sub(room::FULL_AFTER);
    assert_eq!(volume.write(id, 4, b"x").await, Err(Status::NoSpc));
    keep_free(0);
    volume.write(id, 4, b"x").await.unwrap();
}

#[tokio::test]
async fn a_change_the_store_refuses_waits_longer_each_time_and_holds_nothing_up() {
    let f = Fixture::new();
    let volume = f.open().await;
    for name in ["bad", "good"] {
        make(&volume, name, b"x").await;
    }
    volume.state.lock().nodes.values_mut().for_each(|node| {
        node.written = None;
    });
    f.s3.fail("PUT", "/bad", 100, Failure::Refused(400, "Nope"));
    f.s3.take_log();
    for _ in 0..5 {
        volume.flush(false).await;
    }
    assert_eq!(f.s3.get("team/good").unwrap(), b"x");
    f.s3.take_log();
    volume.flush(false).await;
    assert!(f.s3.take_log().is_empty(), "not due");
    // A stop tries it once, and a new credential has it due at once.
    assert_eq!(volume.flush(true).await.owed, 1);
    volume.replace_store(f.store());
    volume.flush(false).await;
    // The log names what the store did: after each try, a look whether it has it all the same.
    assert_eq!(f.s3.take_log(), ["HEAD team/bad"; 2]);
}

#[tokio::test]
async fn a_key_longer_than_the_store_takes_is_refused_when_it_is_made() {
    let f = Fixture::new();
    let volume = f.open().await;
    let name = "n".repeat(250);
    let mut dir = ROOT;
    for _ in 0..4 {
        dir = volume.mkdir(dir, &name, set(), ROOT_CALLER).await.unwrap();
    }
    let how = CreateHow::Unchecked(set());
    let long = volume
        .create(dir, "0123456789abcde", how, ROOT_CALLER)
        .await;
    assert_eq!(long, Err(Status::NameTooLong));
    let fits = volume.create(dir, "0123456789abcd", how, ROOT_CALLER);
    fits.await.unwrap();
    // The names below count where a directory moves.
    volume
        .mkdir(ROOT, "deeper", set(), ROOT_CALLER)
        .await
        .unwrap();
    let deeper = path(&volume, "deeper").unwrap();
    let moved = volume.rename(ROOT, &name, deeper, &name).await;
    assert_eq!(moved, Err(Status::NameTooLong));
    assert_eq!(volume.flush(true).await.owed, 0);
}

#[tokio::test]
async fn a_key_that_is_no_path_is_never_taken_for_another() {
    let f = Fixture::new();
    f.s3.put("team/a/b", b"right");
    f.s3.put("team/a//b", b"no path, and longer");
    f.s3.put("team/a/../b", b"nor this");
    let volume = f.open().await;
    for _ in 0..2 {
        let b = path(&volume, "a/b").unwrap();
        assert_eq!(read_all(&volume, b).await, b"right");
        assert_eq!(volume.lookup(ROOT, "b"), Err(Status::NoEnt));
        assert_eq!(volume.refresh(true).await.unwrap(), 0);
    }
}

#[tokio::test]
async fn a_change_is_guarded_by_the_time_its_caller_saw() {
    let f = Fixture::new();
    let volume = f.open().await;
    let id = make(&volume, "f", b"12345").await;
    let seen = volume.attributes(id).unwrap().ctime;
    volume.write(id, 5, b"6").await.unwrap();
    let (before, now) = volume.change_of(id).unwrap();
    let before = before.unwrap();
    assert_eq!((before.size, before.ctime, now.size), (5, seen, 6));
    let cut = volume.set_attributes(id, cut_to(1), Some(seen)).await;
    assert_eq!(cut, Err(Status::NotSync));
    let cut = volume.set_attributes(id, cut_to(1), Some(now.ctime)).await;
    assert_eq!(cut.unwrap().size, 1);
    // The groups of the caller count beside its own.
    let owned = SetAttributes {
        mode: Some(0o040),
        gid: Some(77),
        ..set()
    };
    volume.set_attributes(id, owned, None).await.unwrap();
    let caller = Caller { uid: 9, gid: 9 };
    assert_eq!(volume.access(id, caller, &[1, 2], 1).await, Ok(0));
    assert_eq!(volume.access(id, caller, &[1, 77], 1).await, Ok(1));
}

impl Volume {
    /// Forgets all that a volume may forget.
    pub(super) fn forget_all(&self) {
        let mut state = self.state.lock();
        let dirs = state
            .nodes
            .values_mut()
            .filter_map(|node| node.list.as_mut());
        dirs.for_each(|list| list.asked = None);
        state.forget(0);
        self.save(&mut state).unwrap();
    }

    /// Checks the books against the tree.
    pub(super) fn check(&self) {
        let state = self.state.lock();
        let sum = |owed: bool| {
            let nodes = state.nodes.values().filter(|n| !owed || n.owed != 0);
            nodes.map(|n| n.held).sum::<u64>()
        };
        assert_eq!((state.cached, state.owed_bytes), (sum(false), sum(true)));
        for (id, node) in &state.nodes {
            assert_eq!(state.owing.contains(id), node.owed != 0, "{node:?}");
            let clean = state.clean.values().any(|clean| clean == id);
            assert_eq!(
                clean,
                node.cached.is_some() && node.owed == 0 && node.stored,
                "{node:?}"
            );
            assert_eq!(node.pins, 0, "{node:?}");
            assert_eq!(node.children.len(), node.listed.len());
            assert!(node.owed == 0 || node.cached.is_some());
            if !node.is_dir() {
                self.check_parts(node);
            }
            let dirs = |id: &&u64| state.nodes[*id].kind == Kind::Dir;
            let dirs = node.children.values().filter(dirs).count();
            assert_eq!(node.list.is_some(), node.is_dir());
            if let Some(list) = &node.list {
                let links = if list.at.is_some() { 2 + dirs } else { 1 };
                assert_eq!(node.attributes(*id).nlink as usize, links);
                let below = state.subtree(*id);
                assert_eq!(list.below as usize, below.len() - 1, "{node:?}");
                let unlisted =
                    |id: &&u64| state.nodes[*id].is_dir() && !state.nodes[*id].is_listed();
                assert_eq!(
                    list.unlisted as usize,
                    below.iter().filter(unlisted).count()
                );
            }
            for (name, child) in &node.children {
                assert_eq!(
                    (&state.nodes[child].name, state.nodes[child].parent),
                    (name, *id)
                );
            }
        }
        assert!(state.unsaved.is_empty() && state.unlinked.is_empty());
        assert!(state.touched.is_empty() || !state.running.is_empty());
        assert_eq!(state.kept.len(), state.absent.len());
        for (place, kept) in &state.kept {
            assert_eq!(state.absent.get(&kept.id), Some(place));
            assert!(!state.nodes.contains_key(&kept.id), "{place:?} {kept:?}");
        }
        assert_eq!(state.all_node_lines().len(), state.logged);
    }

    /// Checks what the cache has of a file against its file and its map there.
    fn check_parts(&self, node: &Node) {
        let limit = node.base.as_ref().map_or(0, |base| {
            assert!(
                base.limit <= base.size && base.limit <= node.size,
                "{node:?}"
            );
            base.limit
        });
        let Some(cached) = &node.cached else {
            assert_eq!((node.stored, limit), (true, node.size), "{node:?}");
            return;
        };
        let grid = self.sizes.grid();
        assert_eq!(cached.count(), grid.over(0, node.size).len(), "{node:?}");
        let missing = |cached: &Cached, at| cached.part(at) == Some(Part::Missing);
        for at in (0..cached.count()).filter(|at| missing(cached, *at)) {
            assert!(grid.start(at) < limit, "{node:?}");
        }
        assert!(node.held <= cached.held(node.size), "{node:?}");
        let length = fs::metadata(self.blob_path(cached.id)).map(|file| file.len());
        assert_eq!(length.ok(), cached.made.then_some(node.size), "{node:?}");
        if node.owed != 0 && cached.made && !cached.is_whole() {
            assert!(cached.mapped, "{node:?}");
        }
        if cached.mapped {
            let map = fs::read(self.map_path(cached.id)).unwrap();
            let read = Cached::read_map(cached.id, grid, node.size, limit, &map);
            for at in 0..cached.count() {
                assert_eq!(missing(&read, at), missing(cached, at), "{at} {node:?}");
            }
        }
    }
}

impl Volume {
    /// Each path with the handle by which a client knows it.
    fn identities(&self) -> BTreeMap<String, [u8; HANDLE_BYTES]> {
        let paths: Vec<_> = {
            let state = self.state.lock();
            let ids = state.nodes.keys();
            ids.map(|id| (state.path_of(*id).unwrap(), *id)).collect()
        };
        let named = paths.into_iter().map(|(path, id)| (path, self.handle(id)));
        named.collect()
    }

    /// Each path with its kind, its mode and its owner, as a client that asks is told.
    pub(super) async fn stated(&self) -> BTreeMap<String, (Kind, u32, u32, u32)> {
        let mut all = BTreeMap::new();
        for (name, handle) in self.identities() {
            let id = self.resolve(&handle).await.unwrap();
            let told = self.asked(id).await.unwrap();
            all.insert(name, (told.kind, told.mode, told.uid, told.gid));
        }
        all
    }
}

/// A server that starts again for the session serves the clients of the one before on: their
/// handles, a listing in parts, the modes and the owners.
#[tokio::test]
async fn a_client_goes_on_with_the_next_server_of_its_session() {
    let f = Fixture::new();
    for key in [
        "listed",
        "dir/below",
        "dir/deep/er",
        "moved",
        "gone",
        "swapped",
    ] {
        f.s3.put(&format!("team/{key}"), key.as_bytes());
    }
    let settings = || VolumeSettings {
        cookie: Some(1),
        ..f.settings("cache")
    };
    let volume = f.open_as(settings()).await.0;
    let caller = Caller { uid: 7, gid: 8 };
    let handle = |volume: &Volume, key: &str| volume.handle(path(volume, key).unwrap());
    // What a client did to the names: the handles stay with the files.
    let kept = [
        ("listed", "listed"),
        ("moved", "dir2/other"),
        ("dir/below", "dir2/below"),
        ("dir/deep/er", "dir2/deep/er"),
        ("swapped", "listed2"),
    ]
    .map(|(from, to)| (handle(&volume, from), to));
    volume.rename(ROOT, "dir", ROOT, "dir2").await.unwrap();
    let dir2 = path(&volume, "dir2").unwrap();
    volume.rename(ROOT, "moved", dir2, "other").await.unwrap();
    volume
        .rename(ROOT, "swapped", ROOT, "listed2")
        .await
        .unwrap();
    let new = SetAttributes {
        mode: Some(0o755),
        ..set()
    };
    let made = volume
        .create(ROOT, "swapped", CreateHow::Guarded(new), caller)
        .await
        .unwrap();
    volume.write(made, 0, b"another file").await.unwrap();
    let mode = SetAttributes {
        mode: Some(0o700),
        ..set()
    };
    volume.set_attributes(dir2, mode, None).await.unwrap();
    volume.set_attributes(ROOT, mode, None).await.unwrap();
    // A file that went and came back is another one.
    let gone = handle(&volume, "gone");
    volume.remove(ROOT, "gone").await.unwrap();
    assert_eq!(volume.resolve(&gone).await, Err(Status::Stale));
    volume
        .create(ROOT, "gone", CreateHow::Unchecked(set()), caller)
        .await
        .unwrap();
    let (page, _) = volume.read_dir(ROOT, 0, 4).await.unwrap();
    let (rest, _) = volume.read_dir(ROOT, page[3].cookie, 100).await.unwrap();
    let before = (volume.identities(), volume.stated().await);
    for sent in [false, true] {
        if sent {
            assert_eq!(volume.flush(true).await.owed, 0);
        }
        let next = f.open_as(settings()).await.0;
        assert_eq!(next.identities(), before.0, "what was owed is sent: {sent}");
        assert_eq!(
            next.stated().await,
            before.1,
            "what was owed is sent: {sent}"
        );
        assert_eq!((next.cookie(), next.verifier()), (1, volume.verifier()));
        for (handle, key) in kept {
            let id = next.resolve(&handle).await.unwrap();
            assert_eq!(id, path(&next, key).unwrap(), "{key}");
        }
        assert_eq!(next.resolve(&gone).await, Err(Status::Stale));
        let again = path(&next, "swapped").unwrap();
        assert_eq!(read_all(&next, again).await, b"another file");
        let seen = next.attributes(again).unwrap();
        assert_eq!((seen.mode, seen.uid, seen.gid), (0o755, 7, 8));
        assert_eq!(next.attributes(ROOT).unwrap().mode, 0o700);
        let (again, ended) = next.read_dir(ROOT, page[3].cookie, 100).await.unwrap();
        let names = |of: &[DirEntry]| of.iter().map(|e| e.name.clone()).collect::<Vec<_>>();
        assert_eq!((names(&again), ended), (names(&rest), true));
        next.check();
    }
}

/// While no server ran, another writer took a name that a client's file had before it moved.
/// The client's handle names its own file still, not the other writer's.
#[tokio::test]
async fn an_id_in_use_is_never_given_to_another_file() {
    let f = Fixture::new();
    f.s3.put("team/a", b"mine");
    let volume = f.open().await;
    let mine = volume.handle(path(&volume, "a").unwrap());
    volume.rename(ROOT, "a", ROOT, "z").await.unwrap();
    assert_eq!(volume.flush(true).await.owed, 0);
    drop(volume);
    f.s3.put("team/a", b"of another");
    let volume = f.open().await;
    let id = volume.resolve(&mine).await.unwrap();
    assert_eq!(id, path(&volume, "z").unwrap());
    assert_eq!(read_all(&volume, id).await, b"mine");
    let other = path(&volume, "a").unwrap();
    assert_eq!(read_all(&volume, other).await, b"of another");
    let before = volume.identities();
    drop(volume);
    assert_eq!(f.open().await.identities(), before);
}

/// Where the log of the nodes cannot be trusted, no handle of before names anything: it could
/// name another file.
#[tokio::test]
async fn handles_are_stale_where_nothing_tells_what_they_named() {
    let f = Fixture::new();
    f.s3.put("team/a", b"mine");
    for (damage, boot) in [(true, "boot-1"), (false, "boot-2")] {
        let volume = f.open().await;
        let handle = volume.handle(path(&volume, "a").unwrap());
        let mode = SetAttributes {
            mode: Some(0o600),
            ..set()
        };
        let id = volume.resolve(&handle).await.unwrap();
        volume.set_attributes(id, mode, None).await.unwrap();
        drop(volume);
        let log = f.dir.path().join("cache").join(nodes::FILE);
        if damage {
            fs::write(&log, b"no log\n").unwrap();
        }
        let settings = VolumeSettings {
            boot: boot.into(),
            ..f.settings("cache")
        };
        let volume = f.open_as(settings).await.0;
        assert_eq!(volume.resolve(&handle).await, Err(Status::Stale));
        let a = path(&volume, "a").unwrap();
        let mode = volume.asked(a).await.unwrap().mode;
        assert_eq!(mode, if damage { 0o600 } else { FILE_MODE });
        assert!(!log.exists(), "the next server does not read it either");
    }
}

/// One step of a guest, the server or the host.
#[derive(Clone, Debug)]
enum Step {
    Write(u8, u16, Vec<u8>),
    Cut(u8, u16),
    Remove(u8),
    MakeDir(u8),
    MakeLink(u8, Vec<u8>),
    RemoveDir(u8),
    /// The mode and the owner of a name.
    State(u8, u8),
    Rename(u8, u8),
    Read(u8),
    ReadAt(u8, u16, u16),
    Flush(bool),
    /// The next upload to the store of a name fails or loses its answer.
    Fail(u8, bool),
    /// The files that the store has leave the cache.
    Evict,
    /// Whether the store copies parts.
    Copies(bool),
    /// The volume forgets what it does not need, as one with many files does.
    Forget,
    Refresh,
    /// The daemon dies and another one adopts the cache.
    Restart,
}

/// The names the steps use: files and directories of two levels.
const NAMES: [&str; 8] = ["a", "b", "c", "d", "d/a", "d/b", "e", "e/a"];

fn steps() -> impl Strategy<Value = Vec<Step>> {
    let name = || 0..NAMES.len() as u8;
    let bytes = proptest::collection::vec(any::<u8>(), 1..40);
    let step = prop_oneof![
        6 => (name(), 0..60u16, bytes).prop_map(|(n, at, b)| Step::Write(n, at, b)),
        2 => (name(), 0..80u16).prop_map(|(n, size)| Step::Cut(n, size)),
        2 => name().prop_map(Step::Remove),
        2 => name().prop_map(Step::MakeDir),
        1 => (name(), proptest::collection::vec(1..=u8::MAX, 1..40))
            .prop_map(|(n, to)| Step::MakeLink(n, to)),
        4 => (name(), any::<u8>()).prop_map(|(n, mode)| Step::State(n, mode)),
        1 => name().prop_map(Step::RemoveDir),
        6 => (name(), name()).prop_map(|(from, to)| Step::Rename(from, to)),
        2 => name().prop_map(Step::Read),
        3 => (name(), 0..80u16, 0..60u16).prop_map(|(n, at, count)| Step::ReadAt(n, at, count)),
        2 => Just(Step::Evict),
        1 => any::<bool>().prop_map(Step::Copies),
        3 => any::<bool>().prop_map(Step::Flush),
        2 => (name(), any::<bool>()).prop_map(|(n, lost)| Step::Fail(n, lost)),
        1 => Just(Step::Refresh),
        1 => Just(Step::Forget),
        1 => Just(Step::Restart),
    ];
    proptest::collection::vec(step, 1..40)
}

/// What a plain directory holds after the same steps: the bytes of a file or the target of a
/// link, or a directory.
type Model = BTreeMap<String, Option<Vec<u8>>>;

/// The kind and the mode of what it holds; the owner has the number of the mode.
type Modes = BTreeMap<String, (Kind, u32)>;

fn parent_of(name: &str) -> &str {
    name.rsplit_once('/').map_or("", |(dir, _)| dir)
}

fn is_empty_dir(model: &Model, name: &str) -> bool {
    model.get(name) == Some(&None) && !model.keys().any(|k| parent_of(k) == name)
}

/// Whether the model's directories let `name` be made.
fn has_parent(model: &Model, name: &str) -> bool {
    parent_of(name).is_empty() || model.get(parent_of(name)) == Some(&None)
}

fn renamed(model: &mut Model, modes: &mut Modes, from: &str, to: &str) -> bool {
    let Some(moved) = model.get(from).cloned() else {
        return false;
    };
    let fits = has_parent(model, to)
        && !(moved.is_none() && to.starts_with(&format!("{from}/")))
        && match (&moved, model.get(to)) {
            (_, None) => true,
            (Some(_), Some(there)) => there.is_some(),
            (None, Some(_)) => from == to || is_empty_dir(model, to),
        };
    if fits && from != to {
        let below: Vec<String> = model
            .keys()
            .filter(|k| *k == from || k.starts_with(&format!("{from}/")))
            .cloned()
            .collect();
        model.remove(to);
        modes.remove(to);
        for old in below {
            let new = format!("{to}{}", &old[from.len()..]);
            let (held, mode) = (model.remove(&old).unwrap(), modes.remove(&old).unwrap());
            model.insert(new.clone(), held);
            modes.insert(new, mode);
        }
    }
    fits
}

/// The node at `key`, as a client looks for it: name after name.
pub(super) async fn at(volume: &Volume, key: &str) -> Answer<u64> {
    let mut at = ROOT;
    for part in key.split('/').filter(|part| !part.is_empty()) {
        at = volume.find(at, part).await?;
        volume.hand([at]);
    }
    Ok(at)
}

/// Every name that the volume shows, as a client that goes through all of it finds them.
async fn entries(volume: &Volume) -> BTreeMap<String, DirEntry> {
    let mut all = BTreeMap::new();
    let mut left = vec![(ROOT, String::new())];
    while let Some((dir, at)) = left.pop() {
        for entry in volume.read_dir(dir, 2, usize::MAX).await.unwrap().0 {
            let name = format!("{at}{}", entry.name);
            if entry.attributes.kind == Kind::Dir {
                left.push((entry.id, format!("{name}/")));
            }
            all.insert(name, entry);
        }
    }
    all
}

/// The kinds and the modes that the volume tells.
async fn told(volume: &Volume) -> Modes {
    let mut modes = Modes::new();
    for (name, entry) in entries(volume).await {
        let told = volume.asked(entry.id).await.unwrap();
        let (mode, owner) = (told.mode, (told.uid, told.gid));
        assert!(owner == (0, 0) || owner == (mode, mode + 1));
        modes.insert(name, (told.kind, mode));
    }
    modes
}

async fn shown(volume: &Volume) -> Model {
    let mut model = Model::new();
    for (name, entry) in entries(volume).await {
        let bytes = match entry.attributes.kind {
            Kind::Dir => None,
            _ => Some(read_all(volume, entry.id).await),
        };
        model.insert(name, bytes);
    }
    model
}

/// Sizes that give a file of a few bytes many parts.
pub(super) const SMALL: Sizes = Sizes {
    part: 5,
    upload: 20,
    copy: 40,
    names: 1,
    nodes: 10_000,
};

/// Waits until no fetch and no listing is on its way.
pub(super) async fn settled(volume: &Volume) {
    let coming = |node: &Node| node.cached.as_ref().is_some_and(|c| !c.coming.is_empty());
    let is_busy = |state: &State| {
        !state.running.is_empty()
            || !state.listings.is_empty()
            || !state.looks.is_empty()
            || state.nodes.values().any(coming)
    };
    while is_busy(&volume.state.lock()) {
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
}

/// The names that the volume shows, with the size of each file: nothing is fetched for it.
async fn sizes(volume: &Volume) -> BTreeMap<String, Option<usize>> {
    let size = |entry: &DirEntry| {
        (entry.attributes.kind != Kind::Dir).then_some(entry.attributes.size as usize)
    };
    let entries = entries(volume).await.into_iter();
    entries.map(|(name, entry)| (name, size(&entry))).collect()
}

/// What [`run`] looks at after each step.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Looks {
    /// Every byte.
    Bytes,
    /// The names and the sizes: the cache lacks parts of most files.
    Names,
    /// Nothing beside what the step names, in a store whose listings have few keys to a page: the
    /// volume knows few of its directories.
    Nothing,
}

/// A program with a directory of the volume to itself, and what a plain directory would hold.
struct Program {
    volume: Volume,
    /// The path of its directory, empty or with its `/`.
    base: String,
    model: Model,
    modes: Modes,
    /// Nothing else happens in the volume: a call is never told to come again.
    is_alone: bool,
}

const NEW_FILE: (Kind, u32) = (Kind::File, FILE_MODE);

impl Program {
    async fn at(&self, name: &str) -> Answer<u64> {
        at(&self.volume, &format!("{}{name}", self.base)).await
    }

    async fn dir_of(&self, name: &str) -> Answer<u64> {
        self.at(parent_of(name)).await
    }

    /// Makes `call` as a client does: again where it is told to, and with a path that it looks up
    /// anew where what it had is stale.
    async fn call<T>(&self, call: impl AsyncFn() -> Answer<T>) -> Answer<T> {
        for _ in 0..if self.is_alone { 0 } else { 100 } {
            match call().await {
                Err(Status::Jukebox | Status::Stale) => {
                    tokio::time::sleep(Duration::from_millis(3)).await;
                }
                done => return done,
            }
        }
        call().await
    }

    /// Does `step` on the volume and on the plain directory; `false` where it is not a program's.
    async fn does(&mut self, step: &Step) -> bool {
        let name = |n: u8| NAMES[usize::from(n)];
        let last = |n: &'static str| n.rsplit('/').next().unwrap();
        let volume = self.volume.clone();
        match step.clone() {
            Step::Write(n, at, bytes) => {
                let n = name(n);
                let is_other = self.modes.get(n).is_some_and(|(k, _)| *k != Kind::File);
                if !has_parent(&self.model, n) || is_other {
                    return true;
                }
                let done = self.call(async || {
                    let dir = self.dir_of(n).await?;
                    let how = CreateHow::Unchecked(set());
                    let id = volume.create(dir, last(n), how, ROOT_CALLER).await?;
                    volume.write(id, u64::from(at), &bytes).await
                });
                done.await.unwrap();
                self.modes.entry(n.into()).or_insert(NEW_FILE);
                let held = self.model.entry(n.into()).or_insert(Some(vec![]));
                let held = held.as_mut().unwrap();
                let end = usize::from(at) + bytes.len();
                held.resize(held.len().max(end), 0);
                held[usize::from(at)..end].copy_from_slice(&bytes);
            }
            Step::Cut(n, size) => {
                let n = name(n);
                if self.modes.get(n).is_some_and(|(k, _)| *k == Kind::File) {
                    let done = self.call(async || {
                        let id = self.at(n).await?;
                        volume.set_attributes(id, cut_to(size.into()), None).await
                    });
                    done.await.unwrap();
                    let held = self.model.get_mut(n).unwrap().as_mut().unwrap();
                    held.resize(usize::from(size), 0);
                }
            }
            Step::Remove(n) => {
                let n = name(n);
                if has_parent(&self.model, n) {
                    let is_file = matches!(self.model.get(n), Some(Some(_)));
                    let done =
                        self.call(async || volume.remove(self.dir_of(n).await?, last(n)).await);
                    let done = done.await;
                    assert_eq!(done.is_ok(), is_file, "{done:?}");
                    if is_file {
                        self.model.remove(n);
                        self.modes.remove(n);
                    }
                }
            }
            Step::MakeDir(_) | Step::MakeLink(..) => {
                let (n, to) = match step {
                    Step::MakeLink(n, to) => (name(*n), Some(to)),
                    Step::MakeDir(n) => (name(*n), None),
                    _ => unreachable!(),
                };
                if has_parent(&self.model, n) {
                    let fits = !self.model.contains_key(n);
                    let made = self.call(async || {
                        let dir = self.dir_of(n).await?;
                        match to {
                            Some(to) => volume.symlink(dir, last(n), to, set(), ROOT_CALLER).await,
                            None => volume.mkdir(dir, last(n), set(), ROOT_CALLER).await,
                        }
                    });
                    let made = made.await;
                    assert_eq!(made.is_ok(), fits, "{made:?}");
                    if fits {
                        let mode = match to {
                            Some(_) => (Kind::Link, LINK_MODE),
                            None => (Kind::Dir, DIR_MODE),
                        };
                        self.model.insert(n.into(), to.cloned());
                        self.modes.insert(n.into(), mode);
                    }
                }
            }
            Step::State(n, mode) => {
                let n = name(n);
                if self.modes.contains_key(n) {
                    let mode = u32::from(mode);
                    let new = SetAttributes {
                        mode: Some(mode),
                        uid: Some(mode),
                        gid: Some(mode + 1),
                        ..set()
                    };
                    let done = self.call(async || {
                        let id = self.at(n).await?;
                        volume.set_attributes(id, new, None).await
                    });
                    done.await.unwrap();
                    self.modes.get_mut(n).unwrap().1 = mode;
                }
            }
            Step::RemoveDir(n) => {
                let n = name(n);
                if has_parent(&self.model, n) {
                    let fits = is_empty_dir(&self.model, n);
                    let done =
                        self.call(async || volume.rmdir(self.dir_of(n).await?, last(n)).await);
                    let done = done.await;
                    assert_eq!(done.is_ok(), fits, "{done:?}");
                    if fits {
                        self.model.remove(n);
                        self.modes.remove(n);
                    }
                }
            }
            Step::Rename(from, to) => {
                let (from, to) = (name(from), name(to));
                if has_parent(&self.model, from) && has_parent(&self.model, to) {
                    let moved = self.call(async || {
                        let (from_dir, to_dir) = (self.dir_of(from).await?, self.dir_of(to).await?);
                        volume.rename(from_dir, last(from), to_dir, last(to)).await
                    });
                    let moved = moved.await;
                    let fits = renamed(&mut self.model, &mut self.modes, from, to);
                    assert_eq!(moved.is_ok(), fits, "{moved:?}");
                }
            }
            Step::Read(_) | Step::ReadAt(..) => {
                let (n, from, count) = match step {
                    Step::Read(n) => (name(*n), 0, u16::MAX),
                    Step::ReadAt(n, from, count) => (name(*n), *from, *count),
                    _ => unreachable!(),
                };
                if let Some(Some(held)) = self.model.get(n) {
                    let read = self.call(async || {
                        let id = self.at(n).await?;
                        volume.read(id, from.into(), count.into()).await
                    });
                    let to = usize::from(from).saturating_add(count.into());
                    let want = &held[usize::from(from).min(held.len())..to.min(held.len())];
                    assert_eq!(read.await.unwrap(), (want.to_vec(), to >= held.len()));
                }
            }
            _ => return false,
        }
        true
    }

    /// Whether the volume shows the names, the sizes and the kinds that the plain directory has.
    async fn is_shown(&self) -> Answer<BTreeMap<String, (Kind, usize)>> {
        let mut all = BTreeMap::new();
        let mut left = vec![(self.at("").await?, String::new())];
        while let Some((dir, at)) = left.pop() {
            for entry in self.volume.read_dir(dir, 2, usize::MAX).await?.0 {
                let name = format!("{at}{}", entry.name);
                let told = self.volume.asked(entry.id).await?;
                if told.kind == Kind::Dir {
                    left.push((entry.id, format!("{name}/")));
                }
                all.insert(name, (told.kind, told.size as usize));
            }
        }
        Ok(all)
    }

    async fn compare(&self, when: &(dyn std::fmt::Debug + Sync)) {
        let shown = self.call(async || self.is_shown().await).await.unwrap();
        let shown = shown.into_iter().map(|(name, (kind, size))| {
            let size = (kind != Kind::Dir).then_some(size);
            (name, (kind, size))
        });
        let want = self.model.iter().map(|(name, held)| {
            let kind = self.modes[name].0;
            (name.clone(), (kind, held.as_ref().map(Vec::len)))
        });
        let (shown, want): (BTreeMap<_, _>, BTreeMap<_, _>) = (shown.collect(), want.collect());
        assert_eq!(shown, want, "{}: after {when:?}", self.base);
    }
}

/// Does `steps` on a volume of `sizes_of` and on a plain directory.
async fn run(steps: Vec<Step>, sizes_of: Sizes, looks: Looks) {
    let f = Fixture::new();
    if looks == Looks::Nothing {
        f.s3.page.store(1, Ordering::SeqCst);
    }
    f.s3.put("team/a", b"first");
    f.s3.put("team/d/a", b"below");
    let model = Model::from([
        ("a".to_owned(), Some(b"first".to_vec())),
        ("d".to_owned(), None),
        ("d/a".to_owned(), Some(b"below".to_vec())),
    ]);
    let modes = Modes::from([
        ("a".to_owned(), NEW_FILE),
        ("d".to_owned(), (Kind::Dir, DIR_MODE)),
        ("d/a".to_owned(), NEW_FILE),
    ]);
    // Small enough that clean files leave it.
    let settings = || VolumeSettings {
        // The files of a few bytes are fetched ahead of a reader where there is room for many.
        cache_max_bytes: Some(if looks == Looks::Nothing { 2_000 } else { 400 }),
        sizes: sizes_of,
        ..f.settings("cache")
    };
    let mut program = Program {
        volume: f.open_as(settings()).await.0,
        base: String::new(),
        model,
        modes,
        is_alone: true,
    };
    for step in steps {
        let volume = &program.volume;
        let name = |n: u8| NAMES[usize::from(n)];
        match step.clone() {
            Step::Flush(all) => {
                volume.flush(all).await;
            }
            Step::Evict => {
                let mut state = volume.state.lock();
                volume.evict(&mut state, 0);
            }
            Step::Copies(copies) => f.s3.copies.store(copies, Ordering::SeqCst),
            Step::Fail(n, lost) => {
                let failure = match lost {
                    true => Failure::AnswerLost,
                    false => Failure::Refused(400, "Nope"),
                };
                for method in ["PUT", "COMPLETE"] {
                    f.s3.fail(method, name(n), 1, failure);
                }
            }
            Step::Refresh => {
                volume.refresh(true).await.unwrap();
            }
            Step::Forget => volume.forget_all(),
            Step::Restart => {
                let mut before = Vec::new();
                for name in program.model.keys() {
                    let id = at(volume, name).await.unwrap();
                    before.push((name.clone(), volume.handle(id)));
                }
                let Program { volume, .. } = program;
                drop(volume);
                program = Program {
                    volume: f.open_as(settings()).await.0,
                    ..program
                };
                let volume = &program.volume;
                // The deepest first: the server knows nothing of the way to it.
                for (name, handle) in before.into_iter().rev() {
                    let id = volume.resolve(&handle).await;
                    let named = id.map(|id| volume.state.lock().path_of(id).unwrap());
                    assert_eq!(named, Ok(name), "every handle names what it named");
                    assert_eq!(volume.handle(id.unwrap()), handle);
                }
            }
            _ => assert!(program.does(&step).await),
        }
        let Program {
            volume,
            model,
            modes,
            ..
        } = &program;
        if looks == Looks::Bytes {
            assert_eq!(&shown(volume).await, model, "after {step:?}");
            assert_eq!(&told(volume).await, modes, "after {step:?}");
        }
        settled(volume).await;
        volume.check();
        if looks != Looks::Nothing || matches!(step, Step::Evict) {
            let model = model.iter();
            let model = model.map(|(name, held)| (name.clone(), held.as_ref().map(Vec::len)));
            assert_eq!(sizes(volume).await, model.collect(), "after {step:?}");
        }
    }
    let Program {
        volume,
        model,
        modes,
        ..
    } = program;
    // Each failure that is left fails one pass at most.
    for _ in 0..50 {
        if volume.flush(true).await.owed == 0 {
            break;
        }
    }
    assert_eq!(volume.owed(), 0);
    assert_eq!(volume.conflicts(), 0, "there is no other writer");
    volume.refresh(true).await.unwrap();
    assert_eq!(shown(&volume).await, model, "after the store has it all");
    assert_eq!(told(&volume).await, modes, "after the store has it all");
    drop(volume);
    // A server that begins with nothing reads the same from the store alone.
    let fresh = f.open_as(f.settings("fresh")).await.0;
    assert_eq!(told(&fresh).await, modes, "from the store alone");
    assert_eq!(shown(&fresh).await, model, "from the store alone");
}

/// Programs that each have a directory of the volume, while it is stored, listed again, listed
/// ahead and forgotten, and another writer has a directory of its own.
async fn run_beside(all: Vec<Vec<Step>>, theirs: Vec<(u8, bool)>, page: usize, wait: u64) {
    let f = Fixture::new();
    let mut programs = Vec::new();
    let sizes = Sizes { names: 2, ..SMALL };
    for at in 0..all.len() {
        let base = format!("in/p{at}/");
        for (name, bytes) in [("a", b"first"), ("d/a", b"below"), ("e/a", b"other")] {
            f.s3.put(&format!("team/{base}{name}"), bytes);
        }
        let held = |bytes: &[u8]| Some(bytes.to_vec());
        programs.push((
            base,
            Model::from([
                ("a".to_owned(), held(b"first")),
                ("d".to_owned(), None),
                ("d/a".to_owned(), held(b"below")),
                ("e".to_owned(), None),
                ("e/a".to_owned(), held(b"other")),
            ]),
        ));
    }
    f.s3.put("team/theirs/x", b"");
    f.s3.page.store(page, Ordering::SeqCst);
    let settings = VolumeSettings {
        cache_max_bytes: Some(600),
        kept_nodes: 12,
        sizes,
        ..f.settings("cache")
    };
    let volume = f.open_as(settings).await.0;
    f.s3.first_byte_ms.store(wait, Ordering::SeqCst);
    let work = programs.into_iter().zip(all).map(|((base, model), steps)| {
        let modes = model.iter().map(|(name, held)| {
            let new = held.as_ref().map_or((Kind::Dir, DIR_MODE), |_| NEW_FILE);
            (name.clone(), new)
        });
        let mut program = Program {
            volume: volume.clone(),
            base,
            modes: modes.collect(),
            model,
            is_alone: false,
        };
        async move {
            for step in steps {
                if program.does(&step).await {
                    program.compare(&step).await;
                }
            }
            program
        }
    });
    let is_done = AtomicBool::new(false);
    let server = async {
        let mut at = 0;
        while !is_done.load(Ordering::SeqCst) {
            match at % 6 {
                0 => drop(volume.flush(false).await),
                1 => drop(volume.refresh(true).await.unwrap()),
                // Rarely enough that a client gets through a directory in between.
                2 if at % 5 == 0 => volume.forget_all(),
                3 => drop(volume.flush(true).await),
                4 => volume.evict(&mut volume.state.lock(), 0),
                _ => volume.age(Duration::from_secs(60)),
            }
            at += 1;
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    };
    let writer = async {
        for (name, is_put) in &theirs {
            let key = format!("team/theirs/{}", NAMES[usize::from(*name)]);
            match is_put {
                true => f.s3.put(&key, &[*name]),
                false => f.s3.remove(&key),
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    let programs = async {
        let ended = futures_util::future::join_all(work).await;
        is_done.store(true, Ordering::SeqCst);
        ended
    };
    let (programs, (), ()) = tokio::join!(programs, server, writer);
    f.s3.first_byte_ms.store(0, Ordering::SeqCst);
    settled(&volume).await;
    assert_eq!(volume.flush(true).await.owed, 0);
    volume.refresh(true).await.unwrap();
    settled(&volume).await;
    volume.check();
    assert_eq!(volume.conflicts(), 0, "nobody else writes what they write");
    drop(volume);
    let fresh = f.open_as(f.settings("fresh")).await.0;
    let theirs: BTreeSet<String> = {
        let keys = f.s3.keys().into_iter();
        let theirs = keys.filter(|key| key.starts_with("team/theirs/") && !key.ends_with('/'));
        theirs.map(|key| key["team/".len()..].to_owned()).collect()
    };
    let last = programs[0].volume.clone();
    for mut program in programs {
        program.is_alone = true;
        for volume in [&last, &fresh] {
            program.volume = volume.clone();
            program.compare(&"the end").await;
            for name in program
                .model
                .keys()
                .filter(|name| program.model[*name].is_some())
            {
                let id = program.at(name).await.unwrap();
                assert_eq!(
                    Some(read_all(volume, id).await),
                    program.model[name],
                    "{name}"
                );
            }
        }
    }
    for volume in [&last, &fresh] {
        let shown = entries(volume).await.into_iter();
        let shown = shown.filter(|(name, entry)| {
            name.starts_with("theirs/") && entry.attributes.kind != Kind::Dir
        });
        assert_eq!(shown.map(|(name, _)| name).collect::<BTreeSet<_>>(), theirs);
    }
}

/// The store lists `d/a` first, which waits to be deleted.
#[tokio::test]
async fn a_file_is_found_again_beside_one_that_was_moved_away() {
    let steps = vec![
        Step::Write(5, 0, vec![0]),
        Step::Flush(true),
        Step::Rename(4, 0),
        Step::Forget,
        Step::ReadAt(5, 0, 0),
    ];
    run(steps, SMALL, Looks::Nothing).await;
}

/// The same for a program that removes the file: the directory is empty then, and stays.
#[tokio::test]
async fn a_file_is_removed_beside_one_that_was_moved_away() {
    let steps = vec![
        Step::Write(5, 0, vec![0]),
        Step::Flush(true),
        Step::Rename(4, 0),
        Step::Forget,
        Step::Remove(5),
    ];
    run(steps, SMALL, Looks::Nothing).await;
}

/// The next server of a session finds a file by its handle where the store lists before it one
/// that waits to be deleted.
#[tokio::test]
async fn a_handle_names_its_file_beside_one_that_was_moved_away() {
    let steps = vec![
        Step::Rename(4, 2),
        Step::Rename(0, 5),
        Step::State(2, 0),
        Step::Flush(false),
        Step::Restart,
    ];
    run(steps, SMALL, Looks::Nothing).await;
}

/// The marker of the directory that had the name before is to be deleted, and not the new one.
#[tokio::test]
async fn a_directory_that_took_the_name_of_another_keeps_its_mode() {
    let steps = vec![
        Step::Rename(0, 4),
        Step::MakeDir(0),
        Step::Rename(0, 2),
        Step::Flush(false),
        Step::Rename(3, 2),
        Step::State(2, 0),
    ];
    run(steps, SMALL, Looks::Names).await;
}

/// The server forgot the mode of `b`, which moves away, and `d` takes the name: its marker is not
/// stored over the one that says the mode.
#[tokio::test]
async fn a_directory_whose_name_another_took_keeps_its_mode() {
    let steps = vec![
        Step::MakeDir(1),
        Step::State(3, 0),
        Step::Flush(false),
        Step::Forget,
        Step::RemoveDir(4),
        Step::Rename(1, 5),
        Step::Rename(3, 1),
    ];
    run(steps, SMALL, Looks::Nothing).await;
}

/// Two directories that the server forgot swap their names: each marker is read before the other
/// one is stored over it, also where the server dies between the two.
#[tokio::test]
async fn directories_that_swap_their_names_keep_their_modes() {
    for ends in [vec![], vec![Step::Restart]] {
        let mut steps = vec![
            Step::MakeDir(1),
            Step::State(1, 7),
            Step::MakeDir(2),
            Step::State(2, 9),
            Step::Flush(true),
            Step::Forget,
            Step::Rename(1, 6),
            Step::Rename(2, 1),
            Step::Rename(6, 2),
        ];
        steps.extend(ends);
        run(steps, SMALL, Looks::Nothing).await;
    }
}

/// The properties below start one for each case.
#[test]
fn a_fake_store_ends_with_its_last_user() {
    let store = FakeS3::start("bucket", "AKENDS");
    let again = store.clone();
    let reached = || std::net::TcpStream::connect(("127.0.0.1", again.port)).is_ok();
    drop(store);
    assert!(reached());
    let port = again.port;
    drop(again);
    let waits = (0..500).any(|_| {
        std::thread::sleep(Duration::from_millis(10));
        std::net::TcpStream::connect(("127.0.0.1", port)).is_err()
    });
    assert!(waits, "the store still accepts after its last user is gone");
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 48, ..ProptestConfig::default() })]

    /// Whatever a guest does, and wherever the daemon dies or the store fails, the volume shows
    /// what a plain directory would, and so does the store in the end.
    #[test]
    fn a_volume_behaves_as_a_plain_directory(steps in steps()) {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(run(steps, Sizes::default(), Looks::Bytes));
    }

    /// The same where the store lists a key at a time.
    #[test]
    fn a_volume_that_knows_little_of_the_store_behaves_as_a_plain_directory(steps in steps()) {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(run(steps, SMALL, Looks::Nothing));
    }

    /// The same for programs beside each other, whatever the server does meanwhile.
    #[test]
    fn programs_that_work_beside_each_other_have_a_plain_directory_each(
        all in proptest::collection::vec(steps(), 3),
        theirs in proptest::collection::vec((0..4u8, any::<bool>()), 0..20),
        page in prop_oneof![Just(1usize), Just(4), Just(50)],
        wait in 0..3u64,
    ) {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(run_beside(all, theirs, page, wait));
    }

    /// The same where a file has many parts, of which the cache lacks some.
    #[test]
    fn a_volume_that_has_parts_of_its_files_behaves_as_a_plain_directory(steps in steps()) {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(run(steps, SMALL, Looks::Names));
    }
}
