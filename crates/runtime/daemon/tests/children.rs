//! The children that read a tenant's archive or a guest's disk, as the real binary: what they are
//! told, what they make in the directory they are given, and, on a Linux host as root, what is
//! left of the process once it reads.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::Write as _;
use std::path::Path;
use std::process::{Child, Command, Stdio};

const BINARY: &str = env!("CARGO_BIN_EXE_agentrund");

/// A build in `work`, over the source it is written.
fn build(work: &Path, confinement: &[&str]) -> Child {
    std::fs::create_dir(work.join("tree")).unwrap();
    Command::new(BINARY)
        .current_dir(work)
        .args(["toolkit-build", "--operation"])
        .arg("0190f3a27c4e7d1a9a7b2f1c3d4e5f60")
        .args(["--out", "image.erofs", "--work", "tree"])
        .args(["--unpack", "tar_gz", "--heap-mib", "512"])
        .args(confinement)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
}

fn archive() -> Vec<u8> {
    let mut builder = tar::Builder::new(Vec::new());
    let mut header = tar::Header::new_gnu();
    header.set_mode(0o755);
    header.set_size(5);
    builder
        .append_data(&mut header, "bin/tool", &b"hello"[..])
        .unwrap();
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    gz.write_all(&builder.into_inner().unwrap()).unwrap();
    gz.finish().unwrap()
}

/// Ends a build whose source is `source`.
fn end(mut child: Child, source: &[u8]) -> std::process::Output {
    // A child that ended already reads nothing.
    let _ = child.stdin.take().unwrap().write_all(source);
    child.wait_with_output().unwrap()
}

#[test]
fn a_build_unpacks_its_source_and_makes_its_image_where_it_stands() {
    let work = tempfile::tempdir().unwrap();
    let ended = end(build(work.path(), &["--unconfined"]), &archive());
    let stderr = String::from_utf8_lossy(&ended.stderr);
    assert!(ended.status.success(), "{stderr}");
    let report = String::from_utf8(ended.stdout).unwrap();
    let size = std::fs::metadata(work.path().join("image.erofs"))
        .unwrap()
        .len();
    assert!(report.contains("\"digest\":\"sha256:"), "{report}");
    assert!(
        report.contains(&format!("\"size_bytes\":{size}")),
        "{report}"
    );
}

#[test]
fn a_build_that_cannot_confine_itself_makes_nothing() {
    let work = tempfile::tempdir().unwrap();
    let away = work.path().join("no-namespace");
    let ended = end(
        build(
            work.path(),
            &["--netns", away.to_str().unwrap(), "--user", "65534:65534"],
        ),
        &archive(),
    );
    assert!(!ended.status.success());
    let stderr = String::from_utf8_lossy(&ended.stderr);
    assert!(stderr.contains("no-namespace"), "{stderr}");
    assert!(!work.path().join("image.erofs").exists());
}

/// What the kernel says of a confined child while it waits for its input: Linux has the
/// namespaces, and only root may give them up.
#[cfg(target_os = "linux")]
#[test]
fn a_child_that_reads_is_an_account_that_can_do_nothing() {
    use std::os::unix::fs::{MetadataExt as _, chown};
    use std::time::{Duration, Instant};

    const ACCOUNT: u32 = 65_534;
    if std::fs::metadata("/proc/self").unwrap().uid() != 0 {
        eprintln!("skipped: only root enters a namespace and takes an account");
        return;
    }
    let mut elsewhere = Command::new("unshare")
        .args(["--net", "sleep", "60"])
        .spawn()
        .unwrap();
    let ns = |pid: u32| std::fs::read_link(format!("/proc/{pid}/ns/net"));
    let own = std::fs::read_link("/proc/self/ns/net").unwrap();
    let netns = format!("/proc/{}/ns/net", elsewhere.id());
    let until = Instant::now() + Duration::from_secs(10);
    while ns(elsewhere.id()).unwrap() == own {
        assert!(Instant::now() < until, "no other namespace was made");
        std::thread::sleep(Duration::from_millis(10));
    }

    let work = tempfile::tempdir().unwrap();
    chown(work.path(), Some(ACCOUNT), Some(ACCOUNT)).unwrap();
    let account = format!("{ACCOUNT}:{ACCOUNT}");
    let child = build(work.path(), &["--netns", &netns, "--user", &account]);
    chown(work.path().join("tree"), Some(ACCOUNT), Some(ACCOUNT)).unwrap();
    let pid = child.id();
    let field = |name: &str| {
        let status = std::fs::read_to_string(format!("/proc/{pid}/status")).unwrap();
        let line = status.lines().find(|line| line.starts_with(name)).unwrap();
        let (_, value) = line.split_once(':').unwrap();
        value.split_whitespace().next().unwrap().to_owned()
    };
    // The bound on processes is the last step before the first read.
    let bounded = || {
        std::fs::read_to_string(format!("/proc/{pid}/limits"))
            .unwrap()
            .lines()
            .any(|line| {
                line.starts_with("Max processes") && line.split_whitespace().nth(2) == Some("0")
            })
    };
    while !bounded() {
        assert!(Instant::now() < until, "the child never confined itself");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(field("Uid"), ACCOUNT.to_string());
    assert_eq!(field("Gid"), ACCOUNT.to_string());
    assert_eq!(u64::from_str_radix(&field("CapEff"), 16).unwrap(), 0);
    assert_eq!(u64::from_str_radix(&field("CapPrm"), 16).unwrap(), 0);
    assert_eq!(field("NoNewPrivs"), "1");
    assert_ne!(ns(pid).unwrap(), own, "the child is on the host's network");

    // Confined, it still builds.
    let ended = end(child, &archive());
    let _ = elsewhere.kill();
    let _ = elsewhere.wait();
    let stderr = String::from_utf8_lossy(&ended.stderr);
    assert!(ended.status.success(), "{stderr}");
    let image = std::fs::metadata(work.path().join("image.erofs")).unwrap();
    assert_eq!(image.uid(), ACCOUNT);
}
