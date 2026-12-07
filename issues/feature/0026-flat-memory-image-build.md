---
id: 26
title: "Flat memory image build: the settling loop's fill of a remote part remains"
type: feature
labels: [type/feature, area/node, area/remote, priority/p2]
status: closed
opened: 2026-12-04
closed: 2026-12-07
resolution: every criterion met; the fill of a remote part moves to issue 0052, with the remote parts it fills
milestone: M3
---

## Summary

The node's flat memory catalog exists (issue 0025). It reconciles, offers, leases, installs a
staged image and evicts under disk pressure. The build is now built too: the link of a published
checkpoint's own image, the decode of a pushed or restored checkpoint's chain, and the driver's
read-ahead of `read_first`, with the decode charged to the maintenance ledger, and restores over an
image of a prefix with the filled part of the newer generations. Of the design's "Filled parts",
only the settling loop's choice of a remote part to copy is not built.

## Motivation

A restore of a checkpoint whose chain the catalog holds maps one file and needs no device. Without
a build, the catalog stays empty outside tests, so every restore takes the checkpoint's own memory
or its device. The warm-restore speed and density the design counts on depend on these images.

## Current behavior

Built (c458fc1 and the commits after it):

- The decode. A create from a checkpoint with a memory chain that finds no image notes the chain as wanted
  (`Builds` in `crates/runtime/node/src/flat/build.rs`). The `engine-flat` loop
  (`crates/runtime/node/src/entry/flat_build.rs`) runs every 5 s. Each pass picks the most recently restored chain whose objects
  the node holds whole. It admits that chain by its bytes under `capacity.disk.evict_above`, has the remote process flatten it
  into the catalog's staging, cancels the flatten under disk pressure, writes the entry with `read_first`, and installs the
  image. A failed build is tried again after 5 minutes; one that found a corrupt object after 6 hours.
- The link. A publication whose encode makes a chain of a checkpoint's own memory image (a snapshot, a fork or a template) has
  that image linked into the catalog at once (`link_image` in `crates/runtime/node/src/entry/flat_build.rs`). The link is one
  inode with the checkpoint's file, and the image loses its write bits. The build's first pass catches up a link a crash left
  owed. Firecracker's and Cloud Hypervisor's sharing of sealed files with the VMMs' group no longer adds a write bit.
- Pushes. The startup checkpoints of an accepted push's `full` templates are wanted by their memory chains
  (`flat_memory_chains` in `crates/runtime/node-api/src/targets.rs`, `Engine::distribute_flat`), those whose template asks
  `flat_memory` first, ahead of every restored chain. The disk guard evicts an asked chain's image after every other. A decode
  also reads the remote process's hydration stores.
- The maintenance ledger (`crates/runtime/node/src/ledger.rs`). The decode is a background job: its image's bytes are its output,
  its chain's objects are pinned, and it waits for the next pass when the ledger has no room. Root-disk exports and compactions
  take background charges too. Retirement runs only while the ledger is idle. A root-disk cut that copies its base is a
  foreground job.
- Prefix images. A chain whose older generations have an image gets the newer ones filled into a part (`build_part` in
  `crates/runtime/node/src/entry/flat_build.rs`, `FlattenJob::into` in `crates/runtime/remote/src/flatten.rs`), kept in the part
  store (`crates/runtime/node/src/flat/parts.rs`). A restore lays the part over the image as layered memory
  (`LocalAssembly::stand_on_part`), leases the two together, and the disk guard evicts idle parts after idle images. A backend
  with no layered memory decodes whole chains instead.
- The read-ahead. A restore that maps an image asks the driver to read the image's `read_first` runs ahead
  (`crates/runtime/node/src/restore/mod.rs`). Firecracker and Cloud Hypervisor read them with `POSIX_FADV_WILLNEED` in 128 KiB
  steps on a thread of their own (`crates/vmm/driver/src/read_ahead.rs`). One reading of an image stands for 2 s, and the reads
  are gated by `burst_restores_at`.

Not built:

- The link of a node-configured template's startup checkpoint. It is never published, so no chain is encoded from its image
  and nothing indexes a link.
- Filled parts of a remote part's descriptor: the settling loop that fills a part worth a copy for a running or paused guest
  (`docs/node/memory/layers.md`, "Filled parts"), which no loop chooses yet. The part store and the restore over a part are
  built; only the choice of a remote part to copy is not.

## Dependencies found (2026-12-06)

- **The fill of a remote part has no part to choose on this build.** No restore makes a part
  device: no `MemoryDeviceSpec` is built with a `part`, and no chain the node lays out holds a
  `RemoteDescriptor`. A restore over the remote process serves the whole chain as one memory
  device (`memory.base` over the device, `crates/runtime/node/src/subsystems/local.rs`). So the
  settling loop's choice waits for remote parts to be built. The part store and the flatten
  job it would use exist.
- **The read-ahead criterion waited for a recorded order (met 2026-12-06).** Issue 0011's recorder
  gives a startup checkpoint's chain its recorded first reads. Running it on real Firecracker found
  two gaps, now closed: the publication takes the recorded chain as a sealed plan, which the link
  of a checkpoint's own image did not take, so nothing was linked; and a restore of a checkpoint on
  the node that built it looked its image up by the chain its own record names, which a published
  checkpoint's record never names, so no restore mapped the linked image. A recorded chain's image
  is now linked, and a checkpoint whose publication made a chain of its own image is that chain to
  its restores. `r2.startup.read-ahead` (one node, real Firecracker): the recorder settled at 277
  runs (6,192 pages), the image was linked with them as `read_first`, and the restore mapped it and
  asked 66 runs of 25.8 MB ahead (219 steps).
- **Elsewhere the build waited for objects nothing fetched (built 2026-12-06, issue 0039).** A node
  that did not build the checkpoint decodes a chain only once it holds its objects whole. The
  lay-out and hydration of pushed startup checkpoints now fill a `full` push's memory chain, and the
  build no longer waits for the VMM state, which a decode does not read. `r2.startup.distributed`
  (two nodes, real Firecracker): the node that did not build the checkpoint decoded its chain about
  a second after the lay-out, and its restore mapped the image.

## Proposed solution

1. Link: a node-configured template's startup checkpoint, once something encodes its chain from its image.
2. The settling loop's fill of a remote part worth a copy, over the part store this issue added.

## Alternatives considered

None. Without a build the catalog serves only images a test installs.

## Acceptance criteria

- [x] A startup checkpoint built on the node is offered by the catalog as a linked image, once its publication encodes its
  chain (a node-configured template's checkpoint, which is never published, is not).
- [x] A checkpoint restored often enough is decoded into an image, which its next restore maps.
- [x] A startup checkpoint a push names at the `full` level is decoded ahead of every restored chain, and first where its
  template asks `flat_memory`; the disk guard evicts its image last.
- [x] A decode takes a background charge of the maintenance ledger and waits for the next pass when the ledger has no room.
- [x] A chain whose older generations have an image is served by that image and a filled part of the newer ones, built without
  decoding the whole chain again.
- [x] A restore of an image reads its `read_first` runs ahead on a real backend (`r2.startup.read-ahead` on Firecracker,
  2026-12-06).

## Resolution

Every criterion is met. Two lines of "Not built" remain:

- The link of a node-configured template's startup checkpoint. That checkpoint is never published, so the first
  criterion excludes it by its own terms.
- The settling loop's fill of a remote part. It needs remote parts, which no node code makes: no restore maps a part
  device, and no chain holds a part's descriptor. It moves to issue 0052, together with the planner's part rows, the part's
  descriptor and the pause's copy from a part device.

## References

- `docs/node/memory/layers.md`, sections "Flat memory images", "Catalog" and "Build"
- `docs/node/memory/README.md`, section "Sources of a restore"
- `docs/decisions/open-questions-node.md`, section "Flat memory images"
- Issue 0025 (the catalog), issue 0011 (the startup checkpoint build's remaining parts)
