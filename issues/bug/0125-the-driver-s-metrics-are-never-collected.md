---
id: 125
title: "The VMM driver's metrics are never collected: process_pool_* and vmm_restore_reads_total never reach /metrics"
type: bug
labels: [type/bug, area/vmm, area/node, priority/p3]
status: closed
opened: 2026-12-11
milestone: M8
closed: 2026-12-11
resolution: "fixed in 083d1fa"
---

## Summary

No runtime code calls the driver's `collect_metrics`. So the process pool's families (`process_pool_available`, `process_pool_claims_total{outcome}` and the others in `docs/operations/metrics.md`) and `vmm_restore_reads_total` never reach the node's `/metrics`. A pool's hits and misses cannot be seen, which hid issue 0115.

## Environment

Branch `feat/kvm`. Found by code reading; the platform does not matter.

## Steps to reproduce

None recorded: the gap was found by reading the code against the design; no run reproduces it alone.

## Expected behavior

What the design describes, as the summary states it.

## Actual behavior

The VMM driver's metrics are never collected: process_pool_* and vmm_restore_reads_total never reach /metrics.

## Logs and evidence

None: the evidence is the code path the summary names.

## Analysis

Inferred from code reading; marked as a hypothesis until a run confirms it. Resolved: fixed in 083d1fa.

## Proposed next steps

None: fixed in 083d1fa.

## Acceptance criteria

- [x] Fixed in 083d1fa.

## References

- Found during the latency and density work on restores and pools.
- Related: issue 0115.
- Fix: `083d1fa`.
