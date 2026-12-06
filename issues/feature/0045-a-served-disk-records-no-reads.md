---
id: 45
title: "A served disk records no reads: a startup checkpoint's disk chain carries no read record"
type: feature
labels: [type/feature, area/node, area/remote, priority/p3]
status: open
opened: 2026-12-06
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

- [ ] A served root records its reads in first-read order, bounded at 4,096 ranges.
- [ ] A cut of a served root writes its record as the manifest's prefetch, keeping the parent's hint where there is none.
- [ ] A startup checkpoint's disk chain carries the build boot's record, and a hot fill of it warms those blocks.

## References

- `docs/artifacts/remote-reads.md` ("The record of first reads")
- `docs/node/disks/chains.md` (the cut's details)
- Issue 0043 (hot data)
