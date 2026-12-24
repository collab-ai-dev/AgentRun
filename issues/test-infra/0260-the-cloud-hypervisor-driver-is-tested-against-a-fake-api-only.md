---
id: 260
title: "The Cloud Hypervisor driver's adoption and TAP attachment are tested against a fake API only"
type: test-infra
labels: [type/test-infra, area/vmm, area/harness, priority/p2, needs/x86-kvm]
status: open
opened: 2026-12-24
milestone: none
---

## Summary

`crates/runtime/cloudhv`'s driver tests replace the VMM by a fake HTTP API. No test adopts a real VMM on a TAP of its own network namespace, nor restores it into a second namespace.

## Proposed next steps

A test program for a KVM host that `scripts/cloudhv-driver-acceptance.sh` runs.

## Acceptance criteria

- [ ] The step of `scripts/cloudhv-driver-acceptance.sh` runs the program on a KVM host.
- [ ] The rows of `scripts/unported-steps.tsv` that name this issue are removed in the same change.

## References

- `scripts/unported-steps.tsv` and the `acc_unported` calls of the steps, which say what each lacks.
