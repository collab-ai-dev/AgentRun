---
id: 49
title: "The held index forgets nothing on deletion, and no read finds a root or a chain document through a peer"
type: feature
labels: [type/feature, area/node, area/remote, priority/p3]
status: closed
opened: 2026-12-07
closed: 2026-12-07
resolution: fixed in 1f39687; the forgetting and the deletion paths move to issue 0051
milestone: M6
---

## Summary

`docs/node/remote-process.md` ("Held manifests") has four deletions name exactly what they deleted: a compaction's
retirement, the sweep of unnamed layers, the eviction of a landed publication and the reclaim of a handoff. The held index
then forgets those objects, and drops an entry left with none. `docs/artifacts/remote-reads.md` ("Peer discovery") has a
read state interests for the digests it reads without a hint, a publication root and a canonical blob document included.
The remote process reloads the hints on an inotify wake. Issue 0047 built what a restart learns again and what a provider
states (roots, chain documents, artifact bindings), and the control plane's hints of them. It could not build these parts,
because what they hang on is not built.

## Current behavior

- No deletion path names what it deleted.
  - The maintenance retirement removes only objects under assigned names, which no held entry names.
  - No sweep of unnamed layers exists.
  - The disk guard has no step for landed publications (`docs/node/disks/roots.md`, "Data kinds").
  - No per-artifact export record exists for a handoff, so nothing reclaims one (`docs/artifacts/publication.md`, "Peer
    exports").
- The held index's step carries `forgotten` and `deleted` (`docs/contracts/schemas/remote-channel.proto`,
  `HeldManifests`), and the remote process applies them. But the control process sends them empty
  (`crates/runtime/node/src/entry/held.rs`).
- A publication root and a chain document are read from the origin alone (`crates/runtime/remote/src/durable.rs`,
  `read_root`, `fetch_document`). A peer reads them only in an explicit import. No interest is ever a root or a document,
  and the node posts every interest with no artifact (`crates/runtime/daemon/src/cell.rs`): its broker does not know the
  artifact a read is for. So no binding excludes a provider for a read of this node.
- The remote process reloads the hints on its records' 2 s tick, not on an inotify wake.

## Proposed solution

1. Build the forgetting in the index: an object deleted for good leaves every entry that names it; an entry left with
   none goes; an entry may be dropped whole. A learn that meets a forgetting not yet told states the index whole, since
   the remote process applies a step's learned entries before its deletions. Call it from each deletion path as that path
   is built, naming only objects no other served store still holds complete.
2. Read a root and a chain document from a hinted holder first, falling back to the origin, and note an interest
   (`publication_root`, `blob_document`) where none is hinted. Carry the artifact a backing or a fill reads for into its
   broker, so its interests name it.
3. Wake the hints' reload on the records' directory.

## Acceptance criteria

- [ ] Each deletion path, once built, forgets exactly what it deleted, and an entry left with no object is dropped.
- [x] A read of a root or a chain document no peer is hinted for states an interest of its kind, and one that is hinted
      reads the holder before the origin.
- [x] An interest names the artifact its read is for, so a provider whose binding differs is not hinted for it.
- [x] The remote process reloads the hints on a wake of their directory.

## Resolution

- `1f39687`.
- **Reads of roots and documents** (`crates/runtime/remote/src/durable.rs`). Where the process reads peers, `ReadRoot`
  and `FetchDocument` (a chain document by its content name) ask a hinted holder first, then the origin. They ask at most
  two holders, each for at most 5 s within the read's deadline. A root is checked against its name and the artifact and
  manifest it must bind, and a document against its digest. A read that finds no holder hinted notes an interest of its
  kind. A root's names the artifact and the tenant of the read (`ReadRoot` now passes its tenant). A document's names
  neither. One read of a key is shared by every reader, as before.
- **Interests' kinds and artifacts.** `remote-reads`' interest carries its kind (manifest, root, document) and the
  artifact, and a broker's settings carry the artifact it reads for. The record the remote process writes names
  `publication_root`, `blob_document` and `artifact_id`. The control process posts them (`crates/runtime/daemon/src/cell.rs`):
  a document's with no tenant and no artifact, a manifest's or a root's only with its tenant.
- **The artifact a read is for.** A served closure's record keeps the checkpoint it is of (`ServedClosure.artifact`, set
  at its fetch), and the backing specs carry it to the broker and to its range reads. A held checkpoint's fill jobs carry
  it too (`HydrationJob.artifact`). A running chain's fill names none, since one chain may stand under several
  checkpoints.
- **The hints' wake** (`crates/runtime/remote/src/wake.rs`). On Linux an inotify watch of the run directory answers a
  write or a rename of the members, policy or hints record, and the reload runs then as well as every 2 s. Elsewhere, or
  where the watch cannot be made, the tick alone reloads them. The descriptor is registered with the runtime through
  `agentrun-uffd-sys`'s safe wrapper, so the remote crate keeps no unsafe code.
- Criterion 1 moves to issue 0051. None of the four deletions exists, and a peer import has no custody to release, so a
  forgetting would have no caller. Issue 0051 builds the forgetting with them.
- Tests: `durable.test.rs` (a root and a document with no holder note their interests), `tests/peer.rs` (a chain
  document read from a hinted holder over mutual TLS when the origin holds none), `wake.test.rs` (on Linux, a named
  record renamed or written in wakes and another file does not), `cell.test.rs` (the kinds posted), and
  `discovery.test.rs`.
- Readings, in `docs/decisions/open-questions-node.md` ("Peer discovery's inventory, interests and held manifests").

## References

- `docs/node/remote-process.md` ("Held manifests")
- `docs/artifacts/remote-reads.md` ("Peer discovery")
- `docs/node/disks/roots.md` ("Data kinds")
- `docs/artifacts/publication.md` ("Peer exports")
- Issue 0047
