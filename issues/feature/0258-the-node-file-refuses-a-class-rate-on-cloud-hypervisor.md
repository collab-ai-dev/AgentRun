---
id: 258
title: "The node's file refuses a class disk rate on the Cloud Hypervisor backend"
type: feature
labels: [type/feature, area/vmm, priority/p2]
status: closed
opened: 2026-12-24
closed: 2027-01-01
milestone: none
resolution: "fixed in cc083de3"
---

## Summary

The check of the node file refuses every rate of `[classes]` on the `cloud-hv` backend, although its driver (`crates/vmm/cloud-hypervisor/src/translate.rs`) sets a rate limiter from a sandbox's limits. A best-effort guest on that backend is held by its cgroup alone.

## Proposed solution

The refusal goes once a start, a restore and an adoption on that backend are shown to hold the class's rate.

## Acceptance criteria

- [x] The two disk ceiling steps of `scripts/cloudhv-acceptance.sh` run and pass.
- [x] The rows of `scripts/unported-steps.tsv` that name this issue are removed in the same change.

## References

- `scripts/unported-steps.tsv` and the `acc_unported` calls of the steps, which say what each lacks.
