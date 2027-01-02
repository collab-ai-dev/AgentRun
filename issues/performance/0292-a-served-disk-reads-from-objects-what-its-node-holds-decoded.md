---
id: 292
title: "A served disk fetches and decodes the layers that its node holds as a decoded image"
type: performance
labels: [type/performance, area/node, priority/p3]
status: closed
opened: 2026-12-31
closed: 2027-01-02
milestone: none
resolution: "Built, and measured: on a node that holds the template's image, it answers 99 % of the first disk reads of a restore."
---

## Summary

A checkpoint of a sandbox lies over the layers of its template. A node that runs the template may hold their image decoded. A restore of the checkpoint from served devices reads the template's part from its objects all the same.

## Motivation

The indexes of all layers are fetched and merged, and each read of a template's block is decoded, beside a file that has the bytes.

## Current behavior

When this was filed, the order for a disk backing had a field for such a base, which the node never sent and the remote process did not read. Bases that several disks share are served from one device, so the decode is done once for each base and node.

Since then the node names the longest run of lowest layers whose image it holds (`held_base`, `crates/runtime/node-channel/src/records/backing.rs`), and the remote process opens the disk over that file. An image that does not open or has another size lets the whole chain be opened, counted in `agentrun_remote_held_bases_total`. The image of a served disk's lowest layers stays on the node while the disk is served.

## Proposed solution

The reader takes the lower layers as a file: where no upper layer owns a block it reads the file at the same offset, and zero past its end. The node names the longest run of lowest layers whose image it holds. A file that is written to, of another size or gone lets the whole chain be opened, with a count.

## Alternatives considered

Leave it: the shared base device and its decoded cache cover restores of one template, and the gain is not measured.

## Acceptance criteria

- [x] It is measured how much of a restore's first reads such a base would answer. 2027-01-02, Firecracker, the scenarios `r2.startup.recorded`, `r2.startup.distributed`, `r2.hydration.running`, `r2.cell-lifecycle.snapshot` and `r2.cell-lifecycle.rollback`: nine disks were opened over an image that the node held. Of the first reads that their checkpoints list, the image answers 1,671,168 of 1,683,456 bytes (99 %): all 237,568 bytes of six disks, and 81,920 of 86,016 bytes of three.
- [x] If built: a chain over its base reads as the whole chain, a zeroed run above the base hides it, and nothing of the lower layers is fetched.

## References

- `docs/node/disks/roots.md`
- `crates/runtime/layer-codec/src/chain.rs`
