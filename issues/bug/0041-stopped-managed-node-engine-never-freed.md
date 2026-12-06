---
id: 41
title: "A stopped managed node's engine and store are never freed: its archive calls hold the interfaces that hold the engine"
type: bug
labels: [type/bug, area/node, area/harness, platform/macos, priority/p1]
status: closed
opened: 2026-12-06
closed: 2026-12-06
resolution: fixed in b6232bc
milestone: M3
---

## Summary

On a managed node, the engine holds its archive calls to the cell (`CellArchives`). They held the
node's interfaces (`NodeApi`) through an `Arc<OnceLock<NodeApi>>`, and the interfaces hold the
engine. That reference cycle meant a stopped control process never freed its engine. Its node
store's connections, its diagnostics writer and its network plane's writer thread lived until the
process exited. A standalone node has no archive calls and was freed.

## Observed

- The simulated acceptance suite, which runs every scenario's nodes in one test process, failed
  `r1.cli.lifecycle`, `r1.cli.pause-resume` and `r2.cli.lifecycle` with `run the CLI: Bad file
  descriptor (os error 9)`, when they ran late in the suite. They passed alone, and the
  failure reproduced at the branch's last commit.
- The failure was in `posix_spawn` itself. The test process held more than 10,300 descriptors,
  and macOS refuses a spawn whose standard-stream pipe is numbered above `OPEN_MAX` (10,240).
- Of 4,700 descriptors sampled mid-run, 3,216 were the `live-N.sqlite` shards of node stores
  whose directories had already been removed: 14 connections per shard, per node. A stack sample
  showed 27 `diagnostics-writer` and 27 `net-writer` threads with only two nodes alive.
- After a stopped node and its runtime were dropped, two strong references to its engine
  remained. Recorded at their clone, both came from `NodeApi::new`: the shared state's engine and
  its placement actor's.

## Resolution

- `agentrun-node-api` gains `WeakNodeApi` (`NodeApi::downgrade`, `WeakNodeApi::upgrade`). The
  control process hands the archive calls a weak handle, and an archive call made after the
  interfaces are gone answers that they are gone.
- With the cycle broken, a stopped node's engine is freed within two seconds of its runtime's
  drop. Its store, its diagnostics writer and its network plane's writer go with it.
- The whole simulated acceptance suite passes: 83 scenarios, with the test process's descriptors
  steady at 1,700 to 2,300 where they used to climb past 10,000.

## Acceptance criteria

- [x] A stopped managed control process's interfaces, and so its engine, are freed once the
      process and its runtime are gone (`crates/runtime/daemon/tests/cell.rs`; the check fails
      without the fix).
- [x] The simulated acceptance suite passes whole on macOS.

## References

- `crates/runtime/daemon/src/cell.rs` (`CellArchives`), `crates/runtime/daemon/src/control.rs`
  (`cell_archives`, the interfaces), `crates/runtime/node-api/src/server.rs` (`WeakNodeApi`)
