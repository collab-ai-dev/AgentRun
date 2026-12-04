---
id: 25
title: "The node builds no flat memory image catalog: no reconcile, lease or eviction of flat images"
type: feature
labels: [type/feature, area/node, area/harness, priority/p2]
status: closed
opened: 2026-12-04
milestone: M2
closed: 2026-12-04
resolution: fixed in the commit after 4ecd1b4 (catalog, plan and lease, disk guard); the build is issue 0026
---

## Summary

The design gives the node a catalog of flat memory images: images indexed by their chain's
generations, rebuilt from the files on disk by a reconcile that runs once in a catalog's life,
offered to restores whose chain they prefix, leased by the executions that map them, built by the
settling loop and evicted by the disk guard. None of it exists in the code. Two acceptance
vectors check it, and the harness reports both as `unbuilt`:

- `v04.source-loss`: a restore whose plan chose a flat image F, with F evicted by the disk guard
  between the plan and the lease.
- `v07.reconcile-twice`: two reconciles in one process over image directories I1, I2 and I3.

## Motivation

A restore from a flat image maps one file with no device. Without the catalog, every restore of
a layered or served checkpoint goes through its chain or its device. The catalog's invariants
(the lease and the eviction never both succeed, and a duplicate is removed only at its last
lease) have no code to hold them.

## Current behavior

- No code builds a flat memory image from a chain or indexes one. A search for a catalog, a
  reconcile of image directories or `read_first` under `crates/runtime` finds nothing.
- The memory plan of a publication (`crates/runtime/node/src/entry/publish.rs`, `memory_plan`)
  reads the backend's single `memory_image`, not a catalog entry.
- `capacity.disk.evict_above` is parsed and validated
  (`crates/runtime/launch/src/pressure.rs`, `PressureThresholds`), but no eviction acts on it
  for memory images.
- The simulated backend writes a placeholder memory image per checkpoint, so it could carry a
  catalog. The vectors can run on the simulated backend once the catalog exists; they are not
  Linux-only.

## Proposed solution

A catalog module of the node, under the engine's memory sources:

1. Entries: one file per image directory, written last, naming the chain's identity and
   generations, the image ID, its length and file identity, and `read_first`.
2. A reconcile that reads every entry of every data directory before it decides anything, then
   applies the five rules of the design's catalog section in a deterministic order. A second call
   in the same process changes nothing.
3. Leases taken by an execution that maps an image, released at its end. An image that is not
   offered is removed at its last lease.
4. Eviction under `capacity.disk.evict_above` that refuses an image a lease holds, and a lease that
   refuses an evicted image. A restore whose chosen image is gone fails retryable
   `artifact_unavailable` and does not fall back to the device form in that attempt.
5. The settling loop's build of the most wanted images.

## Alternatives considered

Keeping every restore on its chain or device form costs the mapped restore's speed and density,
which the design counts on for warm restores.

## Acceptance criteria

- [x] `v07.reconcile-twice` runs on the simulated backend and passes, including the variant with
      I1 held and incomplete.
- [x] `v04.source-loss` runs on the simulated backend and passes: the start fails retryable
      `artifact_unavailable`, with no fallback in that attempt, and the lease and the eviction
      never both succeed.
- [x] Both scenarios move from `Scenario::unbuilt` to `Scenario::run` in
      `crates/tools/bench/tests/acceptance/rest.rs`.

## Resolution

The node's flat memory catalog is `crates/runtime/node/src/flat/`:

- `entry.rs`: the image directory and its entry (`FlatEntry`): the chain's identity and
  generations, the image ID, the image's length and file identity, and `read_first`
  (`read_first_of`). An entry is complete when its image is the file it names, read only.
- `reconcile.rs`: reads every entry under every root before it decides, then applies the five
  rules in image ID order, whatever the listing order.
- `catalog.rs` (`FlatCatalog`): the reconcile, once in the catalog's life (a second call answers
  `ran: false`); offers by the longest generation prefix; leases; adoption of a restart's leases
  before the reconcile; installs of a staged image; eviction. A lease and an eviction take the
  catalog's one lock.
- `disk.rs`: the disk guard's step (`guard`) over each filesystem that holds a root, through a
  `DiskMeter`: `statvfs` on a host, the simulated host's model on the simulated backend.

The engine reconciles in recovery's inventory, after adoption (`InventoryReport::flat_memory`).
A local resume and a create from a checkpoint plan an image of the checkpoint's whole chain
(`Core::plan_flat`) and lease it before admission (`Core::lease_flat`). A gone image fails the
start retryable `artifact_unavailable`, with no other source tried. The start guard hands the lease
to the VMM's launch, which gives it back after the VMM exits. The run links the image into its VM
directory, and a restart takes the lease again from that link (`StartAssembly::mapped_image`). The
lifecycle sweep runs the disk guard (`Engine::guard_disk`).

Tests: the unit tests beside each module, and `v04.source-loss` and `v07.reconcile-twice` (with
its held and incomplete variant) on the simulated backend.

Not built here: the settling loop's build of images and the driver's read-ahead of
`read_first` (issue 0026). The readings taken are in `docs/decisions/open-questions-node.md`,
section "Flat memory images".

## References

- `docs/node/memory/layers.md`, sections "Flat memory images", "Catalog" and "Build"
- `docs/node/memory/README.md`, sections "Sources of a restore" and "Invariants"
- `docs/implementation/acceptance.md`, vectors V04 and V07
