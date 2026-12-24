---
id: 255
title: "The node file has no Landlock choice for the VMMs"
type: feature
labels: [type/feature, area/vmm, area/node, priority/p3]
status: open
opened: 2026-12-24
milestone: none
---

## Summary

`node.landlock` covers the network process, the remote process and the egress workers. A VMM's ruleset has no key, so a drill cannot run the two cases beside each other and measure what the ruleset costs.

## Proposed solution

A key beside `node.landlock` with the same three values, read when a VMM is jailed.

## Acceptance criteria

- [ ] A drill runs with `ACC_VMM_LANDLOCK` set and reads the ruleset of a jailed VMM.
- [ ] The rows of `scripts/unported-steps.tsv` that name this issue are removed in the same change.

## References

- `scripts/unported-steps.tsv` and the `acc_unported` calls of the steps, which say what each lacks.
