use std::sync::atomic::Ordering;

use super::super::Status;
use super::super::VolumeSettings;
use super::super::listing::tests::names;
use super::super::tests::{Fixture, SMALL, at, settled};
use super::*;

/// The directories that clients ask for are listed again, by as few requests as show them.
#[tokio::test]
async fn a_refresh_asks_for_what_clients_ask_for() {
    let f = Fixture::new();
    for file in 0..1_500 {
        f.s3.put(&format!("team/large/{file}"), b"");
    }
    for dir in 0..10 {
        for file in 0..90 {
            f.s3.put(&format!("team/some/{dir}/{file}"), b"");
        }
    }
    f.s3.put("team/few/a/b/x", b"");
    f.s3.put("team/few/y", b"");
    let volume = f.open().await;
    let _ = names(&volume, ROOT).await;
    f.s3.take_log();
    let listed = async || {
        volume.age(FRESH);
        volume.refresh(false).await.unwrap();
        let mut log = f.s3.take_log();
        log.sort_unstable();
        log
    };
    assert_eq!(listed().await, ["LIST team/*"]);
    assert_eq!(listed().await, [""; 0], "nobody asked since");
    let few = at(&volume, "few/a/b").await.unwrap();
    names(&volume, few).await;
    f.s3.take_log();
    // The way to it was asked for too: one request shows all that is below its first directory.
    assert_eq!(listed().await, ["LIST team/*", "LIST team/few/"]);
    names(&volume, few).await;
    assert_eq!(listed().await, ["LIST team/few/"], "no more than for less");
    // Many of one directory: that one.
    let some = at(&volume, "some").await.unwrap();
    names(&volume, some).await;
    volume.age(FRESH);
    for dir in 0..6 {
        let dir = at(&volume, &format!("some/{dir}")).await.unwrap();
        names(&volume, dir).await;
    }
    f.s3.take_log();
    volume.refresh(false).await.unwrap();
    let mut log = f.s3.take_log();
    log.sort_unstable();
    assert_eq!(log, ["LIST team/*", "LIST team/some/"]);
    // A large one takes its pages.
    let large = at(&volume, "large").await.unwrap();
    names(&volume, large).await;
    listed().await;
    names(&volume, large).await;
    volume.age(FRESH);
    f.s3.take_log();
    volume.refresh(false).await.unwrap();
    assert_eq!(f.s3.take_log(), ["LIST team/large/", "LIST team/large/"]);
    volume.check();
}

/// Another writer adds, replaces and removes files and directories, some of them in directories
/// that this server never listed.
#[tokio::test]
async fn what_another_writer_does_is_seen_in_every_directory_that_is_known() {
    for page in [1, 2, 1_000] {
        let f = Fixture::new();
        f.s3.page.store(page, Ordering::SeqCst);
        let all = [
            "a/keep",
            "a/gone",
            "a/deep/er/gone",
            "b/c/gone",
            "b/marked/",
            "z",
        ];
        for name in all {
            f.s3.put(&format!("team/{name}"), b"");
        }
        let settings = VolumeSettings {
            sizes: SMALL,
            ..f.settings("cache")
        };
        let volume = f.open_as(settings).await.0;
        for dir in ["", "a", "a/deep", "b", "b/marked"] {
            let dir = at(&volume, dir).await.unwrap();
            names(&volume, dir).await;
        }
        let gone = ["a/gone", "a/deep/er/gone", "b/c/gone", "b/marked/"];
        for name in gone {
            f.s3.remove(&format!("team/{name}"));
        }
        for name in ["a/new", "n/e/w", "z/not a path"] {
            f.s3.put(&format!("team/{name}"), b"");
        }
        assert!(volume.refresh(true).await.unwrap() >= 5, "{page}");
        settled(&volume).await;
        volume.check();
        let root = names(&volume, ROOT).await.into_iter().collect::<Vec<_>>();
        assert_eq!(root, ["a", "n", "z"], "{page}");
        let a = at(&volume, "a").await.unwrap();
        assert_eq!(names(&volume, a).await.len(), 2, "{page}");
        at(&volume, "n/e/w").await.unwrap();
        for name in ["b", "a/deep", "a/gone"] {
            assert_eq!(at(&volume, name).await, Err(Status::NoEnt), "{name} {page}");
        }
        assert_eq!(volume.owed(), 0);
    }
}
