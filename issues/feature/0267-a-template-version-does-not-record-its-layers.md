---
id: 267
title: "A template version's record does not name its layers"
type: feature
labels: [type/feature, area/publication, area/control-plane, priority/p3]
status: open
opened: 2026-12-24
milestone: none
---

## Summary

The public record of a version published from a sandbox names its checkpoint and its root. Which layers it shares with the version it came from is readable only from its internal registration or from the objects themselves, so no drill and no tenant sees whether a publication stored a change or a whole disk.

## Proposed solution

The layers of the root chain, by digest and size, in the version's record.

## State

Every read of a version has `layers`, the base first, each by the digest of its manifest and the bytes that the origin stores of it, and `disk_digest`, the digest of the document of the root's own disk. They are read from the registration that the store keeps. The layer steps of the drill are written and compare a version with its source. They have not run on a host yet.

## Acceptance criteria

- [ ] The layer steps of `scripts/managed-template-acceptance.sh` run and pass.
- [x] The rows of `scripts/unported-steps.tsv` that name this issue are removed in the same change.

## References

- `scripts/unported-steps.tsv` and the `acc_unported` calls of the steps, which say what each lacks.
