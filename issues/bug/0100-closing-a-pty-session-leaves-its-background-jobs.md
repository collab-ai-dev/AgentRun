---
id: 100
title: "Closing a PTY session leaves its background jobs running: the kill reaches only the leader's process group"
type: bug
labels: [type/bug, area/guest, priority/p2]
status: closed
opened: 2026-12-11
closed: 2026-12-31
milestone: M8
resolution: "fixed in ba8c3716: the kill of a PTY ends every process of its session"
---

## Summary

`CloseSession` and `KillExecution` end a process by signaling one process group: the leader's. A PTY session's shell leads a session, and an interactive shell gives each job a process group of its own. Closing the session therefore leaves the shell's background jobs running. The design says a close signals "the whole group or session". sandbox-lab also kills every member of the session.

## Environment

Branch `feat/kvm`. Found by code reading; the platform does not matter.

## Steps to reproduce

None recorded: the gap was found by reading the code against the design; no run reproduces it alone.

## Expected behavior

What the design describes, as the summary states it.

## Actual behavior

Closing a PTY session leaves its background jobs running: the kill reaches only the leader's process group.

## Logs and evidence

None: the evidence is the code path the summary names.

## Analysis

Inferred from code reading; marked as a hypothesis until a run confirms it. Not yet fixed.

## Proposed next steps

- Build or fix what the summary names, in the crate it points to.
- Remove the fault string that names this issue from the scenario once it holds.

## Resolution

A process on a PTY leads a session. Its kill signals the leader's group and then every process whose session is the leader's, and looks again for those born meanwhile, before the leader is reaped. The test starts an interactive shell with a job in the background, kills the session and waits for the job's end; without the change the job goes on.

## Acceptance criteria

- [x] The behaviour the summary describes holds, with a unit or acceptance test that fails without the fix.
- [x] Workspace tests and `python3 scripts/verify.py` stay green.

## References

- Found during the acceptance harness work (scenario runner, kill points, levels, isolation).
- `crates/guest/linux-agent/src/session.rs`, `crates/guest/linux-agent/src/spawn.test.rs`
