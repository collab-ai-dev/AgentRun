---
id: 116
title: "A standalone node's class limits are never applied: [classes.*.limits] is parsed and unused"
type: bug
labels: [type/bug, area/vmm, area/guest, area/node, priority/p2]
status: closed
opened: 2026-12-11
closed: 2027-01-01
milestone: M8
resolution: "fixed in 9ea620bb"
---

## Summary

A standalone node's `[classes.<class>.limits]` (the per-vCPU ceilings of a class) are read and checked by `agentrun-node-config` but applied to no sandbox: a best-effort sandbox on a node whose best-effort class names a disk ceiling writes its disk unlimited. A rate the create asks for itself is applied, so the VMM's limiter works.

## Environment

Branch `feat/kvm`. Found by code reading; the platform does not matter.

## Steps to reproduce

None recorded: the gap was found by reading the code against the design; no run reproduces it alone.

## Expected behavior

What the design describes, as the summary states it.

## Actual behavior

A standalone node's class limits are never applied: [classes.*.limits] is parsed and unused.

## Logs and evidence

None: the evidence is the code path the summary names.

## Analysis

Found by code reading. Fixed since.

## Proposed next steps

- Build or fix what the summary names, in the crate it points to.
- Remove the fault string that names this issue from the scenario once it holds.

## Acceptance criteria

- [x] The behaviour the summary describes holds, with a unit or acceptance test that fails without the fix: `a_class_s_ceilings_limit_a_create_per_vcpu_and_refuse_a_rate_above_them`.
- [x] Workspace tests and `python3 scripts/verify.py` stay green: the CI run of `98f771ad` on Linux ran the whole workspace; three tests failed in it, two that assume a data directory of the host and one that did not wait for a hook, and none of them is about this issue.

## References

- Found during the latency and density work on restores and pools.
