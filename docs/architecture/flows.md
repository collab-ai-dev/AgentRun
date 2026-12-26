# Flows

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The main flows end to end, as one table of steps each, with the page that owns each step |
| Owner area | architecture |
| Depends on | [lifecycle/README.md](../lifecycle/README.md), [control-plane/scheduling.md](../control-plane/scheduling.md) |

## Create

| Step | Where | Page |
|---|---|---|
| Authenticate, rate-limit, validate, resolve the source from the catalog | API server | [contracts/api/sandboxes.md](../contracts/api/sandboxes.md#create) |
| Try a take of warm stock | API server → node | [control-plane/templates.md](../control-plane/templates.md#the-take-first-create-path) |
| Acquire approximate quota; queue; fair admission; rank a sample; Direct or Queued | API server | [control-plane/scheduling.md](../control-plane/scheduling.md) |
| Admit against the ledger and the host's memory; plan the start | Node | [node/admission-and-capacity.md](../node/admission-and-capacity.md) |
| Slot, VMM, backings, boot or restore, readiness | Node | [lifecycle/create.md](../lifecycle/create.md) |
| Answer `201`; the roster carries the sandbox to every replica's directory | Node → API server | [control-plane/facts.md](../control-plane/facts.md#the-roster-and-the-directory) |

**No step writes the control store.**

## Restore of a published checkpoint on another node

Root from a peer or the origin (it carries what the cold start reads first) → the closure laid out → memory and disk served or decoded → VMM restore → seed → ready
([artifacts/remote-reads.md](../artifacts/remote-reads.md#a-restores-files), [node/memory/layers.md](../node/memory/layers.md)).

## Pause and archive

Hook → close the admission → capture → seal (one transaction) → answer `200` (local) → release behind the answer; for an archive, publish (encode, send, ready) and commit the
anchor `Archived` in one store transaction ([lifecycle/pause-resume.md](../lifecycle/pause-resume.md), [lifecycle/archive.md](../lifecycle/archive.md)).

## Archived resume

One conditional anchor write (tenancy t → t + 1, pending) → place the restore → the target restores under its lease → confirm (waited for 250 ms at most) → `200`
([lifecycle/archive.md](../lifecycle/archive.md)).

## Migration

Target hold of room → rounds → stop and hold before commit → the target imports from the source as a peer → commit → the source releases
([lifecycle/migration.md](../lifecycle/migration.md)).

## Publication and collection

Encode (selected result) → send (new physical copies, root last) → ready (one transaction, copies bound) … later: release → condemn → deliver to every node → decide →
fenced delete → purge ([artifacts/publication.md](../artifacts/publication.md), [artifacts/collection.md](../artifacts/collection.md)).
