---
id: 320
title: "No plan gives a guest to the page fault handler"
type: feature
labels: [type/feature, area/node, priority/p3]
status: open
opened: 2027-01-01
milestone: none
---

## Summary

The handler of a guest's page faults (`userfaultfd`) is whole and has a suite over a real guest, and nothing of the node starts it: a restore over remote parts of a memory needs a block device in user space.

## Motivation

A host without `ublk` can restore from local files only. Each supported kernel has `ublk`, so no host is known that needs this today.

## Current behavior

- The remote process refuses a memory backing that names no device: "the userfaultfd pager is off" (`open_memory`, `crates/runtime/remote/src/driver/mod.rs`).
- The control process chooses a memory device or local files for each start, and never the handler.
- Two rows of `scripts/linux-suites.sh` ("node pager", "pager takeover") have no test for this reason.
- The handler's suite ran on Linux 6.8 alone.

## Proposed solution

1. The control process names the handler where a start needs remote parts, the host has no device for them and `remote_memory.userfaultfd` allows it.
2. The remote process opens such a backing: it expects the VMM by its process and account, answers once the handler is armed, and a replacement process takes each over by its records.
3. A capture of such a guest is a Diff, with the discarded pages of the handler's records.
4. The read record of the run goes on with what the handler read, so that the next restore plays it back.

## Alternatives considered

Leave it as it is, for a later host. The handler then has its suite as its only user.

## Acceptance criteria

- [ ] With the setting on and no device, a paused sandbox of another node resumes here and its guest reads what it wrote.
- [ ] The guest goes on when the remote process is replaced under it.
- [ ] Its next pause holds every page that it wrote and no page that it gave back.
- [ ] The handler's suite passes on each supported kernel.
- [ ] The setting is off by default, and a host that gives no `userfaultfd` refuses it with the kernel's reason.

## References

- `docs/node/memory/layers.md`, the section on the handler
- `crates/runtime/pager/tests/guest.rs`
- Related: issue 0289
