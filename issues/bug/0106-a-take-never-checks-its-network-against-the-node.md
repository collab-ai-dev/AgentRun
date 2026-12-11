---
id: 106
title: "A take never checks its network against the node: required capabilities, adapter profile and guest families are bound unchecked"
type: bug
labels: [type/bug, area/guest, area/node, priority/p3]
status: open
opened: 2026-12-11
milestone: M8
---

## Summary

A take of warm stock binds the request's network without the validation that step 3 of the take requires. The step compares the effective network against the node's current probe and checks its DNS servers against the node's boundary. Without it, a take the node cannot serve is answered `running` instead of `no_warm`, and the caller does not move on to another node or a create.

## Environment

Branch `feat/kvm`. Found by code reading; the platform does not matter.

## Steps to reproduce

None recorded: the gap was found by reading the code against the design; no run reproduces it alone.

## Expected behavior

What the design describes, as the summary states it.

## Actual behavior

A take never checks its network against the node: required capabilities, adapter profile and guest families are bound unchecked.

## Logs and evidence

None: the evidence is the code path the summary names.

## Analysis

Inferred from code reading; marked as a hypothesis until a run confirms it. Not yet fixed.

## Proposed next steps

- Build or fix what the summary names, in the crate it points to.
- Remove the fault string that names this issue from the scenario once it holds.

## Acceptance criteria

- [ ] The behaviour the summary describes holds, with a unit or acceptance test that fails without the fix.
- [ ] Workspace tests and `python3 scripts/verify.py` stay green.

## References

- Found during the native network work.
