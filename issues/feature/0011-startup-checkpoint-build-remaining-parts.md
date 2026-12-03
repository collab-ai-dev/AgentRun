---
id: 11
title: "Startup checkpoint build: pmem images, hydration fill, backend shed, recorder, build role, build-node choice"
type: feature
labels: [type/feature, area/node, area/control-plane, priority/p2]
status: open
opened: 2026-12-04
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

- [ ] A build on Firecracker runs free page hinting after the agent's steps; on Cloud Hypervisor it
      waits for the anonymous memory to hold; the checkpoint's memory is measurably smaller.
- [ ] The build's chain carries a recorded order and restores use it.
- [ ] Build sandboxes carry the role `build` and a node restart ends the ones it finds.
- [ ] `hydrate: false` is refused where the design refuses it; pmem images are mapped where the
      VMM supports them.
- [ ] The cell picks the build's node by holdings, then free memory.

## References

- `crates/runtime/node/src/entry/startup.rs` (`StartupBuildSettings`, `shed_request`)
- `crates/control-plane/api/src/create.rs`, `crates/control-plane/api/src/nodes.rs`
- `docs/decisions/open-questions.md`: sections named above
- `docs/control-plane/templates.md`, `docs/node/warm-stock.md`
- Commits `0059461`, `cb86ffa`
