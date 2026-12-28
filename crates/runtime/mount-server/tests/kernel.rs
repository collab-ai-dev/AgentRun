#![allow(clippy::unwrap_used, clippy::expect_used)]
#![forbid(unsafe_code)]

//! A session's server against Linux's kernel NFS client: the client mounts it from a loopback
//! port with the options a guest mounts a live mount with (NFS and MOUNT on that one port), and
//! files, directories, renames, removes, truncates and a large file go through it to a fake S3
//! store; a second server of the same store, as after a pause, serves them back. A daemon that
//! is gone from one moment to the next and serves again leaves a program that writes unharmed.
//!
//! Needs Linux with an NFSv3 client in its kernel, and root. The options name everything that the
//! kernel needs, so no `mount.nfs` is asked for. Skipped, saying why, where one is missing.

mod support;

#[cfg(target_os = "linux")]
fn root() -> bool {
    std::fs::read_to_string("/proc/self/status")
        .unwrap()
        .lines()
        .find_map(|l| l.strip_prefix("Uid:"))
        .and_then(|ids| ids.split_whitespace().nth(1).map(|id| id == "0"))
        .unwrap_or(false)
}

/// Whether this host can run the tests; says why not.
#[cfg(target_os = "linux")]
fn can_mount() -> bool {
    if !root() {
        eprintln!("skipped: mounting needs root");
        return false;
    }
    // Whoever runs the test loads the client (`modprobe nfsv3`): a test changes no host's kernel.
    let client = std::fs::read_to_string("/proc/filesystems")
        .unwrap()
        .contains("\tnfs\n");
    if !client {
        eprintln!("skipped: this kernel has no NFS client");
    }
    client
}

#[cfg(target_os = "linux")]
fn sh(command: &str) -> (bool, String) {
    let out = std::process::Command::new("sh")
        .arg("-c")
        .arg(command)
        .output()
        .unwrap();
    let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&out.stderr));
    (out.status.success(), text.trim().to_owned())
}

#[cfg(target_os = "linux")]
fn ok(command: &str) -> String {
    let (good, text) = sh(command);
    assert!(good, "`{command}`: {text}");
    text
}

// A guest's live mount as its agent makes it, cached or not as the node's rule says.
#[cfg(target_os = "linux")]
fn mount_options(port: u16, read_only: bool, cache: bool) -> String {
    let mount = agentrun_guest_wire::operations::NfsMount {
        name: "work".into(),
        guest_path: "/work".into(),
        server: "127.0.0.1".into(),
        port: port.into(),
        read_only,
        cache,
        cache_secs: None,
        cache_lookups: None,
    };
    let options = agentrun_guest_wire::nfs::live_options(&mount);
    let data = agentrun_guest_wire::nfs::nfs_data([127, 0, 0, 1].into(), port, &options);
    let access = if read_only { "ro" } else { "rw" };
    format!("{data},nodev,nosuid,sync,{access}")
}

#[cfg(target_os = "linux")]
#[test]
fn the_kernel_client_writes_through_a_session_to_the_store_and_reads_it_back() {
    use std::path::Path;
    use std::sync::Arc;
    use std::time::Duration;

    use agentrun_mount_server::client::{Client, Stopped};
    use agentrun_mount_server::daemon::Daemon;
    use agentrun_mount_server::protocol::{Secret, SessionName, StartSession, StoreSpec};
    use support::s3::FakeS3;
    use tokio_util::sync::CancellationToken;

    if !can_mount() {
        return;
    }
    let s3 = FakeS3::start("volume", "AKKERNEL");
    s3.put("team/seed/hello.txt", b"from the store\n");
    let work = tempfile::tempdir().unwrap();
    let dir = work.path().join("mount-server");
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let daemon = Arc::new(Daemon::open(&dir).unwrap());
    let shutdown = CancellationToken::new();
    runtime.spawn(Arc::clone(&daemon).serve(shutdown.clone()));
    let client = Client::new(&dir, "/nonexistent");
    while client.hello().is_err() {
        std::thread::sleep(Duration::from_millis(10));
    }
    let start = |name: &str, read_only: bool| StartSession {
        session: SessionName::parse(name).unwrap(),
        operation: "op-1".into(),
        store: StoreSpec {
            endpoint: s3.endpoint(),
            region: None,
            product: None,
            bucket: "volume".into(),
            prefix: "team/".into(),
        },
        read_only,
        exclusive: false,
        cache_max_bytes: Some(8 << 20),
        file_mode: None,
        keep_attributes: None,
        credential: Some(Secret::new(s3.credential())),
    };
    let mnt = work.path().join("mnt");
    std::fs::create_dir_all(&mnt).unwrap();
    let mnt = mnt.to_str().unwrap().to_owned();

    // An exclusive, uncached mount: the writer.
    let (port, _) = client
        .start(start("prov-writer", false), Duration::from_secs(10))
        .unwrap();
    ok(&format!(
        "mount -i -t nfs -o {} 127.0.0.1:/ {mnt}",
        mount_options(port, false, false)
    ));
    let unmount = scopeguard(&mnt);
    assert_eq!(ok(&format!("cat {mnt}/seed/hello.txt")), "from the store");
    ok(&format!(
        "mkdir -p {mnt}/work/deep && echo one > {mnt}/work/a.txt"
    ));
    ok(&format!("echo two >> {mnt}/work/a.txt"));
    ok(&format!(
        "dd if=/dev/urandom of={mnt}/work/deep/big.bin bs=1M count=12 status=none"
    ));
    let big = ok(&format!(
        "sha256sum {mnt}/work/deep/big.bin | cut -d' ' -f1"
    ));
    ok(&format!(
        "echo gone > {mnt}/work/gone.txt && rm {mnt}/work/gone.txt"
    ));
    ok(&format!("mv {mnt}/seed {mnt}/moved"));
    ok(&format!(
        "printf 0123456789 > {mnt}/t.txt && truncate -s 4 {mnt}/t.txt"
    ));
    ok(&format!("mkdir {mnt}/empty"));
    ok(&format!("chmod 0700 {mnt}/work/a.txt"));
    assert_eq!(ok(&format!("stat -c %a {mnt}/work/a.txt")), "700");
    // A log that is rotated while it is written, and a file that is removed while it is open.
    ok(&format!(
        "cd {mnt} && exec 3>>log && echo one >&3 && mv log log.1 && echo two > log && echo three >&3"
    ));
    assert_eq!(
        ok(&format!(
            "cd {mnt} && echo kept > open && exec 4<open && rm open && cat <&4"
        )),
        "kept"
    );
    // More entries than one page of a listing holds, removed as they are listed.
    ok(&format!(
        "mkdir {mnt}/many && cd {mnt}/many && for i in $(seq 700); do : > a-file-with-a-longer-name-$i; done"
    ));
    assert_eq!(ok(&format!("ls {mnt}/many | wc -l")), "700");
    ok(&format!("rm -r {mnt}/many"));
    // A program that has a directory listed sees a change by the directory's times.
    ok(&format!(
        "cd {mnt} && mkdir times && a=$(stat -c %Y.%y times) && : > times/x && b=$(stat -c %Y.%y times) && [ \"$a\" != \"$b\" ] && rm -r times"
    ));
    // A link is an object, and what the store cannot keep is refused.
    ok(&format!("ln -s a.txt {mnt}/work/link"));
    assert_eq!(ok(&format!("cat {mnt}/work/link")), "one\ntwo");
    assert!(!sh(&format!("ln {mnt}/work/a.txt {mnt}/work/hard")).0);
    assert!(!sh(&format!("mkfifo {mnt}/work/pipe")).0);
    ok(&format!(
        "touch -d @86400 {mnt}/t.txt && chown 7:8 {mnt}/t.txt"
    ));
    assert!(
        !sh(&format!("rmdir {mnt}/work")).0,
        "a directory with entries stays"
    );
    let listing = ok(&format!("cd {mnt} && find . | sort"));
    assert_eq!(
        listing,
        ". ./empty ./log ./log.1 ./moved ./moved/hello.txt ./t.txt ./work ./work/a.txt ./work/deep ./work/deep/big.bin ./work/link"
            .replace(' ', "\n")
    );
    drop(unmount);
    let stop = |name: &str| {
        client
            .stop(
                &SessionName::parse(name).unwrap(),
                "op-1",
                std::time::Instant::now() + Duration::from_secs(60),
            )
            .unwrap()
    };
    // What was not sent while the mount was written is sent now: the store has it all.
    let stopped = stop("prov-writer");
    assert!(matches!(stopped, Stopped::Sent(_)), "{stopped:?}");
    assert_eq!(s3.get("team/work/a.txt").unwrap(), b"one\ntwo\n");
    assert_eq!(s3.get("team/t.txt").unwrap(), b"0123");
    assert_eq!(s3.get("team/moved/hello.txt").unwrap(), b"from the store\n");
    assert!(s3.get("team/seed/hello.txt").is_none());
    assert!(s3.get("team/work/gone.txt").is_none());
    assert_eq!(s3.get("team/empty/").unwrap(), b"");
    assert_eq!(s3.get("team/log").unwrap(), b"two\n");
    assert_eq!(s3.get("team/log.1").unwrap(), b"one\nthree\n");
    // Six files and a link, and the markers of directories that a client made or moved.
    let left = s3.keys();
    let (markers, files): (Vec<_>, Vec<_>) = left.iter().partition(|key| key.ends_with('/'));
    assert_eq!(files.len(), 7, "{left:?}");
    let directories = [
        "team/empty/",
        "team/moved/",
        "team/work/",
        "team/work/deep/",
    ];
    assert!(
        markers
            .iter()
            .all(|key| directories.contains(&key.as_str())),
        "{left:?}"
    );
    assert_eq!(s3.get("team/work/deep/big.bin").unwrap().len(), 12 << 20);
    let mode = s3.metadata("team/work/a.txt").unwrap()["file-permissions"].clone();
    assert_eq!(mode, "0100700");
    for file in 0..500 {
        s3.put(&format!("team/seen/{file}"), b"x");
    }

    // A cached, read-only mount of a fresh server: the files come back from the store.
    let (port, adopted) = client
        .start(start("prov-reader", true), Duration::from_secs(10))
        .unwrap();
    assert!(!adopted);
    ok(&format!(
        "mount -i -t nfs -o {} 127.0.0.1:/ {mnt}",
        mount_options(port, true, true)
    ));
    let unmount = scopeguard(&mnt);
    assert_eq!(
        ok(&format!(
            "sha256sum {mnt}/work/deep/big.bin | cut -d' ' -f1"
        )),
        big
    );
    assert_eq!(ok(&format!("cat {mnt}/work/a.txt")), "one\ntwo");
    // What the writer's client said of its files, from the store alone; and the kinds of entries
    // that no client looked at yet.
    let stat = |what: &str| ok(&format!("cd {mnt} && stat -c '%F %a %u %g %Y' {what}"));
    assert_eq!(stat("t.txt"), "regular file 644 7 8 86400");
    assert!(stat("work/a.txt").starts_with("regular file 700 0 0 "));
    assert_eq!(ok(&format!("cd {mnt} && find . -type l")), "./work/link");
    assert_eq!(ok(&format!("readlink {mnt}/work/link")), "a.txt");
    assert_eq!(ok(&format!("find {mnt}/seen -type f | wc -l")), "500");
    assert_eq!(
        ok(&format!("ls -l {mnt}/seen | grep -c '^-rw-rw-rw-'")),
        "500"
    );
    assert!(Path::new(&format!("{mnt}/empty")).is_dir());
    let (wrote, text) = sh(&format!("echo x > {mnt}/new.txt"));
    assert!(!wrote, "a read-only mount refused the write: {text}");
    drop(unmount);
    assert_eq!(stop("prov-reader"), Stopped::Sent(0));
    shutdown.cancel();
    assert_eq!(s3.refused.load(std::sync::atomic::Ordering::SeqCst), 0);
}

#[cfg(target_os = "linux")]
struct Unmount(String);

#[cfg(target_os = "linux")]
impl Drop for Unmount {
    fn drop(&mut self) {
        let _ = sh(&format!("umount {}", self.0));
    }
}

#[cfg(target_os = "linux")]
fn scopeguard(path: &str) -> Unmount {
    Unmount(path.to_owned())
}

/// A daemon over `dir` in a runtime of its own: ending the runtime ends the daemon between two
/// of its steps, with nothing sent and nothing closed in order.
#[cfg(target_os = "linux")]
fn serving(dir: &std::path::Path) -> tokio::runtime::Runtime {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let daemon = std::sync::Arc::new(agentrun_mount_server::daemon::Daemon::open(dir).unwrap());
    runtime.spawn(daemon.serve(tokio_util::sync::CancellationToken::new()));
    let client = agentrun_mount_server::client::Client::new(dir, "/nonexistent");
    while client.hello().is_err() {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    runtime
}

#[cfg(target_os = "linux")]
#[test]
fn a_program_that_writes_goes_on_after_the_server_was_gone() {
    use std::time::{Duration, Instant};

    use agentrun_mount_server::client::Client;
    use agentrun_mount_server::protocol::{Secret, SessionName, StartSession, StoreSpec};
    use support::s3::FakeS3;

    if !can_mount() {
        return;
    }
    let s3 = FakeS3::start("volume", "AKGONE");
    s3.put("team/seed.txt", b"of the store");
    let work = tempfile::tempdir().unwrap();
    let dir = work.path().join("mount-server");
    let client = Client::new(&dir, "/nonexistent");
    let session = SessionName::parse("prov-writer").unwrap();
    let start = || {
        let start = StartSession {
            session: session.clone(),
            operation: "op-1".into(),
            store: StoreSpec {
                endpoint: s3.endpoint(),
                region: None,
                product: None,
                bucket: "volume".into(),
                prefix: "team/".into(),
            },
            read_only: false,
            exclusive: false,
            cache_max_bytes: None,
            file_mode: None,
            keep_attributes: None,
            credential: Some(Secret::new(s3.credential())),
        };
        client.start(start, Duration::from_secs(10)).unwrap().0
    };
    let mnt = work.path().join("mnt");
    std::fs::create_dir_all(&mnt).unwrap();
    let mnt = mnt.to_str().unwrap().to_owned();
    let first = serving(&dir);
    let port = start();
    ok(&format!(
        "mount -i -t nfs -o {} 127.0.0.1:/ {mnt}",
        mount_options(port, false, false)
    ));
    let unmount = scopeguard(&mnt);
    // It keeps its files open: one of the store, one of its own that has another name by now.
    let program = format!(
        "cd {mnt} && exec 3>>was && exec 4<seed.txt && mv was log && mkdir d && cd d || exit 1
         i=0; while [ $i -lt 60 ]; do
           echo $i >&3 && : > made-$i || exit 1
           i=$((i+1)); sleep 0.05
         done
         cat <&4"
    );
    let program = std::process::Command::new("sh")
        .args(["-c", &program])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    std::thread::sleep(Duration::from_secs(1));
    first.shutdown_timeout(Duration::from_secs(5));
    std::thread::sleep(Duration::from_millis(500));
    let again = Instant::now();
    let second = serving(&dir);
    assert_eq!(start(), port, "it serves where the client looks for it");
    let done = program.wait_with_output().unwrap();
    let said = String::from_utf8_lossy(&done.stderr);
    assert!(done.status.success(), "{said}");
    assert_eq!(done.stdout, b"of the store", "{said}");
    println!("the program ended {:?} after the restart", again.elapsed());
    let lines: String = (0..60).map(|i| format!("{i}\n")).collect();
    assert_eq!(ok(&format!("cat {mnt}/log")), lines.trim());
    assert_eq!(ok(&format!("ls {mnt}/d | wc -l")), "60");
    drop(unmount);
    let bound = Instant::now() + Duration::from_secs(60);
    client.stop(&session, "op-1", bound).unwrap();
    assert_eq!(s3.get("team/log").unwrap(), lines.as_bytes());
    second.shutdown_timeout(Duration::from_secs(5));
}

/// A client goes through a tree of which the server lists each part as it is asked for: it walks,
/// moves and removes directories that were never listed, and holds a file open while the server
/// goes and another one knows nothing of the way to it.
#[cfg(target_os = "linux")]
#[test]
fn a_program_goes_through_a_tree_that_the_server_lists_on_the_way() {
    use std::time::{Duration, Instant};

    use agentrun_mount_server::client::Client;
    use agentrun_mount_server::protocol::{Secret, SessionName, StartSession, StoreSpec};
    use support::s3::FakeS3;

    if !can_mount() {
        return;
    }
    const DIRS: usize = 60;
    const FILES: usize = 10;
    let s3 = FakeS3::start("volume", "AKTREE");
    for dir in 0..DIRS {
        for file in 0..FILES {
            let key = format!("team/tree/{dir}/sub/{file}");
            s3.put(&key, format!("{dir} {file}").as_bytes());
        }
    }
    for file in 0..500 {
        s3.put(&format!("team/wide/{file}"), b"one of many");
    }
    s3.page.store(20, std::sync::atomic::Ordering::SeqCst);
    let work = tempfile::tempdir().unwrap();
    let dir = work.path().join("mount-server");
    let client = Client::new(&dir, "/nonexistent");
    let session = SessionName::parse("prov-walker").unwrap();
    let start = || {
        let start = StartSession {
            session: session.clone(),
            operation: "op-1".into(),
            store: StoreSpec {
                endpoint: s3.endpoint(),
                region: None,
                product: None,
                bucket: "volume".into(),
                prefix: "team/".into(),
            },
            read_only: false,
            exclusive: false,
            cache_max_bytes: None,
            file_mode: None,
            keep_attributes: None,
            credential: Some(Secret::new(s3.credential())),
        };
        client.start(start, Duration::from_secs(10)).unwrap().0
    };
    let mnt = work.path().join("mnt");
    std::fs::create_dir_all(&mnt).unwrap();
    let mnt = mnt.to_str().unwrap().to_owned();
    let first = serving(&dir);
    s3.take_log();
    let port = start();
    assert_eq!(s3.take_log().len(), 2, "a start costs two requests");
    ok(&format!(
        "mount -i -t nfs -o {} 127.0.0.1:/ {mnt}",
        mount_options(port, false, true)
    ));
    let unmount = scopeguard(&mnt);
    // A name of a directory with many, and one that is not there.
    assert_eq!(ok(&format!("cat {mnt}/wide/321")), "one of many");
    assert!(!sh(&format!("cat {mnt}/wide/none")).0);
    // Files that are open, and a working directory, over the end of the server.
    let program = format!(
        "cd {mnt}/tree/7/sub && exec 3<5 && sleep 2 && cat <&3 && echo && cat 6 && echo && ls | wc -l"
    );
    let program = std::process::Command::new("sh")
        .args(["-c", &program])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    std::thread::sleep(Duration::from_secs(1));
    first.shutdown_timeout(Duration::from_secs(5));
    let second = serving(&dir);
    assert_eq!(start(), port, "it serves where the client looks for it");
    let done = program.wait_with_output().unwrap();
    let said = String::from_utf8_lossy(&done.stderr);
    assert!(done.status.success(), "{said}");
    let read = String::from_utf8(done.stdout).unwrap();
    assert_eq!(
        read.split_whitespace().collect::<Vec<_>>(),
        ["7", "5", "7", "6", "10"]
    );
    // A walk, by a program that trusts the number of a directory's links where there is one.
    s3.take_log();
    let files = ok(&format!("find {mnt}/tree -type f | wc -l"));
    assert_eq!(files, (DIRS * FILES).to_string());
    let lists = s3.take_log();
    let lists = lists.iter().filter(|done| done.starts_with("LIST")).count();
    println!("a walk of {DIRS} directories took {lists} listings");
    assert!(lists < 2 * DIRS, "{lists}");
    assert_eq!(ok(&format!("ls {mnt}/wide | wc -l")), "500");
    // Directories that this server's clients did not go through.
    let third = {
        second.shutdown_timeout(Duration::from_secs(5));
        let third = serving(&dir);
        assert_eq!(start(), port);
        third
    };
    ok(&format!(
        "mv {mnt}/tree/1 {mnt}/moved && rm -r {mnt}/tree/2"
    ));
    assert_eq!(ok(&format!("cat {mnt}/moved/sub/3")), "1 3");
    assert!(!sh(&format!("rmdir {mnt}/tree/3")).0);
    assert_eq!(
        ok(&format!("ls {mnt}/tree | wc -l")),
        (DIRS - 2).to_string()
    );
    drop(unmount);
    let bound = Instant::now() + Duration::from_secs(60);
    client.stop(&session, "op-1", bound).unwrap();
    let keys = s3.keys();
    let below = |dir: &str| {
        keys.iter()
            .filter(|k| k.starts_with(dir) && !k.ends_with('/'))
            .count()
    };
    assert_eq!(below("team/moved/sub/"), FILES);
    assert_eq!((below("team/tree/1/"), below("team/tree/2/")), (0, 0));
    assert_eq!(below("team/tree/"), (DIRS - 2) * FILES);
    third.shutdown_timeout(Duration::from_secs(5));
}
