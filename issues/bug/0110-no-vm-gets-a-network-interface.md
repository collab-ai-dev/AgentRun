---
id: 110
title: "No VM gets a network interface: every spec the node builds has no NIC, so a sandbox's native network binding reaches no guest"
type: bug
labels: [type/bug, area/vmm, area/guest, area/node, priority/p0, needs/x86-kvm]
status: closed
opened: 2026-12-11
milestone: M8
closed: 2026-12-11
resolution: "fixed in d2a6968 (a boot that binds a native network takes the node's guest NIC and names its guest link on the line; a Cloud Hypervisor restore takes its lent TAP queue)"
---

## Summary

On a real backend, a guest has only `lo`, even when its create names a native network and the node builds the slot, the admission and the kernel gates for it. Every VM spec the node builds has `nics: Vec::new()`, and no production code ever builds a `Nic`. So no TAP is lent, the VMM gets no network device, and native egress, isolation and live policy updates reach no guest.

## Environment

Branch `feat/kvm`. Found by code reading; the platform does not matter.

## Steps to reproduce

None recorded: the gap was found by reading the code against the design; no run reproduces it alone.

## Expected behavior

What the design describes, as the summary states it.

## Actual behavior

No VM gets a network interface: every spec the node builds has no NIC, so a sandbox's native network binding reaches no guest.

## Logs and evidence

None: the evidence is the code path the summary names.

## Analysis

Inferred from code reading; marked as a hypothesis until a run confirms it. Resolved: fixed in d2a6968 (a boot that binds a native network takes the node's guest NIC and names its guest link on the line; a Cloud Hypervisor restore takes its lent TAP queue).

## Proposed next steps

None: fixed in d2a6968 (a boot that binds a native network takes the node's guest NIC and names its guest link on the line; a Cloud Hypervisor restore takes its lent TAP queue).

## Acceptance criteria

- [x] Fixed in d2a6968 (a boot that binds a native network takes the node's guest NIC and names its guest link on the line; a Cloud Hypervisor restore takes its lent TAP queue).

## References

- Found during the native network work.
- Fix: `d2a6968`.
