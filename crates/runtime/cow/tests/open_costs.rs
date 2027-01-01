#![cfg(target_os = "linux")]
#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What an engine of a large disk costs: memory follows what was written to the disk and not the
//! disk's size, at the open of its writer and at a switch to a child. Linux only: elsewhere a
//! filesystem may report the holes of a new file as data, which a rebuild then reads.

use std::alloc::{GlobalAlloc, Layout, System};
use std::fs::{self, File};
use std::os::unix::fs::symlink;
use std::sync::atomic::{AtomicU64, Ordering};

use agentrun_cow::delta::{
    BLOCK, DeltaHeader, FlushPolicy, MAP_PAGE, Ownership, ParentKind, PartKind, PayloadCache,
};
use agentrun_cow::file::create_delta;
use agentrun_cow::{CowEngine, EngineOptions, EngineRequest};

/// Counts every byte this process asks its allocator for.
struct Counting;

static ASKED: AtomicU64 = AtomicU64::new(0);

// SAFETY: every call goes to the system allocator as it came.
#[allow(unsafe_code)]
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ASKED.fetch_add(layout.size() as u64, Ordering::Relaxed);
        // SAFETY: the caller's promise is the system allocator's.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        ASKED.fetch_add(layout.size() as u64, Ordering::Relaxed);
        // SAFETY: the caller's promise is the system allocator's.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: the caller's promise is the system allocator's.
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static COUNTING: Counting = Counting;

const SIZE: u64 = 256 << 30;

fn header(parent_kind: ParentKind, parent: &str) -> DeltaHeader {
    DeltaHeader {
        size: SIZE,
        sealed: false,
        parent_kind,
        parent_name: parent.to_owned(),
        flush_policy: FlushPolicy::Order,
        payload_cache: PayloadCache::PageCache,
        level: 0,
        part_kind: PartKind::Payload,
        allocate_ahead: 0,
        rebase: false,
        remote: None,
    }
}

/// Bytes asked for while `work` ran. The one test of this program runs on its own.
fn asked(work: impl FnOnce()) -> u64 {
    let before = ASKED.load(Ordering::Relaxed);
    work();
    ASKED.load(Ordering::Relaxed) - before
}

#[test]
fn an_engine_of_a_large_disk_takes_memory_for_what_was_written() {
    let dir = tempfile::tempdir().unwrap();
    let path = |name: &str| dir.path().join(name);
    File::create(path("base")).unwrap().set_len(SIZE).unwrap();
    create_delta(&path("w0.cow"), &header(ParentKind::RawFile, "base")).unwrap();
    symlink("w0.cow", path("drive")).unwrap();
    let mut engine = None;
    let open = asked(|| {
        engine = Some(CowEngine::open(&path("drive"), EngineOptions::default()).unwrap());
    });
    assert!(open < 1 << 20, "an open asked for {open} bytes");
    let mut engine = engine.unwrap();
    // One block in each of 40 places, 4 GiB apart.
    let write = asked(|| {
        for i in 0..40 {
            engine.write(i * (4 << 30), &[7; BLOCK as usize]).unwrap();
        }
    });
    assert!(write < 1 << 20, "40 writes asked for {write} bytes");
    engine
        .execute(EngineRequest::WriteZeroes {
            offset: MAP_PAGE * BLOCK,
            len: BLOCK,
        })
        .unwrap();
    // A reopen reads the parts of the map and of the payload that hold something.
    drop(engine);
    let mut engine = None;
    let reopen = asked(|| {
        engine = Some(CowEngine::open(&path("drive"), EngineOptions::default()).unwrap());
    });
    assert!(reopen < 2 << 20, "a reopen asked for {reopen} bytes");
    let mut engine = engine.unwrap();
    assert_eq!(engine.ownership(39 << 20), Ownership::Data);
    assert_eq!(engine.ownership(MAP_PAGE), Ownership::Zero);
    fs::hard_link(path("w0.cow"), path("c1.cow")).unwrap();
    let child = header(ParentKind::SealedDelta, "c1.cow");
    create_delta(&path("w1.cow"), &child).unwrap();
    let switch = asked(|| engine.switch_to(&path("w1.cow")).unwrap());
    assert!(switch < 2 << 20, "a switch asked for {switch} bytes");
    let mut block = [0u8; BLOCK as usize];
    engine.read(39 * (4 << 30), &mut block).unwrap();
    assert_eq!(block, [7; BLOCK as usize]);
}
