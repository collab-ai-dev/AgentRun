---
id: 254
title: "A cell cannot choose the version of the egress adapter profile that its creates ask for"
type: feature
labels: [type/feature, area/control-plane, priority/p3]
status: open
opened: 2026-12-24
milestone: none
---

## Summary

A create that names no network asks its node for version 1 of the egress adapter profile, whatever the nodes serve. An operator can neither pin another version for such creates nor move a cell from one to the next.

## Proposed solution

A key of the API server's file that names the version, checked against what each node's report says it serves.

## Acceptance criteria

- [ ] The drills' step "the API server asks adapter profile N" runs for a version other than 1.
- [ ] The rows of `scripts/unported-steps.tsv` that name this issue are removed in the same change.

## References

- `scripts/unported-steps.tsv` and the `acc_unported` calls of the steps, which say what each lacks.
