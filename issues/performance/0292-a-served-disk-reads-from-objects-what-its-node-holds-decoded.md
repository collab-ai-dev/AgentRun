---
id: 292
title: "A served disk fetches and decodes the layers that its node holds as a decoded image"
type: performance
labels: [type/performance, area/node, priority/p3]
status: open
opened: 2026-12-31
milestone: none
---

## Summary

A checkpoint of a sandbox lies over the layers of its template. A node that runs the template may hold their image decoded. A restore of the checkpoint from served devices reads the template's part from its objects all the same.

## Motivation

The indexes of all layers are fetched and merged, and each read of a template's block is decoded, beside a file that has the bytes.

## Current behavior

The order for a disk backing has a field for such a base (`held_base`, `crates/runtime/node-channel/src/records/backing.rs`); the node always sends none and the remote process does not read it. Bases that several disks share are served from one device, so the decode is done once for each base and node.

## Proposed solution

The reader takes the lower layers as a file: where no upper layer owns a block it reads the file at the same offset, and zero past its end. The node names the longest run of lowest layers whose image it holds. A file that is written to, of another size or gone lets the whole chain be opened, with a count.

## Alternatives considered

Leave it: the shared base device and its decoded cache cover restores of one template, and the gain is not measured. Take the field out then.

## Acceptance criteria

- [ ] It is measured how much of a restore's first reads such a base would answer.
- [ ] If built: a chain over its base reads as the whole chain, a zeroed run above the base hides it, and nothing of the lower layers is fetched.

## References

- `docs/node/disks/roots.md`
- `crates/runtime/layer-codec/src/chain.rs`
