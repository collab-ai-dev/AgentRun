---
id: 103
title: "The readiness gate checks no root evidence and no VM generation device: a guest booted on the wrong root, or without vmgenid, is marked ready"
type: bug
labels: [type/bug, area/vmm, area/guest, area/node, priority/p1]
status: closed
opened: 2026-12-11
milestone: M8
closed: 2026-12-11
resolution: "fixed in 2fab35c (the readiness gate compares Ready's root evidence with what the VM description lays out and requires a bound VM generation device where sandbox-lab does)"
---

## Summary

The agent reports its root and whether a VM generation device is bound, in `Ready`. The node drops both fields unread, and its only check on `Ready` is that a restore took its seed. A guest whose root does not match its specification, or whose kernel binds no vmgenid device, therefore starts as a ready sandbox. The design says such a start must fail. This affects every cold boot and restore on Firecracker and on Cloud Hypervisor.

## Environment

Branch `feat/kvm`. Found by code reading; the platform does not matter.

## Steps to reproduce

None recorded: the gap was found by reading the code against the design; no run reproduces it alone.

## Expected behavior

What the design describes, as the summary states it.

## Actual behavior

The readiness gate checks no root evidence and no VM generation device: a guest booted on the wrong root, or without vmgenid, is marked ready.

## Logs and evidence

None: the evidence is the code path the summary names.

## Analysis

Inferred from code reading; marked as a hypothesis until a run confirms it. Resolved: fixed in 2fab35c (the readiness gate compares Ready's root evidence with what the VM description lays out and requires a bound VM generation device where sandbox-lab does).

## Proposed next steps

None: fixed in 2fab35c (the readiness gate compares Ready's root evidence with what the VM description lays out and requires a bound VM generation device where sandbox-lab does).

## Acceptance criteria

- [x] Fixed in 2fab35c (the readiness gate compares Ready's root evidence with what the VM description lays out and requires a bound VM generation device where sandbox-lab does).

## References

- Found during the cell, mounts and remote-process work.
- Fix: `2fab35c`.
