---
id: 18
title: "R1 burst.simulated-50 and R2 replica-loss are CPU-bound on the nested development VM"
type: test-infra
labels: [type/test-infra, area/harness, platform/aarch64, priority/p2, needs/bare-metal]
status: open
opened: 2026-12-04
milestone: none
---

## Summary

Two acceptance scenarios fail on the nested aarch64 Lima VM because the host runs out of CPU, not
(as far as the runs show) because of a defect: `r1.burst.simulated-50` and `r2.replica-loss`. Their
results on this host do not say whether the code meets the scenario.

## What is not validated

- `r1.burst.simulated-50` (`crates/tools/bench/tests/acceptance/r1.rs`): a burst of 50 creates.
- `r2.replica-loss` (`crates/tools/bench/tests/acceptance/r2.rs`): a replica killed mid-burst; every
  answered create usable.

## Current environment and why it falls short

- Lima VM `agentrun` (`vz`, aarch64, nested KVM) on an Apple M3. The runs were reported as having
  3 vCPUs available; `limactl list` shows the VM configured with 6 CPUs and 14 GiB on 2026-12-04.
  The cell, two nodes, the egress workers, the guests and the harness all share those CPUs.
- Nested KVM adds exit costs to every guest boot.

## Required environment

A bare-metal Linux host of the release's host class (or at least a VM with dedicated cores well
above the scenario's concurrency), so that a failure is attributable to the code.

## Evidence

Firecracker backend on the Lima VM:

```text
r1.burst.simulated-50   fail  68.0 s   no create of the burst was served
r2.replica-loss         fail  153.6 s  a create the surviving replica answered: 503 capacity_unavailable: no node took the create before its deadline
r2.replica-loss         fail  152.0 s  (rerun) 503 capacity_unavailable: the nodes tried failed the create
```

Same run: R1 30 of 34 pass; R2 15 of 21 pass.

## Proposed next steps

1. Run both scenarios on a bare-metal host (issue 0017).
2. If they pass there, have the harness check available cores before these scenarios and mark them
   `needs-host` with the reason instead of failing.
3. If they fail there, open bugs.

## Acceptance criteria

- [ ] Both scenarios pass on a release-class host, or bugs are opened for their failures.
- [ ] On an undersized host the harness reports them as not runnable, with the reason.

## References

- `crates/tools/bench/tests/acceptance/r1.rs`, `crates/tools/bench/tests/acceptance/r2.rs`
- `docs/implementation/acceptance.md` (R1, R2)
