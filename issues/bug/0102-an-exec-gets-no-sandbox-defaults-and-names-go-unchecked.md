---
id: 102
title: "An exec gets no sandbox defaults and its variable names go unchecked: the environment is the agent's own, the request's and HOME"
type: bug
labels: [type/bug, area/guest, priority/p3]
status: closed
opened: 2026-12-11
closed: 2026-12-31
milestone: M8
resolution: "fixed in ba8c3716: executions and sessions take the sandbox's defaults, and a name that no process can hold is refused"
---

## Summary

The design builds a process's environment in layers: the agent's own, the sandbox's defaults over it, the request's over those, and the user's `HOME`. The Linux agent skips the sandbox's defaults for executions and sessions. The map set by `PUT /v1/sandboxes/{id}/environment` reaches the environment file, hooks and the template's application, but no exec or session. The agent also accepts any variable name in a request. sandbox-lab refuses an empty name, a name with `=` or NUL, and its reserved names.

## Environment

Branch `feat/kvm`. Found by code reading; the platform does not matter.

## Steps to reproduce

None recorded: the gap was found by reading the code against the design; no run reproduces it alone.

## Expected behavior

What the design describes, as the summary states it.

## Actual behavior

An exec gets no sandbox defaults and its variable names go unchecked: the environment is the agent's own, the request's and HOME.

## Logs and evidence

None: the evidence is the code path the summary names.

## Analysis

Inferred from code reading; marked as a hypothesis until a run confirms it. Not yet fixed.

## Proposed next steps

- Build or fix what the summary names, in the crate it points to.
- Remove the fault string that names this issue from the scenario once it holds.

## Resolution

An execution and a session take the sandbox's defaults under what their request names. The SDK daemon alone keeps none, since its own messages tell it the map. An empty name, one with `=` or NUL, a value with NUL and a reserved name are refused as an invalid request, and nothing starts.

## Acceptance criteria

- [x] The behaviour the summary describes holds, with a unit or acceptance test that fails without the fix.
- [x] Workspace tests and `python3 scripts/verify.py` stay green.

## References

- Found during the acceptance harness work (scenario runner, kill points, levels, isolation).
- `crates/guest/agent-core/src/connection.rs`, `crates/guest/agent-core/tests/processes.rs`
