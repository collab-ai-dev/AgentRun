---
id: 104
title: "VMM Landlock rulesets handle no network access: TCP bind and connect are left to the empty network namespace alone"
type: feature
labels: [type/feature, area/vmm, area/node, priority/p3]
status: open
opened: 2026-12-11
milestone: M8
---

## Summary

Every VMM's Landlock ruleset handles file rights and, from ABI 6, scopes. It handles no network access, so a VMM's TCP `bind` and `connect` are not restricted by Landlock. sandbox-lab handles both with no port rule from ABI 4, which denies every TCP bind and connect. In both projects a VMM runs in the node's empty network namespace, so this is defence in depth, not an open path.

## Motivation

The design describes the capability and a scenario or a release depends on it; without it the node or cell behaves as the title says.

## Current behavior

VMM Landlock rulesets handle no network access: TCP bind and connect are left to the empty network namespace alone.

## Proposed solution

Build the missing parts the summary lists, each with unit tests, and run the scenario that names this issue on a real backend.

## Alternatives considered

None.

## Acceptance criteria

- [ ] The behaviour the summary describes holds, with a unit or acceptance test that fails without the fix.
- [ ] Workspace tests and `python3 scripts/verify.py` stay green.

## References

- Found during the acceptance harness work (scenario runner, kill points, levels, isolation).
