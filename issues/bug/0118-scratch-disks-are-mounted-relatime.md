---
id: 118
title: "Scratch disks are mounted relatime, not as the guest's access-time argument says"
type: bug
labels: [type/bug, area/vmm, area/guest, priority/p3]
status: closed
opened: 2026-12-11
milestone: M8
closed: 2026-12-11
resolution: "fixed in 50f01ae"
---

## Summary

The Linux agent mounts a scratch disk with `nodev,nosuid` only, so the kernel's default `relatime` applies, while the guest's root, under the same `agentrun_disk_atime=noatime`, is mounted `noatime`. Every scratch disk on Firecracker is affected (Cloud Hypervisor takes none).

## Environment

Branch `feat/kvm`. Found by code reading; the platform does not matter.

## Steps to reproduce

None recorded: the gap was found by reading the code against the design; no run reproduces it alone.

## Expected behavior

What the design describes, as the summary states it.

## Actual behavior

Scratch disks are mounted relatime, not as the guest's access-time argument says.

## Logs and evidence

None: the evidence is the code path the summary names.

## Analysis

Inferred from code reading; marked as a hypothesis until a run confirms it. Resolved: fixed in 50f01ae.

## Proposed next steps

None: fixed in 50f01ae.

## Acceptance criteria

- [x] Fixed in 50f01ae.

## References

- Found during the node disk, capture and memory work.
- Fix: `50f01ae`.
