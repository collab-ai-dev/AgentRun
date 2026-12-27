---
id: 273
title: "A failed take of an offer keeps the charge of its stock until the next count"
type: bug
labels: [type/bug, area/control-plane, priority/p3]
status: closed
opened: 2026-12-27
milestone: none
closed: 2026-12-27
resolution: "fixed: the failed reply of a take names its stock and whether it ended, and the replica gives that charge back once"
---

## Summary

A queued create may be served by an idle sandbox that a node offers. Where the take of that offer fails after the node has picked the sandbox, the node ends it and answers `CreateFailed`, which names no sandbox. The scheduler places the create again, and nobody gives the charge of the ended stock back: the tenant holds one charge too many until the next count of its sandboxes, 30 s at most.

A take the API server sends itself does not have this gap: its answer names the stock and whether it ended.

## Expected behavior

The reply of a failed take names its stock and whether it ended, and the replica that placed the create gives that charge back once.

## Acceptance criteria

- [x] `CreateReply` of a take that failed names the stock and says whether it ended.
- [x] The charge goes back once, before the create's next attempt.
- [x] Stock whose end is not proven keeps its charge.

## References

- `crates/runtime/node-api/src/placement/offers.rs`: `run_take`, which drops the name.
- `crates/control-plane/placement/src/engine.rs`: the reply `Failed` of an attempt that takes stock.
- `crates/control-plane/api/src/quota.rs`: `QuotaGate::lost`.
