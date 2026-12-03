---
id: 16
title: "R3 handoffs move a 1 GiB sparse disk densely (~17 s import against a 20 s stop budget)"
type: performance
labels: [type/performance, area/remote, area/node, priority/p1]
status: open
opened: 2026-12-04
milestone: M8
---

## Summary

In the R3 mobility scenarios, a handoff's closure import moves the sandbox's 1 GiB sparse disk as
if it were dense: every byte crosses the peer transport and is written on the target. The import
takes about 17 s, against a 20 s budget for the stop, so the running and paused migrations miss
their bounds. Agent `regress` worked on it; the analysis below says what changed and what remains.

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

Observed (agent `regress`, simulated backend, scenarios run alone):

- The closure of a simulated sandbox is four blobs: `memory.sim` (2 GiB, a placeholder over holes),
  `drive-1.img` (1 GiB, the checkpoint's link of the disk's base, all holes in the simulated
  template), the VM state and the manifest. Every blob is hashed whole by the encode and moved
  whole by the import (`bytes=3221226883 fetched_bytes=3221230030` above), and the drive file
  carried the base alone: the guest's writes, which the hold keeps as sealed deltas, did not travel.
- `r3.migration.paused` failed first for another reason: the target refused the restore of a
  `held` descriptor (`a checkpoint only peers hold: this node imports no closure from a peer`), and
  a node's first registration went out before its remote process opened the peer endpoint. Both
  are fixed (see below); the paused migration then passes in about 39 s of its 40 s bound.
- `r3.migration.running`, `r3.evacuation` and `v18.unknown-transfer-commit` still fail on the
  dense transfer: the running handoff's import passes its 20 s deadline
  (`the import's deadline passed`) and the commit expires. All three failed the same way in the
  68-pass baseline run, so they are not regressions of the recent commits.

Changes made (not yet committed):

- `crates/runtime/node/src/entry/publish.rs` (`disk_plan`): a checkpoint's held drive chain is
  published as `DiskPlan::Local` over `drive-<i>.img`, so only written ranges become layers.
  `crates/runtime/publication/src/disk.rs` (`chain_ext4_profile`) reads the disk's ext4 superblock
  through the chain, so a filesystem the guest made over holes counts.
- Held restores and the peer endpoint: `crates/runtime/node-api/src/resolve.rs`,
  `crates/runtime/node/src/subsystems/published.rs`, `crates/runtime/node/src/entry/remote.rs`,
  `crates/runtime/daemon/src/cell.rs`.

What still travels dense (inferred from the code):

- A disk whose chain states no ext4 filesystem (the simulated template's never-formatted holes
  disk) stays a blob, as does every drive past the first planned one.
- Memory a backend says nothing of (`Driver::memory_image` and the layers layouts answer none on
  the simulated backend) is a blob; Firecracker and Cloud Hypervisor encode it.

## Proposed next steps

1. Let the simulated backend state a memory layout that a node with no remote memory device can
   restore, or move blobs sparsely over the peer transport (a range answered as a hole: a peer
   wire change in `specs/proto/peer.proto` first).
2. Publish a disk with no filesystem as a whole-disk chain rather than a blob holding its base.
3. Then rerun `r3.migration.running`, `r3.evacuation` and `v18.unknown-transfer-commit`.

## Acceptance criteria

- [ ] The import of a 1 GiB disk with little data moves bytes proportional to its data.
- [ ] `r3.migration.running`, `r3.migration.paused` and `r3.evacuation` pass on the simulated
      backend and on Firecracker.

## References

- `crates/tools/bench/tests/acceptance/rest.rs`, `crates/runtime/remote/`,
  `crates/runtime/node/src/entry/handoff.rs`
- `docs/lifecycle/migration.md`, `docs/artifacts/remote-reads.md`, `docs/implementation/acceptance.md` (R3)
