#![allow(clippy::unwrap_used, clippy::expect_used)]
#![forbid(unsafe_code)]

//! A session's server against Linux's kernel NFS client: the client mounts it from a loopback
//! port with the options a guest mounts a live mount with (NFS and MOUNT on that one port), and
//! files, directories, renames, removes, truncates and a large file go through it to a fake S3
//! store; a second server of the same store, as after a pause, serves them back.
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

    if !root() {
        eprintln!("skipped: mounting needs root");
        return;
    }
    // Whoever runs the test loads the client (`modprobe nfsv3`): a test changes no host's kernel.
    if !std::fs::read_to_string("/proc/filesystems")
        .unwrap()
        .contains("\tnfs\n")
    {
        eprintln!("skipped: this kernel has no NFS client");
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
    // What the store cannot keep is refused.
    assert!(!sh(&format!("ln -s a.txt {mnt}/work/link")).0);
    assert!(!sh(&format!("ln {mnt}/work/a.txt {mnt}/work/hard")).0);
    assert!(
        !sh(&format!("rmdir {mnt}/work")).0,
        "a directory with entries stays"
    );
    let listing = ok(&format!("cd {mnt} && find . | sort"));
    assert_eq!(
        listing,
        ". ./empty ./log ./log.1 ./moved ./moved/hello.txt ./t.txt ./work ./work/a.txt ./work/deep ./work/deep/big.bin"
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
    // Six files, and markers of directories that are still there: one that has files by now may
    // have been sent while it had none.
    let left = s3.keys();
    let (markers, files): (Vec<_>, Vec<_>) = left.iter().partition(|key| key.ends_with('/'));
    assert_eq!(files.len(), 6, "{left:?}");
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
