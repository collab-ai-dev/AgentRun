---
id: 45
title: "A served disk records no reads: a startup checkpoint's disk chain carries no read record"
type: feature
labels: [type/feature, area/node, area/remote, priority/p3]
status: closed
opened: 2026-12-06
closed: 2026-12-06
resolution: fixed in ca8b474
milestone: M7
---

## Summary

`docs/artifacts/remote-reads.md` ("The record of first reads") has a startup checkpoint's disk chain carry the blocks its
build's boot read first, in order: "the served disk of the build's boot (a disk base's read record)", at most 4,096 ranges.
`docs/node/disks/chains.md` has a cut turn "the backing's read record" into the manifest's prefetch list, with the parent's hint
kept where there is no record. A start's disk playback and a hot fill read that record.

## Current behavior

- Only a memory device records its reads (`crates/runtime/remote/src/driver/mod.rs`, `Recorded`). A served root's
  `ChainBacking` records nothing, and no cut writes a disk chain's `prefetch`. A startup checkpoint's disk chain
  therefore carries its parent's list, which is empty for a chain over a template image.
- A startup build boots a flat copy of its writable disk unless `remote_block.serve_overlay_startup_builds` is set, so even a
  recording served disk would see no build reads by default.
- On real Firecracker (`r2.startup.hot`, 2026-12-06), the hot fill of the checkpoint's disk chain ended with no range to
  warm, while its memory chain's fill warmed 9.19 MB.

## Proposed solution

Record the first reads of a served root the way a memory device does: lock-free runs in first-read order, normalized to the
disk's logical blocks, at most 4,096 ranges. Write them into the cut's manifest as its prefetch list. Then decide, as the design
leaves it, whether a startup build serves its writable disk so the record exists by default.

## Acceptance criteria

- [x] A served root records its reads in first-read order, bounded at 4,096 ranges.
- [x] A cut of a served root writes its record as the manifest's prefetch, keeping the parent's hint where there is none.
- [x] A startup checkpoint's disk chain carries the build boot's record, and a hot fill of it warms those blocks.

## Resolution

- `ca8b474`:
  - **The remote process:** a served root's backing (`RecordedDisk` in `crates/runtime/remote/src/driver/mod.rs`)
    records the blocks its guest reads in first-read order, each once, in the disk's logical blocks (never below 4 KiB),
    at most 4,096 ranges (`ReadRecord::runs_at_most`). The channel's flush names a backing kind; a flush of the root
    kind publishes the record as `worker.reads`.
  - **The publication:** a local disk plan carries recorded first reads, which the encode writes as the prefetch list,
    widened to whole logical blocks and clipped to the disk, in place of the base's hint; none keeps the hint
    (`disk::recorded_prefetch`, `DiskEncoder::local_recorded`). A sealed disk plan takes a chain the node encoded.
  - **The node:**
    - a seal over exactly one served drive keeps the root's record in the checkpoint's hold, and the plan over the served
      chain names it, so a cut carries its record;
    - the startup recorder encodes the checkpoint's drive as the publication would and serves it whole. When the memory
      settles, the root's record becomes the prefetch list of a document over the same layers, which the publication takes
      as the drive's sealed chain.
  - Tests: `reads.test.rs` (the bound), `records/mod.test.rs` (blocks as byte extents), `driver/mod.test.rs` (a root
    records in its blocks, a flush publishes), `service.test.rs` and `table.test.rs` (the flush by kind),
    `disk.test.rs` (widening and bound, a record replacing the hint, the sealed chain), `backings.test.rs` (the root's
    record read over the channel), `publish.test.rs` (a recorded drive published sealed, a lost one encoded again),
    `remote.test.rs` (a cut over a served disk carries its device's record, and one with none keeps the hint).
- On the Lima VM with real Firecracker:
  - `r2.startup.recorded`: the recorder named its disk chain (42 ranges), published over two layers with that list.
    The whole recording, memory and disk, took 4.7 to 5.7 s.
  - `r2.startup.hot`: the disk chain's hot fill on the node that did not build warmed its ranges (`ranges=2`,
    16,896 bytes fetched, the overlay upper's whole two layers), where before it ended with nothing to warm.
  - Every r2 scenario that runs on this host passes (23; four are simulated-only or need another host), and no run
    logged a warning from the new paths.
- Reading, in `docs/decisions/open-questions-node.md` ("The disk's record of first reads"): the record comes from the
  recorder's restore, which every recorded build runs, rather than from the build's boot, which is served only with
  `remote_block.serve_overlay_startup_builds`. A restore's reads are what a later start reads. A build the node serves
  already keeps its hold, and its capture carries the boot's record.

## References

- `docs/artifacts/remote-reads.md` ("The record of first reads")
- `docs/node/disks/chains.md` (the cut's details)
- Issue 0043 (hot data)
