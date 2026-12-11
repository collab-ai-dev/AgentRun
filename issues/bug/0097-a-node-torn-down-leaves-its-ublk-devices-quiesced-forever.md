---
id: 97
title: "A node removed after its remote process stopped leaves its ublk devices quiesced forever, and every whole-host sync hangs on them"
type: bug
labels: [type/bug, area/remote, area/node, platform/x86_64, priority/p2]
status: open
opened: 2026-12-11
milestone: M8
---

## Summary

On the x86_64 lab host, nine ublk devices stayed in `UBLK_S_DEV_QUIESCED` with no server for more than a day. A whole-host `sync` then hung in `sync_bdevs` for nearly seven hours, until the devices were deleted by hand. A stopping remote process leaves every device for the next process, as designed. When that node is never started again (its directory is removed), nothing deletes the devices, and every whole-host `sync` and any reader of them waits forever.

## Environment

Branch `feat/kvm`. Found by code reading; the platform does not matter.

## Steps to reproduce

None recorded: the gap was found by reading the code against the design; no run reproduces it alone.

## Expected behavior

What the design describes, as the summary states it.

## Actual behavior

A node removed after its remote process stopped leaves its ublk devices quiesced forever, and every whole-host sync hangs on them.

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

- Found during the acceptance harness work (scenario runner, kill points, levels, isolation).
