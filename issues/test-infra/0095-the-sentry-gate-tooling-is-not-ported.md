---
id: 95
title: "The sentry's regression gate has no tooling: no driver, census, gVisor harness, runtime suites, gate reader or host check, so the gate cannot pass"
type: test-infra
labels: [type/test-infra, area/harness, area/guest, priority/p2, needs/x86-kvm]
status: open
opened: 2026-12-11
milestone: none
---

## Summary

M10 exits when "the gate passes in full", and R4's `Sentry` scenario has the same pass condition. The gate is a regression of QEMU guests: gVisor's syscall tests, the census with two fuzzes, the census of a tenant with no root, five runtime suites, lock order and the agent's drills, judged by a gate reader that prints `SENTRY REGRESSION PASSES`. None of that tooling is in the repository; only the census's two lists are, under `docs/`. `r4.sentry` therefore cannot pass. Neither can the eight harness-guest drills of `r4.oci`, which run in the census guest.

## What is not validated

The sentry's regression gate has no tooling: no driver, census, gVisor harness, runtime suites, gate reader or host check, so the gate cannot pass.

## Current environment and why it falls short

The development Mac runs only the simulated backend; the real-backend runs need the x86_64 KVM acceptance host, one scenario at a time under the acceptance lock.

## Required environment

The x86_64 KVM acceptance host with the kit environment (`kit-fc.sh` or `kit-ch.sh`), and the host tools the scenario names.

## Evidence

The scenario reports the gap as a fault naming this issue.

## Proposed next steps

- Build or fix what the summary names, in the crate it points to.
- Remove the fault string that names this issue from the scenario once it holds.

## Acceptance criteria

- [ ] `r4.sentry` runs on a real backend without a fault naming issue 0095.
- [ ] Workspace tests and `python3 scripts/verify.py` stay green.

## References

- Found during the acceptance harness work (scenario runner, kill points, levels, isolation).
- Scenarios: `r4.sentry`, `r4.oci` (`crates/tools/bench/tests/acceptance/`).
