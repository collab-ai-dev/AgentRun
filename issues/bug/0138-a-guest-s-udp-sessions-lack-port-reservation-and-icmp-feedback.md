---
id: 138
title: "A guest's UDP sessions keep no reserved source port and carry no ICMP error back to the guest"
type: bug
labels: [type/bug, area/guest, priority/p3]
status: open
opened: 2026-12-11
milestone: M8
---

## Summary

Issue 0132 gave a guest's UDP its egress worker sessions. Two parts the design names for them are not built: each session's upstream socket takes an ephemeral port of the kernel's choosing (no reservation, no cool-down before a port serves another tuple), and an ICMP error an upstream socket reads (unreachable, a smaller path MTU) is logged and not translated back to the guest's tuple.

## Environment

Branch `feat/kvm`. Found by code reading; the platform does not matter.

## Steps to reproduce

None recorded: the gap was found by reading the code against the design; no run reproduces it alone.

## Expected behavior

What the design describes, as the summary states it.

## Actual behavior

A guest's UDP sessions keep no reserved source port and carry no ICMP error back to the guest.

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
- Related: issue 0132.
