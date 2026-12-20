---
id: 216
title: "The simplest served call: three per-call objects on two cache lines of their own"
type: performance
labels: [type/performance, area/sentry, priority/p2, needs/x86-kvm]
status: in-progress
opened: 2026-12-17
milestone: S9
---

## Status on this tree

This record was closed with "fixed in the commit that adds this file (ThreadPage, Record and LinuxSpace aligned to 128 bytes)". The builds and runs it cites are KVM runs of an earlier tree, not of
this one, so they do not validate it. The change it describes is in this tree; the record stays in progress
until runs of this tree meet its acceptance, the perf cases `null_call` and `null_call_4proc` (at or below 1.005), and it is closed again only with those
run IDs.
Reopen it as open if a case misses its target; attach the instruction, cycle and locked-instruction
difference that locates the gap.

## Summary

The shortest served call (`getppid`, `lat_syscall null`) cost 1 to 2 % more than under the reference sentry
(sandbox-lab `68803deb47`), worst with four processes: `null_call` read 1.003 to 1.016 and `null_call_4proc` 1.010 to
1.019, above one in all eleven runs since build `s5000`, on five sets of host CPUs. This sentry retired fewer
instructions for the call than the reference, so the cost was a stall. The counters named false sharing on three
small heap objects every served call touches, in `crates/sentry/sentry/src/linux/space.rs`: the thread's page state
`ThreadPage` (72 bytes, written at every call), the space record `Record` (80 bytes with the `Arc` counts, its serial
read at every enter) and the space handle `LinuxSpace` (40 bytes with the counts). jemalloc lays its 80- and 48-byte
classes at strides that straddle 64-byte lines, so these objects shared lines with other threads' objects.

`#[repr(align(128))]` on the three types puts each on two cache lines of its own. User L1D refills a call at four
processes fell from 0.69 to below the measurement's resolution, and `null_call`/`null_call_4proc` went to 0.997/1.005
(`w113`).

## Environment

The x86_64 bare-metal KVM lab host, one QEMU guest of 4 vCPUs running the switcher kernel, all sentries in the same
guest on the same pinned host CPUs. Branch `feat/sentry`, builds `s5000`, `w107` and `w110` to `w115`; the reference
is sandbox-lab's sentry at `68803deb47`.

## Workload and method

- Found by the performance comparison against the reference: `null_call` (a `getppid` loop) and `null_call_4proc`.
- The probe `pp3` (`null1`, `null4`, `pipe4`): P processes each making a fixed number of `getppid`, two lengths,
  counters in groups of four so nothing is multiplexed, 3 to 5 rounds, all four builds counted in one guest.
- Sampling on `l1d.replacement:u` itself to place the refills.

## Measurements

Per call at four processes (`null4`):

| Count | `w110` | `s5000` | `w107` | Reference |
|---|---|---|---|---|
| user cycles | 391.9 | 382.5 | 386.1 | 380.5 |
| user instructions | 412.2 | 412.2 | 412.2 | 418.7 |
| `l1d.replacement:u` | 0.69 | 0.51 | 0.51 | 0.04 |
| locked loads, user / kernel | 1 / 6 | 1 / 6 | 1 / 6 | 1 / 6 |
| mispredicted returns | 2.00 | 2.00 | 2.00 | 2.00 |

| Case | Measured | Baseline or budget | Ratio |
|---|---|---|---|
| `null_call`, before | — | reference | 1.003 to 1.016 |
| `null_call_4proc`, before | 0.581 to 0.590 µs (drifting build to build) | 0.578 to 0.581 µs | 1.010 to 1.019 |
| the floor (the same binary in both arms) | — | — | 1.003, 0.999 |

Against the floor the deficit was 0.6 to 1.7 points. An earlier instruction trace showed this sentry retiring fewer
instructions for the call than the reference (392 against 407 lines).

## Target

`null_call` and `null_call_4proc` at or below 1.005 against the reference over seven rounds, in two runs on different
picked windows, with the stall named.

## Analysis

At one process the counts are level (total cycles 0.998). At four, this sentry's user code refilled an L1D line on two
thirds of its calls and the reference's almost never, with the same locked operations: plain stores to lines another
core reads. The four processes share nothing of their own, so the shared lines were the sentry's. Sampled on
`l1d.replacement:u`, 46 % of the refills landed in `LinuxSpace::enter`, after the load of the record's serial (the
first field after the `ArcInner` counts) and after the load of the thread's page through its thread-local pointer.

Every served call touches three small heap objects:

- `ThreadPage`, the calling thread's page state in a `Box`: 72 bytes. Every served call writes it (`copies` is set to
  `None` before the switch and to the exit's call by the return; `fpu` is set to `None` after the enter). This holds
  once issue 0204 has moved it from a thread-local `RefCell` into a `Box` named by a raw thread-local pointer; in the
  base tree it was inline in TLS.
- `Record`, the space's record in an `Arc`: 64 bytes plus the two counts, 80, read at every enter for its `serial`.
- `LinuxSpace`, the handle in the `Arc<dyn Space>`: 24 bytes plus the counts, 40, read at every enter.

jemalloc (16 arenas, thread caches up to 4 KiB, `docs/sentry/costs.md`) serves 72 to 80 bytes from its 80-byte class
and 40 from its 48-byte class, at 80- and 48-byte strides that straddle 64-byte lines. A fork makes the child's record
and, at its first enter, the child's page close together in time, and so close together in a slab; one thread's
per-call write to its page then took the line from the core of a thread that read its own record or page there.

This explains two puzzles of the issue. `null_call` with "one process" was affected because lmbench's `benchmp` forks,
so the case runs two sentry threads. The build-to-build drift was the layout: where the 80-byte slots fall moves with
each build's allocation order, and the refill count with it (0.69 and 0.28 in two runs of the same `w110` binary). The
reference keeps the same state in thread-local cells and in the page the switcher maps, so nothing it writes per call
lies on a line another thread reads.

Ruled out on the way, each by a count: mispredicted returns (2.00 a call in every sentry), thread migrations (10 to 18
in a 3-second run in both), TLB flushes of the sentry's space (dTLB walks 2.00 a call in the kernel for both), a larger
XSAVE footprint (no `ymm`/`zmm` on a hot path in either binary), the kernel's cycles (level).

## Fix

Rule: per-call state must not live in a small heap allocation that can share a cache line with another thread's
object. Every object that a served call writes, or reads at every enter, is aligned to 128 bytes: two cache lines,
because the adjacent-line prefetcher fetches 128-byte pairs (the same reason `crossbeam_utils::CachePadded` is 128 on
x86_64). Its size then rounds up to a multiple of 128, and no other allocation can lie on its lines. The other way is
a thread-local `Cell`, which issue 0204 uses for `BOUND` and `RESULTS`.

In `crates/sentry/sentry/src/linux/space.rs`:

1. `pub struct Record`: `#[repr(align(128))]`, documented (every enter reads its serial).
2. `pub struct LinuxSpace`: `#[repr(align(128))]`.
3. `struct ThreadPage` (`mapping`, `copies`, `fpu`; issue 0204's shape): `#[repr(align(128))]`, so `Box<ThreadPage>`
   comes from a 128-aligned allocation.
4. The new sibling test file `space.test.rs`, declared at the end of `space.rs`.

`Box<ThreadPage>` becomes a 128-byte allocation aligned to 128; `ArcInner<Record>` and `ArcInner<LinuxSpace>` become
256 bytes, with the strong and weak counts alone in the first 128 and the value in the second. The cost is about 50
more bytes per sentry thread and about 200 more per space record and per handle. The issue's builds: `w111` aligned
the page and the record, `w112` is an intermediate build, `w113` aligned the handle too. The futex shards'
`CachePadded` (`w116`) is issue 0214's.

Tests: `crates/sentry/sentry/src/linux/space.test.rs`,
`what_each_served_call_writes_or_reads_shares_no_cache_line_with_another_object`: `align_of` is 128 for
`ThreadPage`, `Record` and `LinuxSpace`, and each `size_of` is a multiple of 128. Without the fix the alignments are
8. No `scripts/verify.py` check is specific to this issue; the guard is this test.

Pitfalls:

- Order of work: this matters only after issue 0204 has moved `ThreadPage` into a `Box`; apply the alignment in the
  same change that boxes it.
- Do not use 64 bytes: the alignment is deliberately 128, for the adjacent-line prefetcher's pairs.
- Below about one refill a call the L1D count no longer tracks the cycles: `w113` read more refills than `w112` in one
  run and fewer cycles.
- For later work: any per-call state a served call writes must not be a small heap allocation; use a thread-local
  `Cell` or an aligned type (issue 0214 does the same for the wait's kept poll list).

### Departure from the design

`docs/sentry/architecture.md` ("Cache lines") names three padded arrays (the futex queue shards, the record-lock
shards and the 16 counters of renames and mount changes) and says "A single field is padded only where a measurement
shows a gain"; `docs/sentry/costs.md` ("Threads, pool and allocator", row "Padding to cache lines") says "Only the
shards of the record-lock table and of the futex queues, and the view's table of moves" and "A pad of one more field
needs a measured gain". This issue is that measurement for three more types, but the branch's commit did not update
those pages. The rebuild follows the branch and records `ThreadPage`, `Record` and `LinuxSpace` at 128 bytes, and the
futex shards' 128-byte `CachePadded` (issue 0214), in both sections.

## Proposed next steps

None: fixed in the commit that adds this file, which also names the three aligned types in the design pages above.

## Acceptance criteria

- [x] The stall named: false sharing of `ThreadPage`, `Record` and `LinuxSpace` (46 % of `l1d.replacement:u` samples
  in `LinuxSpace::enter`).
- [x] `null_call` and `null_call_4proc` at or below 1.005 against the reference in two runs on different picked
  windows, met with `w113`:

  | Run | `null_call` | `null_call_4proc` |
  |---|---|---|
  | `w111` against `w110`, one guest | 0.992 | 0.994 |
  | `w111` against the reference, cores 7–13 | 1.003 | 1.013 |
  | `w111` against the reference, cores 14–20 | 1.002 | 1.013 |
  | `w113` against `w111`, one guest | 0.997 | 0.992 |
  | `w113` against the reference, cores 1–7 | 0.997 | 1.005 |
  | `w113` against the reference, cores 8–14 | 0.997 | 1.005 |
  | `w115` (with issue 0214's kept poll list) against the reference, cores 51–57 | 1.000 | 0.999 |
  | `w115` against the reference, cores 84–90 | 0.995 | 0.999 |

- [x] `pp3`, five rounds in one guest, per call at four processes: total cycles against the reference `w110` 1.009,
  `w111` 0.999, `w112` 0.996, `w113` 0.996; user cycles 1.036, 1.005, 1.003, 0.987; wall time per call `w110`
  592.7 ns, `w111` 581.6, `w112` 579.4, the reference 584.6; total cycles per call `w110` 1,740.9 against 1,725.4,
  `w113` 1,711.7 against 1,719.2.
- [x] No neighbour worse in the `w113` runs: `pipe_latency_4proc` 0.987/0.990, `pipe_latency` 0.987/0.986,
  `sched_pipe` 0.988/0.982, `stat_4proc` 0.947/0.955, `open_close_4proc` 0.999/0.995, `unix_latency` 0.997/0.992,
  `tcp_latency` 1.000/1.002; micro geomean 0.997/0.998, concurrency 0.984/0.986.
- [x] The full regression of `w113` passes: 14,753 gVisor cases, the census (97 workloads) with its fuzz, the one-user
  census (71), the five runtimes, the lock order (75 orders between 61 classes) and the drills (5 of 5).
  `scripts/verify.py` on the host (as root, `/tmp` on tmpfs) passes every gate it runs, with 7,990 tests.
- [x] `docs/sentry/architecture.md` ("Cache lines") and `docs/sentry/costs.md` ("Padding to cache lines") record the
  three aligned types.

## References

- Code: `crates/sentry/sentry/src/linux/space.rs` (`Record`, `LinuxSpace`, `ThreadPage`, `LinuxSpace::enter`,
  `own_page`), `crates/sentry/sentry/src/linux/space.test.rs`.
- Design: `docs/sentry/architecture.md` ("Cache lines", "The thread's context"), `docs/sentry/costs.md` ("Padding to
  cache lines", "Measurement rules"), `docs/architecture/workspace.md` ("Cache lines").
- Issues 0204 (`ThreadPage` boxed behind a raw thread-local pointer), 0214 (the kept poll list on a line of its own;
  the futex shards' `CachePadded`), 0215 (the same counter method), 0218 (counts one early futex answer the same way).
- Builds: `s5000`, `w107`, `w110` to `w115`.
