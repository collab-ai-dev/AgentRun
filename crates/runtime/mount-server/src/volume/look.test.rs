use std::sync::atomic::Ordering;
use std::time::Duration;

use super::super::tests::{Fixture, make, path, read_all, set, settled};
use super::super::{
    Caller, CreateHow, FILE_MODE, Kind, MAX_LINK, SetAttributes, SetTime, Told, VolumeSettings,
};
use super::*;
use crate::fake_s3::Failure;

const CALLER: Caller = Caller { uid: 7, gid: 8 };

const OLD: Time = Time {
    seconds: 86_400,
    nanos: 5,
};

fn mode(mode: u32) -> SetAttributes {
    SetAttributes {
        mode: Some(mode),
        ..set()
    }
}

async fn told(volume: &Volume, name: &str) -> Attributes {
    let id = match name {
        "" => ROOT,
        name => path(volume, name).unwrap(),
    };
    volume.asked(id).await.unwrap()
}

/// How often the store was asked for each kind of request.
fn count(log: &[String], method: &str) -> usize {
    let begins = |done: &&String| done.starts_with(&format!("{method} "));
    log.iter().filter(begins).count()
}

async fn stored(volume: &Volume) {
    let flushed = volume.flush(true).await;
    assert_eq!((flushed.owed, flushed.conflicts), (0, 0), "{flushed:?}");
}

/// What a sandbox finds after it went to another node, whose server has nothing but the store.
#[tokio::test]
async fn another_node_shows_the_modes_the_owners_the_times_and_the_links() {
    let f = Fixture::new();
    f.s3.put("team/theirs", b"theirs");
    f.s3.put("team/implied/file", b"x");
    let volume = f.open().await;
    let script = make(&volume, "script", b"#!/bin/sh").await;
    let dir = volume
        .mkdir(ROOT, "dir", mode(0o755), CALLER)
        .await
        .unwrap();
    let below = volume.create(dir, "below", CreateHow::Unchecked(mode(0o644)), CALLER);
    below.await.unwrap();
    let target = b"../a \xff target";
    let link = volume.symlink(dir, "link", target, mode(0), CALLER).await;
    link.unwrap();
    stored(&volume).await;
    let dated = SetAttributes {
        mtime: SetTime::Client(OLD),
        atime: SetTime::Client(Time { nanos: 6, ..OLD }),
        ..mode(0o750)
    };
    volume.set_attributes(script, dated, None).await.unwrap();
    for name in ["theirs", "implied", "dir"] {
        let owned = SetAttributes {
            uid: Some(1_000),
            mtime: SetTime::Client(OLD),
            ..mode(0o500)
        };
        let id = path(&volume, name).unwrap();
        volume.set_attributes(id, owned, None).await.unwrap();
    }
    volume
        .set_attributes(ROOT, mode(0o711), None)
        .await
        .unwrap();
    stored(&volume).await;
    let names = [
        "",
        "script",
        "theirs",
        "implied",
        "dir",
        "dir/below",
        "dir/link",
    ];
    let next = f.open_as(f.settings("other")).await.0;
    for name in names {
        let (one, other) = (told(&volume, name).await, told(&next, name).await);
        let of = |a: &Attributes| (a.kind, a.mode, a.uid, a.gid, a.size);
        assert_eq!(of(&one), of(&other), "{name}");
        if !name.is_empty() && name != "dir" {
            assert_eq!(one.mtime, other.mtime, "{name}");
        }
    }
    let other = told(&next, "script").await;
    assert_eq!(
        (other.mode, other.mtime, other.atime.nanos),
        (0o750, OLD, 6)
    );
    let link = told(&next, "dir/link").await;
    assert_eq!((link.kind, link.uid, link.size), (Kind::Link, 7, 13));
    let read = next.read_link(link.fileid).await;
    assert_eq!(read.unwrap(), target);
    // The names and the forms that other tools have for them.
    let said = f.s3.metadata("team/script").unwrap();
    assert_eq!(said["file-permissions"], "0100750");
    assert_eq!(said["file-mtime"], "86400000000005ns");
    let said = f.s3.metadata("team/dir/link").unwrap();
    assert_eq!(
        (&*said["file-permissions"], &*said["file-owner"]),
        ("0120777", "7")
    );
    assert_eq!(f.s3.get("team/dir/link").unwrap(), target);
    let said = f.s3.metadata("team/implied/").unwrap();
    assert_eq!(
        (&*said["file-permissions"], &*said["file-owner"]),
        ("0040500", "1000")
    );
    assert_eq!(
        f.s3.metadata("team/").unwrap()["file-permissions"],
        "0040711"
    );
}

#[tokio::test]
async fn a_change_of_the_mode_sends_no_byte_and_leaves_what_others_said() {
    let f = Fixture::new();
    let bytes = vec![3; 18];
    let said = [
        ("other", "stays"),
        ("file-owner", "44"),
        ("file-mtime", "5ns"),
    ];
    f.s3.put_with("team/f", &bytes, &said);
    let volume = f.open_small().await;
    let id = path(&volume, "f").unwrap();
    assert_eq!(read_all(&volume, id).await, bytes);
    volume.set_attributes(id, mode(0o400), None).await.unwrap();
    f.s3.take_log();
    f.s3.sent.store(0, Ordering::SeqCst);
    stored(&volume).await;
    assert_eq!(f.s3.take_log(), ["HEAD team/f", "COPY team/f"]);
    assert_eq!(f.s3.received.load(Ordering::SeqCst), 0);
    let now = f.s3.metadata("team/f").unwrap();
    assert_eq!((&*now["other"], &*now["file-owner"]), ("stays", "44"));
    assert_eq!(
        (&*now["file-permissions"], &*now["file-mtime"]),
        ("0100400", "5ns")
    );
    // The cache still has the file, and the store's next listing says nothing new.
    assert_eq!(volume.refresh(true).await.unwrap(), 0);
    assert_eq!(read_all(&volume, id).await, bytes);
    assert_eq!(f.s3.sent.load(Ordering::SeqCst), 0);
    // Nothing changes, so nothing is owed.
    volume.set_attributes(id, mode(0o400), None).await.unwrap();
    assert_eq!(volume.owed(), 0);
    volume.check();
}

#[tokio::test]
async fn a_large_file_is_copied_in_parts_for_its_new_mode() {
    let f = Fixture::new();
    f.s3.put("team/f", &[3; 90]);
    let volume = f.open_small().await;
    let id = path(&volume, "f").unwrap();
    volume.set_attributes(id, mode(0o400), None).await.unwrap();
    stored(&volume).await;
    assert_eq!(f.s3.received.load(Ordering::SeqCst), 0);
    assert_eq!(f.s3.get("team/f").unwrap(), [3; 90]);
    assert_eq!(
        f.s3.metadata("team/f").unwrap()["file-permissions"],
        "0100400"
    );
    volume.check();
}

#[tokio::test]
async fn a_store_that_copies_nothing_gets_the_file_with_its_new_mode() {
    let f = Fixture::new();
    f.s3.copies.store(false, Ordering::SeqCst);
    f.s3.put("team/f", &[3; 18]);
    let volume = f.open_small().await;
    let id = path(&volume, "f").unwrap();
    volume.set_attributes(id, mode(0o400), None).await.unwrap();
    stored(&volume).await;
    assert_eq!(
        f.s3.metadata("team/f").unwrap()["file-permissions"],
        "0100400"
    );
    // It knows conditional writes all the same.
    let other = make(&volume, "g", b"mine").await;
    f.s3.put("team/g", b"theirs");
    volume.write(other, 0, b"M").await.unwrap();
    assert_eq!(volume.flush(true).await.conflicts, 1);
    assert_eq!(f.s3.get("team/g").unwrap(), b"theirs");
}

/// The answer that brings a small file's bytes says the rest of it too.
#[tokio::test]
async fn a_first_use_costs_one_request() {
    let f = Fixture::new();
    let said = [("file-permissions", "0100700")];
    f.s3.put_with("team/small", b"small", &said);
    f.s3.put_with("team/large", &[1; 100_000], &said);
    f.s3.put_with("team/empty", b"", &said);
    f.s3.put_with("team/dir/", b"", &[("file-permissions", "0040700")]);
    f.s3.put("team/implied/file", b"x");
    let volume = f.open_as(f.settings("cache")).await.0;
    f.s3.take_log();
    volume.read_dir(ROOT, 0, 100).await.unwrap();
    assert!(f.s3.take_log().is_empty(), "a listing asks nothing");
    for (name, want) in [
        ("small", Some("GET team/small")),
        ("large", Some("HEAD team/large")),
        ("empty", Some("HEAD team/empty")),
        ("dir", Some("HEAD team/dir/")),
        ("implied", None),
    ] {
        let id = path(&volume, name).unwrap();
        for _ in 0..3 {
            let mode = volume.asked(id).await.unwrap().mode;
            assert_eq!(mode, if want.is_some() { 0o700 } else { 0o777 }, "{name}");
        }
        // The listing's order may have the neighbours looked at ahead.
        settled(&volume).await;
        let log = f.s3.take_log();
        let own = log
            .iter()
            .filter(|done| done.ends_with(name) || done.ends_with("dir/"));
        assert!(own.count() <= 1, "{log:?}");
    }
    let small = path(&volume, "small").unwrap();
    assert_eq!(read_all(&volume, small).await, b"small");
    assert!(f.s3.take_log().is_empty(), "the look brought it");
}

/// `ls -l`: the entries are looked at beside each other, and each of them once.
#[tokio::test]
async fn a_client_that_goes_through_a_directory_waits_for_few_looks() {
    let f = Fixture::new();
    const FILES: usize = 200;
    for file in 0..FILES {
        f.s3.put(&format!("team/{file}"), b"");
    }
    let volume = f.open().await;
    let (entries, _) = volume.read_dir(ROOT, 2, FILES).await.unwrap();
    f.s3.take_log();
    f.s3.first_byte_ms.store(5, Ordering::SeqCst);
    let began = std::time::Instant::now();
    for entry in &entries {
        volume.asked(entry.id).await.unwrap();
    }
    let took = began.elapsed();
    let log = f.s3.take_log();
    assert_eq!(count(&log, "HEAD"), FILES);
    // One after the other they take a second at least.
    assert!(took.as_millis() < 700, "{took:?}");
}

#[tokio::test]
async fn a_client_that_looks_here_and_there_has_nothing_looked_at_ahead() {
    let f = Fixture::new();
    for file in 0..100 {
        f.s3.put(&format!("team/{file:02}"), b"");
    }
    let volume = f.open().await;
    let (entries, _) = volume.read_dir(ROOT, 2, 100).await.unwrap();
    f.s3.take_log();
    for at in [50, 10, 70, 20, 90, 40] {
        volume.asked(entries[at].id).await.unwrap();
    }
    assert_eq!(count(&f.s3.take_log(), "HEAD"), 6);
}

/// A shell's `cat *` goes by the names, and the listing by its own order.
#[tokio::test]
async fn a_client_that_goes_by_the_names_waits_for_few_looks() {
    let f = Fixture::new();
    const FILES: usize = 300;
    for file in 0..FILES {
        f.s3.put(&format!("team/{file:03}"), b"");
    }
    let volume = f.open().await;
    f.s3.take_log();
    f.s3.first_byte_ms.store(5, Ordering::SeqCst);
    let began = std::time::Instant::now();
    for file in 0..FILES {
        told(&volume, &format!("{file:03}")).await;
    }
    let took = began.elapsed();
    settled(&volume).await;
    assert_eq!(count(&f.s3.take_log(), "HEAD"), FILES);
    assert!(took.as_millis() < 1_000, "{took:?}");
}

/// A program that reads the small files of a directory, in the listing's order and by the names,
/// also where it looked at all of them before.
#[tokio::test]
async fn a_client_that_reads_a_directory_waits_for_few_files() {
    const FILES: usize = 300;
    let f = Fixture::new();
    for file in 0..FILES {
        f.s3.put(&format!("team/{file:03}"), file.to_string().as_bytes());
    }
    f.s3.put("team/large", &vec![1; 200_000]);
    for (is_by_name, has_looked) in [(false, false), (true, false), (false, true), (true, true)] {
        f.s3.first_byte_ms.store(0, Ordering::SeqCst);
        let cache = format!("cache-{is_by_name}-{has_looked}");
        let volume = f.open_as(f.settings(&cache)).await.0;
        let (mut entries, _) = volume.read_dir(ROOT, 2, FILES + 1).await.unwrap();
        entries.retain(|entry| entry.name != "large");
        if is_by_name {
            entries.sort_by(|one, other| one.name.cmp(&other.name));
        }
        if has_looked {
            for entry in &entries {
                volume.asked(entry.id).await.unwrap();
            }
            settled(&volume).await;
        }
        // A look that the client waited for brought the bytes too.
        let there = count(&f.s3.take_log(), "GET");
        assert!(there < FILES / 3, "{there}");
        f.s3.first_byte_ms.store(5, Ordering::SeqCst);
        let began = std::time::Instant::now();
        for entry in &entries {
            let id = volume.find(ROOT, &entry.name).await.unwrap();
            let want: usize = entry.name.parse().unwrap();
            assert_eq!(read_all(&volume, id).await, want.to_string().as_bytes());
        }
        let took = began.elapsed();
        settled(&volume).await;
        let log = f.s3.take_log();
        let fetched = there + count(&log, "GET");
        assert_eq!(fetched, FILES, "each file once, and not the large one");
        assert!(count(&log, "HEAD") <= 8, "{}", count(&log, "HEAD"));
        // One after the other they take a second and a half at least.
        assert!(
            took.as_millis() < 1_000,
            "{is_by_name} {has_looked} {took:?}"
        );
        volume.check();
    }
}

/// `find -type f`: it wants the kind of every entry, and goes from directory to directory.
#[tokio::test]
async fn a_client_that_goes_through_a_tree_waits_for_few_looks() {
    const DIRS: usize = 100;
    let f = Fixture::new();
    for dir in 0..DIRS {
        for file in 0..3 {
            f.s3.put(&format!("team/tree/{dir}/{file}"), b"x");
        }
        f.s3.put(&format!("team/tree/a-file-{dir}"), b"");
    }
    f.s3.put("team/tree/7/link", b"0");
    let volume = f.open().await;
    let tree = path(&volume, "tree").unwrap();
    f.s3.take_log();
    f.s3.first_byte_ms.store(5, Ordering::SeqCst);
    let began = std::time::Instant::now();
    let (mut files, mut waited) = (0, 0);
    let mut left = vec![tree];
    while let Some(dir) = left.pop() {
        let (entries, _) = volume.read_dir(dir, 2, usize::MAX).await.unwrap();
        volume.lists(dir);
        for entry in entries.iter().rev() {
            if entry.told == Told::Nothing {
                waited += 1;
            }
            let told = volume.asked(entry.id).await.unwrap();
            match told.kind {
                Kind::Dir => left.push(entry.id),
                _ => files += 1,
            }
        }
    }
    let took = began.elapsed();
    settled(&volume).await;
    assert_eq!(files, DIRS * 4 + 1);
    let log = f.s3.take_log();
    assert_eq!(
        count(&log, "HEAD") + count(&log, "GET"),
        DIRS * 4 + 1,
        "each once"
    );
    assert!(waited < 100, "{waited}");
    // One after the other they take two seconds at least.
    assert!(took.as_millis() < 1_000, "{took:?}");
    volume.check();
}

/// A program that wants the names alone has no more looked at than the first entries.
#[tokio::test]
async fn a_listing_of_a_large_directory_looks_at_its_first_entries() {
    let f = Fixture::new();
    for file in 0..900 {
        f.s3.put(&format!("team/d/{file}"), b"x");
    }
    let volume = f.open().await;
    let dir = path(&volume, "d").unwrap();
    f.s3.take_log();
    for _ in 0..3 {
        volume.read_dir(dir, 0, usize::MAX).await.unwrap();
        volume.lists(dir);
        settled(&volume).await;
    }
    assert!(count(&f.s3.take_log(), "HEAD") <= 3 * 64);
}

#[tokio::test]
async fn a_listing_says_what_it_knows() {
    let f = Fixture::new();
    f.s3.put("team/small", b"x");
    f.s3.put("team/large", &vec![1; MAX_LINK + 1]);
    f.s3.put("team/dir/", b"");
    let volume = f.open().await;
    volume.asked(path(&volume, "small").unwrap()).await.unwrap();
    f.s3.put("team/other", b"x");
    volume.refresh(true).await.unwrap();
    let (entries, _) = volume.read_dir(ROOT, 2, 100).await.unwrap();
    let told = |name: &str| {
        let mut entries = entries.iter();
        let entry = entries.find(|entry| entry.name == name).unwrap();
        (entry.told, entry.attributes.kind)
    };
    assert_eq!(told("small"), (Told::All, Kind::File));
    assert_eq!(told("large"), (Told::Kind, Kind::File));
    assert_eq!(told("dir"), (Told::Kind, Kind::Dir));
    assert_eq!(told("other").0, Told::Nothing, "it may be a link");
}

#[tokio::test]
async fn what_another_writer_says_of_a_file_is_seen() {
    let f = Fixture::new();
    f.s3.put("team/f", b"same");
    f.s3.put("team/dir/", b"");
    for name in ["f", "dir/"] {
        f.s3.date(&format!("team/{name}"), 1_000);
    }
    let volume = f.open().await;
    let before = told(&volume, "f").await;
    assert_eq!((before.mode, before.mtime.seconds), (FILE_MODE, 1_000));
    told(&volume, "dir").await;
    let said = [("file-permissions", "0100711"), ("file-owner", "9")];
    f.s3.put_with("team/f", b"same", &said);
    f.s3.put_with("team/dir/", b"", &said);
    f.s3.take_log();
    volume.refresh(true).await.unwrap();
    let after = told(&volume, "f").await;
    assert_eq!((after.mode, after.uid), (0o711, 9));
    assert!(after.ctime > before.ctime);
    assert_eq!(told(&volume, "dir").await.mode, 0o711);
    let log = f.s3.take_log();
    let asked = (count(&log, "LIST"), count(&log, "GET"));
    assert_eq!(asked, (1, 0), "{log:?}");
    // Its marker goes.
    f.s3.remove("team/f");
    assert_eq!(volume.refresh(true).await.unwrap(), 1);
}

/// A change of the mode is of whatever the file is by the time that it is stored.
#[tokio::test]
async fn a_new_mode_goes_over_a_version_that_another_writer_stored() {
    for is_gone in [false, true] {
        let f = Fixture::new();
        f.s3.put("team/f", b"first");
        let volume = f.open().await;
        let id = path(&volume, "f").unwrap();
        volume.set_attributes(id, mode(0o400), None).await.unwrap();
        if is_gone {
            f.s3.remove("team/f");
        } else {
            f.s3.put_with("team/f", b"another", &[("file-group", "3")]);
        }
        stored(&volume).await;
        volume.check();
        if is_gone {
            assert_eq!(path(&volume, "f"), Err(Status::NoEnt));
            continue;
        }
        let after = volume.asked(id).await.unwrap();
        assert_eq!((after.mode, after.gid, after.size), (0o400, 3, 7));
        assert_eq!(read_all(&volume, id).await, b"another");
        assert_eq!(f.s3.get("team/f").unwrap(), b"another");
        let said = f.s3.metadata("team/f").unwrap();
        assert_eq!(
            (&*said["file-permissions"], &*said["file-group"]),
            ("0100400", "3")
        );
    }
}

/// A file that is cut and written anew has its mode still, and so has one that is renamed.
#[tokio::test]
async fn a_file_that_nobody_looked_at_keeps_what_its_object_says() {
    let f = Fixture::new();
    let said = [("file-permissions", "0100700"), ("file-owner", "9")];
    for name in ["cut", "written", "moved", "large"] {
        let bytes = vec![1; if name == "large" { 70 } else { 12 }];
        f.s3.put_with(&format!("team/{name}"), &bytes, &said);
    }
    let volume = f.open_small().await;
    let id = |name: &str| path(&volume, name).unwrap();
    let cut = SetAttributes {
        size: Some(0),
        ..set()
    };
    let how = CreateHow::Unchecked(cut);
    volume.create(ROOT, "cut", how, CALLER).await.unwrap();
    volume.write(id("written"), 3, b"new").await.unwrap();
    for (from, to) in [("moved", "moved.new"), ("large", "large.new")] {
        volume.rename(ROOT, from, ROOT, to).await.unwrap();
    }
    stored(&volume).await;
    for name in ["cut", "written", "moved.new", "large.new"] {
        let said = f.s3.metadata(&format!("team/{name}")).unwrap();
        assert_eq!(said["file-permissions"], "0100700", "{name}");
        assert_eq!(said["file-owner"], "9", "{name}");
    }
    volume.check();
}

#[tokio::test]
async fn a_directory_that_moves_takes_its_mode_along() {
    for restarts in [false, true] {
        let f = Fixture::new();
        for (dir, mode) in [("a/", "0040700"), ("a/b/", "0040750")] {
            f.s3.put_with(&format!("team/{dir}"), b"", &[("file-permissions", mode)]);
        }
        let mut volume = f.open().await;
        volume.rename(ROOT, "a", ROOT, "z").await.unwrap();
        // The store is away for the new markers: the old ones stay until they were read.
        f.s3.fail("HEAD", "/a/", 1, Failure::Refused(400, "Nope"));
        f.s3.fail("PUT", "/z/b/", 1, Failure::Refused(400, "Nope"));
        assert_ne!(volume.flush(true).await.owed, 0);
        assert!(f.s3.get("team/a/").is_some());
        if restarts {
            drop(volume);
            volume = f.open().await;
        }
        stored(&volume).await;
        assert_eq!(f.s3.keys(), ["team/z/", "team/z/b/"]);
        let next = f.open_as(f.settings("other")).await.0;
        assert_eq!(told(&next, "z").await.mode, 0o700, "{restarts}");
        assert_eq!(told(&next, "z/b").await.mode, 0o750, "{restarts}");
    }
}

/// A daemon that dies right after a client was answered, and a server that no client of the one
/// before asks.
#[tokio::test]
async fn the_journal_says_what_the_store_lacks() {
    let f = Fixture::new();
    f.s3.put("team/f", b"theirs");
    let volume = f.open().await;
    let own = make(&volume, "own", b"own").await;
    let dated = SetAttributes {
        mtime: SetTime::Client(OLD),
        ..mode(0o600)
    };
    for id in [own, path(&volume, "f").unwrap()] {
        volume.set_attributes(id, dated, None).await.unwrap();
    }
    volume
        .symlink(ROOT, "link", b"to", set(), CALLER)
        .await
        .unwrap();
    volume
        .mkdir(ROOT, "dir", mode(0o700), CALLER)
        .await
        .unwrap();
    // A write after the time was set has its own.
    let later = make(&volume, "later", b"x").await;
    volume.set_attributes(later, dated, None).await.unwrap();
    volume.write(later, 0, b"y").await.unwrap();
    let names = ["own", "f", "link", "dir", "later"];
    let mut before = Vec::new();
    for name in names {
        before.push(told(&volume, name).await);
    }
    drop(volume);
    let settings = VolumeSettings {
        cookie: None,
        ..f.settings("cache")
    };
    let next = f.open_as(settings).await.0;
    for sent in [false, true] {
        for (name, before) in names.iter().zip(&before) {
            let after = told(&next, name).await;
            let of = |a: &Attributes| (a.kind, a.mode, a.uid, a.gid);
            assert_eq!(of(&after), of(before), "{name} {sent}");
            match *name {
                "own" | "f" => assert_eq!(after.mtime, OLD),
                "later" => assert!(after.mtime.seconds > OLD.seconds),
                _ => {}
            }
        }
        stored(&next).await;
    }
    next.check();
    assert_eq!(
        f.s3.metadata("team/f").unwrap()["file-permissions"],
        "0100600"
    );
}

/// A volume whose objects are to say nothing: no request beside a listing, and a change that
/// holds until the server ends.
#[tokio::test]
async fn a_volume_that_keeps_no_attributes_asks_for_none() {
    let f = Fixture::new();
    f.s3.put_with("team/f", &[1; 100_000], &[("file-permissions", "0100700")]);
    let settings = || VolumeSettings {
        keep_attributes: false,
        cookie: Some(1),
        ..f.settings("cache")
    };
    let volume = f.open_as(settings()).await.0;
    f.s3.take_log();
    assert_eq!(told(&volume, "f").await.mode, FILE_MODE);
    let id = path(&volume, "f").unwrap();
    volume.set_attributes(id, mode(0o400), None).await.unwrap();
    assert_eq!(volume.owed(), 0);
    let link = volume.symlink(ROOT, "link", b"to", set(), CALLER).await;
    assert_eq!(link, Err(Status::Perm));
    make(&volume, "own", b"own").await;
    stored(&volume).await;
    assert_eq!(f.s3.take_log(), ["PUT team/own"]);
    let said = f.s3.metadata("team/own").unwrap();
    assert_eq!(said.keys().collect::<Vec<_>>(), ["agentrun-upload"]);
    drop(volume);
    let next = f.open_as(settings()).await.0;
    assert_eq!(told(&next, "f").await.mode, 0o400, "for the same client");
}

#[tokio::test]
async fn links_that_other_tools_stored_are_links() {
    let f = Fixture::new();
    f.s3.put_with("team/link", b"to/there", &[("file-permissions", "0120777")]);
    // One without a target is a file.
    f.s3.put_with("team/none", b"", &[("file-permissions", "0120777")]);
    let volume = f.open().await;
    let id = volume.find(ROOT, "link").await.unwrap();
    assert_eq!(volume.attributes(id).unwrap().kind, Kind::Link);
    assert_eq!(volume.read_link(id).await.unwrap(), b"to/there");
    assert_eq!(volume.write(id, 0, b"x").await, Err(Status::Inval));
    let none = volume.find(ROOT, "none").await.unwrap();
    assert_eq!(volume.attributes(none).unwrap().kind, Kind::File);
    assert_eq!(volume.read_link(none).await, Err(Status::Inval));
    let long = vec![b'x'; MAX_LINK + 1];
    let made = volume.symlink(ROOT, "long", &long, set(), CALLER).await;
    assert_eq!(made, Err(Status::NameTooLong));
    let made = volume.symlink(ROOT, "link", b"x", set(), CALLER).await;
    assert_eq!(made, Err(Status::Exist));
}

/// A store that is away has the client wait, and one that refuses the credential fails it.
#[tokio::test]
async fn a_look_that_fails_says_so_and_the_next_call_looks_again() {
    let f = Fixture::new();
    f.s3.put("team/f", &[1; 100_000]);
    let volume = f.open_as(f.settings("cache")).await.0;
    for (failure, status) in [
        (Failure::Refused(503, "SlowDown"), Status::Jukebox),
        (Failure::Refused(403, "AccessDenied"), Status::Io),
    ] {
        f.s3.fail("HEAD", "/f", 6, failure);
        assert_eq!(volume.find(ROOT, "f").await, Err(status));
        while volume.find(ROOT, "f").await.is_err() {}
        volume
            .state
            .lock()
            .nodes
            .values_mut()
            .for_each(|n| n.is_old());
    }
    // It went before it was looked at.
    f.s3.remove("team/f");
    assert_eq!(volume.find(ROOT, "f").await, Err(Status::NoEnt));
    assert_eq!(volume.owed(), 0);
}

#[tokio::test]
async fn nothing_is_looked_at_ahead_while_the_store_is_away() {
    let f = Fixture::new();
    for file in 0..9 {
        f.s3.put(&format!("team/d/{file}"), b"x");
    }
    let volume = f.open().await;
    let dir = path(&volume, "d").unwrap();
    f.s3.take_log();
    let until = Instant::now() + Duration::from_secs(60);
    volume.state.lock().away = Some(until);
    volume.lists(dir);
    settled(&volume).await;
    assert_eq!(f.s3.take_log(), [""; 0]);
    volume.state.lock().away = None;
    volume.lists(dir);
    settled(&volume).await;
    assert_eq!(f.s3.take_log().len(), 9);
}
