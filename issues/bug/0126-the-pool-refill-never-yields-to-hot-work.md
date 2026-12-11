---
id: 126
title: "The pool's refill never yields to hot work: begin_hot_work is never called"
type: bug
labels: [type/bug, area/vmm, area/node, priority/p3]
status: closed
opened: 2026-12-11
milestone: M8
closed: 2026-12-11
resolution: "fixed in 6a4d344"
---

## Summary

The VMM pool's refill is meant to step aside while the node serves hot work (creates and restores in flight), but nothing calls `begin_hot_work`. Since issue 0115's fix started the refill, a burst's creates and the refill's builds compete for the same CPUs and locks.

## Environment

Branch `feat/kvm`. Found by code reading; the platform does not matter.

## Steps to reproduce

None recorded: the gap was found by reading the code against the design; no run reproduces it alone.

## Expected behavior

What the design describes, as the summary states it.

## Actual behavior

The pool's refill never yields to hot work: begin_hot_work is never called.

## Logs and evidence

None: the evidence is the code path the summary names.

## Analysis

Inferred from code reading; marked as a hypothesis until a run confirms it. Resolved: fixed in 6a4d344.

## Proposed next steps

None: fixed in 6a4d344.

## Acceptance criteria

- [x] Fixed in 6a4d344.

## References

- Found during the latency and density work on restores and pools.
- Related: issue 0115.
- Fix: `6a4d344`.
