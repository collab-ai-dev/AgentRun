---
id: 269
title: "Drill steps wait for something the node does not say"
type: feature
labels: [type/feature, area/node, area/remote, area/harness, priority/p2]
status: closed
opened: 2026-12-24
milestone: none
closed: 2026-12-25
resolution: "each step reads a counter, a phase or a log field, or was dropped where the design does something else; no row names this issue"
---

## Summary

These steps have their feature. They cannot run because no metric, log line or answer shows that it happened; an operator meets the same gap. `scripts/unported-steps.tsv` lists each step, and the reason beside its `acc_unported` call names the missing field or counter.

## Proposed solution

One observable for each, landed with the drill step that reads it: a counter before a log line; a line at `info` once for a change, never for a request; an ID in the line and never in a label.

## Acceptance criteria

- [x] No row of `scripts/unported-steps.tsv` names this issue.
- [x] The rows of `scripts/unported-steps.tsv` that name this issue are removed in the same change.

## References

- `scripts/unported-steps.tsv` and the `acc_unported` calls of the steps, which say what each lacks.

## What was dropped

- The paused sandbox an evacuation moves: its new node restores it and pauses it again, so it does start a VM.
- The pager's removal journal: a memory backing is a device and has none.

## What is not validated

The shell cell drills have not run with these steps (no host here runs a cell of several nodes). Each new check that decides something was run over a sound and a broken stand-in (`scripts/drill-checks.test.py`), and the node's lines and counters have unit tests. A publication's deadline is waited for only with `ACC_PUBLICATION_DEADLINE=1`: it is half an hour.
