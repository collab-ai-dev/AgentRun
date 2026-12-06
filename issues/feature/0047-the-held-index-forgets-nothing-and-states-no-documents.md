---
id: 47
title: "The held index forgets nothing, and the provider inventory states no chain documents, roots or bindings"
type: feature
labels: [type/feature, area/node, area/remote, area/control-plane, priority/p3]
status: closed
opened: 2026-12-06
closed: 2026-12-07
resolution: fixed in c6fdda5 and 60b6c6a; the forgetting moves to issue 0049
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
      object is dropped. *Moved to issue 0049: none of these deletions exists yet.*
- [x] A restart learns the laid-out closures and handoff records again.
- [x] A chain document and a publication root are stated and hinted, and a provider whose binding differs is not hinted.

## Resolution

- `c6fdda5` (a restart learns again):
  - A fetch keeps the entry it learned (the manifest and the objects its root references) in the closure's directory as
    `held.entry`, so the entry goes with the closure.
  - An import keeps its entry under the published directory's `held/`, one file per manifest, beside the objects it
    installed.
  - The first telling after a start learns every published row, every fetched closure's kept entry and every import's kept
    entry (`crates/runtime/node/src/entry/held.rs`).
- `60b6c6a` (the inventory states roots, chain documents and bindings):
  - **The remote process** (`crates/runtime/remote/src/inventory.rs`): the inventory names the publication roots and the
    chain documents the provider serves by their digests, each list at most 1,024, with the manifest each root binds its
    artifact to. A file must hash to its name and decode as a root, or as a disk or memory chain document. A file named
    by its content is read once while it stays. The roots are looked for every second, the documents every 10 s.
  - **The node** carries them in its facts (`node-api/src/facts/provider.rs`).
  - **The control plane** indexes them (`placement/src/view.rs`). It hints no provider for a manifest interest that names
    an artifact where the provider's root binds that artifact to another manifest (`api/src/discovery.rs`). It already
    answered root and document interests from those lists.
- Criterion 1 moves to issue 0049. None of the four deletions exists:
  - the maintenance retirement removes only objects under assigned names, which no held entry names;
  - there is no sweep of unnamed layers;
  - the disk guard has no step for landed publications;
  - there is no per-artifact export record to reclaim.

  A forgetting with no caller would be dead code. The peer-first reads of roots and documents, and interests that name
  their artifact, move there too: the broker does not know the artifact a read is for.
- Tests: `held.test.rs`, `remote.test.rs` (a fetched closure's entry learned again after a restart), `inventory.test.rs`,
  `provider.test.rs`, `view.test.rs`, `discovery.test.rs`.
- On the Lima VM with real Firecracker, `r2.discovery.peer` and `r2.startup.distributed` pass. Each node holding a
  publication root states it with its artifact's binding, whose manifest is one the node states as held; the nodes with no
  root state none. Every node states its chain documents (1 to 4). A first run showed a root written 8 s before the
  process stopped going unstated under a 10 s look, so the roots are now looked for every second.
- Readings, in `docs/decisions/open-questions-node.md` ("Peer discovery's inventory, interests and held manifests").

## References

- `docs/node/remote-process.md` ("Held manifests")
- `docs/artifacts/remote-reads.md` ("Peer discovery")
- `docs/control-plane/facts.md` ("Peer discovery")
- Issue 0042 (the inventory, interests, hints and the held index)
