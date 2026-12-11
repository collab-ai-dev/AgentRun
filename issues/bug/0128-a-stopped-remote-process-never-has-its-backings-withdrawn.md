---
id: 128
title: "A stopped remote process never has its backings withdrawn: restores wait out a 12 s stop instead of failing at once"
type: bug
labels: [type/bug, area/remote, area/control-plane, area/node, priority/p2]
status: closed
opened: 2026-12-11
milestone: M8
closed: 2026-12-11
resolution: "fixed in 8ed2f3a and 9b17b12 (the control process judges the remote process by its beats, withdraws a hung process's backings, refuses a restore that stands on them at once and serves agentrun_remote_up; further.14's creates retry nothing, 6a499f8)"
---

## Summary

With the remote process stopped (`SIGSTOP`) for 12 s, every restore that needs its devices waits for `SIGCONT` and is ready about 300 ms after it, including restores sent 9 and 10 s into the stop. With two nodes open, a restore sent after 8 s can still land on the stopped node. The design withdraws a hung remote process's backings, so creates fail at once and placement chooses another node.

## Environment

Branch `feat/kvm`. Found by code reading; the platform does not matter.

## Steps to reproduce

None recorded: the gap was found by reading the code against the design; no run reproduces it alone.

## Expected behavior

What the design describes, as the summary states it.

## Actual behavior

A stopped remote process never has its backings withdrawn: restores wait out a 12 s stop instead of failing at once.

## Logs and evidence

None: the evidence is the code path the summary names.

## Analysis

Inferred from code reading; marked as a hypothesis until a run confirms it. Resolved: fixed in 8ed2f3a and 9b17b12 (the control process judges the remote process by its beats, withdraws a hung process's backings, refuses a restore that stands on them at once and serves agentrun_remote_up; further.14's creates retry nothing, 6a499f8).

## Proposed next steps

None: fixed in 8ed2f3a and 9b17b12 (the control process judges the remote process by its beats, withdraws a hung process's backings, refuses a restore that stands on them at once and serves agentrun_remote_up; further.14's creates retry nothing, 6a499f8).

## Acceptance criteria

- [x] Fixed in 8ed2f3a and 9b17b12 (the control process judges the remote process by its beats, withdraws a hung process's backings, refuses a restore that stands on them at once and serves agentrun_remote_up; further.14's creates retry nothing, 6a499f8).

## References

- Found during the cell, mounts and remote-process work.
- Fix: `8ed2f3a`, `9b17b12`, `6a499f8`.
