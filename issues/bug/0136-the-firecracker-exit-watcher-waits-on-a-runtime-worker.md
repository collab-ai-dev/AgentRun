---
id: 136
title: "The Firecracker exit watcher calls a blocking waitid on a runtime worker, which can hold the worker for a whole VMM exit"
type: bug
labels: [type/bug, area/vmm, priority/p3, needs/x86-kvm]
status: closed
opened: 2026-12-11
milestone: M8
closed: 2026-12-11
resolution: "fixed in b2d7bcf (both exit watches reap on a blocking thread); the trace showed the reap itself, not a wait for the exit, holding the workers"
---

## Summary

`watch_exit` in `crates/vmm/firecracker/src/host.rs` waits for its pidfd to become readable and then calls `waitid` without `WNOHANG` on a tokio worker. When the readiness comes before the process can be reaped, the worker blocks for the rest of the exit: the work of issue 0124 saw 24 to 48 ms where the KVM teardown runs in the exit.

## Environment

Branch `feat/kvm`. Found by code reading; the platform does not matter.

## Steps to reproduce

None recorded: the gap was found by reading the code against the design; no run reproduces it alone.

## Expected behavior

What the design describes, as the summary states it.

## Actual behavior

The Firecracker exit watcher calls a blocking waitid on a runtime worker, which can hold the worker for a whole VMM exit.

## Logs and evidence

None: the evidence is the code path the summary names.

## Analysis

Inferred from code reading; marked as a hypothesis until a run confirms it. Resolved: fixed in b2d7bcf (both exit watches reap on a blocking thread); the trace showed the reap itself, not a wait for the exit, holding the workers.

## Proposed next steps

None: fixed in b2d7bcf (both exit watches reap on a blocking thread); the trace showed the reap itself, not a wait for the exit, holding the workers.

## Acceptance criteria

- [x] Fixed in b2d7bcf (both exit watches reap on a blocking thread); the trace showed the reap itself, not a wait for the exit, holding the workers.

## References

- Found during the burst work on VMM lifecycle off the restore path.
- Related: issue 0124.
- Fix: `b2d7bcf`.
