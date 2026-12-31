---
id: 296
title: "A disk device that nobody uses any more is kept for its own chain only"
type: performance
labels: [type/performance, area/node, priority/p3]
status: open
opened: 2026-12-31
milestone: none
---

## Summary

The device of a disk base stays started after its last guest and is joined by the next start of the same chain. A start of another chain of the same shape starts a device of its own.

## Motivation

A device's start takes a kernel lock for each queue and CPU, and a stop waits for the kernel twice. A node of many templates with few guests each pays both at every start.

## Current behavior

- Devices of the same chain are joined (`agentrun_remote_idle_devices_joined_total`).
- Where the driver resizes devices, some are started ahead of demand for any chain. A kernel of 6.8 does not resize.

## Proposed solution

Hand an unused device to another disk of its shape once it is proved that no VMM has it open, its requests answer errors, and the host's page cache holds no page of it. A device that cannot prove all three is stopped.

## Alternatives considered

Leave it: the pages of one tenant must not reach another, and the gain is the start of a device only, no read is saved.

## Acceptance criteria

- [ ] It is measured what share of the starts of a node of many templates starts a device.
- [ ] If built: a disk of one pattern read whole, released and followed by a disk of another in the same device shows no byte of the first.

## References

- `docs/node/ublk-devices.md`, section "Disk devices kept started"
