use std::time::Duration;

use agentrun_guest_wire::operations::SetOnlineMemoryRequest;

use super::{OnlineMemory, plugged_online};

const MAP: &str = "40000000-7fffffff : System RAM\n  40200000-4123ffff : Kernel code\n100000000-107ffffff : System RAM (virtio_mem)\n108000000-10fffffff : System RAM (virtio_mem)\n";

#[test]
fn the_plugged_memory_online_is_the_sum_of_the_virtio_mem_ranges() {
    assert_eq!(plugged_online(MAP), 256 << 20);
    assert_eq!(plugged_online("40000000-7fffffff : System RAM\n"), 0);
}

#[test]
fn the_wait_answers_once_the_plugged_memory_is_online_and_fails_past_its_bound() {
    let dir = tempfile::tempdir().unwrap();
    let iomem = dir.path().join("iomem");
    std::fs::write(&iomem, MAP).unwrap();
    let memory = OnlineMemory::new(&iomem, Duration::from_millis(1), Duration::from_millis(50));
    let answer = memory
        .wait(&SetOnlineMemoryRequest { plugged_mib: 256 })
        .unwrap();
    assert_eq!(answer.plugged_mib, 256);
    assert_eq!(
        memory
            .wait(&SetOnlineMemoryRequest { plugged_mib: 0 })
            .unwrap()
            .plugged_mib,
        256
    );
    let error = memory
        .wait(&SetOnlineMemoryRequest { plugged_mib: 512 })
        .unwrap_err();
    assert!(error.message.contains("not 512"), "{error:?}");
}

use super::{Resize, reclaim_ranges};
use crate::guard::GuardShared;

#[test]
fn the_reclaim_ranges_are_every_system_ram_range_with_near_ones_joined() {
    // The plugged ranges touch: one range; the boot memory ends 2 GiB below them: its own.
    assert_eq!(
        reclaim_ranges(MAP),
        vec![(0x4000_0000, 0x8000_0000), (0x1_0000_0000, 0x1_1000_0000)]
    );
    // Plugged memory 512 MiB above the boot memory is joined to it.
    let near = "40000000-7fffffff : System RAM\n  40200000-4123ffff : Kernel code\na0000000-a7ffffff : System RAM (virtio_mem)\n";
    assert_eq!(reclaim_ranges(near), vec![(0x4000_0000, 0xa800_0000)]);
}

fn resize_dirs(sentry: bool, damon: bool) -> (tempfile::TempDir, Resize) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::write(
        root.join("meminfo"),
        "MemTotal:        1048576 kB\nMemFree: 1 kB\n",
    )
    .unwrap();
    std::fs::write(root.join("iomem"), MAP).unwrap();
    std::fs::create_dir_all(root.join("user")).unwrap();
    std::fs::write(root.join("user/memory.max"), "1\n").unwrap();
    if damon {
        let regions = root.join("damon/kdamonds/0/contexts/0/targets/0/regions");
        std::fs::create_dir_all(regions.join("0")).unwrap();
        std::fs::write(root.join("damon/kdamonds/nr_kdamonds"), "1\n").unwrap();
        std::fs::write(root.join("damon/kdamonds/0/state"), "on\n").unwrap();
        std::fs::write(regions.join("nr_regions"), "0\n").unwrap();
    }
    let resize = Resize {
        meminfo: root.join("meminfo"),
        iomem: root.join("iomem"),
        workload: Some(root.join("user")),
        shm: None,
        damon: root.join("damon"),
        reclaim: std::sync::Arc::default(),
        sentry,
    };
    (dir, resize)
}

#[test]
fn a_resize_writes_the_workload_limit_again_and_tells_the_guard() {
    let (dir, resize) = resize_dirs(true, false);
    let guard = GuardShared::default();
    let applied = resize.apply(&guard).unwrap();
    let limit = (1u64 << 30) - (128 << 20);
    assert_eq!(applied.limit, Some(limit));
    assert_eq!(
        std::fs::read_to_string(dir.path().join("user/memory.max")).unwrap(),
        limit.to_string()
    );
    let high: u64 = std::fs::read_to_string(dir.path().join("user/memory.high"))
        .unwrap()
        .parse()
        .unwrap();
    assert!(high < limit);
    assert_eq!(*guard.resized.lock(), Some((limit, 1 << 30)));
    // No DAMON context runs: no range is committed.
    assert_eq!(applied.reclaim_ranges, 0);
    // While a rescue stands, the raised limit is the guard's to lower.
    let max = dir.path().join("user/memory.max");
    let raised = limit + (16 << 20);
    std::fs::write(&max, format!("{raised}\n")).unwrap();
    guard
        .rescued
        .store(true, std::sync::atomic::Ordering::Release);
    assert_eq!(resize.apply(&guard).unwrap().limit, Some(limit));
    assert_eq!(std::fs::read_to_string(&max).unwrap(), raised.to_string());
}

#[test]
fn a_resize_commits_the_ranges_to_the_running_damon_context() {
    let (dir, resize) = resize_dirs(false, true);
    let applied = resize.apply(&GuardShared::default()).unwrap();
    assert_eq!(applied.reclaim_ranges, 2);
    let regions = dir
        .path()
        .join("damon/kdamonds/0/contexts/0/targets/0/regions");
    assert_eq!(
        std::fs::read_to_string(regions.join("nr_regions")).unwrap(),
        "2"
    );
    let read = |file: &str| std::fs::read_to_string(regions.join(file)).unwrap();
    assert_eq!(read("0/start"), 0x4000_0000u64.to_string());
    assert_eq!(read("0/end"), 0x8000_0000u64.to_string());
    assert_eq!(read("1/start"), 0x1_0000_0000u64.to_string());
    assert_eq!(read("1/end"), 0x1_1000_0000u64.to_string());
    assert_eq!(
        std::fs::read_to_string(dir.path().join("damon/kdamonds/0/state")).unwrap(),
        "commit"
    );
    assert!(!dir.path().join("user/memory.high").exists());
}

/// A guest's map as its kernel writes it: the plugged ranges lie inside the range of the
/// device that plugs them, one level down.
const NESTED: &str = "00001000-0009ffff : System RAM\n00100000-1fffffff : System RAM\n  01000000-01ffffff : Kernel code\n  02000000-027fffff : Kernel data\n8000000000-805fffffff : virtio0\n  8000000000-800fffffff : System RAM (virtio_mem)\n";

#[test]
fn the_reclaim_ranges_take_the_plugged_ranges_inside_their_device_s_range() {
    assert_eq!(plugged_online(NESTED), 256 << 20);
    // The boot memory's two ranges are one; the plugged range, 512 GiB up, is its own.
    assert_eq!(
        reclaim_ranges(NESTED),
        vec![(0x1000, 0x2000_0000), (0x80_0000_0000, 0x80_1000_0000)]
    );
}

#[test]
fn a_resize_writes_the_ranges_of_a_stopped_context_and_commits_nothing() {
    let (dir, resize) = resize_dirs(false, true);
    let state = dir.path().join("damon/kdamonds/0/state");
    std::fs::write(&state, "off\n").unwrap();
    let applied = resize.apply(&GuardShared::default()).unwrap();
    // The context starts again over its regions as they are written: the stop leaves them.
    assert_eq!(applied.reclaim_ranges, 2);
    let regions = dir
        .path()
        .join("damon/kdamonds/0/contexts/0/targets/0/regions");
    assert_eq!(
        std::fs::read_to_string(regions.join("nr_regions")).unwrap(),
        "2"
    );
    assert_eq!(
        std::fs::read_to_string(regions.join("1/end")).unwrap(),
        0x1_1000_0000u64.to_string()
    );
    assert_eq!(std::fs::read_to_string(&state).unwrap(), "off\n");
}

#[test]
fn a_plugged_range_is_online_once_its_memory_blocks_are() {
    let dir = tempfile::tempdir().unwrap();
    let iomem = dir.path().join("iomem");
    std::fs::write(&iomem, NESTED).unwrap();
    // Blocks of 128 MiB: the plugged range is blocks 4096 and 4097. The map names the second
    // from when the kernel adds it; its pages are the guest's once its state reads online.
    let blocks = dir.path().join("memory");
    for block in [4096, 4097] {
        std::fs::create_dir_all(blocks.join(format!("memory{block}"))).unwrap();
    }
    std::fs::write(blocks.join("block_size_bytes"), "8000000\n").unwrap();
    std::fs::write(blocks.join("memory4096/state"), "online\n").unwrap();
    std::fs::write(blocks.join("memory4097/state"), "offline\n").unwrap();
    let memory = OnlineMemory::new(&iomem, Duration::from_millis(1), Duration::from_millis(50))
        .with_blocks(&blocks);
    let error = memory
        .wait(&SetOnlineMemoryRequest { plugged_mib: 256 })
        .unwrap_err();
    assert!(
        error.message.starts_with("128 MiB of plugged memory"),
        "{error:?}"
    );
    // A block the kernel has not made yet is not online either.
    std::fs::remove_file(blocks.join("memory4097/state")).unwrap();
    assert!(
        memory
            .wait(&SetOnlineMemoryRequest { plugged_mib: 256 })
            .is_err()
    );
    std::fs::write(blocks.join("memory4097/state"), "online\n").unwrap();
    let answer = memory
        .wait(&SetOnlineMemoryRequest { plugged_mib: 256 })
        .unwrap();
    assert_eq!(answer.plugged_mib, 256);
    // A guest whose blocks do not read is asked its map alone.
    let unread = OnlineMemory::new(&iomem, Duration::from_millis(1), Duration::from_millis(50))
        .with_blocks(dir.path().join("absent"));
    assert_eq!(
        unread
            .wait(&SetOnlineMemoryRequest { plugged_mib: 256 })
            .unwrap()
            .plugged_mib,
        256
    );
}
