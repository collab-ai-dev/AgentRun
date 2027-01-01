---
id: 257
title: "A template of the node's own file boots over decoded images only, never on a served root"
type: feature
labels: [type/feature, area/node, area/remote, priority/p2]
status: open
opened: 2026-12-24
milestone: none
---

## Summary

A template that the node's own file declares starts as a delta over a decoded image, so a standalone node never opens a root backing for a boot. The node refuses `remote_block.serve_held_images = true`. The drills of the served root run on registered templates only.

## Current behavior

- The first boot of a registered template that the node does not hold stands on served devices: the disk's chain under its writer, and each image that is not decoded here (`lay_out_served_boot`, `crates/runtime/node/src/subsystems/local.rs`).
- A template that the node holds boots over its files.
- The remote process reads the hydration and publication stores, peers and the durable origin. The objects of a declared template are in none of them.

## Proposed solution

The remote process reads a declared template's objects where they lie, as an origin that is complete on the node. The record of a template held whole keeps its chains and their objects, as the record of a template held at its head does. Both then let `serve_held_images` be taken.

## Acceptance criteria

- [ ] The three root steps of `scripts/cloudhv-acceptance.sh --served-root` and the boot of `scripts/capture-trim-acceptance.sh --served` run.
- [ ] The rows of `scripts/unported-steps.tsv` that name this issue are removed in the same change.

## References

- `scripts/unported-steps.tsv` and the `acc_unported` calls of the steps, which say what each lacks.
