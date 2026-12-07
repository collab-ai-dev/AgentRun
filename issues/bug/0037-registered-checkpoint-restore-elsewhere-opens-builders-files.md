---
id: 37
title: "A registered template's checkpoint restored on a node that lacks the template opens the capturing node's tools image"
type: bug
labels: [type/bug, area/node, priority/p1, needs/real-kernel]
status: closed
opened: 2026-12-06
closed: 2026-12-06
resolution: fixed in 1d66706
milestone: M7
---

## Summary

A checkpoint of a registered template names the template's tools image and decoded images by
the paths of the node that captured it. Restored on another node, the VM's tools drive still
points at the capturing node's tools pool, and Firecracker refuses the restore. A node that never
pulled the template holds neither the tools image nor the images.

## Environment

- `feat/flat` at `ad733e8` with the startup recorder work.
- Lima VM `agentrun` (`vz`, aarch64, nested KVM on an Apple M3), Firecracker v1.18.0-dev with the
  series, two nodes of one cell on one host.

## Steps to reproduce

Run `r2.startup.recorded` on real Firecracker: it prepares the registered template's startup
checkpoint through the cell (built and published on one node), drains that node, and creates
from the startup checkpoint, which the other node restores from the publication.

## Expected behavior

The other node restores the checkpoint over its own copies of the template's files and the
command runs.

## Actual behavior

Every attempt fails at the snapshot's load, and the create answers `503 capacity_unavailable`:

```
PUT /snapshot/load: the VMM answered 400: Load snapshot error: Failed to restore from snapshot:
Failed to build microVM from snapshot: Failed to restore devices: Error restoring MMIO devices:
Block: Virtio backend error: Error manipulating the backing file: Permission denied (os error 13) d0
```

`d0` is the tools drive of a kernel-booting guest. Its link in the run directory points at the
capturing node's `<data>/tools/<digest>.img`, which this node's VMM may not read (on two hosts it
would not exist). The restoring node has no `tools/` directory at all.

## Analysis

- A restore keeps the saved description's paths for every read-only drive. The overlay images
  were already pointed at this node's decoded store by name (`localize_overlay`), but the tools
  drive was not.
- A registered restore (`restore_snapshot_registered`, `restore_startup_registered`) carries the
  template's `registered` reference, the one a boot pulls the template by, but the node API used
  it for nothing: a node that lacks the checkpoint fetched the publication and restored with
  neither the template's images nor its tools image.
- The publication's `tools` field is never filled (`EncodeOrder.tools` is always `None`), so a
  restore cannot fetch the tools image from the root either. Pulling the template covers it: the
  version pins the tools image the guest booted from.

## Proposed solution

1. A restore points the tools drive at this node's tools pool by its digest, where the pool holds
   a file of its size (`localize_tools`, beside `localize_overlay`).
2. A registered restore on a node that does not hold the checkpoint resolves the publication,
   then pulls the template (images decoded, tools image pooled) within the start's budget, as a
   boot does, then restores.

## Alternatives considered

- Fill the root's `tools` and fetch the tools image at the restore: it covers the tools drive
  but not the overlay images, which the template's pull lays out anyway.

## Acceptance criteria

- [x] A restore's tools drive is this node's pooled copy where it holds one (unit test).
- [x] A registered restore on a node that lacks the template pulls it first (unit tests).
- [x] `r2.startup.recorded` restores the published startup checkpoint on a node that never held
      the template, on real Firecracker.

## Resolution

Both parts of the proposed solution are built. With the tools drive localized alone, the restore
passed once the node had pulled the template by a boot. With the pull at the restore, the
scenario passes with no boot (37 s): the restoring node had no tools pool before the create, holds
the template's tools image after it, and its memory device played the recorded order back (269
reads, 24.8 MB, 244 ms) before the guest ran the command. The reading is in
`docs/decisions/open-questions-node.md` ("The template files a registered checkpoint lies over").

## References

- `crates/runtime/node/src/entry/registered.rs` (`localize_overlay`, `localize_tools`)
- `crates/runtime/node/src/restore/mod.rs`
- `crates/runtime/node-api/src/control.rs` (`start_workload`), `crates/runtime/node-api/src/start.rs`
- `crates/runtime/node/src/entry/pull.rs` (`pull_for_restore`)
- Issue 0011 (the recorder scenario that found it)
