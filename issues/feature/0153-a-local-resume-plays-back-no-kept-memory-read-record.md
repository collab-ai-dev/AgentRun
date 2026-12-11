---
id: 153
title: "A local resume of a device-served guest's checkpoint plays back the served chain's old prefetch, not the read record its capture kept; a shared device's member keeps no record of its own"
type: feature
labels: [type/feature, area/guest, area/publication, area/node, priority/p3]
status: open
opened: 2026-12-11
milestone: M8
---

## Summary

Since issue 0096, a capture over a memory device keeps the device's read record in its hold, and a publication writes it as the chain's prefetch list. Two parts of 0096's proposal are still open: - A local resume or fork of the checkpoint, on the node that captured it, does not play the kept record back. It opens the served chain with that chain's own prefetch, which is the template's first start. - A shared memory device keeps one record, the founder's. A member's capture keeps the founder's record, not its own guest's.

## Motivation

The design describes the capability and a scenario or a release depends on it; without it the node or cell behaves as the title says.

## Current behavior

A local resume of a device-served guest's checkpoint plays back the served chain's old prefetch, not the read record its capture kept; a shared device's member keeps no record of its own.

## Proposed solution

Build the missing parts the summary lists, each with unit tests, and run the scenario that names this issue on a real backend.

## Alternatives considered

None.

## Acceptance criteria

- [ ] The behaviour the summary describes holds, with a unit or acceptance test that fails without the fix.
- [ ] Workspace tests and `python3 scripts/verify.py` stay green.

## References

- Found during the node disk, capture and memory work.
- Related: issue 0096.
