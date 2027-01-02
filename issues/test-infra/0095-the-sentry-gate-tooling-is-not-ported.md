---
id: 95
title: "The sentry's regression gate has no tooling: no driver, census, gVisor harness, runtime suites, gate reader or host check, so the gate cannot pass"
type: test-infra
labels: [type/test-infra, area/harness, area/guest, priority/p2, needs/x86-kvm]
status: closed
opened: 2026-12-11
closed: 2027-01-02
milestone: none
resolution: "The tooling is there since issue 0210; a full run of the gate stays with issues 0210 and 0017"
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

- [x] `r4.sentry` names no issue: the gate has its own runner, and the scenario stands for it in the list of R4.
- [x] Workspace tests and `python3 scripts/verify.py` stay green.

## Outcome (2027-01-02)

Issue 0210 ported the whole of it: `scripts/sentry-regression.sh` (the driver), `scripts/sentry-regression-gate.py` (the reader that
prints the verdict), `scripts/sentry-census/`, `scripts/sentry-syscall-tests/`, `scripts/sentry-runtime-tests/` and
`scripts/sentry-test-host.sh` (the host check). A full run of the gate passed with them (`pt97` of issue 0210). What is left is a full
run against a reference with a soak, and that is an open box of issue 0210 and a row of issue 0017.

## References

- Found during the acceptance harness work (scenario runner, kill points, levels, isolation).
- Scenarios: `r4.sentry`, `r4.oci` (`crates/tools/bench/tests/acceptance/`).
