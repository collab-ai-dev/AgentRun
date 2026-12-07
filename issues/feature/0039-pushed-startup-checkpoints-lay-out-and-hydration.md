---
id: 39
title: "Pushed startup checkpoints are neither laid out nor hydrated: no node but the builder holds a pushed chain whole"
type: feature
labels: [type/feature, area/node, area/remote, priority/p2]
status: closed
opened: 2026-12-06
closed: 2026-12-06
milestone: M7
---

## Summary

`docs/node/remote-process.md` ("Pushed templates", "Pushed startup checkpoints") has a node lay out the startup checkpoints the
control plane pushes to it and run a hydration pass whose jobs follow the template's level (`full`: the head job and the
whole memory chain from generation 0). None of it is built. A push only names the chains the flat memory build wants
(`crates/runtime/node-api/src/targets.rs`, `flat_memory_chains`), and the build decodes a chain only once its objects are held
whole. So on any node but the one that built the checkpoint, a `full` push, a template's `flat_memory` and a restored chain
never become a flat image.

## Motivation

The `full` level and `flat_memory` exist so that the nodes a template runs on map its startup image with no serving process
and read its recorded first reads ahead. Today only the build's node does, through the link of its own image.

## Current behavior

- The distribution owner, the lay-out of pushed checkpoints (*wanted*, *laying*, *held*, *ready*, *declined*) and the
  hydration pass and its jobs (`memory-head-<chain>`, the whole chain, hot ranges under `hydration.hot_cap_bytes`) have no code.
- The node never orders a fill (`RemoteChannel::fill` has no caller); the remote process's fill and hydration store exist.
- Only the warm-up run holds a pushed template's root, images and tools; nothing holds its startup checkpoints.
- Observed on the Lima VM (real Firecracker, two nodes): after the published startup checkpoint was restored on the node that
  did not build it, over a memory device that played the recorded order back, the chain stayed wanted and no flat image was
  built in 120 s; the device had fetched only the pages read.

## Proposed solution

Build the distribution owner, the lay-out and the hydration pass as the design has them, starting with the `full` level's
memory jobs, so that the flat memory build finds a pushed chain held whole in the hydration store.

## Resolution

- **Lay-out** (`crates/runtime/node-api/src/startups.rs`): each accepted push keeps the startup checkpoints of the node's class
  (it presents their CPU template, and its restore format reads theirs), *wanted*, *laying*, *held* or *declined* with a reason
  (no class, an agent wire it does not restore, no durable origin, an origin it does not read, a memory or disk chain without its
  plane); one of another class is ignored. A thread lays them out one at a time, the earliest due first: a checkpoint the node
  built is held at once; otherwise the resolver reads its root as a restore would, with no grant, and the engine writes its memory
  chain's document and names each object with the copy the root grants. A failure or a panic is due again 30 s later.
- **Hydration** (`crates/runtime/node/src/entry/hydration.rs`, the `engine-hydration` loop): each pass derives the held
  checkpoints' memory jobs (`memory-head-<chain>` at every level; `memory-<chain>`, the whole chain, at `full`), none for a chain
  decoded here, and fills the objects the node's stores lack through the remote process, at most eight at a time, one per chain,
  none while the hydration store's disk is pressed, a job whose fill did not finish waiting 30 s.
- **Decode** (`crates/runtime/node/src/entry/flat_build.rs`): the build waits for the objects a decode reads, not the VMM state,
  which no job fills.
- **Restore** (`crates/runtime/node/src/entry/create.rs`, `subsystems/local.rs`): a published closure's served memory chain is
  its checkpoint's chain, so its restore maps an image decoded here and opens no memory device.
- Readings recorded in `docs/decisions/open-questions-node.md` ("Found while laying out pushed startup checkpoints on real
  Firecracker"). What the pass does not derive yet is issue 0040.

Measured on the Lima VM (real Firecracker, two nodes, `r2.startup.distributed`, 2026-12-06): on the node that did not build the
checkpoint the lay-out took 2 ms; the head job filled 3 objects (36,512 bytes) in 2 ms, and the whole job then only the data
object (14.1 MB) in 39 ms; the image was decoded a second later; with the builder drained, the startup restore there mapped it and
asked 69 runs (25.4 MB) ahead.

## Acceptance criteria

- [x] A node lays out the startup checkpoints of its class a push names, and declines the others with a reason
      (`startups::tests`; a checkpoint of another class is ignored, as the design has it).
- [x] A held checkpoint's jobs follow its template's level; at `full` the hydration store holds the whole memory chain
      (`hydration::tests`; the memory jobs: the disk and hot jobs are issue 0040).
- [x] On a node that did not build it, a `full` push of a template that asks `flat_memory` ends in a flat image of its
      startup chain that a restore maps (real backend: `r2.startup.distributed` on Firecracker, 2026-12-06).

## References

- `docs/node/remote-process.md` ("Pushed templates", "Pushed startup checkpoints"), `docs/node/memory/layers.md`
- `crates/runtime/node-api/src/targets.rs`, `crates/runtime/node/src/entry/flat_build.rs` (`build_one`, `held_whole`)
- `crates/runtime/remote/src/fill.rs`, `crates/runtime/node/src/subsystems/remote.rs` (`fill`)
- Issue 0026 (the flat memory image build)
- Issue 0040 (what the hydration pass does not derive yet)
