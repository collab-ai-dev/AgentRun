---
id: 26
title: "Nothing builds a flat memory image: no link of a startup image, no decode, no read-ahead"
type: feature
labels: [type/feature, area/node, area/remote, priority/p2]
status: open
opened: 2026-12-04
milestone: M3
---

## Summary

The node's flat memory catalog exists (issue 0025): it reconciles, offers, leases, installs a
staged image and evicts under disk pressure. Nothing puts an image into it. The settling loop's
build of the design's "Build" section is not built, and neither is the driver's read-ahead of an
image's `read_first` runs.

## Motivation

A restore of a checkpoint whose chain the catalog holds maps one file and needs no device. Without
a build, the catalog stays empty outside tests, so every restore takes the checkpoint's own memory
or its device. The warm-restore speed and density the design counts on depend on these images.

## Current behavior

- `FlatCatalog::stage` and `FlatCatalog::install` (`crates/runtime/node/src/flat/catalog.rs`)
  take a staged image directory into the catalog. Only the acceptance harness calls them
  (`install_flat` in `crates/tools/bench/tests/acceptance/rest.rs`).
- A startup checkpoint's build encodes no memory chain, so the first build item (link the image
  the startup build captured) has no chain to index the link by.
- No flatten job reaches the remote process from the settling loop, though
  `lay_out_remote_memory` in `crates/runtime/node/src/entry/remote.rs` already sends a
  `FlattenJob` for a closure.
- `read_first_of` (`crates/runtime/node/src/flat/entry.rs`) computes the runs. Nothing records
  a restore's first reads to compute them from, and no driver reads them ahead.
- A restore plans an image only where it holds the checkpoint's whole chain
  (`Core::plan_flat`). An image of a prefix would also need a filled copy of the newer
  generations.

## Proposed solution

1. Link: the image of a startup checkpoint this node built, once its chain is encoded from that
   image, linked into the catalog (one inode with the image every create maps).
2. Decode: a flatten job to the remote process into the catalog's staging directory, admitted by
   the maintenance ledger, under `capacity.disk.evict_above`, cancelled by disk pressure, then
   `FlatCatalog::install`. The most wanted images first, a failed build retried after 5 minutes and
   one that found a corrupt object after 6 hours.
3. Read-ahead: the restore's first-read record into `read_first`, and the driver's
   `POSIX_FADV_WILLNEED` of those runs on both real backends, gated as the design says.
4. A restore of an image of a prefix of its chain, with the filled copy of the newer generations.

## Alternatives considered

None. Without a build the catalog serves only images a test installs.

## Acceptance criteria

- [ ] A startup checkpoint built on the node is offered by the catalog as a linked image.
- [ ] A checkpoint restored often enough is decoded into an image, which its next restore maps.
- [ ] A restore of an image reads its `read_first` runs ahead on a real backend.

## References

- `docs/node/memory/layers.md`, sections "Flat memory images", "Catalog" and "Build"
- `docs/node/memory/README.md`, section "Sources of a restore"
- `docs/decisions/open-questions-node.md`, section "Flat memory images"
- Issue 0025 (the catalog), issue 0011 (the startup checkpoint build's remaining parts)
