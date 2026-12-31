---
id: 91
title: "Encode and publication metrics are served by no process: agentrun_memory_encode_* and agentrun_publication_* are never registered"
type: bug
labels: [type/bug, area/remote, area/guest, area/publication, priority/p3]
status: closed
opened: 2026-12-11
closed: 2026-12-31
milestone: M8
resolution: "fixed in ec976d82 and 12b61cb0: both families are on the control process's page and on the remote process's"
---

## Summary

The encode's metrics (`agentrun_memory_encode_*`) and the publication steps' metrics (`agentrun_publication_*`) are counted in process memory, but no node process serves them. The control process's registry does not include them, and the remote process has no metrics endpoint. Operators cannot see encode failures or repairs, and V11's expected outcome cannot be checked on a real node because it names `agentrun_memory_encode_repairs_total`.

## Environment

Branch `feat/kvm`. Found by code reading; the platform does not matter.

## Steps to reproduce

None recorded: the gap was found by reading the code against the design; no run reproduces it alone.

## Expected behavior

What the design describes, as the summary states it.

## Actual behavior

Encode and publication metrics are served by no process: agentrun_memory_encode_* and agentrun_publication_* are never registered.

## Logs and evidence

None: the evidence is the code path the summary names.

## Analysis

Inferred from code reading; marked as a hypothesis until a run confirms it. Not yet fixed.

## Proposed next steps

- Build or fix what the summary names, in the crate it points to.
- Remove the fault string that names this issue from the scenario once it holds.

## Resolution

The control process registers both families, and the remote process serves a page of its own, on which they are too. A test of each reads the page a process serves and looks for the names. A gate compares the names of the metrics page of the design with the names in the code, in both directions.

## Acceptance criteria

- [x] The behaviour the summary describes holds, with a unit or acceptance test that fails without the fix.
- [x] Workspace tests and `python3 scripts/verify.py` stay green.

## References

- Found during the acceptance harness work (scenario runner, kill points, levels, isolation).
- `crates/runtime/daemon/src/control.test.rs`, `crates/runtime/remote/src/metrics.test.rs`
