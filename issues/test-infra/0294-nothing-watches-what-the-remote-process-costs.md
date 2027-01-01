---
id: 294
title: "No bench, stored count or tool says what a step of the remote process costs or where a guest hangs"
type: test-infra
labels: [type/test-infra, area/harness, area/node, priority/p2]
status: open
opened: 2026-12-31
milestone: none
---

## Summary

The settings of the remote process (windows, hedges, queue shapes, ring threads, cache sizes, stock) were taken over with figures measured on other code. Nothing here can measure one of them again, and no test fails when a restore asks for more than it did.

## Motivation

A change that doubles the requests of a restore, or holds a lock longer, passes every gate. A guest that hangs in a burst shows as a timeout, and its VMM is gone before anybody looks.

## Current behavior

- `crates/tools/bench` measures codecs, checksums, lifecycle levels and whole populations. It has no bench of one step of the remote process.
- `scripts/fetch-counters.py` turns two scrapes into a table by hand. No scenario compares one with a stored count.
- `scripts/trace-latency.sh` follows faults and device reads. Nothing sums waits by lock.
- A test holds a restore to its requests, its bytes and its devices, for one alone and three at once (`a_restore_asks_its_origin_for_what_it_always_did_and_for_no_byte_twice` in `crates/runtime/remote/src/driver/mod.test.rs`). Threads, and a held read that allocates nothing, are not counted.

## Proposed solution

In this order:

1. A hold on a hung guest: at half the bound the bench reads the state, wait channel and kernel stack of each thread of its VMM, the guest's console and what the remote process has open for it, and again 2 s later.
2. Counts of a restore alone and of a few at once (requests, bytes, devices added, threads) against a file of the repository, and a held read that allocates nothing.
3. Benches of a device's start and stop, a served disk's read, a miss's window and the fetch paths over a source with set delays; each setting's text names the one that decides it.
4. Two builds in turn (A, B, B, A) with a verdict by ratio.
5. Populations of peers and of guests that come and go, for shares and leaks.
6. Waits by lock and kernel stack.

## Alternatives considered

Whole populations alone: their noise hides a step, and they need a host that has nothing else to do.

## Acceptance criteria

- [ ] A commit that makes each restore fetch its root twice fails a job.
- [ ] A VMM stopped by a signal in a burst is described before it is torn down.
- [ ] Each row "Remote process" of the settings' table names a command that prints the figure behind its default.

## References

- `docs/implementation/benchmarks.md`
- Related: issue 0164, issue 0264
