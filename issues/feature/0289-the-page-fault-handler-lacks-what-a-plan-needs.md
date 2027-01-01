---
id: 289
title: "The page fault handler lacks the parts that a plan needs before it may name it"
type: feature
labels: [type/feature, area/node, priority/p3]
status: closed
opened: 2026-12-31
closed: 2027-01-01
milestone: none
resolution: "fixed in ce2ff6a2"
---

## Summary

A guest's memory can be served by handling its page faults in user space (`userfaultfd`) where a host has no block device in user space. The handler, its claims, its journal and its take-over are written, and nothing calls them outside tests.

## Motivation

A host without `ublk` can restore from local files only.

## Current behavior

- The remote process refuses such a backing: the handler is off.
- Four defects of the handler are repaired and have tests: a page discarded right after its fill, an install between the read of a discard and its record, a fill that the kernel refuses, and a take-over of another process or of a torn journal.
- Not there: the install half of a playback, the writer of the bitmap of discarded pages, a question to the host at the start of the process, and a suite over a real descriptor with a real guest.

## Proposed solution

Install a recorded plan behind the guest in windows, around the pages that are present; publish the bitmap from the journal; ask the host once at the start and refuse the setting with the kernel's reason; then a suite of a guest that reads, writes and gives pages back while the process is replaced.

## Alternatives considered

Take the handler out: hosts of the supported kernels have `ublk`, and the code has no user. It is some 2,000 lines with its tests.

## Acceptance criteria

- [x] It is decided whether the handler stays: it does, and is whole.
- [x] If it stays: the suite passes, with a bound on each fault, and the handler is off by default.

The suite ran on Linux 6.8 alone. The other supported kernels, and a plan of the node that uses the handler, are issue 0320.

## References

- `docs/node/memory/layers.md`, the section on the handler
- `crates/runtime/pager/src/fault.rs`, `succession.rs`, `handshake.rs`
