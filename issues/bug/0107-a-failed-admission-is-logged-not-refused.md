---
id: 107
title: "A failed admission is logged, not refused: a failed open answers running with no egress, and a failed cut is recorded retired"
type: bug
labels: [type/bug, area/guest, area/node, priority/p2]
status: closed
opened: 2026-12-11
milestone: M8
closed: 2026-12-11
resolution: "fixed in 95ab158 (a refused bind or gate fails the open, retryably; a refused cut stays closing)"
---

## Summary

Opening and closing an egress admission call into the network plane, and the engine only logs those calls' errors. On a native node those calls also bind the policy and change the kernel gates. - A failed open. The create or take still commits `running` with the admission recorded `open`, while the guest has no egress. - A failed cut. The admission is recorded `retired` while the kernel's `open` set keeps its mark, so neither recovery nor a later close finishes the cut.

## Environment

Branch `feat/kvm`. Found by code reading; the platform does not matter.

## Steps to reproduce

None recorded: the gap was found by reading the code against the design; no run reproduces it alone.

## Expected behavior

What the design describes, as the summary states it.

## Actual behavior

A failed admission is logged, not refused: a failed open answers running with no egress, and a failed cut is recorded retired.

## Logs and evidence

None: the evidence is the code path the summary names.

## Analysis

Inferred from code reading; marked as a hypothesis until a run confirms it. Resolved: fixed in 95ab158 (a refused bind or gate fails the open, retryably; a refused cut stays closing).

## Proposed next steps

None: fixed in 95ab158 (a refused bind or gate fails the open, retryably; a refused cut stays closing).

## Acceptance criteria

- [x] Fixed in 95ab158 (a refused bind or gate fails the open, retryably; a refused cut stays closing).

## References

- Found during the native network work.
- Fix: `95ab158`.
