---
id: 51
title: "No deletion path reclaims what a node holds for its peers: imports, unnamed layers and landed publications stay, and the held index forgets nothing"
type: feature
labels: [type/feature, area/node, area/remote, priority/p2]
status: closed
opened: 2026-12-07
closed: 2026-12-07
resolution: fixed in 1bcf801, 9c8db14 and d701840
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

- [x] The held index forgets deleted objects and dropped entries, and a step never learns what it also deletes.
- [x] An import is journaled in custody, reconciled by the sweep and released with its settlement; a release removes what
      the import alone linked and forgets it.
- [x] Retirement and the sweep of unnamed layers delete content-named objects no owner names, and forget them.
- [x] The disk guard evicts landed publications after laid-out closures, and forgets what it deleted.
- [x] A handoff's export record is reclaimed by a release, a rollback or the sweep, taking only objects nothing else names.

## Resolution

- `1bcf801`: the forgetting and import custody.
  - **Forgetting** (`crates/runtime/node/src/entry/held.rs`). An object deleted for good leaves every entry that names
    it, and an entry left with none goes. A learn of an object whose deletion is not yet told states the index whole.
  - **Custody** (`crates/runtime/node/src/entry/custody.rs`). A peer import is journaled `importing`, then `held` with its
    checkpoint. Each lifecycle sweep reconciles it: adopted once its checkpoint has an artifact row, else deleted after
    600 s; a stale import is cancelled. A release journals its settlement, then takes what the import alone linked.
- `9c8db14`: the owners, retirement, the export record and the eviction of landed publications.
  - **Owners** (`crates/runtime/node/src/entry/owners.rs`). One list, as paths under the store, serves every reclaim of
    the publication store and the release of an import's custody. It names:
    - publication records' copies and kept roots;
    - rootfs heads;
    - the served closures of artifact rows;
    - imports in custody and imports' kept entries.

    A gathering waits while a publication owes work or a maintenance job runs, and stops at a served closure that does
    not read.
  - **Activity lock** (`PublicationStore::encoding`, `reclaiming`). It is `.disk-activity.lock`, taken shared by every
    disk encoder and exclusive by every reclaim, neither waiting. An encode meeting a reclaim fails retryably; a round
    meeting one leaves its root unencoded.
  - **Retirement** (`crates/runtime/node/src/entry/maintenance.rs`). It runs in the maintenance pass and each lifecycle
    sweep. It deletes candidates no owner names, content-named ones included, and forgets them. First, each encode cache
    entry older than an hour records its object as a candidate and goes.
  - **Export record.** A `held` outcome carries every copy its root binds (`PublicationOutcome::Held.objects`), so the
    job row names what the export holds. Three paths reclaim it:
    - the artifact's release, which now refuses only a publication that still owes work;
    - the handoff's rollback;
    - the sweep of exports whose artifact has no row.
  - **Landed publications.** The disk guard evicts `ready` jobs at the origin after laid-out closures, the one that ended
    first going first (`DiskGuardReport.landed_evicted`). An ended job's files are reclaimed from half of its retention
    on, before history retention drops its row.
  - **Reclaimed records.** A reclaimed record's manifest leaves the held index whole (the step's `forgotten`), and the
    record is not learned again.
- Readings recorded in `docs/decisions/open-questions-node.md`:
  - "The owners of the publication store".
  - "Reclaiming the publication store".
  - "Forgetting", now revised.
- `docs/contracts/node-channels.md` gives the `held` outcome its `objects`.
- `d701840`: a held publication's status names no copies.
  - Its record keeps them as the export record, but a handoff's commit binds a status's copies at an origin, which a held
    root has none of. The cell refused the commit, so migrations, evacuations and exports never committed: acceptance
    scenarios `r3.migration.running`, `r3.migration.paused`, `r3.evacuation`, `v18.unknown-transfer-commit` and
    `further.16-closure-export-import`.

## References

- `docs/node/remote-process.md` ("Held manifests", "Explicit peer imports")
- `docs/artifacts/collection.md` ("Node-side collection")
- `docs/artifacts/publication.md` ("Peer exports")
- `docs/node/disks/roots.md` ("Data kinds")
- `docs/node/store.md` (`custody`, `custody_checkpoints`)
- Issues 0047, 0049
