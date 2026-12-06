---
id: 11
title: "Startup checkpoint build: pmem images, hydration fill, backend shed, recorder, build role, build-node choice"
type: feature
labels: [type/feature, area/node, area/control-plane, priority/p2]
status: closed
opened: 2026-12-04
closed: 2026-12-06
resolution: fixed in 1d66706
milestone: M7
---

## Summary

The node builds a registered template's startup checkpoint (boot, the agent's reclaim steps, stop,
seal), but several parts the design names are not built, and the cell picks the build's node with
less information than the design assumes.

## Motivation

The startup checkpoint is what most creates restore from. Its memory size (shed), its restore
order (recorder) and where it is built (near the template's bytes) set the create latency and the
cell's network and disk load for every sandbox of the version.

## Current behavior

Node (`crates/runtime/node/src/entry/startup.rs`; `docs/decisions/open-questions.md`, "The parts of
a startup build the node does not run yet"):

- **Images as pmem.** The build boots with the images as read-only drives. Mapping them (or the
  devices that serve them) as pmem, the hydration fill before a build on a VMM that maps no served
  device, `build_fill_stall_secs`, and the refusal of `hydrate: false` are not written; `hydrate`
  is accepted and changes nothing.
- **The backend's shed.** After the agent's steps, the design has the backend shed free pages
  (Firecracker's free page hinting run, Cloud Hypervisor's wait for its anonymous memory to hold).
  The driver has no such call; the build runs the agent's steps (`shed_request`) and the stop only.
- **The recorder.** The build's memory is an Image the VMM writes and is encoded later by the
  publication, so no recorder runs and the chain has no recorded order.
- **The role `build`.** Rows carry no role; a build sandbox is bounded by a kill at the build's
  budget plus 300 s, and the inventory does not end build sandboxes before the node serves.

Cell (`crates/control-plane/api/src/create.rs`; same page, "The cell's side of startup
checkpoints"): the API server's node table knows restore format, CPU templates and sold memory, not
free memory, holdings of the template's bytes, runtime or origins. It picks the node that sells the
most memory among those with room; "nearest the template's bytes, then most free memory" waits for
the table to carry the placement view's facts.

## Proposed solution

Build the four node parts in this order: backend shed (a small change that shrinks every
checkpoint the build seals), recorder, role `build` with inventory cleanup, pmem images with the hydration fill. On the
cell, choose the build node from the placement view (free memory, holdings) rather than the node
table.

## Alternatives considered

- Keep the approximate node choice: correct but moves the template's bytes to a node that may not
  hold them.

## Acceptance criteria

- [x] A build on Firecracker runs free page hinting after the agent's steps; on Cloud Hypervisor it
      waits for the anonymous memory to hold; the checkpoint's memory is measurably smaller
      (measured on Firecracker; Cloud Hypervisor's run waits for issue 0017).
- [x] The build's chain carries a recorded order and restores use it.
- [x] Build sandboxes carry the role `build` and a node restart ends the ones it finds.
- [x] `hydrate: false` is refused where the design refuses it; pmem images are mapped where the
      VMM supports them (issue 0035; the refusing case, a VMM that maps no served device over
      images not decoded, is one no build of this node reaches, since its pull decodes every image).
- [x] The cell picks the build's node by holdings, then free memory.

## Progress

Built and unit-tested on macOS (2026-12-05); the readings are in `docs/decisions/open-questions-node.md`.

- **Backend shed (partly met).** The driver has a `shed` call. Firecracker runs one free page hinting
  run (start with `acknowledge_on_stop`, status every 5 ms until done, stop past the bound);
  Cloud Hypervisor waits for the leaf's anonymous memory to hold within 2 MiB for 5 s (the
  `memory.stat` read is Linux-only); the simulated backend records it. The build sheds after the
  agent's steps where the plan names steps, within `hinting_bound_ms`; a shed that ends short is
  logged and the build captures anyway, one in doubt fails the build.
- **Shed measured (2026-12-06, met on Firecracker).** `r1.startup.shed` builds the template's
  startup checkpoint (512 MiB) on two nodes after the guest wrote 64 MiB to its disk; one node names
  the steps `drop_caches` and `compact_memory`, the other none. On real Firecracker (Lima VM):
  `the backend shed the build's free pages took_ms=208`, and the checkpoint's memory holds 13,099
  pages of data (51 MiB) against 27,946 (109 MiB) without the steps; the scenario passes. Both
  memory files still allocate about 120 MB on disk: a booted guest's capture takes its written
  pages from KVM's dirty log, which still lists the pages the shed gave back, so the VMM wrote them
  as zeros. Since issue 0036 the VMM leaves them holes: the shed build's base allocates 53 MiB. Cloud Hypervisor's wait is unit-tested only; it is not qualified on this
  host (issue 0017).
- **Role `build` (met).** Rows carry `role`; both kinds of build set it; the inventory ends every
  `build` row before the node serves and drops it.
- **`hydrate: false` (partly met).** The refusal is written over the node's facts (pmem layout,
  every image decoded, served-device pmem) and checked before a registered build starts. This node
  lays images out as drives and decodes every image at its pull, so nothing is refused today.
  Open: pmem images, the hydration fill before a build and `build_fill_stall_secs`, since the node
  has no pmem layout for an overlay root's images.
- **Cell's node choice (met).** The API server ranks the nodes of a class the version may take by
  the placement view's facts: placeable, reading the origin, with the build's memory free; nearest
  the template's bytes, then the most free memory. With no facts, the table rule stays.
- **Pmem images (2026-12-06, partly met).** A template's VM attaches its decoded images as read-only
  pmem devices mounted with DAX where the node decided `lower_dax`, and the build boots them that
  way (issue 0035). The proof that decides it now runs a guest from a read-only DAX pmem device;
  the nested Lima VM fails it, so pmem is off there. Open: the hydration fill before a build and
  `build_fill_stall_secs`, which no build of this node reaches (every image is decoded first).
- **Recorder (2026-12-06, built).** The pieces, bottom up:
  - The memory device's read record (`crates/runtime/pager/src/reads.rs`): lock-free slots of
    `(first page, count)`, normalized to first-read order, each page once, at most 16,384 runs. The
    founder of a whole device records its reads; `FlushMemory` publishes `pager.reads` for the
    founder only (`crates/runtime/remote/src/driver/shared.rs`).
  - Playback (`crates/runtime/remote/src/driver/playback.rs`): the spec's plan over the chain (the
    recorded order, the newest generation's data, or the first where it holds runs, cut at the
    budget); a recorder's and a replacement's devices play nothing back. The prefault reads the
    plan through the block device, buffered 1 MiB reads, at most 8 per device under half its tags
    and 32 per node, logging which order it played back.
  - The recorder (`crates/runtime/node/src/entry/recorder.rs`): after the capture, the node encodes
    the image into a seed chain in its publication store, restores the checkpoint over that chain's
    device as a role-`build` sandbox under the build's network with no playback, reads the record
    every 250 ms until it settles (growth of at most 1/64 over 2 s, or 30 s), and writes the runs as
    the prefetch list of a chain document of their own (`with_prefetch`). The publication takes that
    chain as the checkpoint's sealed chain, named on the publication row.
  - Three defects kept every prepare through the cell from finishing, none of them the recorder's:
    the API server sent the build's workload with no memory backend, which the store's schema
    refused (`400 invalid_request`); the node's sealed descriptor named the capture's own operation,
    so the store refused the seal (`409 lifecycle_conflict`) and the operation waited forever; and a
    `local_only` create named no memory backend, which the node's schema refused. The schema now
    lets a workload name none (`specs/openapi/internal.yaml`).
  - `r2.startup.recorded` prepares the template's startup checkpoint through the cell and creates
    from it. On real Firecracker (Lima VM) the recorder settled at 249 to 273 runs of about 5,700
    to 6,100 pages (22 to 24 MiB) in 4.6 to 18 s, and the published chain names that order. The
    build's node is then drained, so the create restores the published checkpoint on the other
    node, which pulls the template first (issue 0037), over a memory device whose prefault played
    the recorded order back: 269 reads, 24.8 MB in 244 ms. The scenario passes in 37 s.

## References

- `crates/runtime/node/src/entry/startup.rs` (`StartupBuildSettings`, `shed_request`)
- `crates/control-plane/api/src/create.rs`, `crates/control-plane/api/src/nodes.rs`
- `docs/decisions/open-questions.md`: sections named above
- `docs/control-plane/templates.md`, `docs/node/warm-stock.md`
- Commits `0059461`, `cb86ffa`
