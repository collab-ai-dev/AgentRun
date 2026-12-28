#![allow(clippy::unwrap_used, clippy::expect_used)]
#![forbid(unsafe_code)]
#![cfg(target_os = "linux")]

//! What a guest's first file calls of a toolkit cost over a loopback connection: Linux's kernel
//! client mounts the tree as a guest does and reads it with nothing of it in its cache, from a
//! server on one thread, as the worker has it. No VM: a guest's own faults are not in it.
//!
//! A measurement, run alone with `--release --ignored --nocapture`. Needs Linux, for its client
//! and its `/proc`, root for `mount`, and the kernel's NFS client loaded. `TMPDIR` names a
//! directory on a disk's filesystem, as a node's images are: a `tmpfs` does not say what it holds.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_egress::exports::{ExportConnection, ExportService, READS_PER_EXECUTION};
use agentrun_egress::{AdmissionKey, METRICS, Moved, Procedure};
use agentrun_guest_wire::nfs;
use agentrun_image_builder::{ToolkitBounds, ToolkitImage, ToolkitOwner};
use agentrun_node_channel::net::v1 as wire;
use sha2::Digest as _;

/// The rounds that count, after one that does not.
const ROUNDS: usize = 40;
const SMALL_FILES: usize = 300;
const LARGE: usize = 8 << 20;

const PROCEDURES: [Procedure; 8] = [
    Procedure::Getattr,
    Procedure::Lookup,
    Procedure::Access,
    Procedure::Readlink,
    Procedure::Read,
    Procedure::Readdir,
    Procedure::Readdirplus,
    Procedure::Other,
];

/// A toolkit's image with small files and a large one; answers its digest and its length.
fn image(work: &Path, at: &Path) -> ([u8; 32], u64) {
    let mut source = tar::Builder::new(Vec::new());
    let mut add = |path: &str, data: &[u8]| {
        let mut header = tar::Header::new_gnu();
        header.set_mode(0o644);
        header.set_size(data.len() as u64);
        source.append_data(&mut header, path, data).unwrap();
    };
    add("large.bin", &vec![7; LARGE]);
    for i in 0..SMALL_FILES {
        add(&format!("small/{i:03}.py"), &[b'#'; 60]);
    }
    let source = source.into_inner().unwrap();
    ToolkitImage {
        operation: [5; 16],
        owner: ToolkitOwner { uid: 0, gid: 0 },
        bounds: ToolkitBounds::default(),
    }
    .build(&mut &source[..], work, at)
    .unwrap();
    let image = std::fs::read(at).unwrap();
    (sha2::Sha256::digest(&image).into(), image.len() as u64)
}

/// Serves the image as mount 0 on a loopback port, on one thread named `served`.
fn serve(image: &Path, digest: [u8; 32], length: u64) -> u16 {
    let service = ExportService::new();
    let key = AdmissionKey {
        epoch: "e1".into(),
        mark: 1,
    };
    let entry = wire::ExportEntry {
        index: 0,
        tree: wire::ExportTree::Mounts as i32,
        name: "0".into(),
        digest: digest.to_vec(),
        toolkit: "tk".into(),
    };
    let image = std::fs::File::open(image).unwrap();
    let named = wire::ExportImage {
        digest: digest.to_vec(),
        length,
    };
    service.write().add_image(&named, Some(image.into()));
    service.write().set_table(&key, &[entry]).unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    let serving = move || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .thread_name("served")
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async move {
            let listener = tokio::net::TcpListener::from_std(listener).unwrap();
            loop {
                let (stream, _) = listener.accept().await.unwrap();
                stream.set_nodelay(true).unwrap();
                let connection = ExportConnection {
                    service: Arc::clone(&service),
                    key: key.clone(),
                    execution_reads: Arc::new(tokio::sync::Semaphore::new(READS_PER_EXECUTION)),
                    cut: tokio_util::sync::CancellationToken::new(),
                };
                tokio::spawn(async move {
                    let _ = connection.serve(stream, &Moved::default()).await;
                });
            }
        });
    };
    std::thread::Builder::new()
        .name("served".into())
        .spawn(serving)
        .unwrap();
    port
}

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

fn read_all(directory: &Path) {
    for entry in std::fs::read_dir(directory).unwrap() {
        assert_eq!(std::fs::read(entry.unwrap().path()).unwrap().len(), 60);
    }
}

#[test]
#[ignore = "a measurement: run it alone, as root, with --release --ignored --nocapture"]
fn what_a_kernel_clients_first_calls_cost() {
    assert!(
        std::fs::read_to_string("/proc/filesystems")
            .unwrap()
            .contains("\tnfs\n"),
        "this kernel has no NFS client"
    );
    let work = tempfile::tempdir().unwrap();
    let path = work.path().join("image.erofs");
    let (digest, length) = image(work.path(), &path);
    let port = serve(&path, digest, length);
    let at = work.path().join("mounted");
    std::fs::create_dir(&at).unwrap();
    let server = [127, 0, 0, 1].into();
    let options = nfs::nfs_data(server, port, &nfs::tree_options(nfs::TOOLKIT_TREE_CACHE));
    let options = std::ffi::CString::new(options).unwrap();

    let mut cases: BTreeMap<&str, (Vec<Duration>, Duration)> = BTreeMap::new();
    let mut calls = [0; PROCEDURES.len()];
    for round in 0..=ROUNDS {
        let before = PROCEDURES.map(|of| METRICS.export_call_seconds.count_of(of));
        let mut timed = |case: &'static str, work: &dyn Fn()| {
            let (cpu, begun) = (served(), Instant::now());
            work();
            let took = begun.elapsed();
            if round > 0 {
                let of = cases.entry(case).or_default();
                of.0.push(took);
                of.1 += served().saturating_sub(cpu);
            }
        };
        timed("1 mount", &|| {
            rustix::mount::mount(
                nfs::nfs_source(server, "/mounts"),
                &at,
                "nfs",
                rustix::mount::MountFlags::RDONLY,
                options.as_c_str(),
            )
            .unwrap();
        });
        timed("2 small files, first", &|| read_all(&at.join("0/small")));
        timed("3 small files, again", &|| read_all(&at.join("0/small")));
        timed("4 large file, first", &|| {
            assert_eq!(std::fs::read(at.join("0/large.bin")).unwrap().len(), LARGE);
        });
        rustix::mount::unmount(&at, rustix::mount::UnmountFlags::empty()).unwrap();
        for (of, (count, before)) in calls.iter_mut().zip(before).enumerate() {
            *count = METRICS.export_call_seconds.count_of(PROCEDURES[of]) - before;
        }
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
    let calls: Vec<String> = PROCEDURES
        .iter()
        .zip(calls)
        .map(|(of, count)| format!("{of:?} {count}"))
        .collect();
    println!("the calls of a round: {}", calls.join(", "));
}
