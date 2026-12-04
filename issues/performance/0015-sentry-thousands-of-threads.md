---
id: 15
title: "Sentry: Processes.ThousandsOfThreads takes ~116 s against 13.8 s native under TCG"
type: performance
labels: [type/performance, area/sentry, platform/x86_64, priority/p3, needs/x86-kvm]
status: open
opened: 2026-12-04
milestone: S9
---

## Summary

gVisor's `processes_test` case `Processes.ThousandsOfThreads` runs about 116 s under the sentry
against 13.8 s on native Linux, both under TCG (emulated x86_64 on this Mac). The cost is in thread
creation. In the regression sample it is killed at the case's timeout (status 137). TCG distorts
the ratio; it needs a measurement on a real switcher host before any change.

## Environment

- Commit: `54f7ed9` (sentry round 3) and later.
- Host: Apple M3, macOS 26.5.2; Lima VM `agentrun` (aarch64) running an x86_64 guest with the
  patched switcher kernel under QEMU TCG (no KVM for x86_64 on this host).

## Workload and method

gVisor syscall test `processes_test`, case `Processes.ThousandsOfThreads`, run once natively in the
TCG guest and once under the sentry on the switcher kernel, by the sentry's gVisor regression
runner.

## Measurements

| Case | Measured (sentry) | Baseline (native, same TCG guest) | Ratio |
|---|---|---|---|
| `Processes.ThousandsOfThreads` | ~116 s | 13.8 s | ~8.4x |

```text
processes_test  Processes.ThousandsOfThreads  status 137   (regression sample x1)
```

## Target

Within the sentry's cost budget against native (`docs/sentry/costs.md`) on a real x86_64 host with
the switcher kernel; passes within the case's timeout.

## Analysis

Reported: the time goes to thread creation; which part of it (the sentry's task setup, the
switcher's state, the host thread) is not profiled. Under TCG every host system call and page fault
is emulated, so per-thread setup costs are inflated by an unknown factor; the ratio on real
hardware is not known.

## Proposed next steps

1. Measure on a real switcher host (issue 0017). Stop here if within budget.
2. Otherwise profile thread creation (`perf` on the sentry) and pool or pre-create host threads.

## Acceptance criteria

- [ ] A measurement on a real x86_64 switcher host is recorded here.
- [ ] The case passes and its ratio to native is within the cost budget, or the budget page records
      why not.

## References

- `crates/sentry/sentry-kernel/src/task/`, `crates/sentry/sentry-kernel/src/spawn.rs`
- `docs/sentry/costs.md`, `docs/sentry/memory-and-processes.md`, `docs/sentry/gates.md`
- Issue 0017
