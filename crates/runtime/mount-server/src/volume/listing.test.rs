use std::collections::BTreeSet;
use std::sync::atomic::Ordering;

use super::super::tests::{Fixture, SMALL, at, make, path, read_all, set, settled};
use super::super::{Caller, CreateHow, Kind, VolumeSettings};
use super::*;
use crate::fake_s3::Failure;

const CALLER: Caller = Caller { uid: 0, gid: 0 };

impl Volume {
    /// Has every directory be listed `by` earlier than it was.
    pub(in crate::volume) fn age(&self, by: Duration) {
        let mut state = self.state.lock();
        for list in state.nodes.values_mut().filter_map(|n| n.list.as_mut()) {
            let earlier = |at: Instant| at.checked_sub(by).unwrap();
            list.at = list.at.map(earlier);
            list.asked = list.asked.map(earlier);
            list.ahead.began = list.ahead.began.map(earlier);
        }
    }
}

pub(in crate::volume) async fn names(volume: &Volume, dir: u64) -> BTreeSet<String> {
    let (entries, _) = volume.read_dir(dir, 2, usize::MAX).await.unwrap();
    entries.into_iter().map(|entry| entry.name).collect()
}

/// A volume of a store that lists `page` keys at a time.
async fn paged(f: &Fixture, page: usize) -> Volume {
    f.s3.page.store(page, Ordering::SeqCst);
    let settings = VolumeSettings {
        sizes: SMALL,
        ..f.settings("cache")
    };
    let volume = f.open_as(settings).await.0;
    f.s3.take_log();
    volume
}

#[tokio::test]
async fn a_mount_takes_two_requests_whatever_the_store_holds() {
    let f = Fixture::new();
    for file in 0..30_000 {
        f.s3.put(&format!("team/{}/{file}", file % 30), b"");
    }
    let volume = f.open().await;
    assert_eq!(f.s3.take_log(), ["LIST team/", "LIST team/*"]);
    assert_eq!(names(&volume, ROOT).await.len(), 30);
    assert_eq!(f.s3.take_log(), [""; 0], "its entries are known");
    // A directory of it: one page of it, then the other.
    let id = path(&volume, "7").unwrap();
    assert_eq!(
        volume.attributes(id).unwrap().nlink,
        1,
        "it is not known how many are in it"
    );
    assert_eq!(names(&volume, id).await.len(), 1_000);
    assert_eq!(f.s3.take_log(), ["LIST team/7/"]);
    assert_eq!(volume.attributes(id).unwrap().nlink, 2);
    // One that has more entries than a page.
    for file in 0..5_000 {
        f.s3.put(&format!("team/{file:05}"), b"");
    }
    let volume = f.open_as(f.settings("other")).await.0;
    assert_eq!(f.s3.take_log(), ["LIST team/", "LIST team/*"]);
    assert_eq!(names(&volume, ROOT).await.len(), 5_030);
    volume.check();
    // Few keys: one request has them all.
    let few = Fixture::new();
    few.s3.put("team/a/b/c", b"x");
    let volume = few.open().await;
    let deep = at(&volume, "a/b/c").await.unwrap();
    assert_eq!(read_all(&volume, deep).await, b"x");
    assert_eq!(few.s3.take_log(), ["LIST team/", "GET team/a/b/c"]);
}

/// A rename and a removal of what was never listed do what they do for one that was.
#[tokio::test]
async fn a_directory_that_was_never_listed_is_renamed_and_removed() {
    let f = Fixture::new();
    let below = ["deep/er/1", "deep/er/2", "deep/marked/", "x", "y"];
    for file in below {
        f.s3.put(&format!("team/tree/{file}"), file.as_bytes());
        f.s3.put(&format!("team/tree-too/{file}"), file.as_bytes());
    }
    f.s3.put("team/empty/", b"");
    f.s3.put("team/last/one", b"");
    f.s3.put("team/implied/last/", b"");
    let volume = paged(&f, 2).await;
    volume.rename(ROOT, "tree", ROOT, "moved").await.unwrap();
    assert_eq!(volume.rmdir(ROOT, "moved").await, Err(Status::NotEmpty));
    assert_eq!(volume.rmdir(ROOT, "tree-too").await, Err(Status::NotEmpty));
    let onto = volume.rename(ROOT, "empty", ROOT, "tree-too").await;
    assert_eq!(onto, Err(Status::NotEmpty));
    volume.rmdir(ROOT, "empty").await.unwrap();
    // A directory that the store implied by its last entry stays.
    let last = at(&volume, "last").await.unwrap();
    volume.remove(last, "one").await.unwrap();
    let implied = at(&volume, "implied").await.unwrap();
    volume.rename(implied, "last", ROOT, "gone").await.unwrap();
    assert_eq!(volume.flush(true).await.owed, 0);
    settled(&volume).await;
    volume.check();
    let mut want: Vec<String> = Vec::new();
    for dir in ["moved", "tree-too"] {
        want.extend(below.map(|file| format!("team/{dir}/{file}")));
    }
    want.extend(["team/last/", "team/implied/", "team/gone/"].map(String::from));
    want.sort_unstable();
    assert_eq!(f.s3.keys(), want);
    let moved = at(&volume, "moved/deep/er/2").await.unwrap();
    assert_eq!(read_all(&volume, moved).await, b"deep/er/2");
}

/// A client that names a few files of a directory with very many does not wait for all of them.
#[tokio::test]
async fn a_name_of_a_wide_directory_is_asked_for_by_itself() {
    let f = Fixture::new();
    for file in 0..100 {
        f.s3.put(&format!("team/wide/{file:03}"), b"a file");
    }
    f.s3.put("team/wide/dir/below", b"");
    f.s3.put("team/other/x", b"");
    let volume = paged(&f, 10).await;
    let wide = at(&volume, "wide").await.unwrap();
    f.s3.take_log();
    let file = volume.find(wide, "050").await.unwrap();
    let first = f.s3.take_log();
    assert_eq!(first[..2], ["LIST team/wide/", "LIST team/wide/*"]);
    assert_eq!(first.len(), 4, "{first:?}");
    assert_eq!(volume.find(wide, "none").await, Err(Status::NoEnt));
    assert_eq!(f.s3.take_log().len(), 2);
    let dir = volume.find(wide, "dir").await.unwrap();
    assert_eq!(volume.attributes(dir).unwrap().kind, Kind::Dir);
    f.s3.take_log();
    assert_eq!(names(&volume, dir).await, ["below".to_owned()].into());
    assert_eq!(
        f.s3.take_log(),
        [""; 0],
        "the look for it had what is in it"
    );
    // It is read, written, made, removed and renamed as any other.
    assert_eq!(read_all(&volume, file).await, b"a file");
    volume.write(file, 0, b"A").await.unwrap();
    let how = CreateHow::Guarded(set());
    let made = volume.create(wide, "001", how, CALLER).await;
    assert_eq!(made, Err(Status::Exist));
    volume.create(wide, "new", how, CALLER).await.unwrap();
    volume.remove(wide, "002").await.unwrap();
    volume.rename(wide, "003", ROOT, "taken").await.unwrap();
    assert_eq!(volume.flush(true).await.owed, 0);
    settled(&volume).await;
    volume.check();
    let keys = f.s3.keys();
    assert_eq!(
        keys.iter().filter(|key| key.contains("/wide/")).count(),
        100
    );
    assert!(!keys.contains(&"team/wide/".into()), "it was not emptied");
    assert_eq!(f.s3.get("team/wide/050").unwrap(), b"A file");
    // Its entries are not known, so another writer's are seen by a look at each.
    f.s3.put("team/wide/none", b"");
    f.s3.put("team/wide/050", b"theirs");
    f.s3.remove("team/wide/010");
    volume.refresh(true).await.unwrap();
    volume.find(wide, "none").await.unwrap();
    assert_eq!(volume.find(wide, "050").await, Ok(file));
    assert_eq!(read_all(&volume, file).await, b"theirs");
    f.s3.remove("team/wide/050");
    volume.refresh(true).await.unwrap();
    assert_eq!(volume.find(wide, "050").await, Err(Status::NoEnt));
    // One that names many of them has the directory listed.
    for file in 20..40 {
        volume.find(wide, &format!("{file:03}")).await.unwrap();
    }
    settled(&volume).await;
    f.s3.take_log();
    assert_eq!(volume.find(wide, "010").await, Err(Status::NoEnt));
    assert_eq!(names(&volume, wide).await.len(), 99);
    assert_eq!(f.s3.take_log(), [""; 0]);
    volume.check();
}

#[tokio::test]
async fn a_directory_of_more_entries_than_a_volume_takes_gives_its_files_by_name() {
    let f = Fixture::new();
    for file in 0..100 {
        f.s3.put(&format!("team/wide/{file:03}"), b"a file");
    }
    f.s3.page.store(10, Ordering::SeqCst);
    let settings = VolumeSettings {
        sizes: super::super::Sizes { nodes: 50, ..SMALL },
        ..f.settings("cache")
    };
    let volume = f.open_as(settings.clone()).await.0;
    let wide = at(&volume, "wide").await.unwrap();
    for _ in 0..2 {
        assert_eq!(volume.read_dir(wide, 0, 10).await, Err(Status::Io));
    }
    let file = volume.find(wide, "007").await.unwrap();
    let (wide_handle, file) = (volume.handle(wide), volume.handle(file));
    assert!(volume.resolve(&file).await.is_ok());
    drop(volume);
    let volume = f.open_as(settings).await.0;
    let wide = volume.resolve(&wide_handle).await.unwrap();
    for _ in 0..2 {
        assert_eq!(volume.resolve(&file).await, Err(Status::Stale));
    }
    let moved = volume.rename(ROOT, "wide", ROOT, "moved").await;
    assert_eq!(moved, Err(Status::XDev));
    f.s3.take_log();
    for file in 0..30 {
        let id = volume.find(wide, &format!("{file:03}")).await.unwrap();
        assert_eq!(read_all(&volume, id).await, b"a file");
    }
    assert!(!f.s3.take_log().contains(&"LIST team/wide/*".into()));
}

/// `find`, `du`, `git status`: a client that goes through a tree of small directories.
#[tokio::test]
async fn directories_are_listed_ahead_of_a_client_that_goes_through_them() {
    let f = Fixture::new();
    const DIRS: usize = 300;
    for dir in 0..DIRS {
        for file in 0..3 {
            f.s3.put(&format!("team/modules/{dir}/{file}"), b"");
        }
        f.s3.put(&format!("team/other/{dir}"), b"");
    }
    let volume = paged(&f, 60).await;
    let settings = VolumeSettings {
        sizes: super::super::Sizes { names: 8, ..SMALL },
        ..f.settings("walker")
    };
    drop(volume);
    let volume = f.open_as(settings).await.0;
    let modules = at(&volume, "modules").await.unwrap();
    let walk = async || {
        f.s3.take_log();
        let mut files = 0;
        for name in names(&volume, modules).await {
            let dir = volume.find(modules, &name).await.unwrap();
            files += names(&volume, dir).await.len();
        }
        settled(&volume).await;
        volume.check();
        let log = f.s3.take_log();
        let listed = log.iter().filter(|done| done.starts_with("LIST")).count();
        (files, listed, log.len())
    };
    // Every key below takes 15 pages.
    let (files, listed, _) = walk().await;
    assert_eq!(files, DIRS * 3);
    assert!((15..80).contains(&listed), "{listed}");
    let again = walk().await;
    assert_eq!(again, (DIRS * 3, 0, 0), "all of it is known");
    // After a while it is asked for again, in the same way.
    volume.age(HOLDS);
    let (files, listed, _) = walk().await;
    assert_eq!(files, DIRS * 3);
    assert!((15..80).contains(&listed), "{listed}");
}

/// What a client does while the store lists a directory is newer than what the store answers.
#[tokio::test]
async fn a_change_during_a_listing_holds() {
    for is_flushed in [false, true] {
        let f = Fixture::new();
        for name in ["d/stays", "d/goes", "d/moves", "d/sub/x", "e/x", "e/y"] {
            f.s3.put(&format!("team/{name}"), name.as_bytes());
        }
        let volume = f.open().await;
        volume.age(HOLDS);
        f.s3.first_byte_ms.store(200, Ordering::SeqCst);
        let (one, other) = (volume.clone(), volume.clone());
        let listing = tokio::spawn(async move { one.refresh(true).await });
        tokio::time::sleep(Duration::from_millis(50)).await;
        f.s3.first_byte_ms.store(0, Ordering::SeqCst);
        // Its calls do not wait for the listing that is on its way: the store is late.
        other.state.lock().away = Some(Instant::now() + AWAY);
        let d = path(&volume, "d").unwrap();
        volume.remove(d, "goes").await.unwrap();
        volume.rename(d, "moves", ROOT, "moved").await.unwrap();
        volume.rename(d, "sub", ROOT, "sub").await.unwrap();
        make(&volume, "new", b"new").await;
        volume.mkdir(ROOT, "made", set(), CALLER).await.unwrap();
        if is_flushed {
            assert_eq!(volume.flush(true).await.owed, 0);
        }
        listing.await.unwrap().unwrap();
        let of = async |dir| names(&volume, dir).await.into_iter().collect::<Vec<_>>();
        let want = ["d", "e", "made", "moved", "new", "sub"];
        assert_eq!(of(ROOT).await, want, "{is_flushed}");
        assert_eq!(of(d).await, ["stays"], "{is_flushed}");
        assert_eq!(volume.flush(true).await.owed, 0);
        volume.refresh(true).await.unwrap();
        assert_eq!(of(ROOT).await, want);
        volume.check();
    }
}

/// A directory that this server empties, and another writer's file in it: the listing of the
/// directory above names it either way.
#[tokio::test]
async fn a_directory_whose_deletes_are_owed_shows_what_others_have_in_it() {
    let f = Fixture::new();
    for name in ["old/x", "old/y", "other/x", "z"] {
        f.s3.put(&format!("team/{name}"), b"");
    }
    {
        let volume = f.open().await;
        volume.rename(ROOT, "old", ROOT, "new").await.unwrap();
        let other = path(&volume, "other").unwrap();
        volume.remove(other, "x").await.unwrap();
        volume.rmdir(ROOT, "other").await.unwrap();
    }
    // The daemon dies with all of it owed.
    let shown = async |volume: &Volume| names(volume, ROOT).await.into_iter().collect::<Vec<_>>();
    let volume = paged(&f, 2).await;
    assert_eq!(shown(&volume).await, ["new", "z"]);
    drop(volume);
    f.s3.put("team/old/theirs", b"");
    let volume = paged(&f, 2).await;
    assert_eq!(shown(&volume).await, ["new", "old", "z"]);
    let old = at(&volume, "old").await.unwrap();
    assert_eq!(names(&volume, old).await, ["theirs".to_owned()].into());
    assert_eq!(volume.flush(true).await.owed, 0);
    settled(&volume).await;
    volume.check();
    assert_eq!(shown(&volume).await, ["new", "old", "z"]);
}

/// What was listed serves on while the store is away, and is asked for again once it is back.
#[tokio::test]
async fn an_old_listing_is_replaced_and_serves_while_the_store_is_away() {
    let f = Fixture::new();
    f.s3.put("team/d/old", b"x");
    let volume = f.open().await;
    let d = path(&volume, "d").unwrap();
    f.s3.put("team/d/new", b"y");
    assert_eq!(
        volume.find(d, "new").await,
        Err(Status::NoEnt),
        "it was listed just now"
    );
    volume.age(HOLDS);
    volume.find(d, "new").await.unwrap();
    f.s3.put("team/d/newer", b"y");
    volume.age(HOLDS);
    f.s3.fail("GET", "bucket", 10, Failure::Refused(503, "SlowDown"));
    for _ in 0..3 {
        volume.find(d, "old").await.unwrap();
    }
    assert_eq!(volume.find(d, "newer").await, Err(Status::NoEnt));
    volume.state.lock().away = None;
    while volume.find(d, "newer").await.is_err() {
        volume.state.lock().away = None;
    }
    // A directory that nobody knows yet cannot be answered for.
    let next = paged(&f, 1).await;
    f.s3.fail("GET", "bucket", 8, Failure::Refused(503, "SlowDown"));
    assert_eq!(next.find(ROOT, "d").await.map(|_| ()), Ok(()));
    let d = path(&next, "d").unwrap();
    assert_eq!(next.read_dir(d, 0, 10).await, Err(Status::Jukebox));
    f.s3.fail("GET", "bucket", 1, Failure::Refused(403, "AccessDenied"));
    while next.read_dir(d, 0, 10).await.is_err() {}
    settled(&next).await;
    next.check();
}

/// The calls that need one listing share it.
#[tokio::test]
async fn calls_that_need_the_same_listing_wait_for_one() {
    let f = Fixture::new();
    for file in 0..20 {
        f.s3.put(&format!("team/d/{file}"), b"");
        f.s3.put(&format!("team/e/{file}"), b"");
    }
    let volume = paged(&f, 25).await;
    let d = path(&volume, "d").unwrap();
    f.s3.first_byte_ms.store(20, Ordering::SeqCst);
    let calls = (0..10).map(|_| volume.read_dir(d, 0, 100));
    let listed = futures_util::future::join_all(calls).await;
    assert!(
        listed
            .iter()
            .all(|listed| listed.as_ref().unwrap().0.len() == 22)
    );
    assert_eq!(f.s3.take_log(), ["LIST team/d/"]);
}

/// What a client was told of a directory before this server listed it is not what it is told
/// after: it drops what it cached of an earlier server's.
#[tokio::test]
async fn the_first_listing_of_a_directory_changes_its_time() {
    let f = Fixture::new();
    f.s3.put("team/d/x", b"");
    f.s3.put("team/d/y", b"");
    for (name, at) in [("x", 1_000), ("y", 2_000)] {
        f.s3.date(&format!("team/d/{name}"), at);
    }
    let mut last = None;
    for page in [1, 10] {
        f.s3.page.store(page, Ordering::SeqCst);
        let volume = f.open().await;
        let d = at(&volume, "d").await.unwrap();
        let before = volume.asked(d).await.unwrap();
        names(&volume, d).await;
        let after = volume.asked(d).await.unwrap();
        assert_eq!(after.ctime > before.ctime, page == 1);
        assert_eq!(after.mtime.seconds, 2_000, "the time of its newest file");
        assert!(last.is_none_or(|last| after.ctime > last));
        last = Some(after.ctime);
    }
}
