---
id: 42
title: "Peer discovery states no provider inventory and answers no hints: a read finds peers only by seeds"
type: feature
labels: [type/feature, area/node, area/remote, area/control-plane, priority/p3]
status: open
opened: 2026-12-06
milestone: M6
---

## Summary

`docs/artifacts/remote-reads.md` ("Peer discovery") has a remote process state a provider inventory and its
interests, the control process carry the inventory in its facts and post the interests, and the API server answer
hints per interest from a replica-local index of inventories. `docs/node/remote-process.md` ("Held manifests") has the
control process learn, keep and tell the index of manifests the node holds, which the inventory names. Only the
members half is built. A read finds a peer only through the seeds a restore is told, otherwise it reads the origin.

## Current behavior

- No code outside tests constructs `ProviderInventory` (`crates/runtime/remote-reads/src/discovery.rs`). The remote
  process writes no inventory record and the facts carry none.
- The control process posts `ranges:discover` with `"interests": []` (`crates/runtime/daemon/src/cell.rs`) and writes
  only the members. The API server answers no interest (`crates/control-plane/api/src/routes/internal.rs`,
  `ranges_discover`).
- The remote process applies `HeldManifests` (`crates/runtime/remote/src/held.rs`), but no part of it reads the
  index: its probe takes only the index's length. The control process never sends the update:
  `RemoteChannel::held_manifests` (`crates/runtime/node/src/subsystems/remote.rs`) has no caller. Nothing learns an
  entry when a template is registered, a checkpoint is laid out or published, or a handoff is exported or imported.

## Proposed solution

Build from the remote process outward:
1. The remote process's inventory reads the held index and the served roots' complete objects, and is written as a
   node-local record on the design's cadence.
2. The control process learns and keeps the held index and tells it.
3. The facts carry the inventory, and an API server replica indexes it and answers hints for posted interests.
4. The control process posts the interests the remote process records and writes the hints it is answered.

## Acceptance criteria

- [ ] A laid-out or published checkpoint, a registered template and an exported or imported handoff are learned as
      held manifests, and the remote process's inventory names them.
- [ ] A node's posted interest is answered with hints naming a peer whose inventory holds the digest, and a read
      without a seed reads that peer before the origin.

## References

- `docs/artifacts/remote-reads.md` ("Peer discovery"), `docs/node/remote-process.md` ("Held manifests"),
  `docs/control-plane/facts.md` ("Peer discovery")
- Issue 0040 (the hydration pass, whose held manifests moved here)
