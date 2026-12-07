---
id: 46
title: "No settling loop lays out a served disk: a pushed checkpoint's flat disk is never settled"
type: feature
labels: [type/feature, area/node, area/control-plane, priority/p3]
status: closed
opened: 2026-12-06
closed: 2026-12-07
resolution: fixed in acaf5b2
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

- [x] A served restore's closure is laid out in the background once its layers are held, and the next restore opens the
      laid-out disk.
- [x] A pushed checkpoint whose distribution asks a flat disk is laid out first, and is then reported ready.
- [x] Disk pressure evicts those disks last, and the loop lays them out again once there is room.
- [x] The API asks a flat disk by default at `disk` and `full`.

## Resolution

- `acaf5b2`:
  - **The settle** (`crates/runtime/node/src/entry/disk_settle.rs`): a pass of the loop that builds flat memory images lays
    out the served disks of a closure once every layer is whole in a store of the node. It runs under the closure's lock
    and a background charge of the maintenance ledger. It keeps the disks' served entries in the closure's settled record
    (`served.settled`), then rewrites `served.json` without them. Pushed
    checkpoints go first, those asking a flat disk before the others, then the closures restores noted. A pushed
    checkpoint's closure the node does not hold yet is fetched first, with served roots alone allowed. A refused charge or
    a failed lay-out waits 30 s.
  - **Restores** (`entry/remote.rs`): every fetch of a closure with served disks is noted, and a restore of a held
    closure notes it again where nothing knows it, so a restarted node relearns its closures. A fetch takes the closure's
    lock within its budget (`fetch_unheld`), so it never overlaps a lay-out of the same closure. It skips the fetch where
    the closure became held meanwhile. A held chain is laid out over a device only where it stands on a device descriptor,
    so a start that read the served record before a settle rewrote it opens the device bare. Only a fetched closure is
    laid out; one the node built keeps its disks as its capture laid them out.
  - **Readiness** (`entry/hydration.rs`, `node-api/src/startups.rs`): a held checkpoint whose disk is laid out is ready
    once its memory form is, reports `flat_disk`, and makes no disk hydration job. The held startup carries what fetches
    its closure.
  - **Eviction** (`disk_settle.rs`, `flat/disk.rs`, `subsystems/local.rs`): the disk guard's last step, after every
    object of the hydration store, takes laid-out disks back above `capacity.disk.evict_above`, toward `evict_to`. It
    finds them by their settled records, which a restart keeps. The closures no pushed checkpoint names go first, then
    pushed ones, those asking a flat disk last. A closure taken back serves its
    disks again (record first, then the hold lets the delta go, then a hole at the image's name). A held checkpoint taken
    back is no longer ready, and the settle lays it out again once the ledger has room.
  - **The API** (`control-plane/api/src/resources.rs`): `flat_disk` is asked by default at `disk` and `full`.
  - Tests: `disk_settle.test.rs`:
    - a served disk laid out and the next restore opening it;
    - a closure read under copies laid out too;
    - a pushed checkpoint fetched, laid out and then ready;
    - a stopped pass;
    - the closure's lock;
    - a laid-out disk taken back under pressure and laid out again once there is room;
    - the eviction order;
    - a start over a stale served record;
    - a restart;
    - a closure the node built.

    `resources.test.rs` covers the API's default.
- On the Lima VM with real Firecracker:
  - `r2.startup.distributed` (distributed `full`, so a flat disk is now asked by default): the node that did not build the
    checkpoint fills its disk chain, then the settle fetches the closure and lays the disk out (143 to 160 ms). The node
    then reports the checkpoint ready, and the startup restore there finds its fetched closure serving no disk.
  - All 23 runnable r2 scenarios pass. Across them the settle laid out five disks (151 to 178 ms each), three of closures
    restores noted, and logged no warning. Each node wrote its settled record beside the served record that still serves
    the closure's memory.
- Readings, in `docs/decisions/open-questions-node.md` ("The settling loop"):
  - every served closure a restore fetches is noted, a grant's included, since a settle reads only what the node holds;
  - the closure's lock serves as the disk output's lock;
  - laid-out disks are the disk guard's last step.

## References

- `docs/node/disks/roots.md` ("The settling loop")
- `docs/node/remote-process.md` ("Pushed startup checkpoints")
- `docs/control-plane/templates.md` ("Distribution")
- Issue 0043
