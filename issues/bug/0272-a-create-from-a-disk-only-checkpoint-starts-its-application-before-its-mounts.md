---
id: 272
title: "A create from a disk-only checkpoint starts its application before its mounts"
type: bug
labels: [type/bug, area/node, priority/p2]
status: closed
opened: 2026-12-27
milestone: none
closed: 2026-12-27
resolution: "fixed: a create over a checkpoint of the disks alone applies its boot record after the mounts, and launches the application once, last"
---

## Summary

A checkpoint of the disks alone is booted, and the boot launches the application of its boot record. A resume on the same node gives the guest its live mounts, scratch disks and toolkit mounts before that. A create or a restore on another node from such a checkpoint binds them after the boot: its application may start before its volumes are there.

## Expected behavior

Every boot over a checkpoint's disks launches the application last, once the guest has its mounts and its network is served.

## Acceptance criteria

- [x] A create from a checkpoint of the disks alone, with a live mount and a toolkit mount, launches its application after both are mounted.
- [x] A create whose guest cannot mount launches no application.

## References

- `crates/runtime/node/src/entry/create.rs`: the caller of `cold_boot_vm`, whose mounts follow in `bind_start`.
- `crates/runtime/node/src/entry/resume_mounts.rs`: the order a resume keeps.
