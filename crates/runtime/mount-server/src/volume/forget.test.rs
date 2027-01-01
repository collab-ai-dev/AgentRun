use std::sync::atomic::Ordering;

use super::super::listing::tests::names;
use super::super::tests::{Fixture, SMALL, at, make, read_all, set, settled};
use super::super::{Caller, CreateHow, SetAttributes, Sizes, VolumeSettings};
use super::*;

const CALLER: Caller = Caller { uid: 0, gid: 0 };

/// A volume that keeps `kept` nodes, of a store that lists `page` keys at a time.
async fn keeping(f: &Fixture, kept: usize, page: usize) -> Volume {
    f.s3.page.store(page, Ordering::SeqCst);
    let settings = VolumeSettings {
        kept_nodes: kept,
        sizes: Sizes { names: 8, ..SMALL },
        ..f.settings("cache")
    };
    f.open_as(settings).await.0
}

fn nodes(volume: &Volume) -> usize {
    volume.state.lock().nodes.len()
}

/// The handle by which a client that looks for `key` knows it.
async fn handle(volume: &Volume, key: &str) -> Vec<u8> {
    let id = at(volume, key).await.unwrap();
    volume.handle(id).to_vec()
}

/// A client that goes through more files than the volume keeps, and holds a few of them.
#[tokio::test]
async fn a_volume_forgets_what_nobody_asks_for_and_finds_it_again() {
    let f = Fixture::new();
    for dir in 0..40 {
        for file in 0..25 {
            f.s3.put(
                &format!("team/tree/{dir}/{file}"),
                format!("{dir} {file}").as_bytes(),
            );
        }
    }
    let volume = keeping(&f, 200, 30).await;
    let first = handle(&volume, "tree/0/7").await;
    let tree = handle(&volume, "tree/0").await;
    // What the store lacks stays, and so does what a client changed.
    let mine = make(&volume, "mine", b"mine").await;
    let changed = at(&volume, "tree/1/1").await.unwrap();
    let mode = SetAttributes {
        mode: Some(0o600),
        ..set()
    };
    volume.set_attributes(changed, mode, None).await.unwrap();
    // Bytes that the cache has are worth more than a name.
    let read = at(&volume, "tree/2/2").await.unwrap();
    assert_eq!(read_all(&volume, read).await, b"2 2");
    let mut most = 0;
    for dir in 0..40 {
        let dir = at(&volume, &format!("tree/{dir}")).await.unwrap();
        assert_eq!(names(&volume, dir).await.len(), 25);
        settled(&volume).await;
        // As if it took a while.
        volume.age(LATELY);
        most = most.max(nodes(&volume));
    }
    assert!(most <= 300, "{most}");
    f.s3.take_log();
    assert_eq!(read_all(&volume, read).await, b"2 2");
    let log = f.s3.take_log();
    assert!(!log.contains(&"GET team/tree/2/2".into()), "{log:?}");
    volume.check();
    assert_eq!(volume.asked(changed).await.unwrap().mode, 0o600);
    assert_eq!(read_all(&volume, mine).await, b"mine");
    volume.forget_all();
    assert!(nodes(&volume) < 8);
    let id = volume.resolve(&first).await.unwrap();
    assert_eq!(volume.handle(id).to_vec(), first);
    assert_eq!(read_all(&volume, id).await, b"0 7");
    let dir = volume.resolve(&tree).await.unwrap();
    assert_eq!(names(&volume, dir).await.len(), 25);
    settled(&volume).await;
    volume.check();
    // A file that went meanwhile is gone.
    let second = handle(&volume, "tree/9/9").await;
    volume.forget_all();
    f.s3.remove("team/tree/9/9");
    assert_eq!(volume.resolve(&second).await, Err(Status::Stale));
    assert_eq!(volume.flush(true).await.owed, 0);
    assert_eq!(
        f.s3.metadata("team/tree/1/1").unwrap()["file-permissions"],
        "0100600"
    );
}

/// A server that starts again lists what its clients' handles are on the way to, and no more.
#[tokio::test]
async fn a_handle_leads_the_next_server_to_its_file() {
    let f = Fixture::new();
    for dir in 0..20 {
        f.s3.put(
            &format!("team/{dir}/a/b/c/file"),
            dir.to_string().as_bytes(),
        );
        f.s3.put(&format!("team/{dir}/x"), b"");
    }
    f.s3.put("team/2/gone/deep/file", b"");
    let volume = keeping(&f, 1_000, 3).await;
    // Files at their places, below a directory that was renamed twice, and one that moved out.
    volume.rename(ROOT, "1", ROOT, "one").await.unwrap();
    let below = at(&volume, "one/a").await.unwrap();
    volume.rename(below, "b", ROOT, "bee").await.unwrap();
    let out = at(&volume, "3/a/b/c").await.unwrap();
    volume.rename(out, "file", ROOT, "out").await.unwrap();
    let made = volume.mkdir(ROOT, "made", set(), CALLER).await.unwrap();
    let inside = super::super::CreateHow::Unchecked(set());
    volume.create(made, "inside", inside, CALLER).await.unwrap();
    let keys = [
        "0/a/b/c/file",
        "bee/c/file",
        "out",
        "made/inside",
        "made",
        "5/a/b",
    ];
    let mut handles = Vec::new();
    for key in keys {
        handles.push((key, handle(&volume, key).await));
    }
    let gone = handle(&volume, "2/gone/deep/file").await;
    let two = at(&volume, "2/gone").await.unwrap();
    let deep = volume.rename(two, "deep", ROOT, "deeper").await;
    deep.unwrap();
    let deeper = at(&volume, "deeper").await.unwrap();
    volume.remove(deeper, "file").await.unwrap();
    volume.rmdir(ROOT, "deeper").await.unwrap();
    for is_stored in [false, true] {
        // The daemon dies.
        let next = keeping(&f, 1_000, 3).await;
        f.s3.take_log();
        for (key, handle) in &handles {
            let id = next.resolve(handle).await.unwrap();
            assert_eq!(
                next.state.lock().path_of(id).as_deref(),
                Some(*key),
                "{is_stored}"
            );
            assert_eq!(next.handle(id).to_vec(), *handle);
        }
        assert_eq!(next.resolve(&gone).await, Err(Status::Stale));
        settled(&next).await;
        next.check();
        // The root, and what is on the way: not the other directories.
        let log = f.s3.take_log();
        assert!(log.iter().all(|done| !done.contains("team/7")), "{log:?}");
        assert_eq!(next.flush(true).await.owed, 0);
    }
    let last = keeping(&f, 1_000, 3).await;
    for (_, handle) in handles.iter().rev() {
        last.resolve(handle).await.unwrap();
    }
    // The directory that holds a file by the ID of its first home has another writer's by now.
    let mut forged = handles[0].1.clone();
    forged[23] ^= 1;
    let id = last.resolve(&forged).await;
    assert_eq!(
        id.map(|id| last.handle(id).to_vec()),
        Ok(handles[0].1.clone())
    );
    forged[15] ^= 1;
    assert_eq!(last.resolve(&forged).await, Err(Status::Stale));
    assert_eq!(last.resolve(&forged[..16]).await, Err(Status::BadHandle));
}

/// The log of the nodes loses the lines of what is gone, and of nothing else.
#[tokio::test]
async fn the_lines_of_what_went_go_once_its_directory_is_listed() {
    let f = Fixture::new();
    for name in ["a/b/c/file", "a/b/other", "z/file", "y/file"] {
        f.s3.put(&format!("team/{name}"), b"");
    }
    let volume = keeping(&f, 1_000, 1).await;
    for key in ["a/b/c", "z", "y"] {
        handle(&volume, key).await;
    }
    let lines = |volume: &Volume| volume.state.lock().logged;
    assert_eq!(lines(&volume), 5);
    drop(volume);
    let volume = keeping(&f, 1_000, 1).await;
    assert_eq!(lines(&volume), 5, "nothing of it was listed yet");
    f.s3.remove("team/a/b/c/file");
    f.s3.remove("team/a/b/other");
    names(&volume, ROOT).await;
    assert_eq!(
        lines(&volume),
        2,
        "what was below a directory that went is gone too"
    );
    settled(&volume).await;
    volume.check();
    drop(volume);
    let volume = keeping(&f, 1_000, 1).await;
    assert_eq!(lines(&volume), 2);
    // A file where there was a directory is another node.
    let z = handle(&volume, "z").await;
    drop(volume);
    f.s3.remove("team/z/file");
    f.s3.put("team/z", b"a file");
    let volume = keeping(&f, 1_000, 1).await;
    let file = handle(&volume, "z").await;
    assert_ne!(file, z);
    assert_eq!(volume.resolve(&z).await, Err(Status::Stale));
    settled(&volume).await;
    volume.check();
}

/// A rename waits for the store to tell what is below the directory that moves, and the volume may
/// forget what has the new name meanwhile. It is there still, so nothing takes its place.
#[tokio::test]
async fn a_name_forgotten_during_a_rename_is_not_free() {
    for (taken, refused) in [
        ("to/there", Status::NotDir),
        ("to/there/x", Status::NotEmpty),
    ] {
        let f = Fixture::new();
        let stored = ["moves/one", "moves/two", taken];
        for name in stored {
            f.s3.put(&format!("team/{name}"), name.as_bytes());
        }
        let volume = keeping(&f, 100, 1).await;
        let to = at(&volume, "to").await.unwrap();
        // Both directories stay known for what the store does not have yet.
        let from = at(&volume, "moves").await.unwrap();
        for dir in [from, to] {
            let how = CreateHow::Unchecked(set());
            volume.create(dir, "new", how, CALLER).await.unwrap();
        }
        settled(&volume).await;
        volume.forget_all();
        at(&volume, "to/there").await.unwrap();
        settled(&volume).await;
        f.s3.first_byte_ms.store(50, Ordering::SeqCst);
        let one = volume.clone();
        let rename = tokio::spawn(async move { one.rename(ROOT, "moves", to, "there").await });
        // It has seen both names, and asks for what is below them.
        tokio::time::sleep(Duration::from_millis(20)).await;
        let is_known = || {
            volume.state.lock().nodes[&to]
                .children
                .contains_key("there")
        };
        assert!(is_known() && !rename.is_finished());
        while is_known() {
            volume.forget_all();
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert_eq!(rename.await.unwrap(), Err(Status::Jukebox), "{taken}");
        f.s3.first_byte_ms.store(0, Ordering::SeqCst);
        // The client asks again.
        let again = volume.rename(ROOT, "moves", to, "there").await;
        assert_eq!(again, Err(refused), "{taken}");
        assert_eq!(volume.flush(true).await.owed, 0);
        for name in stored {
            let id = at(&volume, name).await.unwrap();
            assert_eq!(read_all(&volume, id).await, name.as_bytes());
        }
        volume.check();
    }
}

/// The same for a call that makes something under a name: a file that was there when it asked,
/// and that the volume forgot before the call went on, is not made again as an empty one.
#[tokio::test]
async fn a_name_forgotten_before_it_is_made_is_not_free() {
    let f = Fixture::new();
    f.s3.put("team/to/there", b"stored");
    let volume = keeping(&f, 100, 1).await;
    let to = at(&volume, "to").await.unwrap();
    volume.mkdir(to, "new", set(), CALLER).await.unwrap();
    let known = volume.know(to, "there").await.unwrap();
    let absent = volume.know(to, "nothing").await.unwrap();
    assert!(known.is_some() && absent.is_none());
    settled(&volume).await;
    let now = |name, known| Volume::child_since(&volume.state.lock(), to, name, known);
    assert_eq!(now("there", known), Ok(known));
    volume.forget_all();
    assert_eq!(now("there", known), Err(Status::Jukebox));
    assert_eq!(now("nothing", absent), Ok(None));
    // The client asks again, and nothing takes the file's place.
    let made = volume.mkdir(to, "there", set(), CALLER).await;
    assert_eq!(made, Err(Status::Exist));
    let how = CreateHow::Unchecked(set());
    let id = volume.create(to, "there", how, CALLER).await.unwrap();
    assert_eq!(read_all(&volume, id).await, b"stored");
    volume.check();
}
