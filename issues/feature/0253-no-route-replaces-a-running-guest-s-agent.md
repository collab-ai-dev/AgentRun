---
id: 253
title: "No route replaces a running guest's agent: a new agent reaches a guest only with a tools release that a later boot pins"
type: feature
labels: [type/feature, area/guest, area/node, priority/p3]
status: open
opened: 2026-12-24
milestone: none
---

## Summary

A node cannot put a newer agent into a guest that runs. A fix of the agent therefore reaches a long-lived sandbox only when it boots again.

## Proposed solution

A control route that hands the new agent binary to the running one, an exec that keeps the sessions and the supervised commands, and a refusal when the wire major differs.

## Acceptance criteria

- [ ] The drills' step "the agent of a running guest is upgraded in place" runs and passes.
- [ ] The rows of `scripts/unported-steps.tsv` that name this issue are removed in the same change.

## References

- `scripts/unported-steps.tsv` and the `acc_unported` calls of the steps, which say what each lacks.
