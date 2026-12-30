#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The system calls the engine makes on a VMM's threads once their seccomp filters are on,
//! against the filters the two VMMs carry. A filter that lacks one ends the VMM the first time the
//! path that makes it runs, which may be long after the start: the child of a cut, for one, opens
//! only as the first cut comes.

use std::path::{Path, PathBuf};

/// Each call, and what the engine makes it for, on the thread that serves a queue.
const AFTER_THE_FILTER: &[(&str, &str)] = &[
    ("io_uring_enter", "each drain of requests"),
    ("io_uring_setup", "the ring of a thread that has none yet"),
    ("read", "the descriptor that says a request ended"),
    ("write", "the same, for one that ended with no operation"),
    ("mmap", "the rings of a new ring, and memory"),
    ("munmap", "the same, given back"),
    ("openat", "the child writer a cut opens"),
    ("flock", "the lock of that child"),
    ("lseek", "the look whether that child holds anything"),
    ("fstat", "which files that child and its chain are"),
    ("fcntl", "a copy of the child's descriptor"),
    ("close", "the descriptors of the writer a cut leaves"),
    ("futex", "the engine's locks"),
];

fn upstream() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../upstream")
}

/// The calls the filter `name` of Firecracker's filters for `arch` allows, whatever their
/// arguments.
fn firecracker_filter(arch: &str, name: &str) -> Vec<String> {
    let path = upstream().join(format!(
        "firecracker/resources/seccomp/{arch}-unknown-linux-musl.json"
    ));
    let text = std::fs::read_to_string(&path).unwrap();
    let filters: serde_json::Value = serde_json::from_str(&text).unwrap();
    let rules = filters[name]["filter"].as_array().unwrap();
    assert_eq!(filters[name]["default_action"], "trap", "{arch} {name}");
    rules
        .iter()
        .map(|rule| rule["syscall"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn the_firecracker_filters_allow_each_call_the_engine_makes() {
    for arch in ["x86_64", "aarch64"] {
        // A drive of one queue runs on the VMM thread, one of several on block workers.
        for name in ["vmm", "blk_worker"] {
            let allowed = firecracker_filter(arch, name);
            let missing: Vec<&str> = (AFTER_THE_FILTER.iter().map(|(call, _)| *call))
                .filter(|call| !allowed.iter().any(|rule| rule == call))
                .collect();
            assert!(
                missing.is_empty(),
                "the {arch} {name} filter lacks {missing:?}"
            );
        }
    }
}

#[test]
fn the_cloud_hypervisor_block_thread_may_use_its_rings() {
    let path = upstream().join("cloud-hypervisor/virtio-devices/src/seccomp_filters.rs");
    let text = std::fs::read_to_string(&path).unwrap();
    let start = text.find("fn virtio_block_thread_rules").unwrap();
    let rules = &text[start..];
    let rules = &rules[..rules.find("\n}\n").unwrap()];
    // What every device's thread may do (the eventfds, memory, locks) is allowed elsewhere.
    for call in ["io_uring_enter", "io_uring_setup"] {
        assert!(
            rules.contains(&format!("libc::SYS_{call},")),
            "the block thread's rules lack {call}"
        );
    }
}
