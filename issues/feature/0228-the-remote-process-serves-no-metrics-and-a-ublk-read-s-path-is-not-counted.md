---
id: 228
title: "The remote process served no metrics, and where a ublk read was served and what each step took were not counted"
type: feature
labels: [type/feature, area/remote, priority/p2]
status: in-progress
opened: 2026-12-17
milestone: M8
---

## Summary

Every family the remote process updates (`agentrun_remote_*`, the device stock, the pagers, the
origin client, publications) was counted and never served: no endpoint rendered the remote
process's registry, so `r2.cold-restores` reported `remote_families_exposed: false` and the ublk
work of issues 0221 to 0223 could not be read off a run. The read-path families the design names for
the ring threads (where a read was served, its wait for a pool thread, the time of each of its
steps) did not exist.

## Restored from feat/align

This record was issue 0193 on feat/align (`d520c429`). The rebuild of feat/align onto main (`3d02b73`) dropped
the file, and another branch has since taken its number, so it is restored here as 0228.

What main carries (`a8188cb6`, branch `feat/vmtest`): the remote process serves its registry on `remote.metrics_listen`
(127.0.0.1:2677 by default; `serve_metrics` in `crates/runtime/daemon/src/remote.rs`), and
`crates/runtime/ublk/src/metrics.rs` has `ublk_reads_total{path}`, `ublk_read_pool_wait_seconds`,
`ublk_read_step_seconds_total{step}` and `ublk_read_steps_total{step}`. The main repair is correcting what they measure
on this branch: the `pool` step records the wait for a pool thread instead of the pool thread's work, the `ring` step
counts declined tries, the thread gauges never go down, and a device start no longer logs its steps. The request
scheduler's families (in flight, waiting, started, promoted, queued, budgets and floors) are also being restored.

## Motivation

A burst's cold reads cannot be split into ring, pool, back and commit time, nor its fetches into scheduler classes,
without these families; the analyses of issues 0221 to 0223 and 0236 read them.

## Current behavior

Served, with the measurement faults above.

## Proposed solution

Record `pool` from a pool thread's first poll to its answer and `ring` only for an answered poll; move the thread gauges
by +1 and -1 as threads start and end; log a device start's steps; export the scheduler's families as the design lists
them.

## Alternatives considered

None.

## Acceptance criteria

- [ ] `r2.cold-restores` reports `remote_families_exposed: true` and the four read steps as the design defines them.
- [ ] Workspace tests and `python3 scripts/verify.py` stay green.

## References

- Design: `docs/node/remote-process.md` (metrics), `docs/operations/metrics.md` (the remote process's families).
- Code: `crates/runtime/daemon/src/remote.rs`, `crates/runtime/ublk/src/metrics.rs`,
  `crates/runtime/remote-reads/src/metrics.rs`.
- Related: issues 0221, 0222, 0223, 0236.
