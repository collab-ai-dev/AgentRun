---
id: 25
title: "The node builds no flat memory image catalog: no reconcile, lease or eviction of flat images"
type: feature
labels: [type/feature, area/node, area/harness, priority/p2]
status: open
opened: 2026-12-04
milestone: M2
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

- [ ] `v07.reconcile-twice` runs on the simulated backend and passes, including the variant with
      I1 held and incomplete.
- [ ] `v04.source-loss` runs on the simulated backend and passes: the start fails retryable
      `artifact_unavailable`, with no fallback in that attempt, and the lease and the eviction
      never both succeed.
- [ ] Both scenarios move from `Scenario::unbuilt` to `Scenario::run` in
      `crates/tools/bench/tests/acceptance/rest.rs`.

## References

- `docs/node/memory/layers.md`, sections "Flat memory images", "Catalog" and "Build"
- `docs/node/memory/README.md`, sections "Sources of a restore" and "Invariants"
- `docs/implementation/acceptance.md`, vectors V04 and V07
