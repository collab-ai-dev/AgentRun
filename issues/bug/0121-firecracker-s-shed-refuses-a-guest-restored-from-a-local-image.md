---
id: 121
title: "Firecracker's shed does not refuse a guest restored from a local image (latent)"
type: bug
labels: [type/bug, area/vmm, area/guest, area/node, priority/p3]
status: open
opened: 2026-12-11
milestone: M8
---

## Summary

Firecracker's `shed` refuses a restored guest by checking that its owner manifest's memory is not `MemoryState::Booted`, but a restore from a local image records `MemoryState::Booted { base: Some(image) }`. A shed asked of such a guest would run a free page hinting run on a restored guest, which the design forbids. Latent: found by reading the code; no node path asks a restored guest for a shed today.

## Environment

Branch `feat/kvm`. Found by code reading; the platform does not matter.

## Steps to reproduce

None recorded: the gap was found by reading the code against the design; no run reproduces it alone.

## Expected behavior

What the design describes, as the summary states it.

## Actual behavior

Firecracker's shed does not refuse a guest restored from a local image (latent).

## Logs and evidence

None: the evidence is the code path the summary names.

## Analysis

Inferred from code reading; marked as a hypothesis until a run confirms it. Not yet fixed.

## Proposed next steps

- Build or fix what the summary names, in the crate it points to.
- Remove the fault string that names this issue from the scenario once it holds.

## Acceptance criteria

- [ ] The behaviour the summary describes holds, with a unit or acceptance test that fails without the fix.
- [ ] Workspace tests and `python3 scripts/verify.py` stay green.

## References

- Found during the node disk, capture and memory work.
