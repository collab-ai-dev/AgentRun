---
id: 114
title: "A node's sandbox record never names its warm key"
type: bug
labels: [type/bug, area/control-plane, area/node, priority/p3]
status: closed
opened: 2026-12-11
milestone: M8
closed: 2026-12-11
resolution: "fixed in 81bc509"
---

## Summary

The node's record of a sandbox has a `warm_key` field (the design lists `warm_key?`), but `crates/runtime/node-api/src/record.rs` always sets it to `None`. A cell or a test that reads a stock row cannot learn the key it would take it by; the harness derives it the way a standalone node builds it.

## Environment

Branch `feat/kvm`. Found by code reading; the platform does not matter.

## Steps to reproduce

None recorded: the gap was found by reading the code against the design; no run reproduces it alone.

## Expected behavior

What the design describes, as the summary states it.

## Actual behavior

A node's sandbox record never names its warm key.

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
