---
id: 51
title: "No deletion path reclaims what a node holds for its peers: imports, unnamed layers and landed publications stay, and the held index forgets nothing"
type: feature
labels: [type/feature, area/node, area/remote, priority/p2]
status: open
opened: 2026-12-07
milestone: M6
---

## Summary

`docs/node/remote-process.md` ("Held manifests") has four deletions name exactly what they deleted: a compaction's
retirement, the sweep of unnamed layers, the eviction of a landed publication and the reclaim of a handoff. The held index
then forgets those objects, and drops an entry left with none. None of the four exists, so nothing the node holds for its
peers is ever reclaimed and the index only grows. Split from issue 0049, which built the reads of roots and chain
documents through peers, the interests' kinds and artifacts, and the hints' wake.

## Current behavior

- **Imports.** A peer import (`crates/runtime/node/src/entry/remote.rs`, `import_from_peer`) links its objects, root and
  chain documents into the publication store and keeps its held entry under `published/held/`. No custody row is
  journaled (`docs/node/remote-process.md`, "Explicit peer imports"; the node store has the `custody` and
  `custody_checkpoints` tables, which no code writes), the lifecycle sweep reconciles nothing, and nothing ever removes
  the attempt directory, the linked files or the entry.
- **Retirement.** The maintenance retirement (`crates/runtime/node/src/entry/maintenance.rs`) removes only objects under
  assigned names, whose owners it reads from the rootfs heads alone. A content-named candidate is kept, because the node
  does not gather the owner list `docs/artifacts/collection.md` ("Node-side collection") names.
- **Unnamed layers.** No sweep records the encode caches' objects as candidates or deletes those no owner names; no
  `.disk-activity.lock` orders encoders and reclamation.
- **Landed publications.** The disk guard has no step for a publication the origin holds (`docs/node/disks/roots.md`,
  "Data kinds").
- **Handoff exports.** No per-artifact record names what an export links (`docs/artifacts/publication.md`, "Peer
  exports"), so no release, rollback or sweep reclaims one.
- **The held index.** The control process sends `forgotten` and `deleted` empty (`crates/runtime/node/src/entry/held.rs`).

## Proposed solution

1. The held index's forgetting: an object deleted for good leaves every entry that names it; an entry left with none
   goes; an entry may be dropped whole. A learn that meets a forgetting not yet told states the index whole, since the
   remote process applies a step's learned entries before its deletions.
2. Import custody: journal a row `importing` before the import and `held` with its checkpoint after; reconcile it at each
   lifecycle sweep as the design says; on release journal the settlement, then remove the attempt, the files the import
   alone linked and its entry, and forget what went.
3. The owner list, shared with what the node claims to a collector; with it, retirement and the sweep of unnamed layers
   delete content-named candidates no owner names, under the activity lock.
4. The guard's eviction of landed publications, and the per-artifact export record with its reclaim.

Each deletion forgets exactly what it deleted, and only objects no other served store still holds complete.

## Acceptance criteria

- [ ] The held index forgets deleted objects and dropped entries, and a step never learns what it also deletes.
- [ ] An import is journaled in custody, reconciled by the sweep and released with its settlement; a release removes what
      the import alone linked and forgets it.
- [ ] Retirement and the sweep of unnamed layers delete content-named objects no owner names, and forget them.
- [ ] The disk guard evicts landed publications after laid-out closures, and forgets what it deleted.
- [ ] A handoff's export record is reclaimed by a release, a rollback or the sweep, taking only objects nothing else names.

## References

- `docs/node/remote-process.md` ("Held manifests", "Explicit peer imports")
- `docs/artifacts/collection.md` ("Node-side collection")
- `docs/artifacts/publication.md` ("Peer exports")
- `docs/node/disks/roots.md` ("Data kinds")
- `docs/node/store.md` (`custody`, `custody_checkpoints`)
- Issues 0047, 0049
