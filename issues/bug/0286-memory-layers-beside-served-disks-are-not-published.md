---
id: 286
title: "A checkpoint's memory is published without the layers over its base"
type: bug
labels: [type/bug, area/node, priority/p1]
status: closed
opened: 2026-12-31
closed: 2026-12-31
milestone: none
resolution: "fixed: memory layers are published over the chain of their base, and layers that no plan takes are refused"
---

## Summary

A sandbox whose disks are served from a published checkpoint and whose memory lies on the node as layers over a base file publishes that base alone. The publication succeeds. A restore from it gets the memory of the sandbox's first capture, not of the capture that was published. It concerns an archive, a move or a snapshot of such a sandbox after its second capture on the node.

## Environment

- Commit: `503081f1` (`feat/host-node`)
- Host: Linux x86_64, no virtual machine
- Backend: the node's own tests, whose driver is a fake
- Guest: none

## Steps to reproduce

1. Take a checkpoint that keeps memory layers over a base file of the node, beside disks that a published closure serves.
2. Publish it.

The test `memory_layers_beside_served_disks_are_published_with_their_base` does both. With the arm of the old code put back it fails.

## Expected behavior

The published memory holds every layer, the newest page of each address first. Where that cannot be made, the publication is refused.

## Actual behavior

The job has no plan for the memory. By the code, the publication then sends the files of the checkpoint's directory. The base is one of them. The layers lie in the node's hold, and nothing names them.

## Logs and evidence

```
test entry::publish::tests::memory_layers_beside_served_disks_are_published_with_their_base ... FAILED
panicked at crates/runtime/node/src/entry/publish.test.rs:809:36:
a memory plan
```

It was found by reading the code while the publication over a template's chain was built. No sandbox is known that lost memory by it.

## Analysis

The publication chose between two plans: one for memory that a device serves, and one for layers over a file. A checkpoint whose closure is served and whose memory is not took neither. The second plan was also given up in several cases with a warning, where the driver stated no layout or the encode failed, and the base went alone then as well.

## Acceptance criteria

- [x] Layers beside served disks are published over the chain of their base (`memory_layers_beside_served_disks_are_published_with_their_base`)
- [x] Layers whose base is gone are refused (`memory_layers_whose_base_is_gone_are_refused_never_sent_alone`)

## References

- [artifacts/encode.md](../../docs/artifacts/encode.md)
- `crates/runtime/node/src/entry/publish.rs`
