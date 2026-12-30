// Copyright 2026 AgentRun authors.
// SPDX-License-Identifier: Apache-2.0

//! A local COW drive's engine on threads that hold the filter of the block workers.
//!
//! A system call that the filter does not name ends the whole VMM, and a debug build runs with an
//! empty filter. So the filter is compiled here from its source, and a child process runs every
//! operation of the engine under it: a call that is missing ends the child, which says its number.

use std::ffi::{c_int, c_void};
use std::fs::File;
use std::os::unix::fs::{FileExt, symlink};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Barrier};
use std::time::Duration;

use agentrun_cow::delta::{DeltaHeader, FlushPolicy, ParentKind, PartKind, PayloadCache};
use agentrun_cow::engine::uring::UringFactory;
use agentrun_cow::engine::{Admission, Drain, Segment};
use agentrun_cow::file::create_delta;
use agentrun_cow::{CowEngine, DriveUpdate, EngineOptions, UpdateOutcome};
use serde_json::{Value, json};
use vmm::seccomp::{BpfProgram, apply_filter, deserialize_binary};
use vmm_sys_util::signal::register_signal_handler;
use vmm_sys_util::tempdir::TempDir;

/// Set in the child process.
const CHILD: &str = "AGENTRUN_LOCAL_COW_FILTER_CHILD";
const NAME: &str = "test_the_engine_runs_under_the_block_workers_filter";
const SIZE: u64 = 64 << 20;
/// Each queue works in a part of the disk of its own.
const PART: u64 = 8 << 20;
const BLOCK: usize = 4096;

/// Says which call the filter refused, and ends the process.
extern "C" fn refused(_signal: c_int, info: *mut libc::siginfo_t, _context: *mut c_void) {
    // SAFETY: the kernel puts the number of the refused call at this place of a SIGSYS.
    let mut call = unsafe { *info.cast::<i32>().offset(6) };
    let mut text = *b"refused system call 0000\n";
    for digit in text[20..24].iter_mut().rev() {
        *digit += u8::try_from(call % 10).unwrap_or(0);
        call /= 10;
    }
    // SAFETY: both calls are safe in a handler, and the text is of this frame.
    unsafe {
        libc::write(libc::STDERR_FILENO, text.as_ptr().cast(), text.len());
        libc::_exit(1);
    }
}

/// The block workers' filter of this machine's kind, compiled into `dir`.
fn filter(dir: &Path) -> Arc<BpfProgram> {
    let arch = std::env::consts::ARCH;
    let source = format!(
        "{}/../../resources/seccomp/{arch}-unknown-linux-musl.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let mut rules: Value = serde_json::from_reader(File::open(source).unwrap()).unwrap();
    if cfg!(debug_assertions) {
        // Before it closes a descriptor the standard library of such a build asks whether it is
        // open.
        let worker = rules["blk_worker"]["filter"].as_array_mut().unwrap();
        worker.push(json!({
            "syscall": "fcntl",
            "args": [{ "index": 1, "type": "dword", "op": "eq", "val": libc::F_GETFD }]
        }));
    }
    let (source, compiled) = (dir.join("filter.json"), dir.join("filter.bpf"));
    std::fs::write(&source, rules.to_string()).unwrap();
    let (source, out) = (source.to_str().unwrap(), compiled.to_str().unwrap());
    seccompiler::compile_bpf(source, arch, out, false, false).unwrap();
    let filters = deserialize_binary(File::open(compiled).unwrap()).unwrap();
    filters["blk_worker"].clone()
}

/// The files of a drive: a base of ones, a writer over it, and the child of the cut to come.
struct Files {
    dir: TempDir,
    child: PathBuf,
    drive: PathBuf,
}

fn files(payload_cache: PayloadCache, allocate_ahead: u8) -> Files {
    let dir = TempDir::new().unwrap();
    let path = |name: &str| dir.as_path().join(name);
    let base = File::create(path("base.raw")).unwrap();
    base.set_len(SIZE).unwrap();
    for part in 0..SIZE / PART {
        base.write_all_at(&[1; 1 << 20], part * PART).unwrap();
    }
    let header = |parent_kind, parent: &str, rebase| DeltaHeader {
        size: SIZE,
        sealed: false,
        parent_kind,
        parent_name: parent.into(),
        flush_policy: FlushPolicy::Order,
        payload_cache,
        level: 0,
        part_kind: PartKind::Payload,
        allocate_ahead,
        rebase,
        remote: None,
    };
    let writer = path("disk.cow");
    create_delta(&writer, &header(ParentKind::RawFile, "base.raw", false)).unwrap();
    std::fs::hard_link(&writer, path("sealed.cow")).unwrap();
    let child = path("child.cow");
    create_delta(&child, &header(ParentKind::SealedDelta, "sealed.cow", true)).unwrap();
    let drive = path("drive");
    symlink(&writer, &drive).unwrap();
    Files { dir, child, drive }
}

/// Memory of a guest, at a block's alignment as direct I/O asks for.
struct Memory {
    bytes: Vec<u8>,
    from: usize,
}

impl Memory {
    fn new(len: usize) -> Self {
        let bytes = vec![0; len + BLOCK];
        let from = bytes.as_ptr().align_offset(BLOCK);
        Memory { bytes, from }
    }

    /// The first `len` bytes, all `byte`.
    fn filled(&mut self, len: usize, byte: u8) -> &mut [u8] {
        let part = &mut self.bytes[self.from..self.from + len];
        part.fill(byte);
        part
    }

    /// The first `len` bytes in segments of a block at most.
    fn segments(&mut self, len: usize) -> Vec<Segment> {
        let part = &mut self.bytes[self.from..self.from + len];
        let parts = part.chunks_mut(BLOCK);
        parts
            .map(|part| Segment::new(part.as_mut_ptr(), part.len()))
            .collect()
    }
}

/// Waits for the request that `engine` holds.
fn end(engine: &mut CowEngine, admission: Admission) {
    assert_eq!(admission, Admission::Queued);
    engine.dispatch();
    if !engine.drain_within(Duration::from_secs(5)) {
        engine.drain(Drain::Finish);
    }
    engine.next_completion().unwrap().result.unwrap();
}

fn write(engine: &mut CowEngine, memory: &mut Memory, at: u64, len: usize, byte: u8) {
    memory.filled(len, byte);
    let segments = memory.segments(len);
    // SAFETY: the memory outlives the request, which `end` waits for.
    let admission = unsafe { engine.enqueue_write(1, at, segments) }.unwrap();
    end(engine, admission);
}

fn read(engine: &mut CowEngine, memory: &mut Memory, at: u64, len: usize) -> Vec<u8> {
    let segments = memory.segments(len);
    // SAFETY: as above.
    let admission = unsafe { engine.enqueue_read(1, at, segments) }.unwrap();
    end(engine, admission);
    memory.bytes[memory.from..memory.from + len].to_vec()
}

/// Every request that a guest can ask of the part of the disk at `at`.
fn requests(engine: &mut CowEngine, memory: &mut Memory, at: u64, byte: u8) {
    // Many blocks at once, some of them again, a piece of one that the layer below holds.
    write(engine, memory, at, 128 << 10, byte);
    write(engine, memory, at + 8192, BLOCK, byte + 1);
    write(engine, memory, at + (512 << 10) + 512, 512, byte + 2);
    let zero = engine.enqueue_zero(1, at + 16384, 8192).unwrap();
    end(engine, zero);
    let flush = engine.enqueue_flush(1).unwrap();
    end(engine, flush);
    let found = read(engine, memory, at, 128 << 10);
    assert!(found[..8192].iter().all(|b| *b == byte));
    assert!(found[8192..12288].iter().all(|b| *b == byte + 1));
    assert!(found[16384..24576].iter().all(|b| *b == 0));
    let merged = read(engine, memory, at + (512 << 10), BLOCK);
    assert!(merged[..512].iter().all(|b| *b != 0 && *b != byte + 2));
    assert!(merged[512..1024].iter().all(|b| *b == byte + 2));
}

/// The life of a drive of `queues` queues, each on a thread that holds `filter`.
fn drive(filter: &Arc<BpfProgram>, queues: usize, cache: PayloadCache, allocate_ahead: u8) {
    let files = files(cache, allocate_ahead);
    let options = EngineOptions {
        factory: Arc::new(UringFactory::probe().unwrap()),
        ..EngineOptions::default()
    };
    let first = CowEngine::open(&files.drive, options).unwrap();
    let mut engines: Vec<_> = (1..queues).map(|_| first.attach().unwrap()).collect();
    engines.push(first);
    let together = Arc::new(Barrier::new(queues));
    let threads: Vec<_> = engines
        .into_iter()
        .enumerate()
        .map(|(queue, mut engine)| {
            let (filter, together) = (filter.clone(), together.clone());
            let update = DriveUpdate::Switch {
                child: files.child.clone(),
            };
            std::thread::spawn(move || {
                apply_filter(&filter).unwrap();
                let mut memory = Memory::new(128 << 10);
                let at = queue as u64 * PART;
                requests(&mut engine, &mut memory, at, 10);
                together.wait();
                // The cut of a running guest: the last to join opens the child.
                let joined = engine.join(&update).unwrap();
                together.wait();
                requests(&mut engine, &mut memory, at, 20);
                together.wait();
                // The seal of a paused one, taken back and made again.
                for update in [DriveUpdate::Seal, DriveUpdate::Unseal, DriveUpdate::Seal] {
                    engine.join(&update).unwrap();
                    together.wait();
                    engine.leave();
                    together.wait();
                }
                usize::from(joined == UpdateOutcome::Applied)
            })
        })
        .collect();
    let applied: usize = threads.into_iter().map(|t| t.join().unwrap()).sum();
    assert_eq!(applied, 1);
    drop(files.dir);
}

#[test]
fn test_the_engine_runs_under_the_block_workers_filter() {
    if std::env::var_os(CHILD).is_none() {
        let child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", NAME, "--nocapture", "--test-threads=1"])
            // The filter is of a build on musl: the allocator of another libc would protect the
            // memory that it keeps for each thread, which the filter rightly refuses.
            .env("MALLOC_ARENA_MAX", "1")
            .env(CHILD, "1")
            .output()
            .unwrap();
        assert!(
            child.status.success(),
            "{}\n{}\n{}",
            child.status,
            String::from_utf8_lossy(&child.stdout),
            String::from_utf8_lossy(&child.stderr)
        );
        return;
    }
    register_signal_handler(libc::SIGSYS, refused).unwrap();
    let dir = TempDir::new().unwrap();
    let filter = filter(dir.as_path());
    for queues in [1, 2, 4] {
        for cache in [PayloadCache::Direct, PayloadCache::PageCache] {
            for allocate_ahead in [0, 3] {
                drive(&filter, queues, cache, allocate_ahead);
            }
        }
    }
}
