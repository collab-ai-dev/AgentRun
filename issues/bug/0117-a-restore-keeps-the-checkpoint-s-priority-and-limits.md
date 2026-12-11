---
id: 117
title: "A restore keeps the checkpoint's priority and limits instead of the sandbox's"
type: bug
labels: [type/bug, area/publication, priority/p2]
status: closed
opened: 2026-12-11
milestone: M8
closed: 2026-12-11
resolution: "fixed in 55a309d"
---

## Summary

A sandbox started from a checkpoint runs with the priority (class) and the limits recorded in the checkpoint, not its own: a best-effort restore of a latency-sensitive checkpoint gets the latency-sensitive OOM score, and a rate the restore asks for is not applied. Both backends.

## Environment

Branch `feat/kvm`. Found by code reading; the platform does not matter.

## Steps to reproduce

None recorded: the gap was found by reading the code against the design; no run reproduces it alone.

## Expected behavior

What the design describes, as the summary states it.

## Actual behavior

A restore keeps the checkpoint's priority and limits instead of the sandbox's.

## Logs and evidence

None: the evidence is the code path the summary names.

## Analysis

Inferred from code reading; marked as a hypothesis until a run confirms it. Resolved: fixed in 55a309d.

## Proposed next steps

None: fixed in 55a309d.

## Acceptance criteria

- [x] Fixed in 55a309d.

## References

- Found during the latency and density work on restores and pools.
- Fix: `55a309d`.
