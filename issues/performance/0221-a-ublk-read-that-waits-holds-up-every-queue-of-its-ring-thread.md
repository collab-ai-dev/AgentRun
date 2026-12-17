---
id: 221
title: "A ublk read that waits holds up every queue of its ring thread: the ring thread serves one tag at a time"
type: performance
labels: [type/performance, area/remote, priority/p2, needs/x86-kvm]
status: in-progress
opened: 2026-12-17
milestone: M8
---

## Summary

A ring thread served each request it took on itself, one at a time: `serve_tag` called the backing's
`read_at`, and a read the node did not hold fetched on that thread. Every other tag of the queue,
and every queue of the other devices the thread held (64 ring threads serve every queue of the
process), waited behind that fetch. The design gives a queue's reads that wait to the device I/O
pool (`remote.device_io_threads`, 64) and tries each read on the ring thread first within a small
budget; the pool was budgeted (`bound.rs`) and never built, and the setting did not exist.

## Restored from feat/align

This record was issue 0186 on feat/align (`d520c429`). The rebuild of feat/align onto main (`3d02b73`) dropped
the file, and another branch has since taken its number, so it is restored here as 0221. Only the record's opening
summary survived; the rest is rebuilt from the main repair's findings and main's code.

What main carries (`a8188cb6`, branch `feat/vmtest`): the pool is built. `ReadPool` (`crates/runtime/ublk/src/worker.rs`)
runs `remote.device_io_threads` (64, `crates/runtime/node-config/src/remote.rs`) threads; a ring thread tries
`BlockBacking::read_now` first and hands a read that would wait to the pool (disk and image reads) or to a task of the
device-reads runtime (memory reads). Two gaps are being repaired on this branch:

- A decoded image the node holds (`HeldImage`, `crates/runtime/remote/src/driver/images.rs`) has no `read_now`, so each
  of its reads goes to the pool even when the page cache holds the bytes. feat/align answered them on the ring thread
  with `preadv2(RWF_NOWAIT)`, which declines when it would wait.
- The pool's threads share a receiver under a mutex held across `recv`, so each job costs a channel wake and a mutex
  hand-off; feat/align and sandbox-lab queue jobs under a mutex with a condvar.

## Environment

The x86_64 KVM acceptance host, feat/align.

## Workload and method

Bursts of restores whose devices read from the origin (`r2.cold-restores`, `r1.burst.1000`), with the remote process's
ublk read families.

## Measurements

The record's own numbers did not survive the rebuild. The cold-restore numbers measured with the pool in place are
issue 0236's.

## Target

A read that waits holds no ring thread: the other tags and queues of its thread go on being served.

## Analysis

As the summary says. The remaining cost on main is the pool hand-off of reads that would not wait (held image reads) and
the pool's double wake.

## Proposed next steps

- Answer a held image's read on its ring thread with `RWF_NOWAIT`, declining to the pool only when it would wait.
- Queue the pool's jobs under a condvar, and yield a ring thread whose wake poll cannot be armed.

## Acceptance criteria

- [ ] Under a burst, `agentrun_remote_ublk_reads_total{path}` shows held image reads answered on the ring thread.
- [ ] Workspace tests and `python3 scripts/verify.py` stay green.

## References

- Design: `docs/node/remote-process.md` (the threads table).
- Code: `crates/runtime/ublk/src/worker.rs` (`ReadPool`, `Worker::run`), `crates/runtime/remote/src/driver/images.rs`.
- Related: issues 0222, 0223, 0228, 0236.
