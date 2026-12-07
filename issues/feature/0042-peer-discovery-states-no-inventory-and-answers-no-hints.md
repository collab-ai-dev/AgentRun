---
id: 42
title: "Peer discovery states no provider inventory and answers no hints: a read finds peers only by seeds"
type: feature
labels: [type/feature, area/node, area/remote, area/control-plane, priority/p3]
status: closed
opened: 2026-12-06
closed: 2026-12-06
resolution: fixed in e72be69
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

## Resolution

- `e72be69`:
  - **The remote process:**
    - writes its provider inventory and its interests as node-local records;
    - reads hydration and hot fills through a broker per manifest, for the job's tenant, so a fill reads hinted peers
      and its first unhinted read of a manifest is an interest;
    - passes `remote_read.background_peer_first` to every fill's and backing's broker.
  - **The control process:**
    - learns, keeps and tells the held manifests from the keepers' pass;
    - states the inventory in its facts;
    - posts the interests and writes the hints it is answered.
  - **The API server:**
    - its scheduler stream also reads the `range_provider` section;
    - the placement view indexes the inventories;
    - `ranges:discover` answers each interest with hints.
- Real backend (Firecracker on the Lima VM, 2026-12-06): `r2.discovery.peer` passes, and the neighbouring scenarios
  `r2.startup.hot`, `r2.startup.distributed`, `r2.hydration.running`, `r2.cell-lifecycle.boot` and
  `r2.cell-lifecycle.snapshot` still pass. Verify passes with 7,364 tests.
- What stays open moved to issue 0047:
  - forgetting what a deletion names;
  - learning laid-out closures and handoff imports again at start;
  - the inventory's chain documents, roots and artifact bindings.

## Acceptance criteria

- [x] A laid-out or published checkpoint, a registered template and an exported or imported handoff are learned as
      held manifests, and the remote process's inventory names them.
      - Unit tests: `publish::tests::a_job_encodes_then_sends_and_waits_for_its_readiness` (learned at `sent`, and
        again after a restart), `remote::tests::a_checkpoint_not_held_is_fetched_then_restored`,
        `register::tests::a_registered_template_boots_and_a_second_registration_is_idempotent`, `held::tests` (the
        whole index, then steps; a gap or a failure states it whole), the daemon's `keepers` tests and the remote's
        `inventory::tests`.
      - Real backend: the builder's inventory named the published startup checkpoint's manifest and the template's
        root.
      - The handoff import learns the objects it installs; no real scenario exercises it.
- [x] A node's posted interest is answered with hints naming a peer whose inventory holds the digest, and a read
      without a seed reads that peer before the origin.
      - Unit tests: `discovery::tests` of the API, `view::tests` of placement, the daemon's `cell::tests`,
        `facts::provider::tests` and `fill::tests::a_fill_s_first_read_of_a_manifest_no_peer_holds_is_an_interest`.
      - Real backend, `r2.discovery.peer` with `remote_read.background_peer_first`:
        - the reader's hot fill read the origin and posted the manifest;
        - the cell hinted the builder;
        - the reader's full memory fill (14.1 MB) then read the builder, with no seed.
      - A fill is a background read: with the key off it leads with the origin, as the design orders.

## References

- `docs/artifacts/remote-reads.md` ("Peer discovery"), `docs/node/remote-process.md` ("Held manifests"),
  `docs/control-plane/facts.md` ("Peer discovery")
- Issue 0040 (the hydration pass, whose held manifests moved here)
