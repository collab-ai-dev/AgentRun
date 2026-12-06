---
id: 47
title: "The held index forgets nothing, and the provider inventory states no chain documents, roots or bindings"
type: feature
labels: [type/feature, area/node, area/remote, area/control-plane, priority/p3]
status: open
opened: 2026-12-06
milestone: M6
---

## Summary

`docs/node/remote-process.md` ("Held manifests") has the control process forget only what is deleted for good. A compaction's
retirement, the sweep of unnamed layers, the eviction of a landed publication and the reclaim of a handoff each name exactly
what they deleted. At start, it learns each publication the store holds whose artifact still has a row, and each handoff
record. `docs/artifacts/remote-reads.md` ("Peer discovery") has the inventory name chain documents too, under which a
publication teaches the remote process its encoded objects. `docs/control-plane/facts.md` ("Peer discovery") excludes from a
hint a node whose artifact binding for the digest differs. Issue 0042 built the inventory, the interests, the hints and the
learning and telling of held manifests, but not these parts.

## Current behavior

- The control process's held index only learns (`crates/runtime/node/src/entry/held.rs`). No deletion names its objects or
  drops an entry. The inventory reads completeness where the objects are, so a deleted object states nothing, but the index
  keeps every digest it ever learned.
- At start the index learns again only the published rows (`learn_published` in
  `crates/runtime/node/src/entry/publish.rs`). Laid-out closures and handoff imports are learned when they happen, and not
  again after a restart.
- The inventory names manifests only (`crates/runtime/remote/src/inventory.rs`). Its root manifests, document digests and
  artifact bindings are empty, so no interest of a root or a blob document is ever hinted, and no binding excludes a provider.
- The remote process reloads the hints on its records' tick, not on an inotify wake.

## Proposed solution

1. Have each deletion path name what it deleted, as the index's `deleted` and `forgotten` steps.
2. Learn the laid-out closures and handoff records again at start.
3. State each served chain's document and each held publication root in the inventory, with the artifact bindings the
   canonical manifests give, and post root and document interests where a read finds no holder for them.

## Acceptance criteria

- [ ] A compaction, a sweep, an eviction and a reclaim each forget exactly what they deleted, and an entry left with no
      object is dropped.
- [ ] A restart learns the laid-out closures and handoff records again.
- [ ] A chain document and a publication root are stated and hinted, and a provider whose binding differs is not hinted.

## References

- `docs/node/remote-process.md` ("Held manifests")
- `docs/artifacts/remote-reads.md` ("Peer discovery")
- `docs/control-plane/facts.md` ("Peer discovery")
- Issue 0042 (the inventory, interests, hints and the held index)
