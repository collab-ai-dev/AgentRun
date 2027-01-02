---
id: 155
title: "A node's own pauses (expiry, idle) do not trim the guest first, and no check bounds a served disk's delta growth"
type: feature
labels: [type/feature, area/harness, area/guest, area/publication, priority/p3]
status: closed
opened: 2026-12-11
closed: 2027-01-02
milestone: M8
resolution: "scripts/capture-trim-acceptance.sh --served bounds a served disk's delta: 380 KiB and 312 KiB of 128 MiB written and deleted, on Linux 6.8 on 2027-01-02. A node's own pauses trim the guest first."
---

## Summary

Since issue 0086, a tenant's pause and snapshot, and so a fork's source, trim the guest before the sandbox lock. Two parts of 0086 were still open: - A node's own pauses (expiry and idle) did not trim. Since 2e87bbb2 they do: the sweep has the guest trim before it takes the sandbox's lock, and a test counts the trims (`the_nodes_own_pauses_trim_the_guest_first`). - No scenario bounds a served disk's delta growth between captures. This part stays open. The design's bound is at most 1/10 of a workload written and deleted.

## Motivation

The design describes the capability and a scenario or a release depends on it; without it the node or cell behaves as the title says.

## Current behavior

A node's own pauses trim the guest first. `scripts/capture-trim-acceptance.sh --served` bounds the growth of a served disk's delta: of a download that came and went between two captures, and of one that was captured and then deleted, the delta holds less than a tenth of what was written.

On 2027-01-02 on Linux 6.8, with a download of 128 MiB (`--download-mib 128`), the two deltas were 380 KiB and 312 KiB.

## Proposed solution

Build the missing parts the summary lists, each with unit tests, and run the scenario that names this issue on a real backend.

## Alternatives considered

None.

## Acceptance criteria

- [x] The behaviour the summary describes holds, with a unit or acceptance test that fails without the fix.
- [x] Workspace tests and `python3 scripts/verify.py` stay green.

## References

- Found during the node disk, capture and memory work.
- Related: issue 0086.
