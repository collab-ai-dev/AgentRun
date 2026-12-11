---
id: 105
title: "A standalone node binds no network when a create names none: the guest gets no egress, not the node's default network"
type: bug
labels: [type/bug, area/harness, area/guest, area/node, priority/p2]
status: closed
opened: 2026-12-11
milestone: M8
closed: 2026-12-11
resolution: "fixed in d2a6968 (a standalone create, warm profile or startup build that names no network runs under the node's default network)"
---

## Summary

On a standalone node, a public create can name no network while its tenant has no warm profile with a network for its source. Such a create is bound to no network at all. The design gives it the node's default network instead. The guest gets no egress, so the gap fails closed. The acceptance harness's latency levels name no network. As a result, their creates, restores and takes open no egress admission. sandbox-lab's benchmark opens one under its node's default network, so the two sets of numbers measure different work.

## Environment

Branch `feat/kvm`. Found by code reading; the platform does not matter.

## Steps to reproduce

None recorded: the gap was found by reading the code against the design; no run reproduces it alone.

## Expected behavior

What the design describes, as the summary states it.

## Actual behavior

A standalone node binds no network when a create names none: the guest gets no egress, not the node's default network.

## Logs and evidence

None: the evidence is the code path the summary names.

## Analysis

Inferred from code reading; marked as a hypothesis until a run confirms it. Resolved: fixed in d2a6968 (a standalone create, warm profile or startup build that names no network runs under the node's default network).

## Proposed next steps

None: fixed in d2a6968 (a standalone create, warm profile or startup build that names no network runs under the node's default network).

## Acceptance criteria

- [x] Fixed in d2a6968 (a standalone create, warm profile or startup build that names no network runs under the node's default network).

## References

- Found during the native network work.
- Fix: `d2a6968`.
