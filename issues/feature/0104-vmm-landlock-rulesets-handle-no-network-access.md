---
id: 104
title: "VMM Landlock rulesets handle no network access: TCP bind and connect are left to the empty network namespace alone"
type: feature
labels: [type/feature, area/vmm, area/node, priority/p3]
status: closed
opened: 2026-12-11
closed: 2026-12-31
milestone: M8
resolution: "fixed in 6e1fb4dd: a VMM's ruleset handles TCP bind and connect and grants no port"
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

## Resolution

The ruleset of every VMM handles both TCP rights and has no rule for a port, so the kernel denies each bind and each connect. A kernel whose Landlock knows no network rights fails the host's qualification.

## Acceptance criteria

- [x] The behaviour the summary describes holds, with a unit or acceptance test that fails without the fix.
- [x] Workspace tests and `python3 scripts/verify.py` stay green.

## References

- Found during the acceptance harness work (scenario runner, kill points, levels, isolation).
- `crates/vmm/driver/src/jail/ruleset.rs`, `crates/vmm/driver/src/jail/ruleset.test.rs`
