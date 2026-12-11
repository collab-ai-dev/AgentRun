---
id: 155
title: "A node's own pauses (expiry, idle) do not trim the guest first, and no check bounds a served disk's delta growth"
type: feature
labels: [type/feature, area/harness, area/guest, area/publication, priority/p3]
status: open
opened: 2026-12-11
milestone: M8
---

## Summary

Since issue 0086, a tenant's pause and snapshot, and so a fork's source, trim the guest before the sandbox lock. Two parts of 0086 are still open: - A node's own pauses (expiry and idle) do not trim. They run from the lifecycle sweep, which takes the sandbox lock first, and the design trims with no lock held. - No scenario bounds a served disk's delta growth between captures. The design's bound is at most 1/10 of a workload written and deleted.

## Motivation

The design describes the capability and a scenario or a release depends on it; without it the node or cell behaves as the title says.

## Current behavior

A node's own pauses (expiry, idle) do not trim the guest first, and no check bounds a served disk's delta growth.

## Proposed solution

Build the missing parts the summary lists, each with unit tests, and run the scenario that names this issue on a real backend.

## Alternatives considered

None.

## Acceptance criteria

- [ ] The behaviour the summary describes holds, with a unit or acceptance test that fails without the fix.
- [ ] Workspace tests and `python3 scripts/verify.py` stay green.

## References

- Found during the node disk, capture and memory work.
- Related: issue 0086.
