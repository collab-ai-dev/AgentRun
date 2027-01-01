---
id: 298
title: "The Linux agent has no file watches, which the guest wire defines"
type: feature
labels: [type/feature, area/guest, priority/p3]
status: closed
opened: 2027-01-01
closed: 2027-01-01
milestone: none
resolution: "fixed in 907e703b"
---

## Summary

The operation `watch_files` and its events are in the guest wire, and `docs/guest/linux-agent.md` says how a watch behaves. No agent serves them.

## Motivation

A client that waits for a file has to ask for it again and again.

## Current behavior

- The Linux agent answers `unsupported` ("this guest does not run `watch_files` yet").
- The client side (`WatchStream` in `crates/common/guest-client`) and the bound of 64 watches (`AgentBounds::watches`) exist and are used by nothing.

## Proposed solution

One inotify descriptor for each watch, read by a task of its own; the tree is recorded before the answer, at most 65,536 entries; on an overflow of the queue the tree is compared with the record. The watch ends with its connection.

## Alternatives considered

Take the operation out of the wire: the facade's watches go through the SDK daemon, so the native SDK alone would lack them.

## Acceptance criteria

- [x] A file made, changed, renamed and removed under a watched tree is told once each, in order.
- [x] A watch whose queue overflowed misses no file that is there at the end.
- [x] A tree past the bound is refused.

## References

- `docs/guest/linux-agent.md`, section "Files, watches and forwards"
- Related: issue 0099 (workspaces)
