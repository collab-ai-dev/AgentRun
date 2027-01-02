---
id: 257
title: "A template of the node's own file boots over decoded images only, never on a served root"
type: feature
labels: [type/feature, area/node, area/remote, priority/p2]
status: closed
opened: 2026-12-24
closed: 2027-01-01
milestone: none
resolution: "On 2027-01-01 both ran on the x86_64 test host: `scripts/cloudhv-acceptance.sh --served-root` passed with its three root steps (124 steps, none failed), and the boot of `scripts/capture-trim-acceptance.sh --served` stood on one served device."
---

## Summary

A template that the node's own file declares starts as a delta over a decoded image, so a standalone node never opens a root backing for a boot. The node refuses `remote_block.serve_held_images = true`. The drills of the served root run on registered templates only.

## Current behavior

- The first boot of a registered template that the node does not hold stands on served devices: the disk's chain under its writer, and each image that is not decoded here (`lay_out_served_boot`, `crates/runtime/node/src/subsystems/local.rs`).
- A template that the node holds boots so too where `remote_block.serve_held_images` is set. Its record names its chains (`TemplateRecord.chains`), which a pull and a registration write. Where no device opens, the boot uses the files.
- The remote process reads the objects of a template that the node file declares beside its manifest (`Composition.template_dirs`).
- On a node with a durable origin such a template boots from its files: the origin has none of its layers, which a disk over the device would name.
- A startup build boots from the template's files. `remote_block.serve_overlay_startup_builds = true` is refused.

## Proposed solution

Run the two drills on a host with KVM.

## Acceptance criteria

- [x] The three root steps of `scripts/cloudhv-acceptance.sh --served-root` and the boot of `scripts/capture-trim-acceptance.sh --served` run.
- [x] The rows of `scripts/unported-steps.tsv` that name this issue are removed in the same change.

## References

- `docs/node/disks/roots.md`, section "A boot over served devices"
