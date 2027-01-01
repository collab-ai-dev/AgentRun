#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::io::Write as _;
use std::os::unix::fs::symlink;
use std::path::Path;
use std::time::Duration;

use agentrun_guest_wire::AgentErrorCode;
use tempfile::TempDir;

use super::*;
use WatchEventKind::{Created, Modified, Removed, Renamed};

fn request(path: &str, recursive: bool) -> FileWatchRequest {
    FileWatchRequest {
        path: path.to_owned(),
        recursive: Some(recursive),
    }
}

/// A watch of `path` in a tree of its own, as a sentry guest resolves it.
fn watch_in(tree: &TempDir, path: &str, recursive: bool) -> Tree {
    Tree::start(&places(tree), &request(path, recursive), ENTRIES_MOST).unwrap()
}

fn places(tree: &TempDir) -> Places {
    Places::tree(tree.path().to_str().unwrap(), false)
}

fn refused(tree: &TempDir, path: &str, most: usize) -> AgentErrorCode {
    Tree::start(&places(tree), &request(path, true), most)
        .unwrap_err()
        .code
}

/// Everything that the kernel's queue holds now, as it is told.
fn told(tree: &mut Tree) -> Vec<(WatchEventKind, String)> {
    let mut all = Vec::new();
    loop {
        let (changes, is_drained) = tree.step().unwrap();
        all.extend(changes.into_iter().map(|change| (change.kind, change.path)));
        if is_drained {
            return all;
        }
    }
}

/// The same with the paths in the order of their names, where the order is the directory's.
fn sorted(tree: &mut Tree) -> Vec<(WatchEventKind, String)> {
    let mut all = told(tree);
    all.sort_by(|a, b| a.1.cmp(&b.1));
    all
}

fn of(changes: &[(WatchEventKind, &str)]) -> Vec<(WatchEventKind, String)> {
    let owned = changes.iter().map(|(kind, path)| (*kind, (*path).into()));
    owned.collect()
}

/// That the record holds what is on the disk, and counts it.
fn is_whole(tree: &Tree) {
    let kept: usize = tree.watched.values().map(|dir| dir.entries.len()).sum();
    assert_eq!(kept, tree.entries);
    assert_eq!(tree.watched.len(), tree.by_path.len());
    for (path, wd) in &tree.by_path {
        let dir = &tree.watched[wd];
        assert_eq!(dir.path, *path);
        let Ok(open) = tree.open(path) else {
            panic!("{:?} is gone", String::from_utf8_lossy(path));
        };
        let now = tree.entries_of(&open, path).ok().unwrap();
        let mut names: Vec<_> = dir.entries.keys().cloned().collect();
        names.sort();
        assert_eq!(names, now.into_keys().collect::<Vec<_>>());
    }
}

/// Has the kernel's queue lose what it holds, and say so.
fn lose(tree: &mut Tree) -> Vec<(WatchEventKind, String)> {
    while !read(tree.inotify.get_ref(), 1).unwrap().1 {}
    let mut told = Told::default();
    let lost = Seen {
        wd: -1,
        flags: ReadFlags::QUEUE_OVERFLOW,
        name: None,
    };
    tree.take(lost, &mut told);
    let changes = told.changes.into_iter();
    let mut all: Vec<_> = changes.map(|change| (change.kind, change.path)).collect();
    all.sort_by(|a, b| a.1.cmp(&b.1));
    all
}

#[tokio::test]
async fn what_happens_to_a_file_is_told_once_each_and_in_order() {
    let root = TempDir::new().unwrap();
    let at = |path: &str| root.path().join(path);
    fs::create_dir_all(at("work/src/deep")).unwrap();
    fs::write(at("work/old"), "there before").unwrap();
    let mut tree = watch_in(&root, "/work", true);
    assert_eq!(told(&mut tree), []);

    let mut file = fs::File::create(at("work/src/deep/a")).unwrap();
    assert_eq!(told(&mut tree), of(&[(Created, "/work/src/deep/a")]));
    // Written in many parts before anybody looks.
    for _ in 0..8 {
        file.write_all(b"text").unwrap();
    }
    drop(file);
    fs::rename(at("work/src/deep/a"), at("work/b")).unwrap();
    fs::remove_file(at("work/b")).unwrap();
    fs::write(at("work/old"), "changed").unwrap();
    assert_eq!(
        told(&mut tree),
        of(&[
            (Modified, "/work/src/deep/a"),
            (Renamed, "/work/src/deep/a"),
            (Created, "/work/b"),
            (Removed, "/work/b"),
            (Modified, "/work/old"),
        ])
    );
    is_whole(&tree);
}

#[tokio::test]
async fn what_came_into_a_new_directory_before_its_watch_is_told_once() {
    let root = TempDir::new().unwrap();
    let at = |path: &str| root.path().join(path);
    fs::create_dir(at("work")).unwrap();
    let mut tree = watch_in(&root, "/work/", true);
    fs::create_dir_all(at("work/a/b/c")).unwrap();
    fs::write(at("work/a/b/c/file"), "x").unwrap();
    assert_eq!(
        sorted(&mut tree),
        of(&[
            (Created, "/work/a"),
            (Created, "/work/a/b"),
            (Created, "/work/a/b/c"),
            (Created, "/work/a/b/c/file"),
        ])
    );
    // And it is watched from then on.
    fs::write(at("work/a/b/c/file"), "y").unwrap();
    fs::write(at("work/a/b/new"), "").unwrap();
    assert_eq!(
        told(&mut tree),
        of(&[(Modified, "/work/a/b/c/file"), (Created, "/work/a/b/new"),])
    );
    is_whole(&tree);

    fs::remove_dir_all(at("work/a")).unwrap();
    let gone = sorted(&mut tree);
    let paths: Vec<_> = gone.iter().map(|(_, path)| path.as_str()).collect();
    assert!(gone.iter().all(|(kind, _)| *kind == Removed), "{gone:?}");
    assert_eq!(
        paths,
        [
            "/work/a",
            "/work/a/b",
            "/work/a/b/c",
            "/work/a/b/c/file",
            "/work/a/b/new"
        ]
    );
    is_whole(&tree);
}

#[tokio::test]
async fn a_directory_that_moves_is_told_of_under_its_new_path() {
    let root = TempDir::new().unwrap();
    let at = |path: &str| root.path().join(path);
    fs::create_dir_all(at("work/one/in")).unwrap();
    fs::create_dir(at("elsewhere")).unwrap();
    fs::write(at("work/one/in/file"), "x").unwrap();
    let mut tree = watch_in(&root, "/work", true);

    fs::rename(at("work/one"), at("work/two")).unwrap();
    let moved = told(&mut tree);
    assert_eq!(
        moved,
        of(&[
            (Renamed, "/work/one"),
            (Created, "/work/two"),
            (Created, "/work/two/in"),
            (Created, "/work/two/in/file"),
        ])
    );
    fs::write(at("work/two/in/file"), "y").unwrap();
    assert_eq!(told(&mut tree), of(&[(Modified, "/work/two/in/file")]));
    is_whole(&tree);

    // Out of the tree: nothing of it is told any more.
    fs::rename(at("work/two"), at("elsewhere/two")).unwrap();
    fs::write(at("elsewhere/two/in/file"), "z").unwrap();
    assert_eq!(told(&mut tree), of(&[(Renamed, "/work/two")]));
    is_whole(&tree);

    // One name for two directories in turn, read after both.
    fs::create_dir(at("work/x")).unwrap();
    fs::write(at("work/x/first"), "").unwrap();
    fs::rename(at("work/x"), at("work/y")).unwrap();
    fs::create_dir(at("work/x")).unwrap();
    fs::write(at("work/x/second"), "").unwrap();
    let changes = told(&mut tree);
    assert_eq!(changes.last().unwrap().1, "/work/x/second", "{changes:?}");
    assert!(changes.contains(&(Created, "/work/y/first".into())));
    is_whole(&tree);
    fs::write(at("work/x/second"), "2").unwrap();
    fs::write(at("work/y/first"), "1").unwrap();
    assert_eq!(
        told(&mut tree),
        of(&[(Modified, "/work/x/second"), (Modified, "/work/y/first")])
    );
}

#[tokio::test]
async fn without_recursion_only_the_directory_itself_is_watched() {
    let root = TempDir::new().unwrap();
    let at = |path: &str| root.path().join(path);
    fs::create_dir_all(at("work/in")).unwrap();
    let mut tree = watch_in(&root, "/work", false);
    fs::write(at("work/in/file"), "x").unwrap();
    fs::create_dir(at("work/new")).unwrap();
    fs::write(at("work/new/file"), "x").unwrap();
    fs::write(at("beside"), "x").unwrap();
    assert_eq!(told(&mut tree), of(&[(Created, "/work/new")]));
    is_whole(&tree);
}

#[tokio::test]
async fn a_file_that_is_replaced_and_a_directory_that_is_made_again_stay_watched() {
    let root = TempDir::new().unwrap();
    let at = |path: &str| root.path().join(path);
    fs::create_dir_all(at("etc/conf.d")).unwrap();
    fs::write(at("etc/conf"), "1").unwrap();
    let mut file = watch_in(&root, "/etc/conf", false);
    let mut dir = watch_in(&root, "/etc/conf.d", false);

    // As an editor saves.
    fs::write(at("etc/conf.new"), "2").unwrap();
    fs::rename(at("etc/conf.new"), at("etc/conf")).unwrap();
    assert_eq!(told(&mut file), of(&[(Created, "/etc/conf")]));
    fs::write(at("etc/conf"), "3").unwrap();
    assert_eq!(told(&mut file), of(&[(Modified, "/etc/conf")]));

    fs::remove_dir(at("etc/conf.d")).unwrap();
    fs::create_dir(at("etc/conf.d")).unwrap();
    fs::write(at("etc/conf.d/a"), "").unwrap();
    assert_eq!(
        told(&mut dir),
        of(&[
            (Removed, "/etc/conf.d"),
            (Created, "/etc/conf.d"),
            (Created, "/etc/conf.d/a"),
        ])
    );
    is_whole(&dir);

    // With the directory that holds it, the watch is over.
    fs::remove_dir_all(at("etc")).unwrap();
    assert_eq!(
        sorted(&mut dir),
        of(&[(Removed, "/etc/conf.d"), (Removed, "/etc/conf.d/a")])
    );
    assert_eq!(told(&mut file), of(&[(Removed, "/etc/conf")]));
    fs::create_dir(at("etc")).unwrap();
    fs::write(at("etc/conf"), "4").unwrap();
    assert_eq!(told(&mut file), []);
    assert!(file.is_over && file.watched.is_empty() && file.entries == 0);
}

#[tokio::test]
async fn a_path_is_resolved_within_the_tree_and_told_as_it_was_asked() {
    let root = TempDir::new().unwrap();
    let at = |path: &str| root.path().join(path);
    fs::create_dir_all(at("etc/real")).unwrap();
    fs::create_dir(at("work")).unwrap();
    symlink("/etc/real", at("link")).unwrap();
    symlink("/etc", at("work/out")).unwrap();
    let mut linked = watch_in(&root, "/link", true);
    let mut work = watch_in(&root, "/work", true);
    fs::write(at("etc/real/file"), "").unwrap();
    assert_eq!(told(&mut linked), of(&[(Created, "/link/file")]));
    // A link in the tree is an entry and leads nowhere.
    assert_eq!(told(&mut work), []);

    let mut whole = watch_in(&root, "/", true);
    fs::write(at("work/file"), "").unwrap();
    assert_eq!(told(&mut whole), of(&[(Created, "/work/file")]));
    is_whole(&whole);

    assert_eq!(refused(&root, "/none", 10), AgentErrorCode::NotFound);
    assert_eq!(refused(&root, "/none/below", 10), AgentErrorCode::NotFound);
    assert_eq!(refused(&root, "work", 10), AgentErrorCode::InvalidRequest);
    assert_eq!(
        refused(&root, "/work/..", 10),
        AgentErrorCode::InvalidRequest
    );
}

#[tokio::test]
async fn what_the_queue_lost_is_found_by_a_comparison() {
    let root = TempDir::new().unwrap();
    let at = |path: &str| root.path().join(path);
    fs::create_dir_all(at("work/kept")).unwrap();
    fs::create_dir_all(at("work/gone/in")).unwrap();
    for name in ["kept/same", "kept/changed", "kept/gone", "gone/in/file"] {
        fs::write(at("work").join(name), "1").unwrap();
    }
    let mut tree = watch_in(&root, "/work", true);

    fs::write(at("work/kept/changed"), "longer").unwrap();
    fs::remove_file(at("work/kept/gone")).unwrap();
    fs::remove_dir_all(at("work/gone")).unwrap();
    fs::create_dir_all(at("work/new/in")).unwrap();
    fs::write(at("work/new/in/file"), "1").unwrap();
    assert_eq!(
        lose(&mut tree),
        of(&[
            (Removed, "/work/gone"),
            (Modified, "/work/kept/changed"),
            (Removed, "/work/kept/gone"),
            (Created, "/work/new"),
            (Created, "/work/new/in"),
            (Created, "/work/new/in/file"),
        ])
    );
    assert_eq!(told(&mut tree), [], "each was told");
    is_whole(&tree);
    assert_eq!(lose(&mut tree), [], "the record is the tree");

    // A directory under the name of another, and one that moved.
    fs::remove_dir_all(at("work/kept")).unwrap();
    fs::create_dir(at("work/kept")).unwrap();
    fs::write(at("work/kept/other"), "1").unwrap();
    fs::rename(at("work/new/in"), at("work/moved")).unwrap();
    let changes = lose(&mut tree);
    for change in [
        (Created, "/work/kept/other".to_owned()),
        (Removed, "/work/kept/same".to_owned()),
        (Created, "/work/moved".to_owned()),
        (Created, "/work/moved/file".to_owned()),
        (Removed, "/work/new/in".to_owned()),
    ] {
        assert!(changes.contains(&change), "{change:?} in {changes:?}");
    }
    is_whole(&tree);
    // All of them are watched on.
    for name in ["kept/a", "moved/a", "new/a"] {
        fs::write(at("work").join(name), "").unwrap();
    }
    assert_eq!(
        told(&mut tree),
        of(&[
            (Created, "/work/kept/a"),
            (Created, "/work/moved/a"),
            (Created, "/work/new/a"),
        ])
    );
}

/// A queue that the kernel itself overflowed: writes to two files in turn are an event each.
#[tokio::test]
async fn a_watch_whose_queue_overflowed_misses_no_file() {
    let queued = fs::read_to_string("/proc/sys/fs/inotify/max_queued_events").unwrap();
    let queued: usize = queued.trim().parse().unwrap();
    if queued > 65_536 {
        // This system's queue is set larger than a test is to fill.
        return;
    }
    let root = TempDir::new().unwrap();
    let at = |path: &str| root.path().join(path);
    fs::create_dir(at("work")).unwrap();
    fs::write(at("work/early"), "1").unwrap();
    let mut files = [0, 1].map(|n| fs::File::create(at("work").join(n.to_string())).unwrap());
    let mut tree = watch_in(&root, "/work", true);
    for write in 0..=queued {
        files[write % 2].write_all(b"x").unwrap();
    }
    fs::create_dir(at("work/late")).unwrap();
    fs::write(at("work/late/file"), "1").unwrap();
    fs::remove_file(at("work/early")).unwrap();
    let changes = told(&mut tree);
    for change in [
        (Created, "/work/late".to_owned()),
        (Created, "/work/late/file".to_owned()),
        (Removed, "/work/early".to_owned()),
    ] {
        let times = changes.iter().filter(|told| **told == change).count();
        assert_eq!(times, 1, "{change:?}");
    }
    is_whole(&tree);
    fs::write(at("work/late/file"), "2").unwrap();
    assert_eq!(told(&mut tree), of(&[(Modified, "/work/late/file")]));
}

#[tokio::test]
async fn a_tree_past_the_bound_is_refused_and_one_that_grows_past_it_is_told_on() {
    let root = TempDir::new().unwrap();
    let at = |path: &str| root.path().join(path);
    fs::create_dir_all(at("work/in")).unwrap();
    for n in 0..3 {
        fs::write(at("work/in").join(n.to_string()), "").unwrap();
    }
    // The directory itself, the one in it and its three files.
    assert_eq!(refused(&root, "/work", 4), AgentErrorCode::InvalidRequest);
    let mut tree = Tree::start(&places(&root), &request("/work", true), 5).unwrap();
    assert_eq!(tree.entries, 5);

    fs::write(at("work/in/3"), "").unwrap();
    fs::remove_file(at("work/in/3")).unwrap();
    fs::remove_file(at("work/in/0")).unwrap();
    assert_eq!(
        told(&mut tree),
        of(&[
            (Created, "/work/in/3"),
            (Removed, "/work/in/3"),
            (Removed, "/work/in/0"),
        ])
    );
    assert!(tree.is_partial);
    assert_eq!(tree.entries, 4);
}

async fn next(watcher: &mut dyn FileWatcher) -> Vec<FileChange> {
    let next = tokio::time::timeout(Duration::from_secs(20), watcher.next());
    next.await.expect("a change").unwrap()
}

/// A wait that is given up, wherever it stands, leaves its changes to the next one.
#[tokio::test]
async fn a_wait_that_is_given_up_loses_no_change() {
    let root = TempDir::new().unwrap();
    let work = root.path().join("work");
    fs::create_dir(&work).unwrap();
    let mut watcher = watch(&places(&root), &request("/work", true)).unwrap();
    let mut told = Vec::new();
    for n in 0..40 {
        fs::write(work.join(n.to_string()), "").unwrap();
        // Given up before its step, while that runs, or once it ended.
        for _ in 0..n % 4 {
            let polled = tokio::time::timeout(Duration::from_millis(1), watcher.next());
            if let Ok(changes) = polled.await {
                told.extend(changes.unwrap());
            }
        }
    }
    while told.len() < 40 {
        told.extend(next(watcher.as_mut()).await);
    }
    let paths: Vec<String> = told.into_iter().map(|change| change.path).collect();
    let made: Vec<String> = (0..40).map(|n| format!("/work/{n}")).collect();
    assert_eq!(paths, made);
}

/// As the core asks for it: on a thread that may block, in a guest without a sentry.
#[tokio::test]
async fn a_watcher_waits_for_the_next_change() {
    let root = TempDir::new().unwrap();
    let path = fs::canonicalize(root.path()).unwrap();
    let asked = request(path.to_str().unwrap(), true);
    let watcher = tokio::task::spawn_blocking(move || watch(&Places::root(), &asked));
    let mut watcher = watcher.await.unwrap().unwrap();
    let quiet = tokio::time::timeout(Duration::from_millis(50), watcher.next()).await;
    assert!(quiet.is_err(), "nothing happened");
    for name in ["a", "b"] {
        let file: &Path = &path.join(name);
        let made = file.to_owned();
        let write = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(20)).await;
            fs::write(made, "").unwrap();
        });
        let changes = next(watcher.as_mut()).await;
        let change = FileChange {
            kind: Created,
            path: file.to_str().unwrap().to_owned(),
        };
        assert_eq!(changes, [change]);
        write.await.unwrap();
    }
}
