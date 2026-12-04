---
id: 16
title: "R3 handoffs move a 1 GiB sparse disk densely (~17 s import against a 20 s stop budget)"
type: performance
labels: [type/performance, area/remote, area/node, priority/p1]
status: closed
opened: 2026-12-04
milestone: M8
closed: 2026-12-04
resolution: fixed in c13b6e0, 164bd0a, 0dc730d and the commit after it (issue 0023)
---

## Summary

In the R3 mobility scenarios, a handoff's closure import moves the sandbox's 1 GiB sparse disk as
if it were dense: every byte crosses the peer transport and is written on the target. The import
takes about 17 s, against a 20 s budget for the stop, so the running and paused migrations miss
their bounds. Agent `regress` fixed it on the simulated backend; the analysis below says what changed and what remains.

## Environment

- Commit: `a07e6b0` / `1a7bf44` (`implementation`).
- Host: Apple M3, macOS 26.5.2; acceptance harness with the simulated backend on macOS (two
  nodes on one host). The scoreboards below are all from that backend.

## Workload and method

Acceptance scenarios `r3.migration.running`, `r3.migration.paused` and `r3.evacuation`
(`crates/tools/bench/tests/acceptance/rest.rs`); the sandbox's writable disk is 1 GiB and mostly
holes (reported).

## Measurements

| Case | Measured | Budget | Note |
|---|---|---|---|
| Closure import of the disk on the target | ~17 s | 20 s stop budget | reported |
| `r3.migration.running` | fails at its 40 s bound | "the source empties and the target runs" within 40 s | 8 of 8 runs |
| `r3.migration.paused` | fails at its 40 s bound | "the source lets the paused sandbox go" within 40 s | 2 of 2 runs |
| `r3.evacuation` | 1 pass (19 s), 1 fail at its 35 s bound | "the drained node empties" within 35 s | |

These scoreboards do not separate the disk's share of the time; the ~17 s is the reported import
time. One logged closure import (4 objects) moved about 3 GiB:

```text
agentrun_remote::service: a closure was imported from a peer ... objects=4 bytes=3221226883 fetched_bytes=3221230030
```

## Target

A sparse disk moves only its allocated extents (bytes on the wire and written on the target
proportional to data, not to the disk's size); the R3 migration and evacuation scenarios pass
within their bounds.

## Analysis

Observed (agent `regress`, simulated backend):

- The closure of a simulated sandbox was four blobs: `memory.sim` (2 GiB, a placeholder over
  holes), `drive-1.img` (1 GiB, all holes in the simulated template), the VM state and the
  manifest. The encode hashed every blob whole and the import moved every blob whole
  (`bytes=3221226883` above). The drive file carried only the base, so the guest's writes did not
  travel.
- Causes:
  - The simulated backend stated no memory layout, so its memory was published as a blob.
  - The harness template's disk had no filesystem, so it stayed a blob.
  - A node whose remote process presents no memory device refused any closure whose memory is a
    chain.
  - A held drive chain was never planned as layers.

Changes (agent `regress`):

- `crates/runtime/node/src/entry/publish.rs` (`disk_plan`) and
  `crates/runtime/publication/src/disk.rs` (`chain_ext4_profile`): a held drive whose chain states
  ext4 is published as a local chain over `drive-<i>.img`, holding only the written ranges.
- `crates/vmm/simulated`: the checkpoint records its memory form, and the backend answers
  `memory_image`, `memory_layers_layout` and `memory_diff_layout` as Firecracker does.
- `crates/runtime/node/src/entry/remote.rs`:
  - A node that serves no memory device has the remote process flatten a chained memory into its
    file before the restore.
  - A disk layer fetched from the origin is keyed by the copy the root grants.
- Harness: the template disk base is a sparse 1 GiB file holding an ext4 superblock.

Result on the simulated backend:

- The running migration's peer import moved `objects=7 bytes=137689` and the scenario took 11 s.
- `r3.migration.running`, `r3.migration.paused`, `r3.evacuation`, `r3.host-loss` and
  `v18.unknown-transfer-commit` pass.
- The full harness run is 71 passed / 9 failed / 33 ignored (it was 68/12/33).

Result on Firecracker (Lima VM, nested KVM, aarch64, 512 MiB guests):

- Two more fixes were needed:
  - A peers-only handoff could not import a disk chain's delta layers, because the encode gave
    them assigned names and a peer serves an object only by its digest. The node's disk plan now
    asks for content names (`LocalDisk::content_names`).
  - A backing on the target did not read the objects its hold installed in
    `<data>/published/objects` (`crates/runtime/remote/src/compose.rs`). It fell back to an
    origin that never had them.
- Imports now move about 13 MB (with the guest's disk writes) or 1.3 MB.
- R3 scoreboard: `r3.migration.running`, `r3.migration.interrupted-source`, `r3.evacuation` and
  `r3.host-loss` pass; `r3.cloud-hypervisor-pvm` is ignored.
- `r3.migration.paused` failed for another reason, fixed under issue 0023: the target's pause of a
  guest restored over a memory device asked for an image. Since then the R3 group on Firecracker
  is 5 passed, 1 ignored.

Still dense (from the code):

- A disk whose chain states no ext4 filesystem stays a blob, as does every drive past the first
  planned one.

## Acceptance criteria

- [x] The import of a 1 GiB disk with little data moves bytes proportional to its data
      (simulated backend: 137,689 bytes).
- [x] `r3.migration.running`, `r3.migration.paused` and `r3.evacuation` pass on the simulated
      backend.
- [x] The same on Firecracker: running, paused and evacuation pass (R3: 5 passed, 1 ignored).

## References

- `crates/tools/bench/tests/acceptance/rest.rs`, `crates/runtime/remote/`,
  `crates/runtime/node/src/entry/handoff.rs`
- `docs/lifecycle/migration.md`, `docs/artifacts/remote-reads.md`, `docs/implementation/acceptance.md` (R3)
