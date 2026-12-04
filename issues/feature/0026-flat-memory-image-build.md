---
id: 26
title: "Flat memory image build: the link of a startup image, pushes and prefix images remain"
type: feature
labels: [type/feature, area/node, area/remote, priority/p2]
status: open
opened: 2026-12-04
milestone: M3
---

## Summary

The node's flat memory catalog exists (issue 0025). It reconciles, offers, leases, installs a
staged image and evicts under disk pressure. The decode of a restored checkpoint's chain and the
driver's read-ahead of `read_first` are now built too. The rest of the design's "Build" section
is not: the link of a startup checkpoint's own image, the build a push asks for, and restores of
an image of a prefix.

## Motivation

A restore of a checkpoint whose chain the catalog holds maps one file and needs no device. Without
a build, the catalog stays empty outside tests, so every restore takes the checkpoint's own memory
or its device. The warm-restore speed and density the design counts on depend on these images.

## Current behavior

Built (the commit after b1a9d48):

- The decode. A create from a checkpoint with a memory chain that finds no image notes the chain as wanted
  (`Builds` in `crates/runtime/node/src/flat/build.rs`). The `engine-flat` loop
  (`crates/runtime/node/src/entry/flat_build.rs`) runs every 5 s. Each pass picks the most recently restored chain whose objects
  the node holds whole. It admits that chain by its bytes under `capacity.disk.evict_above`, has the remote process flatten it
  into the catalog's staging, cancels the flatten under disk pressure, writes the entry with `read_first`, and installs the
  image. A failed build is tried again after 5 minutes; one that found a corrupt object after 6 hours.
- The read-ahead. A restore that maps an image asks the driver to read the image's `read_first` runs ahead
  (`crates/runtime/node/src/restore/mod.rs`). Firecracker and Cloud Hypervisor read them with `POSIX_FADV_WILLNEED` in 128 KiB
  steps on a thread of their own (`crates/vmm/driver/src/read_ahead.rs`). One reading of an image stands for 2 s, and the reads
  are gated by `burst_restores_at`.

Not built:

- The link of a startup checkpoint's own image. A startup checkpoint's build encodes no memory chain (issue 0011), so nothing
  indexes the link.
- The build a push asks for (`full` distribution, `flat_memory`). No push reaches the node with a distribution level.
- The maintenance ledger. The decode is admitted by the ledger's room rule as the only job of its kind.
- Restores of an image of a prefix of their chain (`Core::plan_flat` plans only whole chains). Such a restore would also need a
  filled copy of the newer generations.

## Proposed solution

1. Link: once a startup checkpoint this node built has its chain encoded from its own image, link that image into the catalog
   (one inode with the image every create maps).
2. Pushes: a startup checkpoint a push names at the `full` level, ahead of the restored chains, and first where the push asks
   `flat_memory`.
3. The maintenance ledger's background charge for the decode, once the ledger exists.
4. A restore of an image of a prefix of its chain, with the filled copy of the newer generations.

## Alternatives considered

None. Without a build the catalog serves only images a test installs.

## Acceptance criteria

- [ ] A startup checkpoint built on the node is offered by the catalog as a linked image.
- [x] A checkpoint restored often enough is decoded into an image, which its next restore maps.
- [ ] A restore of an image reads its `read_first` runs ahead on a real backend. Built for both backends; not yet run on a
  KVM host.

## References

- `docs/node/memory/layers.md`, sections "Flat memory images", "Catalog" and "Build"
- `docs/node/memory/README.md`, section "Sources of a restore"
- `docs/decisions/open-questions-node.md`, section "Flat memory images"
- Issue 0025 (the catalog), issue 0011 (the startup checkpoint build's remaining parts)
