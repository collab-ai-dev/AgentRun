---
id: 224
title: "A Firecracker burst misses its jailed stock two times in three, and its spawns that give a TAP run one or two at a time"
type: performance
labels: [type/performance, area/vmm, area/node, priority/p1, needs/x86-kvm]
status: closed
opened: 2026-12-11
milestone: M5
closed: 2026-12-17
resolution: fixed in 3d02b73 (Firecracker's refill shares only the CPUs with hot work, a slow build holds the parallel builds to half of those beside it, a jailed build takes its TAP ready-made from the slot stock and defers when none is ready, and plans take the partitions in turn)
---

## Summary

In the aligned levels (4,096 creates 32 at a time, the node's pool defaults, native network), Firecracker's jailed partition
started full (1,024) and still missed 2,774 of 4,099 claims (B-24); Cloud Hypervisor missed 1,405 of 4,099. The burst rate is
set by the mean create (the delete and the client are about 3 ms of a 35 to 38 ms cycle), and a miss costs four to five times
a hit. Three causes, found by reading the pool against the burst's phases, held the refill to one or two builds at a time
while the burst drained the partition.

## Environment

The x86_64 KVM acceptance host (240 CPUs), feat/align, run B-24; Firecracker and Cloud Hypervisor, jailed processes, a native
network on every create.

## Workload and method

The aligned levels: 4,096 creates 32 at a time with the node's pool defaults, each followed by its delete, the process pool's
partitions and takes read off `agentrun_process_pool_*` (by jail).

## Measurements

| Backend | Jailed partition at start | Claims missed | Hits |
|---|---:|---:|---:|
| Firecracker | 1,024 (full) | 2,774 of 4,099 (68 %) | 1,325 |
| Cloud Hypervisor | The node's default | 1,405 of 4,099 (34 %) | 2,694 |

| Part of a create | Measured |
|---|---|
| A create's cycle | 35 to 38 ms |
| The delete and the client in it | about 3 ms |
| A miss (an inline spawn) against a hit | four to five times |

A full partition of 1,024 covers a quarter of the burst; the other 3,075 claims hit only as fast as the refill builds.
Firecracker's refill built about 300 processes in the burst.

## Target

The design (`docs/vmm/README.md`, "Process pool"): Firecracker's partitions refill with 16 workers; a build is held to one at
a time only while hot work that shares a host-wide lock with it runs, and for 100 ms after. sandbox-lab's burst at refill 16
restored 975 to 1,057 a second on Firecracker (M-44 in `docs/provenance.md`). A burst from a full stock claims a stocked
process for nearly every create.

## Analysis

The three causes, each in `crates/vmm/driver/src/pool.rs` and the backends' hosts:

1. **Firecracker paced its refill as if a build took a lock a start waits on.** The pool starts at `HotPace::OneBuild`: one build
   while hot work runs and for `hot_grace` (100 ms) after. Cloud Hypervisor set `HotPace::FreeCpus`; Firecracker kept the
   default. A burst is hot work from its first create to its last, so Firecracker's refill built one process at a time for the
   whole burst. A pooled Firecracker build shares only the CPUs with a start: a jailed one takes its jail ready-made from the
   network slot stock, which paces its own builds (`docs/node/network/topology.md`: a slot build yields to starts and takes
   `rtnl`, not the process pool).
2. **A slow build halved the parallel builds again and again.** A build four times slower than the fastest ever seen halved
   `parallel`, down to 1. The fastest build was an idle host's, so under a burst every build counted as slow, and the slow
   builds of one contended stretch each halved it again: the refill sat at one or two builds.
3. **A jailed build with no ready slot was a failure, and the first partition was always served first.** A jailed process is
   born holding a ready slot's TAP queue. With no slot ready, the build counted as failed and its partition backed off
   (100 ms doubling to 5 s), while the plans that reserved builds walked the partitions from the first, so the isolated
   partition took the builds the jailed one lacked.

Main (`3d02b73`) carries the fix of each:

1. Firecracker's host sets `HotPace::FreeCpus(available_parallelism)` (`crates/vmm/firecracker/src/host.rs`).
2. A build is slow only above `SLOW_BUILD` (20 ms) and four times a fast build time that drifts toward slower builds
   (`FAST_DRIFT`, 64), and a slow build holds `parallel` to half of the builds that ran beside it, once per contended stretch.
3. A jailed build with no ready slot settles as `BuildOutcome::Deferred`: its partition looks again after `DEFERRED_BACKOFF`
   (50 ms), and no failure is counted. Plans take the partitions in turn (`turn`), from the one after the last reserved.

## Proposed next steps

None in the code. The aligned levels' misses per partition are measured again with the ported burst bench on a release node
(issue 0230).

## Acceptance criteria

- [x] Firecracker's refill builds beside hot work on the CPUs it leaves.
- [x] A contended stretch of slow builds halves the parallel builds once, not at each build.
- [x] A jailed partition without a ready slot defers without a failure, and the isolated partition does not take its builds.
- [x] `crates/vmm/driver/src/pool.test.rs` covers the pacing, deferral and turns.

## References

- Design: `docs/vmm/README.md` ("Process pool"), `docs/node/network/topology.md` (slot builds), `docs/provenance.md` (M-44,
  M-46).
- Code: `crates/vmm/driver/src/pool.rs` (`HotPace`, `note_build_time`, `BuildOutcome::Deferred`, `plan`),
  `crates/vmm/driver/src/pool_metrics.rs`, `crates/vmm/firecracker/src/host.rs` (`build_and_settle`, `claim_jailed`),
  `crates/vmm/cloud-hypervisor/src/driver.rs`.
- Related: issues 0225, 0230.
- Found during the burst work on feat/align, where it was issue 0189; restored on 2026-12-17 under its new number.
