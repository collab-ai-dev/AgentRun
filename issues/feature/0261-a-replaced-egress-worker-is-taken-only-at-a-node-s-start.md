---
id: 261
title: "A replaced egress worker executable is offered to the supervisor only when the node starts"
type: feature
labels: [type/feature, area/node, priority/p3]
status: open
opened: 2026-12-24
milestone: none
---

## Summary

`agentrund` hands the installed worker executable to its egress supervisor once, at its start. A release that replaces the file reaches no new worker group before the control process restarts, and no log line says that a candidate was refused.

## Proposed solution

A look at the installed executable when a worker group is made, the self-test of a changed one, and a line for a refused candidate.

## Acceptance criteria

- [ ] The step "failed egress candidate is rejected without replacing the active version" of the native egress drill runs.
- [ ] The rows of `scripts/unported-steps.tsv` that name this issue are removed in the same change.

## References

- `scripts/unported-steps.tsv` and the `acc_unported` calls of the steps, which say what each lacks.
