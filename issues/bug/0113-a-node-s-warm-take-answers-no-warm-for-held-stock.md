---
id: 113
title: "A node's warm take answers no_warm for stock a probe holds, so a cell never retries a held take at once"
type: bug
labels: [type/bug, area/control-plane, area/node, priority/p2]
status: closed
opened: 2026-12-11
milestone: M8
closed: 2026-12-11
resolution: "fixed in 81bc509"
---

## Summary

`POST /internal/v1/warm:take` turns every `EngineError::NoWarm { .. }` into `{"outcome": "no_warm", "error": null}`. The engine answers `NoWarm { stock_held: true }` when a probe holds every idle stock of the key, and the design answers `stock_held` there, retryable at once. The API server takes stock only over this route, and treats any answer but `taken` as "try the next node". So it never retries a probe-held take at once.

## Environment

Branch `feat/kvm`. Found by code reading; the platform does not matter.

## Steps to reproduce

None recorded: the gap was found by reading the code against the design; no run reproduces it alone.

## Expected behavior

What the design describes, as the summary states it.

## Actual behavior

A node's warm take answers no_warm for stock a probe holds, so a cell never retries a held take at once.

## Logs and evidence

None: the evidence is the code path the summary names.

## Analysis

Inferred from code reading; marked as a hypothesis until a run confirms it. Resolved: fixed in 81bc509.

## Proposed next steps

None: fixed in 81bc509.

## Acceptance criteria

- [x] Fixed in 81bc509.

## References

- Found during the latency and density work on restores and pools.
- Fix: `81bc509`.
