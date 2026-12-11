---
id: 120
title: "Firecracker restores and boot resumes never mount a fresh scratch disk: the driver describes no restored VM"
type: bug
labels: [type/bug, area/vmm, area/publication, area/node, priority/p2]
status: closed
opened: 2026-12-11
milestone: M8
closed: 2026-12-11
resolution: "fixed in cf52600"
---

## Summary

On Firecracker, a run that starts from a capture that dropped its scratch disks never mounts them again: a fork child keeps the read-only `tmpfs` its source parked over the path, and a sandbox resumed (booted) from a pause to its disks alone has nothing mounted at the path. The node logs that the restored VM describes no drive.

## Environment

Branch `feat/kvm`. Found by code reading; the platform does not matter.

## Steps to reproduce

None recorded: the gap was found by reading the code against the design; no run reproduces it alone.

## Expected behavior

What the design describes, as the summary states it.

## Actual behavior

Firecracker restores and boot resumes never mount a fresh scratch disk: the driver describes no restored VM.

## Logs and evidence

None: the evidence is the code path the summary names.

## Analysis

Inferred from code reading; marked as a hypothesis until a run confirms it. Resolved: fixed in cf52600.

## Proposed next steps

None: fixed in cf52600.

## Acceptance criteria

- [x] Fixed in cf52600.

## References

- Found during the node disk, capture and memory work.
- Fix: `cf52600`.
