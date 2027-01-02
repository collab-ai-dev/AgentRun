---
id: 260
title: "The Cloud Hypervisor driver's adoption and TAP attachment are tested against a fake API only"
type: test-infra
labels: [type/test-infra, area/vmm, area/harness, priority/p2, needs/x86-kvm]
status: closed
opened: 2026-12-24
closed: 2027-01-01
milestone: none
resolution: "further.32-guest-network-over-restarts passes on both VMMs"
---

## Summary

The driver tests of `crates/vmm/cloud-hypervisor` replace the VMM by a fake HTTP API. No test adopts a real VMM on a TAP of its own network namespace, nor restores it into a second namespace.

## What is there

The scenario `further.32-guest-network-over-restarts` has it on a whole node, for either VMM. A guest reads a witness outside the host over its TAP. The control process is killed, and the next one adopts the VMM, which alone holds the TAP's queue. That process pauses the guest and resumes it. Then the guest is paused, the node stops, and the host loses the node's namespaces, links and tables. The node makes a new hub and restores the guest on a TAP there. The guest reads the witness after each step.

## Proposed next steps

None.

## Acceptance criteria

- [x] The scenario passes on a KVM host with Cloud Hypervisor.
- [x] The rows of `scripts/unported-steps.tsv` that name this issue are removed in the same change.

## References

- `crates/tools/bench/tests/acceptance/isolation.rs`, `network_over_restarts`.
