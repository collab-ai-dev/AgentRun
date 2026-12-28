#![allow(clippy::unwrap_used, clippy::expect_used)]
#![forbid(unsafe_code)]
#![cfg(target_os = "linux")]

//! What a guest's file calls of a live mount cost over a loopback connection: Linux's kernel
//! client mounts a session's server as a guest does, with nothing of the volume in its cache nor
//! in the server's, over a fake S3 store that holds each answer back for a while. No VM: a guest's
//! own faults are not in it.
//!
//! A measurement, run alone with `--release --ignored --nocapture`. Needs Linux, for its client
//! and its `/proc`, root for `mount`, and the kernel's NFS client loaded. `TMPDIR` names a
//! directory with 5 GiB free.

mod support;

use std::collections::BTreeMap;
use std::io::Read as _;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use agentrun_guest_wire::nfs;
use agentrun_guest_wire::operations::NfsMount;
use agentrun_mount_server::client::Client;
use agentrun_mount_server::daemon::Daemon;
use agentrun_mount_server::protocol::{Secret, SessionName, StartSession, StoreSpec};
use support::s3::FakeS3;
use tokio_util::sync::CancellationToken;

/// The rounds that count, after one that does not. The last ones read the large file too.
const ROUNDS: usize = 12;
const LARGE_ROUNDS: usize = 3;

/// How long the store takes to begin an answer.
const STORE_MS: u64 = 10;

const SMALL_FILES: usize = 300;
const DIRECTORIES: usize = 300;
const OTHERS: usize = 30_000;
const LARGE: usize = 1 << 30;

/// The processor time that the server's threads took.
fn served() -> Duration {
    let threads = std::fs::read_dir("/proc/self/task").unwrap();
    let took = threads.filter_map(|thread| {
        let thread = thread.ok()?.path();
        let name = std::fs::read_to_string(thread.join("comm")).ok()?;
        let took = std::fs::read_to_string(thread.join("schedstat")).ok()?;
        (name.trim() == "served").then(|| took.split(' ').next()?.parse::<u64>().ok())?
    });
    Duration::from_nanos(took.sum())
}

/// The calls that the client sent for the mount at `at`, by procedure.
fn calls(at: &Path) -> String {
    let stats = std::fs::read_to_string("/proc/self/mountstats").unwrap();
    let named = format!(" mounted on {} ", at.display());
    let lines = stats.lines().skip_while(|line| !line.contains(&named));
    let own = lines
        .skip(1)
        .take_while(|line| !line.starts_with("device "));
    let counts = own.filter_map(|line| {
        let (name, numbers) = line.trim().split_once(": ")?;
        let count: u64 = numbers.split_whitespace().next()?.parse().ok()?;
        let is_call = name.chars().all(|c| c.is_ascii_uppercase()) && count > 0;
        is_call.then(|| format!("{name} {count}"))
    });
    counts.collect::<Vec<_>>().join(", ")
}

fn read_files(directory: &Path) -> usize {
    let entries = std::fs::read_dir(directory).unwrap();
    let files = entries.map(|entry| std::fs::read(entry.unwrap().path()).unwrap().len());
    files.sum()
}

/// The files below `directory`, by the kinds that its listings tell.
fn walk(directory: &Path) -> usize {
    let entries = std::fs::read_dir(directory).unwrap();
    let files = entries.map(|entry| {
        let entry = entry.unwrap();
        match entry.file_type().unwrap().is_dir() {
            true => walk(&entry.path()),
            false => 1,
        }
    });
    files.sum()
}

fn read_through(file: &Path) -> usize {
    let mut file = std::fs::File::open(file).unwrap();
    let mut piece = vec![0; 1 << 20];
    let mut length = 0;
    loop {
        match file.read(&mut piece).unwrap() {
            0 => return length,
            read => length += read,
        }
    }
}

#[test]
#[ignore = "a measurement: run it alone, as root, with --release --ignored --nocapture"]
fn what_a_kernel_clients_calls_cost() {
    assert!(
        std::fs::read_to_string("/proc/filesystems")
            .unwrap()
            .contains("\tnfs\n"),
        "this kernel has no NFS client"
    );
    let s3 = FakeS3::start("volume", "AKCOST");
    for file in 0..SMALL_FILES {
        s3.put(&format!("team/small/{file:03}.py"), &[b'#'; 60]);
    }
    for file in 0..DIRECTORIES * 3 {
        let (dir, file) = (file / 3, file % 3);
        s3.put(&format!("team/tree/{dir}/{file}"), &[b'#'; 60]);
    }
    for file in 0..OTHERS {
        s3.put(&format!("team/others/{file}"), b"");
    }
    s3.put("team/large.bin", &vec![7; LARGE]);
    s3.first_byte_ms.store(STORE_MS, Ordering::SeqCst);

    let work = tempfile::tempdir().unwrap();
    let dir = work.path().join("mount-server");
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name("served")
        .enable_all()
        .build()
        .unwrap();
    let daemon = Arc::new(Daemon::open(&dir).unwrap());
    runtime.spawn(daemon.serve(CancellationToken::new()));
    let client = Client::new(&dir, "/nonexistent");
    while client.hello().is_err() {
        std::thread::sleep(Duration::from_millis(10));
    }
    let at = work.path().join("mounted");
    std::fs::create_dir(&at).unwrap();

    let mut cases: BTreeMap<&str, (Vec<Duration>, Duration)> = BTreeMap::new();
    let mut of_a_round = String::new();
    for round in 0..=ROUNDS {
        let mut timed = |case: &'static str, work: &mut dyn FnMut()| {
            let (cpu, begun) = (served(), Instant::now());
            work();
            let took = begun.elapsed();
            if round > 0 {
                let of = cases.entry(case).or_default();
                of.0.push(took);
                of.1 += served().saturating_sub(cpu);
            }
        };
        let session = SessionName::parse(&format!("cost-{round}")).unwrap();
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
        let mut port = 0;
        timed("1 a session's start", &mut || {
            port = client
                .start(start.clone(), Duration::from_secs(60))
                .unwrap()
                .0;
        });
        let server = [127, 0, 0, 1].into();
        let options = nfs::live_options(&NfsMount {
            name: "work".into(),
            guest_path: "/work".into(),
            server: "127.0.0.1".into(),
            port: port.into(),
            read_only: false,
            cache: true,
            cache_secs: None,
            cache_lookups: None,
        });
        let options = std::ffi::CString::new(nfs::nfs_data(server, port, &options)).unwrap();
        let mount = || {
            rustix::mount::mount(
                nfs::nfs_source(server, "/"),
                &at,
                "nfs",
                rustix::mount::MountFlags::empty(),
                options.as_c_str(),
            )
            .unwrap();
        };
        let unmount = || {
            rustix::mount::unmount(&at, rustix::mount::UnmountFlags::empty()).unwrap();
        };
        timed("2 mount", &mut || mount());
        timed("3 small files, first", &mut || {
            assert_eq!(read_files(&at.join("small")), SMALL_FILES * 60);
        });
        timed("5 walk of 300 directories, first", &mut || {
            assert_eq!(walk(&at.join("tree")), DIRECTORIES * 3);
        });
        std::fs::create_dir(at.join("made")).unwrap();
        timed("7 small files, written", &mut || {
            for file in 0..SMALL_FILES {
                std::fs::write(at.join(format!("made/{file}")), [b'#'; 60]).unwrap();
            }
        });
        std::fs::remove_dir_all(at.join("made")).unwrap();
        of_a_round = calls(&at);
        unmount();
        mount();
        timed("4 small files, from the server's cache", &mut || {
            assert_eq!(read_files(&at.join("small")), SMALL_FILES * 60);
        });
        timed("6 walk, from the server's memory", &mut || {
            assert_eq!(walk(&at.join("tree")), DIRECTORIES * 3);
        });
        if round > ROUNDS - LARGE_ROUNDS {
            timed("8 1 GiB, first", &mut || {
                assert_eq!(read_through(&at.join("large.bin")), LARGE);
            });
            unmount();
            mount();
            timed("9 1 GiB, from the server's cache", &mut || {
                assert_eq!(read_through(&at.join("large.bin")), LARGE);
            });
        }
        unmount();
        let bound = Instant::now() + Duration::from_secs(60);
        client.stop(&session, "op-1", bound).unwrap();
    }
    for (case, (mut times, cpu)) in cases {
        times.sort();
        println!(
            "{case}: median {:.3} ms, 90th percentile {:.3} ms, the server's processor {:.3} ms",
            times[times.len() / 2].as_secs_f64() * 1e3,
            times[times.len() * 9 / 10].as_secs_f64() * 1e3,
            cpu.as_secs_f64() * 1e3 / times.len() as f64,
        );
    }
    println!("the calls of a round's first mount: {of_a_round}");
}
