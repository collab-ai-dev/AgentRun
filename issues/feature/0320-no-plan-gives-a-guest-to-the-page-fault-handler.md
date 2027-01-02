---
id: 320
title: "No plan gives a guest to the page fault handler"
type: feature
labels: [type/feature, area/node, priority/p3]
status: closed
opened: 2027-01-01
closed: 2027-01-02
milestone: none
resolution: "built, and run over real guests: `further.38-paged-without-devices`"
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

## State

Built. A node whose remote process presents no block device gives a guest's remote memory to a pager where `remote_memory.userfaultfd` is on. Firecracker alone loads a snapshot over a pager.

On 2027-01-02, x86_64, nested KVM, Linux 6.8:

- The scenario `further.38-paged-without-devices` passed each of its five runs, over two nodes whose driver of devices takes no command and a remote process with the rights of its unit. A guest writes files on the first node, and its published snapshot is restored on the second, which has nothing of it. The remote process is replaced in the middle of the reading, and the guest reads what it wrote: in one run the first process served 7,406 pages and the next one 18,217.
- The guest removes a file of 24 MiB and is paused. Every page that the handler's records name as given back is a hole in the checkpoint's own layer: 40,796 pages in one run, 37,388 in another. It resumes from that checkpoint and reads the files it kept, goes through two more pauses with new writes between them, and its last snapshot restores on the first node. (These pages were checked in the last two of the five runs.)
- As root: the pager's 124 tests and its 2 over a real guest, the remote process's 2 for a paged guest, and the 18 of the system calls.

## Acceptance criteria

- [x] With the setting on and no device, a paused sandbox of another node resumes here and its guest reads what it wrote.
- [x] The guest goes on when the remote process is replaced under it.
- [x] Its next pause holds every page that it wrote and no page that it gave back.
- [x] The handler's suite passes on the functionally qualified host kernel (6.8); any other kernel is qualified by the acceptance suites before it carries tenants.
- [x] The setting is off by default, and a host that gives no `userfaultfd` refuses it with the kernel's reason.

## References

- `docs/node/memory/layers.md`, the section on the handler
- `crates/runtime/pager/tests/guest.rs`
- Related: issue 0289
