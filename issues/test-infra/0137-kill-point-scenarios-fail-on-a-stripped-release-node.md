---
id: 137
title: "Kill-point scenarios fail on a release node: the release profile strips the symbols their debugger breaks on"
type: test-infra
labels: [type/test-infra, area/harness, area/node, priority/p3, needs/x86-kvm]
status: closed
opened: 2026-12-11
milestone: none
closed: 2026-12-11
resolution: "fixed in b0683ae (a kill-point scenario on a node whose binary names no kill point's symbol is refused as needs-symbols, not failed)"
---

## Summary

`r1.restart.unreached-kill-point` reports that its kill point is not armed when the acceptance runs a release node. A kill point is a debugger's breakpoint on the symbol of its function, and the release profile has `strip = "symbols"`, so the symbol is not there.

## What is not validated

Kill-point scenarios fail on a release node: the release profile strips the symbols their debugger breaks on.

## Current environment and why it falls short

The development Mac runs only the simulated backend; the real-backend runs need the x86_64 KVM acceptance host, one scenario at a time under the acceptance lock.

## Required environment

The x86_64 KVM acceptance host with the kit environment (`kit-fc.sh` or `kit-ch.sh`), and the host tools the scenario names.

## Evidence

The scenario reports the gap as a fault naming this issue.

## Proposed next steps

None: fixed in b0683ae (a kill-point scenario on a node whose binary names no kill point's symbol is refused as needs-symbols, not failed).

## Acceptance criteria

- [x] Fixed in b0683ae (a kill-point scenario on a node whose binary names no kill point's symbol is refused as needs-symbols, not failed).

## References

- Found during the acceptance harness work (scenario runner, kill points, levels, isolation).
- Scenarios: `r1.restart.unreached-kill-point` (`crates/tools/bench/tests/acceptance/`).
- Fix: `b0683ae`.
