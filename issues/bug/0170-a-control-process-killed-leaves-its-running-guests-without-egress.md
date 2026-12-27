---
id: 170
title: "A control process that is killed leaves its running guests without egress: only a graceful stop records their slots"
type: bug
labels: [type/bug, area/node, priority/p1]
status: closed
opened: 2026-12-11
milestone: M8
closed: 2026-12-27
resolution: "fixed: a new control process takes over the slots of its running guests also after a kill"
---

## Summary

After a `SIGKILL` of the control process, the next process takes over no slot of its running guests. Their TAPs stay in the hub, but the seal at start removes their slot elements, and the restated admissions are bound to fresh slots of the stock that no VM uses. The guests run on with no egress until they are paused and resumed.

## Environment

Branch `feat/kvm`. Found by code reading; the platform does not matter.

## Steps to reproduce

None recorded: the gap was found by reading the code against the design; no run reproduces it alone.

## Expected behavior

What the design describes, as the summary states it.

## Actual behavior

A control process that is killed leaves its running guests without egress: only a graceful stop records their slots.

## Logs and evidence

None: the evidence is the code path the summary names.

## Analysis

Inferred from code reading; marked as a hypothesis until a run confirms it. Fixed since: the next process takes the slots of the running guests over from the hub and restates their admissions. `r1.isolation.workers-gone` kills the control process and every egress worker under a running guest; on 2026-12-27, over Firecracker, the guest read its witness again 0.9 s after the kill.

## Proposed next steps

- Build or fix what the summary names, in the crate it points to.
- Remove the fault string that names this issue from the scenario once it holds.

## Acceptance criteria

- [x] The behaviour the summary describes holds, with a unit or acceptance test that fails without the fix.
- [x] Workspace tests and `python3 scripts/verify.py` stay green.

## References

- Found during the native network work.
