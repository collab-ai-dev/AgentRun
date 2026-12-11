---
id: 94
title: "Desktops have no client surface: no desktop calls in the SDK or the CLI, and no browser page for the gateway"
type: feature
labels: [type/feature, area/guest, priority/p3]
status: open
opened: 2026-12-11
milestone: M8
---

## Summary

The server side of desktops is built: the guest helpers, the desktop protocol, the gateway, and the owner ingress's screen and pointer routes. The client side is not. The Rust SDK and the CLI have no desktop call, and nothing builds the page the gateway serves. A client can open no Windows desktop, read no screen and send no pointer action, accessibility request, native RDP tunnel or browser session through AgentRun's own clients, so `r4.desktops` has no way in.

## Motivation

The design describes the capability and a scenario or a release depends on it; without it the node or cell behaves as the title says.

## Current behavior

Desktops have no client surface: no desktop calls in the SDK or the CLI, and no browser page for the gateway.

## Proposed solution

Build the missing parts the summary lists, each with unit tests, and run the scenario that names this issue on a real backend.

## Alternatives considered

None.

## Acceptance criteria

- [ ] `r4.desktops` runs on a real backend without a fault naming issue 0094.
- [ ] Workspace tests and `python3 scripts/verify.py` stay green.

## References

- Found during the acceptance harness work (scenario runner, kill points, levels, isolation).
- Scenarios: `r4.desktops` (`crates/tools/bench/tests/acceptance/`).
