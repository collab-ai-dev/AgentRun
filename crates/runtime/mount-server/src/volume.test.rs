#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;
use crate::fake_s3::FakeS3;
use crate::protocol::{Secret, StoreSpec};

const ROOT_CALLER: Caller = Caller { uid: 0, gid: 0 };

struct Fixture {
    s3: FakeS3,
    dir: tempfile::TempDir,
}

impl Fixture {
    fn new() -> Fixture {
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

    async fn open_with(&self, cookie: u64, max: Option<u64>, read_only: bool) -> (Volume, bool) {
        Volume::open(
            self.store(),
            VolumeSettings {
                cache: self.dir.path().join("cache"),
                read_only,
                cache_max_bytes: max,
                cookie,
                fsid: 9,
            },
        )
        .await
        .unwrap()
    }

    async fn open(&self) -> Volume {
        self.open_with(1, None, false).await.0
    }
}

fn set() -> SetAttributes {
    SetAttributes::default()
}

async fn read_all(volume: &Volume, id: u64) -> Vec<u8> {
    let (bytes, eof) = volume.read(id, 0, 1 << 20).await.unwrap();
    assert!(eof);
    bytes
}

fn path(volume: &Volume, key: &str) -> Answer<u64> {
    let mut at = ROOT;
    for part in key.split('/') {
        at = volume.lookup(at, part)?;
    }
    Ok(at)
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
    let (entries, eof) = volume.read_dir(ROOT, 0, 100).unwrap();
    assert!(eof);
    let names: Vec<_> = entries.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, [".", "..", "a.txt", "empty", "notes"]);
    // A listing goes on from a cookie.
    let (rest, _) = volume.read_dir(ROOT, entries[2].cookie, 100).unwrap();
    assert_eq!(rest[0].name, "empty");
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
            owed: 0,
            refused: false
        }
    );
    assert_eq!(f.s3.get("team/new.txt").unwrap(), b"hello world");
    assert!(!f.dir.path().join("cache").join(Journal::FILE).exists());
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
        assert_eq!(volume.set_attributes(id, long).await, Err(Status::FBig));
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
    volume.remove(d, "only.txt").unwrap();
    assert_eq!(volume.remove(d, "only.txt"), Err(Status::NoEnt));
    volume.rmdir(ROOT, "gone").unwrap();
    volume.flush(true).await;
    assert_eq!(f.s3.keys(), vec!["team/d/".to_owned()]);
    // `d` is empty and kept; now it goes.
    let fresh = f.open().await;
    assert!(path(&fresh, "d").is_ok());
    fresh.rmdir(ROOT, "d").unwrap();
    fresh.flush(true).await;
    assert!(f.s3.keys().is_empty());
}

#[tokio::test]
async fn a_directory_with_entries_is_not_removed() {
    let f = Fixture::new();
    f.s3.put("team/d/x", b"x");
    let volume = f.open().await;
    assert_eq!(volume.rmdir(ROOT, "d"), Err(Status::NotEmpty));
    assert_eq!(volume.remove(ROOT, "d"), Err(Status::IsDir));
    let d = path(&volume, "d").unwrap();
    assert_eq!(volume.rmdir(d, "x"), Err(Status::NotDir));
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
    volume.mkdir(ROOT, "full", set(), ROOT_CALLER).unwrap();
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
        volume.mkdir(ROOT, "made", set(), ROOT_CALLER).unwrap();
        volume.remove(ROOT, "doomed.txt").unwrap();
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
            owed: 0,
            refused: false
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
        volume.mkdir(ROOT, "d", set(), ROOT_CALLER),
        Err(Status::Rofs)
    );
    assert_eq!(volume.remove(ROOT, "r.txt"), Err(Status::Rofs));
    assert_eq!(volume.access(id, ROOT_CALLER, 0x3f).unwrap() & 0x1c, 0);
    assert_eq!(read_all(&volume, id).await, b"r");
}

#[tokio::test]
async fn handles_of_another_server_are_stale_and_creates_are_checked() {
    let f = Fixture::new();
    let volume = f.open().await;
    let handle = volume.handle(ROOT);
    assert_eq!(volume.node_of(&handle), Ok(ROOT));
    let mut other = handle;
    other[0] ^= 1;
    assert_eq!(volume.node_of(&other), Err(Status::Stale));
    assert_eq!(volume.node_of(&handle[..8]), Err(Status::BadHandle));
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
    volume.remove(ROOT, "e").unwrap();
    assert_eq!(volume.node_of(&removed), Err(Status::Stale));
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
    f.s3.objects.lock().remove("team/removed.txt");
    f.s3.objects.lock().remove("team/dir/inner.txt");
    assert!(volume.refresh().await.unwrap() >= 4);
    assert_eq!(read_all(&volume, changed).await, b"version two");
    let added = path(&volume, "new/added.txt").unwrap();
    assert_eq!(read_all(&volume, added).await, b"added");
    assert_eq!(volume.lookup(ROOT, "removed.txt"), Err(Status::NoEnt));
    assert_eq!(volume.lookup(ROOT, "dir"), Err(Status::NoEnt));
    // What this server owes the store stays.
    assert_eq!(read_all(&volume, mine).await, b"owed");
    assert_eq!(volume.owed(), 1);
}
