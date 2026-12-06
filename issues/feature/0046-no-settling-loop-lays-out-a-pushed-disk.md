---
id: 46
title: "No settling loop lays out a served disk: a pushed checkpoint's flat disk is never settled"
type: feature
labels: [type/feature, area/node, area/control-plane, priority/p3]
status: open
opened: 2026-12-06
milestone: M7
---

## Summary

`docs/node/disks/roots.md` ("The settling loop") notes a served restore of a closure whose origin the node reads with its own
credentials. Once the node holds every layer of that disk, a background pass lays it out (`assembled` alone allowed), under
the disk output's lock and the maintenance ledger, and the next restore opens it. A pushed startup checkpoint's disk is laid
out the same way, first where its distribution asks a flat disk. Disk pressure evicts those last, and the loop lays them out
again once there is room. `docs/node/remote-process.md` ("Pushed startup checkpoints") has a held checkpoint *ready* only
when its asked flat disk is settled. `docs/control-plane/templates.md` ("Distribution") asks `flat_disk` by default at `disk`
and `full`.

## Current behavior

- No settling loop exists. A served disk is laid out only by a restore that allows `assembled` and not `served`
  (`crates/runtime/node/src/entry/remote.rs`, `fetch_closure`), never in the background.
- A held checkpoint with a disk chain and `flat_disk` asked therefore never becomes ready
  (`crates/runtime/node/src/entry/hydration.rs`, `HeldStartup::ready`). The disk form is settled only where the checkpoint has
  no disk chain to lay out, as for one the node built.
- The API asks no flat disk unless the request names one (`crates/control-plane/api/src/resources.rs`,
  `flat_disk: ... unwrap_or(false)`), at every level. That is why a template distributed `full` is ready once its memory
  image is decoded.

## Proposed solution

Build the settling loop over the noted served closures and the held checkpoints whose disk chains the hydration store holds
whole: lay each disk out into its closure, under the disk output's lock and the maintenance ledger, the pushed ones first
where their distribution asks a flat disk. Mark a laid-out disk settled for the ready check, and evict them last. Then
default `flat_disk` to true at `disk` and `full` in the API.

## Acceptance criteria

- [ ] A served restore's closure is laid out in the background once its layers are held, and the next restore opens the
      laid-out disk.
- [ ] A pushed checkpoint whose distribution asks a flat disk is laid out first, and is then reported ready.
- [ ] Disk pressure evicts those disks last, and the loop lays them out again once there is room.
- [ ] The API asks a flat disk by default at `disk` and `full`.

## References

- `docs/node/disks/roots.md` ("The settling loop")
- `docs/node/remote-process.md` ("Pushed startup checkpoints")
- `docs/control-plane/templates.md` ("Distribution")
- Issue 0043
