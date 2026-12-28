---
id: 108
title: "A placement-channel take drops the request's options: TakeWarm binds no network, environment, mounts, toolkits or memory guard"
type: bug
labels: [type/bug, area/control-plane, area/publication, area/node, priority/p3]
status: closed
opened: 2026-12-11
milestone: M8
closed: 2026-12-28
resolution: "fixed: the channel carries the take that the HTTP route takes, whole, and both run the same code"
---

## Summary

A node serves `TakeWarm` on the placement channel, but it hands the engine only some of the take it receives. It keeps the tenant, key, lifecycle and labels, and runs the take with default start options. Everything else the encoded take names is dropped: - the network; - the environment; - live mounts and toolkits; - the memory guard; - diagnostics, source policy and replica period. The gap is latent today: the cell takes through `/internal/v1/warm:take`, which binds all of these. The design names `TakeWarm` as the take.

## Environment

Branch `feat/kvm`. Found by code reading; the platform does not matter.

## Steps to reproduce

None recorded: the gap was found by reading the code against the design; no run reproduces it alone.

## Expected behavior

What the design describes, as the summary states it.

## Actual behavior

A placement-channel take drops the request's options: TakeWarm binds no network, environment, mounts, toolkits or memory guard.

## Logs and evidence

None: the evidence is the code path the summary names.

## Analysis

Inferred from code reading; marked as a hypothesis until a run confirms it. Not yet fixed.

## Proposed next steps

- Build or fix what the summary names, in the crate it points to.
- Remove the fault string that names this issue from the scenario once it holds.

## Acceptance criteria

- [x] The behaviour the summary describes holds, with a unit or acceptance test that fails without the fix.
- [x] Workspace tests and `python3 scripts/verify.py` stay green.

## References

- Found during the acceptance harness work (scenario runner, kill points, levels, isolation).
