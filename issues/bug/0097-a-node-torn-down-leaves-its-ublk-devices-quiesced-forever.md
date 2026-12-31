---
id: 97
title: "A node removed after its remote process stopped leaves its ublk devices quiesced forever, and every whole-host sync hangs on them"
type: bug
labels: [type/bug, area/remote, area/node, platform/x86_64, priority/p2]
status: in-progress
opened: 2026-12-11
milestone: M8
---

## Summary

On the x86_64 lab host, nine ublk devices stayed in `UBLK_S_DEV_QUIESCED` with no server for more than a day. A whole-host `sync` then hung in `sync_bdevs` for nearly seven hours, until the devices were deleted by hand. A stopping remote process leaves every device for the next process, as designed. When that node is never started again (its directory is removed), nothing deletes the devices, and every whole-host `sync` and any reader of them waits forever.

## Environment

Branch `feat/kvm`. Found by code reading; the platform does not matter.

## Steps to reproduce

Remove a node's directories while its remote process is stopped and its guests' devices are still started. On the lab host such
devices were left by test runs, and the host's `sync` waits for them.

## Expected behavior

What the design describes, as the summary states it.

## Actual behavior

A node removed after its remote process stopped leaves its ublk devices quiesced forever, and every whole-host sync hangs on them.

## Logs and evidence

None: the evidence is the code path the summary names.

## Analysis

Nothing said that the node of a mark is gone for good, so a sweep could not tell its devices from those that a stopped node comes
back for.

A mark's file now names the system directory of its process's node. The sweep of any other node's remote process stops and
deletes the started devices of a mark whose lock is free and whose directory was removed, at its start and each hour
(`docs/node/ublk-devices.md`, "Device marks", item 3). The unit tests run it against a fake kernel.

Devices whose mark was written before that change name no directory and stay until the host resets.

## Proposed next steps

- Run it once on a real kernel: stop a remote process with a served device, remove the node's directories, start another node,
  and see the device go.

## Acceptance criteria

- [x] The behaviour holds in a unit test that fails without the fix.
- [ ] It holds on a real kernel.
- [ ] Workspace tests and `python3 scripts/verify.py` stay green.

## References

- Found during the acceptance harness work (scenario runner, kill points, levels, isolation).
