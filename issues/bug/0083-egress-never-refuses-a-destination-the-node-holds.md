---
id: 83
title: "The egress worker never asks whether the node holds a destination: a guest's allowed flow can reach the node's own addresses outside the deny set"
type: bug
labels: [type/bug, area/harness, area/guest, area/node, priority/p1]
status: closed
opened: 2026-12-11
milestone: M8
closed: 2026-12-11
resolution: "fixed in d93951c (the worker asks the kernel whether the node holds a flow's destination before any connect)"
---

## Summary

The design keeps a guest away from its own node by three rules. The first is that a proxied flow is refused when the node holds its destination, whatever the policy allows. The egress worker does not apply that rule: it judges a destination against the deny set and the policy, then dials it. Code reading suggests that a guest whose policy allows an address can reach a service the node listens on at that address, where the address lies outside the deny set. A run has not confirmed this. Such addresses include a public IPv4 or IPv6 address of the host, or a documentation-range address on a host link. This blocks the `r1.isolation` acceptance scenario and the M4 exit ("a guest cannot reach its node").

## Environment

Branch `feat/kvm`. Seen on the x86_64 KVM acceptance host with the Firecracker and Cloud Hypervisor kits.

## Steps to reproduce

On a real backend (the x86_64 KVM acceptance host, kit environment `kit-fc.sh` or `kit-ch.sh`):

```sh
acceptance --exact r1.isolation --test-threads 1 --nocapture
```

## Expected behavior

What the design describes, as the summary states it.

## Actual behavior

The egress worker never asks whether the node holds a destination: a guest's allowed flow can reach the node's own addresses outside the deny set.

## Logs and evidence

The scenario reports the fault that names this issue; its message carries the values it read.

## Analysis

Observed in a run. Resolved: fixed in d93951c (the worker asks the kernel whether the node holds a flow's destination before any connect).

## Proposed next steps

None: fixed in d93951c (the worker asks the kernel whether the node holds a flow's destination before any connect).

## Acceptance criteria

- [x] Fixed in d93951c (the worker asks the kernel whether the node holds a flow's destination before any connect).

## References

- Found during the native network work.
- Scenarios: `r1.isolation` (`crates/tools/bench/tests/acceptance/`).
- Fix: `d93951c`.
