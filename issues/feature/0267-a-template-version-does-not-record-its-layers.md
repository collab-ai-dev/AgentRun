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

## Acceptance criteria

- [ ] The layer steps of `scripts/managed-template-acceptance.sh` run and pass.
- [ ] The rows of `scripts/unported-steps.tsv` that name this issue are removed in the same change.

## References

- `scripts/unported-steps.tsv` and the `acc_unported` calls of the steps, which say what each lacks.
