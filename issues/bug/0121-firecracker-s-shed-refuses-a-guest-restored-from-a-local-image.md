---
id: 121
title: "Firecracker's shed does not refuse a guest restored from a local image (latent)"
type: bug
labels: [type/bug, area/vmm, area/guest, area/node, priority/p3]
status: closed
opened: 2026-12-11
closed: 2027-01-01
milestone: M8
resolution: "fixed in b3fb1ff3"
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

Confirmed by a unit test. The manifest records a guest restored from a local image and a booted guest that was captured alike: booted, over a base. A shed is for a guest that stands on no image, as a startup build is before its capture, which is its only caller: any other guest is refused now.

## Proposed next steps

None.

## Acceptance criteria

- [x] The behaviour the summary describes holds, with a unit test that fails without the fix: `a_shed_of_a_guest_restored_from_a_local_image_is_refused_before_any_request`.
- [x] Workspace tests and `python3 scripts/verify.py` stay green: the tests of the changed crates, the lints of the workspace and the gates that build nothing, on 2027-01-01.

## References

- Found during the node disk, capture and memory work.
