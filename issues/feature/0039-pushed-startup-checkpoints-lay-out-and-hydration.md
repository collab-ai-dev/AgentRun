---
id: 39
title: "Pushed startup checkpoints are neither laid out nor hydrated: no node but the builder holds a pushed chain whole"
type: feature
labels: [type/feature, area/node, area/remote, priority/p2]
status: open
opened: 2026-12-06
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

## Acceptance criteria

- [ ] A node lays out the startup checkpoints of its class a push names, and declines the others with a reason.
- [ ] A held checkpoint's jobs follow its template's level; at `full` the hydration store holds the whole memory chain.
- [ ] On a node that did not build it, a `full` push of a template that asks `flat_memory` ends in a flat image of its
      startup chain that a restore maps (real backend).

## References

- `docs/node/remote-process.md` ("Pushed templates", "Pushed startup checkpoints"), `docs/node/memory/layers.md`
- `crates/runtime/node-api/src/targets.rs`, `crates/runtime/node/src/entry/flat_build.rs` (`build_one`, `held_whole`)
- `crates/runtime/remote/src/fill.rs`, `crates/runtime/node/src/subsystems/remote.rs` (`fill`)
- Issue 0026 (the flat memory image build)
