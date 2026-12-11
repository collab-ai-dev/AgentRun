---
id: 88
title: "Network epoch retirement is not built: a node whose marks are spent refuses native creates until the host reboots"
type: feature
labels: [type/feature, area/guest, area/node, priority/p2]
status: open
opened: 2026-12-11
milestone: M8
---

## Summary

A node hands out one admission mark per admission from its configured range and never reuses one within an epoch. The design retires a spent epoch at the next start: 1. close every admission; 2. prove that no socket of the epoch remains; 3. begin the next epoch; 4. readmit every running guest. Only the ledger's parts and the socket-destroy primitive exist. Nothing runs the retirement.

## Motivation

The design describes the capability and a scenario or a release depends on it; without it the node or cell behaves as the title says.

## Current behavior

Network epoch retirement is not built: a node whose marks are spent refuses native creates until the host reboots.

## Proposed solution

Build the missing parts the summary lists, each with unit tests, and run the scenario that names this issue on a real backend.

## Alternatives considered

None.

## Acceptance criteria

- [ ] The behaviour the summary describes holds, with a unit or acceptance test that fails without the fix.
- [ ] Workspace tests and `python3 scripts/verify.py` stay green.

## References

- Found during the native network work.
