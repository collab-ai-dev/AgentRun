---
id: 221
title: "A ublk read that waits holds up every queue of its ring thread: the ring thread serves one tag at a time"
type: performance
labels: [type/performance, area/remote, priority/p1, needs/x86-kvm]
status: closed
opened: 2026-12-11
milestone: M6
closed: 2026-12-17
resolution: fixed in 3d02b73 (the device I/O pool, `remote.device_io_threads`, and the ring thread's one try) and in 394d781 (a held image's read answered on its ring thread with RWF_NOWAIT; the pool queues under a condvar) and 5a16978 (a file system that cannot refuse to wait no longer turns non-waiting reads off for the whole process) and e05e29a (a chain's waiting read answers from the bytes its warm delivered)
---

## Summary

A ring thread served each request it took on itself, one at a time: `serve_tag` called the backing's
`read_at`, and a read the node did not hold fetched on that thread. Every other tag of the queue,
and every queue of the other devices the thread held (64 ring threads serve every queue of the
process), waited behind that fetch. The design gives a queue's reads that wait to the device I/O
pool (`remote.device_io_threads`, 64) and tries each read on the ring thread first within a small
budget; the pool was budgeted (`bound.rs`) and never built, and the setting did not exist.

## Environment

The x86_64 KVM acceptance host (240 CPUs), feat/align on `50f1417e`; bursts of restores over served disk bases,
image devices and memory devices.

## Workload and method

Bursts of restores whose devices read from the origin (`r2.cold-restores`, `r1.burst.1000`), read off the remote process's
ublk read families (issue 0228): where each read was served, its wait for a pool thread, and the time of each step.

## Measurements

| Case | Measured | Baseline or budget | Ratio |
|---|---|---|---|
| A read handed off, at 1,000 restores of 128 checkpoints (sandbox-lab, `docs/node/remote-process.md`, the threads table) | 6.6 ms while it shared the serving runtime | 0.37 ms answered inline on its ring thread | 18 |
| Ring threads, at 1,000 restores of 128 checkpoints whose parts the node held (M-298) | last guest ready 564 to 638 ms with 16 ring threads | 502 to 513 ms with 64 | 1.1 to 1.3 |

A ring thread that fetches holds every queue it serves for the fetch's round trip: 1 ms to the origin in the reference cell
(issue 0236), tens of milliseconds for a cold object, against the 0.37 ms of a read answered inline.

## Target

A read that waits holds no ring thread: the ring thread's other tags and queues go on being served, and a read the node holds
is answered on the ring thread within its budget.

## Analysis

The located cause was the one serving path: a ring thread ran every read to its end. Main carries the design's split:

- `ReadPool` (`crates/runtime/ublk/src/worker.rs`) runs `remote.device_io_threads` (64, `crates/runtime/node-config/src/remote.rs`)
  threads. A ring thread tries `BlockBacking::read_now` once within its budget and hands a read that would wait to the pool
  (disk and image reads) or to a task of the device reads' runtime (memory reads, issue 0236).

Two gaps remained on main, both closed in 394d781:

- A decoded image the node holds (`HeldImage`, `crates/runtime/remote/src/driver/images.rs`) had no `read_now`, so each of its
  reads went to the pool even when the page cache held the bytes, as it does for a hot template's image. It now answers on
  the ring thread through `agentrun_remote_reads::read_exact_nowait` (`crates/runtime/remote-reads/src/nowait.rs`):
  `preadv2(RWF_NOWAIT)`, retried on `EINTR`, declining on `EAGAIN`, and declining for good, logged once, where the kernel
  refuses the flag; it never falls back to a blocking read on the ring thread. Off Linux it declines.
- The pool's threads shared a channel's receiver under a mutex held across `recv`, so each job cost a channel wake and a mutex
  hand-off. The pool now queues jobs in a `VecDeque` under a `parking_lot` mutex with a condvar (`notify_one` a job), and a
  ring thread whose wake poll cannot be armed yields instead of spinning.

## Proposed next steps

None in the code. The burst's ublk read families (`agentrun_remote_ublk_reads_total{path}`, the read steps) are read in the
lab runs of issue 0236.

## Acceptance criteria

- [x] A read that would wait is handed to the device I/O pool or the device reads' runtime; the ring thread serves its other
      tags meanwhile.
- [x] A held image's read the page cache holds is answered on its ring thread, and one that would wait goes to the pool.
- [x] The pool wakes one thread a job, with no mutex held across a wait.
- [x] `cargo test -p agentrun-ublk -p agentrun-remote -p agentrun-remote-reads` and `python3 scripts/verify.py` pass on the
      repair's build.
      Verified on main at e05e29a: the workspace's tests on macOS and in an aarch64 Linux VM (root-only tests included), and
      every `verify.py` gate but cargo-deny, e2b-conformance, doc-commands and store-postgres.

## References

- Design: `docs/node/remote-process.md` (the threads table), `docs/operations/metrics.md` (the ublk read families).
- Code: `crates/runtime/ublk/src/worker.rs` (`ReadPool`, `Worker::run`), `crates/runtime/remote/src/driver/images.rs`
  (`HeldImage`), `crates/runtime/remote-reads/src/nowait.rs`.
- Related: issues 0222, 0223, 0228, 0236.
- Found during the ublk read-path work on feat/align, where it was issue 0186; restored on 2026-12-17 under its new number.
