---
id: 291
title: "A template version with its source's memory stops the guest twice, minutes apart"
type: feature
labels: [type/feature, area/node, area/control-plane, priority/p3]
status: open
opened: 2026-12-31
milestone: none
---

## Summary

A publication "with the running state" publishes the files first and then takes a checkpoint of the same sandbox.

## Motivation

The guest stops twice. The version's layers hold the files of the first moment and its checkpoint those of the second. The layer of the first is built and sent although a start of the version restores the checkpoint, whose disk is its own.

## Current behavior

`crates/runtime/node-api/src/publish.rs` calls `publish_template` and then `snapshot_named`.

## Proposed solution

One stop: the state of the VM, its memory and the seals of its disks. The version names the source's layers as they are and its writable disk as the source's chain with the sealed layers on it. The version records that it has no disk to boot from.

## Alternatives considered

Keep both: a version that boots and restores needs the frozen files too. Then the second product should come from the same cut.

## Acceptance criteria

- [ ] One stop in the guest's clock, and no layer built.
- [ ] A process that writes a counter to a file and to memory finds equal values after a start from the version.

## References

- `crates/runtime/node/src/entry/publish_template.rs`
- Related: issue 0290
