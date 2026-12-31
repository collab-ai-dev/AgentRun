---
id: 101
title: "An OOM kill can be published without its mark: the exit is sent before the reap and no kernel-log catch-up runs on exit 137"
type: bug
labels: [type/bug, area/guest, priority/p3]
status: closed
opened: 2026-12-11
closed: 2026-12-31
milestone: M8
resolution: "fixed in ba8c3716: the agent asks who ended the leader before it tells the end"
---

## Summary

A leader that the kernel's OOM killer or the memory guard ended should carry `oom_killed` on its exit. Two things work against that: - The agent publishes the exit before it reaps the leader. - It refuses a mark once the exit is published, and never reads the kernel log first. So the exit can race the task that reads `/dev/kmsg`, or the guard's thread. When the mark loses, the exit, the usage and the client all miss the OOM kill.

## Environment

Branch `feat/kvm`. Found by code reading; the platform does not matter.

## Steps to reproduce

None recorded: the gap was found by reading the code against the design; no run reproduces it alone.

## Expected behavior

What the design describes, as the summary states it.

## Actual behavior

An OOM kill can be published without its mark: the exit is sent before the reap and no kernel-log catch-up runs on exit 137.

## Logs and evidence

None: the evidence is the code path the summary names.

## Analysis

Inferred from code reading; marked as a hypothesis until a run confirms it. Not yet fixed.

## Proposed next steps

- Build or fix what the summary names, in the crate it points to.
- Remove the fault string that names this issue from the scenario once it holds.

## Resolution

Once a leader ended, and before its end is told and before it is reaped, the agent asks the platform whether it ended for memory. The Linux agent reads the kernel's log to its end for a leader that `SIGKILL` ended. A mark is refused only once the leader is reaped.

## Acceptance criteria

- [x] The behaviour the summary describes holds, with a unit or acceptance test that fails without the fix.
- [x] Workspace tests and `python3 scripts/verify.py` stay green.

## References

- Found during the acceptance harness work (scenario runner, kill points, levels, isolation).
- `crates/guest/agent-core/src/process.rs`, `crates/guest/agent-core/tests/processes.rs`
