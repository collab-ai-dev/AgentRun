---
id: 259
title: "A standalone node boots its configured tools drive in place and keeps no immutable copy of it"
type: feature
labels: [type/feature, area/node, priority/p3]
status: open
opened: 2026-12-24
milestone: none
---

## Summary

`vmm.tools_drive` is opened where the operator put it. Its tools store holds only the drives that managed template versions pin. A drive that is replaced under running guests changes what they read.

## Proposed solution

The import of the configured drive into the tools store at the start of the node, and guests that open the stored inode.

## Acceptance criteria

- [ ] The step "the tools drive shares its immutable store inode" of `scripts/cloudhv-acceptance.sh` runs and passes.
- [ ] The rows of `scripts/unported-steps.tsv` that name this issue are removed in the same change.

## References

- `scripts/unported-steps.tsv` and the `acc_unported` calls of the steps, which say what each lacks.
