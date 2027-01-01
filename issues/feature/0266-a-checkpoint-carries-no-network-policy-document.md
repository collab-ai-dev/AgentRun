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

Done: every capture of a run under an inline policy writes the document's canonical bytes into the checkpoint as `network-policy`, and they are published with its files. A restore and a fork's child take them from the files of a checkpoint the node holds, else from the publication root, and ask the cell only for what the closure does not give. `agentrun_network_policy_content_reads_total{source="closure"}` counts them.

## Acceptance criteria

- [ ] The steps "its new node read the policy from the checkpoint's closure" and "read no inline policy from the control plane" pass on a host: both are written in `scripts/managed-cell-acceptance.sh` and have not run.
- [x] The rows of `scripts/unported-steps.tsv` that name this issue are removed in the same change.

## References

- `scripts/unported-steps.tsv` and the `acc_unported` calls of the steps, which say what each lacks.
