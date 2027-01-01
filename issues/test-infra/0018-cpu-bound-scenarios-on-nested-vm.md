---
id: 18
title: "R1 burst.simulated-50 and R2 replica-loss are CPU-bound on the nested development VM"
type: test-infra
labels: [type/test-infra, area/harness, platform/aarch64, priority/p2, needs/bare-metal]
status: closed
opened: 2026-12-04
closed: 2027-01-01
milestone: none
resolution: "fixed in b106f18e"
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

## Measurements (2026-12-06)

Firecracker on the Lima VM (6 logical CPUs, 14 GiB), `r1.burst.simulated-50` with its burst sized
by `AGENTRUN_ACCEPTANCE_BURST`; the scenario now tallies its retryable refusals:

| Burst | Answered in | Served | Refused |
|---|---|---|---|
| 6 | 14.2 s | 6 | none |
| 12 | 100.5 s | 12 | none |
| 20 | 63.0 s | 0 | 20 `HOST_PRESSURE: the host is at critical pressure` |
| 50 (four runs) | 63.0 s | 0 or 1 | 19 or 20 `HOST_PRESSURE`, 30 `LEDGER_SHORT: vCPU short` |

At 20 the node admitted every create. Its 20 VMMs stayed runnable for 58 s (21 to 25 runnable
threads on 6 CPUs, each VMM at 20 to 100 % of a CPU) while host memory available fell by only
900 MiB. Every attempt's budget then ran out ("the attempt's budget ran out" in the node's log), and
the cell's retries found the vCPU ledger at its ceiling (critical pressure). The node's starts lane
holds at least 32 places (one per CPU, from 32 to 256), so on a host with fewer than 32 CPUs it
starts more guests at once than it has CPUs. Here, under nested KVM, that slows the guests' boots
far past the create budget instead of only delaying the last answer. Memory was never short.

## Harness check (2026-12-06)

`crate::real::needs_cpus` (`crates/tools/bench/tests/acceptance/real.rs`) answers a scenario as
`needs-host`, with the reason, on a real backend where the host has fewer logical CPUs
(`available_parallelism`) than the guests the scenario starts at once: for
`r1.burst.simulated-50`, its burst capped at the starts lane's floor (32); for `r2.replica-loss`,
its two bursts of 8 (16). The runner reports `needs-host` like `needs-linux` (ignored, not failed)
and counts it on the scoreboard. The simulated backend always runs both.

```text
r1.burst.simulated-50 needs-host 0.0 32 guests start at once and the host has 6 logical CPUs
r2.replica-loss needs-host 0.0 16 guests start at once and the host has 6 logical CPUs
r1.burst.simulated-50 pass 20.65            (AGENTRUN_ACCEPTANCE_BURST=6)
```

On macOS, on the simulated backend, both still pass.

## x86_64 bare-metal run (2026-12-08)

On a bare-metal x86_64 KVM host with 240 CPUs, both scenarios pass on Firecracker in a full
acceptance run (`--test-threads 1`): `r1.burst.simulated-50` serves its whole burst, and
`r2.replica-loss` answers every create usable. On Cloud Hypervisor `r2.replica-loss` failed for a
different reason, a node that refuses networked creates before its first egress group (issue
0069), not CPU.

## Proposed next steps

1. Run both scenarios on a bare-metal host (issue 0017).
2. Done: the harness checks available CPUs before these scenarios and marks them `needs-host`
   with the reason instead of failing (see "Harness check").
3. If they fail there, open bugs.

## Acceptance criteria

- [x] Both scenarios pass on a release-class host, or bugs are opened for their failures.
- [x] On an undersized host the harness reports them as not runnable, with the reason.

## References

- `crates/tools/bench/tests/acceptance/r1.rs`, `crates/tools/bench/tests/acceptance/r2.rs`
- `docs/implementation/acceptance.md` (R1, R2)
