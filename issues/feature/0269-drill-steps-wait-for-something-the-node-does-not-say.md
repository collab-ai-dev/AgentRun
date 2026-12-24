---
id: 269
title: "Drill steps wait for something the node does not say"
type: feature
labels: [type/feature, area/node, area/remote, area/harness, priority/p2]
status: open
opened: 2026-12-24
milestone: none
---

## Summary

These steps have their feature. They cannot run because no metric, log line or answer shows that it happened; an operator meets the same gap. `scripts/unported-steps.tsv` lists each step, and the reason beside its `acc_unported` call names the missing field or counter.

## Proposed solution

One observable for each, landed with the drill step that reads it: a counter before a log line; a line at `info` once for a change, never for a request; an ID in the line and never in a label.

## Acceptance criteria

- [ ] No row of `scripts/unported-steps.tsv` names this issue.
- [ ] The rows of `scripts/unported-steps.tsv` that name this issue are removed in the same change.

## References

- `scripts/unported-steps.tsv` and the `acc_unported` calls of the steps, which say what each lacks.
