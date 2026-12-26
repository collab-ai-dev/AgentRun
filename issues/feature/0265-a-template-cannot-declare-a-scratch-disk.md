---
id: 265
title: "A template cannot declare a scratch disk"
type: feature
labels: [type/feature, area/node, priority/p3]
status: open
opened: 2026-12-24
milestone: none
---

## Summary

A node's template routes take only provider mount slots. A scratch disk's base file is built at the first create that names its size, which that create pays for.

## Proposed solution

A scratch slot in the template's record (`specs/` first), and the base built when the template is put.

## Acceptance criteria

- [ ] The three template steps of `scripts/scratch-disk-acceptance.sh` run and pass.
- [ ] The rows of `scripts/unported-steps.tsv` that name this issue are removed in the same change.

## References

- `scripts/unported-steps.tsv` and the `acc_unported` calls of the steps, which say what each lacks.
