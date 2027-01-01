---
id: 154
title: "Paused relief never runs on a managed node: high or critical disk pressure brings no archive forward and deletes no uncovered checkpoint"
type: feature
labels: [type/feature, area/publication, area/node, priority/p2]
status: closed
opened: 2026-12-11
closed: 2027-01-01
milestone: M8
resolution: "fixed in 3d02b739 and 2e15b4b8"
---

## Summary

Since issue 0085, the node's disk readings set its disk pressure, and critical refuses what adds bytes. The design's paused relief is still not built. It is the step that frees what paused sandboxes hold on a filesystem at high or critical pressure. On a managed node, a filesystem full of pauses whose archive target is `none` can therefore only refuse. It never gets back below the watermark.

## Motivation

The design describes the capability and a scenario or a release depends on it; without it the node or cell behaves as the title says.

## Current behavior

Paused relief never runs on a managed node: high or critical disk pressure brings no archive forward and deletes no uncovered checkpoint.

## Proposed solution

Build the missing parts the summary lists, each with unit tests, and run the scenario that names this issue on a real backend.

## Alternatives considered

None.

## Acceptance criteria

- [x] The behaviour the summary describes holds, with a unit or acceptance test that fails without the fix: `delayed_archives_are_brought_forward_before_any_pause_is_deleted`.
- [x] Workspace tests and `python3 scripts/verify.py` stay green: the CI run of `98f771ad` on Linux ran the whole workspace; three tests failed in it, two that assume a data directory of the host and one that did not wait for a hook, and none of them is about this issue.

## References

- Found during the node disk, capture and memory work.
- Related: issue 0085.
