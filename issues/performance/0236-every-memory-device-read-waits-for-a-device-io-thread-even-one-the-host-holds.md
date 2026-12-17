---
id: 236
title: "Every memory-device read waits for a device I/O thread, even one the host holds: 1,000 cold restores of 20 checkpoints take 1.31 to 1.35 s against sandbox-lab's 351 to 370 ms"
type: performance
labels: [type/performance, area/remote, priority/p1, needs/x86-kvm]
status: in-progress
opened: 2026-12-17
milestone: M8
---

## Summary

The copied cold cell (`scripts/origin-populations.sh`, sandbox-lab's reference command: one
Firecracker producer, a consumer behind a 1 ms round trip to its MinIO store, 20 checkpoints of a
1 GiB guest with 128 MiB of filled memory pushed at `head`, then 1,000 restores at once, the fill
not waited for) on the lab host: 1,000 restores of 20 checkpoints take 1.31 to 1.35 s (cells J and K), against
sandbox-lab's 351 to 370 ms. Every memory-device read waited for a device I/O thread, even one whose bytes the host
already held.

## Restored from feat/align

This record was issue 0201 on feat/align (`d520c429`). The rebuild of feat/align onto main (`3d02b73`) dropped
the file, and another branch has since taken its number, so it is restored here as 0236. Only the record's opening
summary survived; the builds and rounds below are rebuilt from what the main repair's findings quote of it.

What main carries (`a8188cb6`, branch `feat/vmtest`): the shape feat/align reached. A memory read the node holds is
answered on its ring thread (`MemoryReads::read_now`, `crates/runtime/remote/src/driver/reads.rs`); a read that waits is
a task of the device-reads runtime (64 `remote-reads` workers) within a 256 MiB room for its buffers. The main repair is
closing five gaps on this branch:

- A waiting read takes room capped at the room's free bytes, not its size, so under a full room every read takes one
  unit and the buffers outgrow the bound.
- The memory device's playback fetch and its read-ahead repeats run on the device-reads runtime; they belong on the
  serving runtime.
- A ring thread's held read can open a cache entry and wait on the disk (ordinary preads, an entry opened on first
  use); it should read resident entries only, with `RWF_NOWAIT`, in one lookup.
- A disk or image chain read that waits blocks a device I/O pool thread for its whole fetch; it should be a task of
  the device-reads runtime, as a memory read is.
- The read steps and thread gauges do not measure what the design says (issue 0228).

## Environment

The x86_64 KVM acceptance host, feat/align, cells `j-c20-3` onwards (J and K).

## Workload and method

`scripts/origin-populations.sh` with sandbox-lab's reference command, as the summary describes; the remote process's
ublk read steps (`ring`, `pool`, `back`, `commit`).

## Measurements

| | 1,000 restores of 20 checkpoints |
|---|---:|
| AgentRun (cells J and K) | 1.31 to 1.35 s |
| sandbox-lab | 351 to 370 ms |

What survives of the record's builds:

- Build 20 made the device-reads runtime (64 `remote-reads` workers), the counterpart of sandbox-lab's device I/O pool,
  on which no fill, fetch or publication runs.
- Round AJ: handed-off guest reads took 0.7 to 0.9 ms on it, against 4.1 to 6.6 ms while they shared workers with
  background work (build 19: 4 to 6 ms). The round's table compared each step with sandbox-lab's `Na20D1` cell.

## Target

sandbox-lab's 351 to 370 ms for the same cell, then better.

## Analysis

A read the host holds must not wait for any thread, and a read that waits must hold none: sandbox-lab runs every device
read as a future on its 64-worker device runtime, and borrows its buffer only when it can be served.

## Proposed next steps

- Close the five gaps above, then run the copied cold cell on main on the lab host with sandbox-lab's command line.

## Acceptance criteria

- [ ] The copied cold cell's 1,000 restores of 20 checkpoints end within sandbox-lab's 351 to 370 ms.
- [ ] Workspace tests and `python3 scripts/verify.py` stay green.

## References

- Design: `docs/node/remote-process.md` (the threads table and the memory bound).
- Code: `crates/runtime/remote/src/driver/reads.rs`, `crates/runtime/remote/src/driver/mod.rs` (`found_memory`),
  `crates/runtime/remote-reads/src/broker.rs`, `crates/runtime/remote/src/chains.rs`, `crates/runtime/ublk/src/worker.rs`.
- Related: issues 0219, 0221, 0228, 0235.
