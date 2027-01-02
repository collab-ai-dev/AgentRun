---
id: 255
title: "The node file has no Landlock choice for the VMMs"
type: feature
labels: [type/feature, area/vmm, area/node, priority/p3]
status: closed
opened: 2026-12-24
closed: 2027-01-01
milestone: none
resolution: "wontfix: every VMM runs under its Landlock ruleset by design, and no setting turns it off"
---

## Summary

`node.landlock` covers the network process, the remote process and the egress workers. A VMM's ruleset has no key, so a drill cannot run the two cases beside each other and measure what the ruleset costs.

## Proposed solution

A key beside `node.landlock` with the same three values, read when a VMM is jailed.

## Decision

Not built. A VMM's ruleset is its only file boundary, and the design requires it on every node (decision D-18, `docs/decisions/register.md`). A key that turns it off would take that away for the sake of a measurement. What the ruleset costs can be read from the spawn times of the kernel's own trace. The drill library refuses a run that asks for another choice.

## Acceptance criteria

- [ ] A drill runs with `ACC_VMM_LANDLOCK` set and reads the ruleset of a jailed VMM.
- [x] The rows of `scripts/unported-steps.tsv` that name this issue are removed in the same change.

## References

- `scripts/unported-steps.tsv` and the `acc_unported` calls of the steps, which say what each lacks.
