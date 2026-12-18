---
id: 236
title: "Every memory-device read waits for a device I/O thread, even one the host holds: 1,000 cold restores of 20 checkpoints take 1.31 to 1.35 s against sandbox-lab's 351 to 370 ms"
type: performance
labels: [type/performance, area/remote, priority/p0, needs/x86-kvm]
status: in-progress
opened: 2026-12-12
milestone: M6
---

## Summary

The copied cold cell (`scripts/origin-populations.sh`, sandbox-lab's reference command: one Firecracker producer, a consumer behind
a 1 ms round trip to its MinIO store, 20 checkpoints of a 1 GiB guest with 128 MiB of filled memory pushed at `head`, then 1,000
restores at once, the fill not waited for) on the lab host: 1,000 restores of 20 checkpoints took 1.31 to 1.35 s (cells J and K),
against sandbox-lab's 351 to 370 ms. Every memory-device read waited for a device I/O thread, even one whose bytes the host already
held.

In progress: the main repair on feat/vmtest. Every located cause is closed in 194f2b8; the cell has not been run again.

## Environment

The x86_64 KVM lab host (240 CPUs), feat/align, the copied cold cell from `j-c20-3` on (cells J and K); a MinIO origin 1 ms away,
Firecracker, memories served by the remote process's memory devices.

## Workload and method

`scripts/origin-populations.sh` with sandbox-lab's reference command, as the summary describes; `restore_us` to the last restore's
answer. Each build's round read the remote process's ublk read steps (`ring`, `pool`, `back`, `commit`), the pool wait and where
each read was served (issue 0228), and compared each step with sandbox-lab's `Na20D1` cell.

## Measurements

| Case | Measured | Baseline or budget | Ratio |
|---|---|---|---|
| 1,000 restores of 20 checkpoints, cells J and K | 1.31 to 1.35 s | sandbox-lab: 351 to 370 ms | 3.5 to 3.8 |
| A handed-off guest read, round AJ, build 20 (the device-reads runtime, 64 `remote-reads` workers, no fill, fetch or publication) | 0.7 to 0.9 ms | 4.1 to 6.6 ms while it shared workers with background work (build 19: 4 to 6 ms) | 0.14 to 0.17 |
| The design's measure (sandbox-lab, `docs/node/remote-process.md`, the threads table): a read handed off at 1,000 restores of 128 checkpoints | 6.6 ms on the serving runtime | 0.37 ms answered inline on its ring thread | 18 |

## Target

sandbox-lab's 351 to 370 ms for the same cell on the same host class, then better.

## Analysis

A read the host holds must not wait for any thread, and a read that waits must hold none: sandbox-lab runs every device read as a
future on its 64-worker device runtime, refuses to wait on the serving thread, and borrows its buffer only when it can be served.

Build 20 on feat/align made the device-reads runtime, and main carries its shape: a memory read the node holds is answered on its
ring thread (`MemoryReads::read_now`, `crates/runtime/remote/src/driver/reads.rs`); a read that waits is a task of the device
reads' runtime within a 256 MiB room for its buffers (`docs/node/remote-process.md`, the threads table and the memory bound). Five
causes remained on main, each closed in 194f2b8:

1. **A waiting read took room capped at the room's free bytes, not at its size.** `DetachedRoom::units_for` gave a read the
   free units, at least one, so under a full room, the burst it exists for, a 512 KiB read waited for one 4 KiB unit and then made
   its whole buffer: the waiting reads' buffers grew to waiting reads × `max_io_bytes`, past the 256 MiB term of the remote
   process's memory bound. The room is now `agentrun_remote_reads::ByteRoom` (`DETACHED_READ_BYTES`, 256 MiB), whose take waits
   for the read's bytes, capped at the room's capacity.
2. **The playback fetch and the read-ahead repeats ran on the device-reads runtime**, which the design keeps for guest reads that
   wait. They run on the serving runtime (issue 0219).
3. **A ring thread's held read could open a cache entry and wait on the disk.** `read_held` went through `SparseCache::entry`,
   which opened a missing entry on the ring thread (a stat, three opens, a `flock`, a single-flight wait), and read with ordinary
   preads, so a page out of the page cache, or an XFS inode lock a fill held on the same file, stopped the ring thread and every
   queue it serves; `read_known` made two lookups. A held read now uses resident entries only (`records_now`, `read_known_now`),
   reads with `RWF_NOWAIT` (`agentrun_remote_reads::read_exact_nowait`), and makes one lookup; a read that would wait is handed off.
4. **A disk or image chain read that waits blocked a device I/O pool thread for its whole fetch.** `ChainBacking` had only
   `read_at` and `read_now`, so more than 64 cold disk reads took every pool thread for an origin round trip and queued the rest,
   reads the node held among them. A chain read that lacks bytes the node does not hold is now a task of the device-reads runtime
   (`ChainBacking::read_detached`, `WaitingReads`): it takes room among the same 256 MiB, warms what its chain lacks through the
   broker, decodes on the worker, and warms again at most twice before it reads on a blocking thread of the serving runtime, as
   the design's threads table now says. The ring thread's look at what a chain read lacks (`ChainReader::lacking_now`, through
   the broker's `holds_now`) opens no entry and makes no read that may wait; until the review of 2026-12-18 it went through
   `ChainReader::lacking`, whose `holds` opened complete files and sparse-cache entries and read their records on the ring thread.
5. **The read steps and thread gauges did not measure what the design defines** (issue 0228), so a round could not be compared
   step by step with sandbox-lab's.

## Proposed next steps

- Run the copied cold cell on the lab host with the repair's release build and sandbox-lab's command line, sandbox-lab's cell beside
  it, and read the ublk read steps against `Na20D1`.
- If the cell stays above 370 ms, split the gap by step and by fetch class (the scheduler's families, issue 0228).

## Acceptance criteria

- [x] A memory read the node holds is answered on its ring thread without opening an entry or waiting on the disk.
- [x] A memory, disk or image read that waits on a fetch holds no thread while it waits, and takes room for its whole buffer
  within 256 MiB; a disk or image read whose warm fails, or whose warmed bytes went a third time, reads on a blocking thread of
  the serving runtime, never on its ring thread or a device I/O pool thread.
- [x] No fill, fetch, publication, playback or read-ahead runs on the device-reads runtime.
- [ ] The copied cold cell's 1,000 restores of 20 checkpoints end within sandbox-lab's 351 to 370 ms on the lab host.

## References

- Design: `docs/node/remote-process.md` (the threads table and the memory bound), `docs/operations/metrics.md` (the ublk read
  families), `docs/implementation/benchmarks.md` ("1,000-restore populations").
- Code: `crates/runtime/remote/src/driver/reads.rs` (`MemoryReads`, `DETACHED_READ_BYTES`), `crates/runtime/remote/src/chains.rs`
  (`ChainBacking::read_detached`, `WaitingReads`), `crates/runtime/remote/src/driver/mod.rs` (`found_memory`, `waiting_reads`),
  `crates/runtime/remote-reads/src/broker.rs`, `crates/runtime/remote-reads/src/nowait.rs`, `crates/runtime/ublk/src/worker.rs`.
- Related: issues 0219, 0221, 0228, 0233, 0235.
- Found during the cold-restore work on feat/align, where it was issue 0201; restored on 2026-12-17 under its new number.
