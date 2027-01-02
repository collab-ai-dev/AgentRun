---
id: 291
title: "A template version with its source's memory stops the guest twice, minutes apart"
type: feature
labels: [type/feature, area/node, area/control-plane, priority/p3]
status: closed
opened: 2026-12-31
closed: 2027-01-01
milestone: none
resolution: "fixed in fdc7d278"
---

## Summary

A publication "with the running state" publishes the files first and then takes a checkpoint of the same sandbox.

## Motivation

The guest stopped twice. The version's layers held the files of the first moment and its checkpoint those of the second. The layer of the first was built and sent although a start of the version restores the checkpoint, whose disk is its own.

## Current behavior

Fixed in fdc7d278: such a version names the images and the writable disk that its source runs over, under the copies that the origin has. Nothing is cut, encoded, built or uploaded, and the one stop is the capture, which takes the memory and the disks together. A test with a fake guest covers it. The scenario `further.36-version-with-its-memory` has a guest's process count in memory and on its disk while the version is published, and compares the two in the source and in a start from the version. It passed on Firecracker. Cloud Hypervisor refuses the publication of a guest that runs on, by design.

## Proposed solution

One stop: the state of the VM, its memory and the seals of its disks. The version names the source's layers as they are and its writable disk as the source's chain with the sealed layers on it. The version records that it has no disk to boot from.

## Alternatives considered

Keep both: a version that boots and restores needs the frozen files too. Then the second product should come from the same cut.

## Acceptance criteria

- [x] One stop in the guest's clock, and no layer built.
- [x] A process that writes a counter to a file and to memory finds equal values after a start from the version.

## References

- `crates/runtime/node/src/entry/publish_template.rs`
- Related: issue 0290
