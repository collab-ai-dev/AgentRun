---
id: 133
title: "A guest's first flows right after its create can fail: nothing on the create path waits for its egress worker"
type: bug
labels: [type/bug, area/guest, area/node, priority/p2]
status: closed
opened: 2026-12-11
milestone: M8
closed: 2026-12-11
resolution: "fixed in 2e1077b (an admission to a worker group whose feed is not connected dials it at once)"
---

## Summary

The first boot on a node reached an allowed peer only at its 5th to 9th dial (100 ms apart); later starts reached it at the first. Nothing on the create path waits until the guest's egress worker serves its admission, so a create can answer `running` while the guest's first connections fail.

## Environment

Branch `feat/kvm`. Found by code reading; the platform does not matter.

## Steps to reproduce

None recorded: the gap was found by reading the code against the design; no run reproduces it alone.

## Expected behavior

What the design describes, as the summary states it.

## Actual behavior

A guest's first flows right after its create can fail: nothing on the create path waits for its egress worker.

## Logs and evidence

None: the evidence is the code path the summary names.

## Analysis

Inferred from code reading; marked as a hypothesis until a run confirms it. Resolved: fixed in 2e1077b (an admission to a worker group whose feed is not connected dials it at once).

## Proposed next steps

None: fixed in 2e1077b (an admission to a worker group whose feed is not connected dials it at once).

## Acceptance criteria

- [x] Fixed in 2e1077b (an admission to a worker group whose feed is not connected dials it at once).

## References

- Found during the native network work.
- Fix: `2e1077b`.
