---
id: 218
title: "A futex wait that finds its word changed costs about 1 % more"
type: performance
labels: [type/performance, area/sentry, priority/p3, needs/x86-kvm]
status: open
opened: 2026-12-16
milestone: S9
---

## Summary

`futex_1thread` (`perf bench futex hash -t 1 -r 10`: one thread doing `FUTEX_WAIT` on many private words whose value
never matches, so every call is the early `EAGAIN`) reads about 1 % dearer under this sentry than under the reference
sentry (sandbox-lab `68803deb47`): 1.014 and 1.009 in two windows. The gap predates the futex shards' padding (issue
0214, `w116`), and the padding does not move it. With one thread no line is shared, so neither the padding nor false
sharing explains it. The cause is not located.

## Environment

The x86_64 bare-metal KVM lab host, one QEMU guest of 4 vCPUs running the switcher kernel, both arms in the same guest
on the same pinned host CPUs (`scripts/sentry-perf/run.sh`). Branch `feat/sentry`, builds `w115` and `w116`; the
reference is sandbox-lab's sentry at `68803deb47`.

## Workload and method

Found by the A/Bs of the futex shards' padding (`w116`), seven rounds a run on auto-picked windows, 2026-12-16. The
`futex_*` cases are `perf bench futex hash -t N -r 10`, a throughput with the ratio inverted so that above one is
worse.

## Measurements

| Case | Measured | Baseline or budget | Ratio |
|---|---|---|---|
| `futex_1thread`, `w116` against the reference, cores 78–84 (`abfx-w116sl-t1`) | 1.034 M ops/s | 1.049 M ops/s | **1.014** |
| `futex_1thread`, `w116` against the reference, cores 11–17 (`abfx-w116sl-t2`) | 1.048 M ops/s | 1.058 M ops/s | **1.009** |
| `futex_4threads`, `w116` against the reference (same two runs) | — | — | 1.009, 1.006 |
| `futex_16threads`, `w116` against the reference (same two runs) | — | — | 0.998, 0.995 |
| `futex_1thread`, `w116` against `w115`, three runs | — | — | 1.002, 1.001, 1.000 |
| `gv_futex_wait_nop` (the same early answer, timed by gVisor's harness) | — | — | 1.004, 1.011 |

`gv_futex_wait_nop` sits inside one run's resolution.

## Target

`futex_1thread` at or below 1.005 against the reference over seven rounds on two windows, with the cause located.

## Analysis

Not located. The early-answer path as the commit that adds this file leaves it, which is the path to compare:

1. `key_for(ctx, addr, true)`.
2. `ctx.space.futex_table()` (a `OnceLock` read).
3. For a counted private key, `ctx.space.futex_waiters(addr, +1)`: a locked `fetch_add` on the switcher's
   waiter-table word (`AcqRel` in `LinuxSpace`).
4. Lock the shard, then `read_word`, which finds a mismatch.
5. Drop the lock, `futex_waiters(addr, -1)`, answer `EAGAIN`.

Since the same commit the early answer allocates no `Waiter` and takes no `Arc`. In the base tree the waiter and its
`Arc` clones of the thread and the space were made before the lock even for a word that had changed; they are now made
only once the compare passes, and the base's `waiter.count(&key)` became a direct `ctx.space.futex_waiters(a, 1)`.
The count rule is unchanged: +1 before the compare, −1 on a fault or a mismatch. This restructuring is narrated in no
issue; it serves issue 0212's `futex_wait_changed` and this case. Earlier, issue 0212 counted 9 locked instructions on
`futex_wait_changed` in both sentries (traces `itsx-w73` and `itsy-w75`).

## Fix

None yet.

Doubt about the commit's ordering: the `Waiter` allocation (`Arc::new`, plus `Arc::clone` of the thread and the
space) now happens inside the shard lock on the path that does queue. That contradicts issue 0213's own rule that the
hot lock should not hold the allocator (`wake_room`). No regression was measured, but the waiter could be allocated
before the lock and dropped on a mismatch, at the cost of an allocation on the `EAGAIN` path. Measure both if
`futex_1thread` and `gv_futex_roundtrip` disagree.

## Proposed next steps

1. Count one early answer in both sentries in one guest, as issue 0216 counted `getppid`, at two lengths: user and
   kernel instructions and cycles a wait, mispredictions by kind, locked loads, and L1D refills.
2. Read the wait's path against the reference's: the key's derivation, the shard's lock, the word's read, and the
   early return.

## Acceptance criteria

- [ ] `futex_1thread` at or below 1.005 against the reference over seven rounds on two windows.
- [ ] The cause is located.

## References

- Code: `crates/sentry/sentry-kernel/src/futex/mod.rs` (`wait`, `key_for`, `read_word`),
  `crates/sentry/sentry-kernel/src/futex/table.rs`, `crates/sentry/sentry/src/linux/space.rs`
  (`SpaceFutex::futex_waiters`).
- Design: `docs/sentry/signals-and-time.md` ("Futexes"), `docs/sentry/platform.md` ("The futex waiter count").
- Issues 0212 (`futex_wait_changed`), 0213 (the futex look and `wake_room`), 0214 (the futex shards' `CachePadded`),
  0216 (the per-call counting method).
- Builds: `w115`, `w116`; runs `abfx-w116sl-t1`, `abfx-w116sl-t2`.
