---
id: 331
title: "Twenty-one scenarios wait for load runs, other hosts or a host tool"
type: test-infra
labels: [type/test-infra, area/harness, area/vmm, platform/x86_64, priority/p2, needs/x86-kvm]
status: open
opened: 2027-01-02
milestone: none
---

## Summary

Every acceptance scenario has a body for a real backend now, and 147 of 193 pass on both VMMs (issue 0082). Twenty
were never run on the KVM host, and one fails there for a tool that the host lacks.

## What is not validated

- **Load**, put off on the host that the lab shares: `r1.burst.1000`, `r1.churn`, `r2.churn`, `r1.density.smoke`,
  `r1.warm-stock.take-burst`, `r1.measure.levels`, `r2.cold-restores` (issue 0164), `r2.e2b.cost`, and the three peer
  forks `r2.fork.peer`, `r2.fork.peers-off` and `r2.fork.peer-refused`, each of which opens 16 or more guests.
- **A full or busy node**: `r3.evacuation.full-targets` (targets that sold 95 % of their memory) and `r3.protected-guests`
  (a node full of busy protected guests).
- **Other hosts and images**: `r3.pvm` needs a PVM host; `r4.windows-macos-android`, `r4.desktops`, `r4.sentry` and
  `r4.oci` need their guest images and hosts (issues 0017, 0093, 0094).
- **Groups of scenarios that ran one by one**: `r1.isolation` (its nine parts pass on both VMMs) and
  `r3.cloud-hypervisor` (the R1 scenarios that Cloud Hypervisor admits, each run there).
- **A host tool**: `further.15-virtio-fs` fails on Cloud Hypervisor because the host has no `virtiofsd`.

## Current environment and why it falls short

The KVM host is a virtual machine of 12 processors and 24 GiB with nested KVM that others use too: it runs functional
checks, a few guests at a time, and takes no packages or downloads for this work.

## Required environment

A host of its own for the load runs, with the processors and memory each scenario names; a PVM host; the R4 guest
images; `virtiofsd` on the host of the virtio-fs scenario.

## Evidence

The last runs of every scenario, up to 2027-01-02, are in issue 0082.

## Proposed next steps

1. Run the load scenarios on a host of their own, their counts set for that host.
2. Run `further.15-virtio-fs` where `virtiofsd` is installed.
3. Run `r3.pvm` and the R4 scenarios once their hosts and images exist.

## Acceptance criteria

- [ ] Each scenario named above has a recorded run on the backends it admits.

## References

- Issue 0082, issue 0164, issue 0017
