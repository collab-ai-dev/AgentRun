---
id: 266
title: "A checkpoint's closure carries no network policy document, so a restore reads an inline policy from the control plane"
type: feature
labels: [type/feature, area/node, area/control-plane, priority/p2]
status: open
opened: 2026-12-24
milestone: none
---

## Summary

A node that restores or receives a sandbox with an inline network policy asks the store for the document. While the store is away such a restore cannot start, although everything else it needs is in the closure.

## Proposed solution

The document as an object of the closure, named by its digest, and the store as the second source.

## Acceptance criteria

- [ ] The steps "its new node read the policy from the checkpoint's closure" and "read no inline policy from the control plane" pass.
- [ ] The rows of `scripts/unported-steps.tsv` that name this issue are removed in the same change.

## References

- `scripts/unported-steps.tsv` and the `acc_unported` calls of the steps, which say what each lacks.
