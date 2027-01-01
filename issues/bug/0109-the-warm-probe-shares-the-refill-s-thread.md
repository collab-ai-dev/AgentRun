---
id: 109
title: "The warm probe shares the refill's thread: a refill burst delays hung-guest detection past 30 s, and a tick has no wall-clock budget"
type: bug
labels: [type/bug, area/guest, area/node, priority/p3]
status: closed
opened: 2026-12-11
closed: 2027-01-01
milestone: M8
resolution: "fixed in 3f6406fc"
---

## Summary

The stock probe runs on one thread with the standalone node's refill, and the refill builds each missing sandbox synchronously, one boot at a time. While a refill runs, no idle guest is probed. A take never probes, so a hung stock guest can be handed out for the refill's whole length beyond the 30 s period. The probe's pacing also lacks two parts of the design's: - the per-tick wall-clock budget; - the random start offset.

## Environment

Branch `feat/kvm`. Found by code reading; the platform does not matter.

## Steps to reproduce

None recorded: the gap was found by reading the code against the design; no run reproduces it alone.

## Expected behavior

What the design describes, as the summary states it.

## Actual behavior

The warm probe shares the refill's thread: a refill burst delays hung-guest detection past 30 s, and a tick has no wall-clock budget.

## Logs and evidence

None: the evidence is the code path the summary names.

## Analysis

Found by code reading. Fixed since.

## Proposed next steps

- Build or fix what the summary names, in the crate it points to.
- Remove the fault string that names this issue from the scenario once it holds.

## Acceptance criteria

- [x] The behaviour the summary describes holds, with a unit or acceptance test that fails without the fix: the probe and the refill have a thread each; `a_refill_builds_nothing_beside_stock_that_a_probe_asks`.
- [x] Workspace tests and `python3 scripts/verify.py` stay green: the CI run of `98f771ad` on Linux ran the whole workspace; three tests failed in it, two that assume a data directory of the host and one that did not wait for a hook, and none of them is about this issue.

## References

- Found during the acceptance harness work (scenario runner, kill points, levels, isolation).
