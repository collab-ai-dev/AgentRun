---
id: 122
title: "Unconfirmed: a fork child's largest process is ended as out of memory while a quarter of the guest is available"
type: bug
labels: [type/bug, area/guest, priority/p3]
status: open
opened: 2026-12-11
milestone: M8
---

## Summary

Unconfirmed. In two runs of the guest self-check, one of the eight fork children of a 1 GiB guest had its writer (256 MiB of anonymous memory, the guest's largest process) ended with `oom_killed: true`, while the guest still showed about 257 MiB available and its kernel log held no OOM line. The other children, the source and the same check with 2 GiB guests were not affected. It may be the agent's memory guard acting as designed on a charge this issue does not explain, or a charge that a restored fork child carries and its source does not.

## Environment

Branch `feat/kvm`. Found by code reading; the platform does not matter.

## Steps to reproduce

None recorded: the gap was found by reading the code against the design; no run reproduces it alone.

## Expected behavior

What the design describes, as the summary states it.

## Actual behavior

Unconfirmed: a fork child's largest process is ended as out of memory while a quarter of the guest is available.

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

- Found during the node disk, capture and memory work.
