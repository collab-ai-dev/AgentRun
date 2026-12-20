---
id: 228
title: "The remote process served no metrics, and where a ublk read was served and what each step took were not counted"
type: feature
labels: [type/feature, area/remote, priority/p2]
status: closed
opened: 2026-12-11
milestone: M6
closed: 2026-12-17
resolution: fixed in 3d02b73 (the remote process serves its registry on `remote.metrics_listen`; the ublk read families) and in 394d781 (the read steps measure what the design defines, the thread gauges move both ways, a device start logs its steps, the scheduler's families and the device read failures are counted) and in 2e15b4b (a test that the listener's setting is an IP address and port)
---

## Summary

Every family the remote process updates (`agentrun_remote_*`, the device stock, the pagers, the origin client, publications)
was counted and never served: no endpoint rendered the remote process's registry, so `r2.cold-restores` reported
`remote_families_exposed: false` and the ublk work of issues 0221 to 0223 could not be read off a run. The read-path families
the design names for the ring threads (where a read was served, its wait for a pool thread, the time of each of its steps) did
not exist.

## Motivation

A burst's cold reads cannot be split into ring, pool, back and commit time, nor its fetches into scheduler classes, without these
families; the analyses of issues 0221 to 0223 and 0236 read them. `docs/operations/metrics.md` lists them as the remote
process's, named `agentrun_remote_<name>`, and `docs/node/remote-process.md` ("Metrics") defines the four read steps.

## Current behavior

- The remote process serves its registry on `remote.metrics_listen` (127.0.0.1:2677 by default; `serve_metrics` in
  `crates/runtime/daemon/src/remote.rs`). `r2.cold-restores` fails a burst after which no node's remote process serves its
  families, and `r1.restart.remote-process` reads `agentrun_remote_ublk_reads_total{path="ring"}` before and after the adopted
  guest re-reads its root, and fails unless the restarted process counted the reads. Both passed on both backends in main's
  lab run of 2026-12-17, except Cloud Hypervisor's `r2.cold-restores`, which failed on its restores, not on the families.
- `crates/runtime/ublk/src/metrics.rs` has `ublk_reads_total{path}`, `ublk_read_pool_wait_seconds`,
  `ublk_read_step_seconds_total{step}` and `ublk_read_steps_total{step}`. Main measured four of them wrongly, each fixed in
  394d781:
  - the `pool` step recorded the wait for a pool thread, which `ublk_read_pool_wait_seconds` already holds; it now records a
    pool thread's work, from its first poll to its answer;
  - the `ring` step counted declined tries too; it is now recorded only for a poll the ring thread answered;
  - the thread gauges only rose; they now move by +1 and -1 as threads start and end (`threads(kind, change)`);
  - a device start no longer logged its steps; `StartSteps` (parameters, open, arm, start) are logged again at each start.
- The request scheduler's families the design lists (`scheduler_in_flight{class}`, `scheduler_waiting{class}`,
  `scheduler_started_total{class}`, `scheduler_promoted_total`, `scheduler_queued_total`, `scheduler_budget`,
  `scheduler_window_budget_bytes`, `scheduler_floor{class}`, `scheduler_floor_changes_total{why}`) are counted in
  `crates/runtime/remote-reads/src/metrics.rs`, and a device read that answers an error counts in
  `device_read_failures_total`.

## Proposed solution

Built as described above.

## Alternatives considered

Serving the remote process's families through the control process's endpoint. The design refuses it: every process serves
its own metrics, and no process renders another's (`docs/operations/metrics.md`, "Where metrics are served"), so a stalled
remote process cannot stall the control process's scrape.

## Acceptance criteria

- [x] The remote process serves its families on `remote.metrics_listen`, an IP address and port
      (`the_metrics_listener_is_an_ip_address_and_port`).
- [x] `r2.cold-restores` and `r1.restart.remote-process` fail when the families are not served or do not move.
- [x] The four read steps, the thread gauges and the scheduler's families measure what the design defines.
- [x] `cargo test -p agentrun-ublk -p agentrun-remote-reads -p agentrun-daemon` and `python3 scripts/verify.py` pass on the
      repair's build.
      Verified on main at e05e29a: the workspace's tests on macOS and in an aarch64 Linux VM (root-only tests included), and
      every `verify.py` gate but cargo-deny, e2b-conformance, doc-commands and store-postgres.

## References

- Design: `docs/node/remote-process.md` ("Metrics"), `docs/operations/metrics.md` (the remote process's families).
- Code: `crates/runtime/daemon/src/remote.rs` (`serve_metrics`), `crates/runtime/ublk/src/metrics.rs`,
  `crates/runtime/ublk/src/worker.rs`, `crates/runtime/ublk/src/lifecycle.rs` (`StartSteps`),
  `crates/runtime/remote-reads/src/metrics.rs`, `crates/runtime/remote/src/metrics.rs`.
- Scenarios: `r2.cold-restores` (`crates/tools/bench/tests/acceptance/cold.rs`), `r1.restart.remote-process`
  (`crates/tools/bench/tests/acceptance/r1.rs`).
- Related: issues 0221, 0222, 0223, 0236.
- Found during the ublk read-path work on feat/align, where it was issue 0193; restored on 2026-12-17 under its new number.
