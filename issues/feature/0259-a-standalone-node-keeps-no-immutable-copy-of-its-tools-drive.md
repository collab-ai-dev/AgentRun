---
id: 259
title: "A standalone node boots its configured tools drive in place and keeps no immutable copy of it"
type: feature
labels: [type/feature, area/node, priority/p3]
status: closed
opened: 2026-12-24
closed: 2027-01-01
milestone: none
resolution: "fixed in 3caeb597"
---

## Summary

`vmm.tools_drive` is opened where the operator put it. Its tools store holds only the drives that managed template versions pin. A drive that is replaced under running guests changes what they read.

## Current behavior

- At its start a node takes the configured drive into the pool of its tools store under the drive's digest, and its guests open that file (`hold_configured`, `crates/runtime/node/src/entry/pushed_tools.rs`). A drive that the operator replaces changes nothing for the guests that run.
- The step of `scripts/cloudhv-acceptance.sh` passes on a host with KVM.

## Proposed solution

The import of the configured drive into the tools store at the start of the node, and guests that open the stored inode.

## Acceptance criteria

- [x] The step "the tools drive shares its immutable store inode" of `scripts/cloudhv-acceptance.sh` runs and passes.
- [x] The rows of `scripts/unported-steps.tsv` that name this issue are removed in the same change.

## References

- `scripts/unported-steps.tsv` and the `acc_unported` calls of the steps, which say what each lacks.
