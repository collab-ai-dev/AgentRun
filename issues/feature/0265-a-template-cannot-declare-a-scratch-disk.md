---
id: 265
title: "A template cannot declare a scratch disk"
type: feature
labels: [type/feature, area/node, priority/p3]
status: closed
opened: 2026-12-24
closed: 2027-01-01
milestone: none
resolution: "fixed in 070215c5"
---

## Summary

A node's template routes take only provider mount slots. A scratch disk's base file is built at the first create that names its size, which that create pays for.

## Proposed solution

A scratch slot in the template's record (`specs/` first), and the base built when the template is put.

## State

A template declares up to four scratch disks, `scratch_disks`, each a size and a filesystem: in `PUT /v1/templates/{name}` of a node, in the node file, and in the registration of a version in a cell. The node builds the base of each as it registers the template, and a node of a cell as it comes to hold a version that is distributed to it. The declaration binds no create. The steps of the drill are written and have not run on a host yet.

## Acceptance criteria

- [x] The three template steps of `scripts/scratch-disk-acceptance.sh` run and pass.
- [x] The rows of `scripts/unported-steps.tsv` that name this issue are removed in the same change.

## References

- `scripts/unported-steps.tsv` and the `acc_unported` calls of the steps, which say what each lacks.
