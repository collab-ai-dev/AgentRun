---
id: 12
title: "Root-disk export: reference a registered template's layers, and capture a root served from a device"
type: feature
labels: [type/feature, area/publication, area/node, priority/p2]
status: open
opened: 2026-12-04
milestone: M6
---

## Summary

The persistent root-disk checkpoint (and a template publication's frozen cut) encodes the root's
held chain over its base. Two gaps:

1. A registered template's layers are **sent again** instead of referenced: a device base's
   descriptor names only the assembly digest of the chain it serves, and the node keeps no map from
   that digest to a chain document, so it cannot name the template's layers.
2. A root **served from a device** is refused (`unsupported`) before the guest is touched, for the
   same reason. Only a root over a file base is captured.

## Motivation

- Re-sending the template's layers on every capture multiplies upload bytes and publication-store
  space by the number of sandboxes of the template.
- Served roots are the density path (no local assembly copy); sandboxes on them cannot take
  root-disk checkpoints or publish templates.

## Current behavior

- `crates/runtime/node/src/entry/rootfs_cut.rs`: the refusal "a root-disk checkpoint of a root
  served from a device".
- A root over a file base: its base is linked into the hold (or copied across filesystems) and
  encoded as the chain's first layer under its content name; the publication store's index reuses
  that layer at later captures of the same node.
- `docs/decisions/open-questions.md`, "A root served from a device has no chain document to encode
  over" and "The frozen cut on Cloud Hypervisor".

## Proposed solution

Keep, on the node, a map from a served chain's assembly digest to its chain document (written when
the node assembles or is told the chain at pull or start), and carry the template's chain document
in the frozen cut. The encode then references the template's layers by digest and encodes only the
sandbox's own layers; a served root becomes capturable.

## Alternatives considered

- Resolve the assembly digest through the cell's catalog at capture time: adds a cell round trip
  and a failure mode to every capture.

## Acceptance criteria

- [ ] A root-disk checkpoint of a sandbox over a registered template uploads only the sandbox's
      layers; its manifest references the template's layers.
- [ ] A root served from a device is captured instead of refused.
- [ ] A template publication with a served root's frozen cut succeeds on Firecracker and Cloud
      Hypervisor.

## References

- `crates/runtime/node/src/entry/rootfs_cut.rs`, `crates/runtime/node/src/entry/maintenance.rs`,
  `crates/runtime/node/src/entry/publish_template.rs`
- `docs/node/disks/chains.md` ("The persistent root-disk checkpoint", "Frozen cuts")
- `docs/decisions/open-questions.md`: sections named above
- Commits `af91b18`, `a2b5bd3`, `54cc3f4`
