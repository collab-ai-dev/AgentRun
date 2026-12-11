---
id: 127
title: "A node-file template never runs its hooks: its record says it has none, so no before_checkpoint or after_restore runs"
type: bug
labels: [type/bug, area/guest, area/publication, area/node, priority/p2]
status: closed
opened: 2026-12-11
milestone: M8
closed: 2026-12-11
resolution: "fixed in c8b289f (a node-file template's record takes the hooks its start declares, as a registered one does)"
---

## Summary

A template configured in the node file with a start that names `before_checkpoint` and `after_restore` hooks never runs either of them: after a snapshot the guest's record of hook runs is empty, and a take of frozen stock answers within a second of its restore. `register.rs` builds the configured template's record with `hooks: TemplateHooks::default()`, so the node believes it has none. Registered templates take theirs from the start (`registered.rs`, `StartShape::of`).

## Environment

Branch `feat/kvm`. Found by code reading; the platform does not matter.

## Steps to reproduce

None recorded: the gap was found by reading the code against the design; no run reproduces it alone.

## Expected behavior

What the design describes, as the summary states it.

## Actual behavior

A node-file template never runs its hooks: its record says it has none, so no before_checkpoint or after_restore runs.

## Logs and evidence

None: the evidence is the code path the summary names.

## Analysis

Inferred from code reading; marked as a hypothesis until a run confirms it. Resolved: fixed in c8b289f (a node-file template's record takes the hooks its start declares, as a registered one does).

## Proposed next steps

None: fixed in c8b289f (a node-file template's record takes the hooks its start declares, as a registered one does).

## Acceptance criteria

- [x] Fixed in c8b289f (a node-file template's record takes the hooks its start declares, as a registered one does).

## References

- Found during the cell, mounts and remote-process work.
- Fix: `c8b289f`.
