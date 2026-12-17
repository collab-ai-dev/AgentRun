---
id: 232
title: "Firecracker's API calls wait for a worker of the node's runtime: each is a task with its own connection and HTTP handshake while the restore's thread waits"
type: performance
labels: [type/performance, area/vmm, priority/p2, needs/x86-kvm]
status: in-progress
opened: 2026-12-17
milestone: M8
---

## Summary

A Firecracker call made each exchange a task of the node's async runtime. The task connected,
ran an HTTP/1.1 handshake, then sent and read. The restore's thread, a blocking thread of the same
runtime, waited on a channel for the answer. A restore's load sends up to five calls in turn. Under
a burst every one of them waits for a runtime worker that the burst's other requests also keep busy.

## Restored from feat/align

This record was issue 0197 on feat/align (`d520c429`). The rebuild of feat/align onto main (`3d02b73`) dropped
the file, and another branch has since taken its number, so it is restored here as 0232.

What main carries (`a8188cb6`, branch `feat/vmtest`): the fix's shape. `crates/vmm/firecracker/src/api/client.rs` runs
each exchange on its calling thread (the node runs each driver call on a blocking thread), and `ApiConnection` keeps
one connection across a restore's calls before its guest runs. The main repair is hardening that client on this branch:
its reads and writes do not retry `EINTR`, which a graceful stop's signal or a debugger's stop raises (a pause under the
restart scenarios' debugger ended `vmm_failed`); a socket timeout answered `EINVAL` on macOS fails the call; a chunked
answer or a status outside 100 to 599 is not refused; and a connection that read past its answer is kept.

## Environment

The x86_64 KVM acceptance host, feat/align.

## Workload and method

Bursts of Firecracker restores, timed by the node's phases.

## Measurements

The record's own numbers did not survive the rebuild.

## Target

A restore's API calls cost their exchange alone, with no wait for a runtime worker.

## Analysis

As the summary says.

## Proposed next steps

- Retry `EINTR` in every read, write and `sendmsg`; let `EINVAL` from a timeout pass; refuse chunked answers and
  statuses outside 100 to 599; keep a connection only when its answer ended exactly at its length.

## Acceptance criteria

- [ ] A pause interrupted by a signal ends as the VMM answered, not `vmm_failed`.
- [ ] Workspace tests and `python3 scripts/verify.py` stay green.

## References

- Design: `docs/vmm/firecracker.md`.
- Code: `crates/vmm/firecracker/src/api/client.rs`.
- Related: issues 0180, 0230.
