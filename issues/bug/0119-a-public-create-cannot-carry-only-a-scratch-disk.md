---
id: 119
title: "A standalone public create cannot carry a scratch disk as its only mount: refused with live_fs and without it"
type: bug
labels: [type/bug, area/publication, area/node, priority/p2]
status: closed
opened: 2026-12-11
milestone: M8
closed: 2026-12-11
resolution: "fixed in 1f1d1e8 (a create names live_fs exactly when it names a provider's mount, on the standalone public route and through a cell)"
---

## Summary

On a standalone node, a public create whose only mount is a scratch disk (`ephemeral`) is refused both ways: with `live_fs`, because the mount plane calls a capture policy without a live mount invalid; without it, because the node's public API requires `live_fs` whenever `mounts` is named. The two rules come from two design pages that disagree, so a tenant cannot ask for a scratch disk through the public API of a standalone node at all. The node's own create (`POST /internal/v1/sandboxes`) takes the same disk.

## Environment

Branch `feat/kvm`. Found by code reading; the platform does not matter.

## Steps to reproduce

None recorded: the gap was found by reading the code against the design; no run reproduces it alone.

## Expected behavior

What the design describes, as the summary states it.

## Actual behavior

A standalone public create cannot carry a scratch disk as its only mount: refused with live_fs and without it.

## Logs and evidence

None: the evidence is the code path the summary names.

## Analysis

Inferred from code reading; marked as a hypothesis until a run confirms it. Resolved: fixed in 1f1d1e8 (a create names live_fs exactly when it names a provider's mount, on the standalone public route and through a cell).

## Proposed next steps

None: fixed in 1f1d1e8 (a create names live_fs exactly when it names a provider's mount, on the standalone public route and through a cell).

## Acceptance criteria

- [x] Fixed in 1f1d1e8 (a create names live_fs exactly when it names a provider's mount, on the standalone public route and through a cell).

## References

- Found during the cell, mounts and remote-process work.
- Fix: `1f1d1e8`.
