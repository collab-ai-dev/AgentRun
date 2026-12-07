---
id: 43
title: "Hydration's hot data, a held checkpoint's readiness and the queue's kept places are not built"
type: feature
labels: [type/feature, area/node, area/remote, priority/p3]
status: closed
opened: 2026-12-06
closed: 2026-12-06
resolution: fixed in 4b5e247
milestone: M7
---

## Summary

Issue 0040 built the hydration pass's memory and disk jobs, its budget and sweep, its metrics and the distribution owner of
pushed templates. `docs/node/remote-process.md` ("The hydration pass", "Pushed startup checkpoints", "Hot data") describes
more around the pass, and none of it is built.

## Current behavior

- Since 2026-12-06 a checkpoint held at `hot` makes, after its disk jobs, a hot job for its memory chain (unless the
  chain is decoded here) and one for each disk chain. The remote process (`crates/runtime/remote/src/hot.rs`) opens the
  chain with no guest, cuts its plan at `hydration.hot_cap_bytes`, and maps it to the object ranges that hold it. It joins
  touching ranges up to 4 MiB, in the order they are first read, and warms them, fetching only what the cache lacks. The
  control process keeps the ledger of hot entries (`crates/runtime/node/src/hot.rs`) within `hydration.hot_budget_bytes`,
  each chunk once. It loses an entry that holds less than half of what it brought in, and lets go the underived, the idle
  and, longest unused first, what is beyond the budget, withdrawing their chunks. It reports `agentrun_hot_*`.
- A startup checkpoint's disk chain carries no read record, since no served disk records its reads (issue 0045): its hot
  fill has nothing to warm.
- Since 2026-12-06 a held checkpoint carries the flat forms its template asks (`FlatAsk`). It is *ready* once each form
  heeded at its level is settled: a flat memory image at `full` where it has no memory chain or the chain is decoded here,
  and a flat disk at `disk` and `full` only where it has no disk chain. No settling loop lays a pushed disk out yet (issue
  0046). Hydration logs "a pushed startup checkpoint is ready" and moves it from `held` to `ready` in
  `agentrun_startup_fill_checkpoints`.
- Since 2026-12-06 the queue keeps its places. A job that waited at a pass goes first at the next. A sandbox that started
  running wakes the pass with its ID, and its chains' jobs go next, in start order. Every other job follows in derivation
  order. While a create runs, and for 100 ms after the last ends, passes begin at least 250 ms apart.
- The pass derives no job a startup build waits on. Builds on this node read a template's images decoded by its pull, so none
  waits yet, but a build that asks for a fill is neither answered held nor failed for missing more than the budget.

## Proposed solution

Build the remote process's hot fill (the prefix of a disk chain's read record and a memory chain's playback plan, cut at
`hydration.hot_cap_bytes`, warmed into the sparse cache) and the control process's hot ledger first. Then report a held
checkpoint's readiness and keep the queue's places.

## Resolution

- `4b5e247`:
  - the remote process's hot fill, and the control process's ledger of hot entries;
  - a held checkpoint's readiness over the flat forms its template asks;
  - the queue's kept places, the started sandboxes' jobs next, and passes spaced while starts are hot.
- Real backend (Firecracker on the Lima VM, 2026-12-06): `r2.startup.hot`, `r2.startup.distributed` and
  `r2.hydration.running` pass. At `full`, the node that did not build the checkpoint reported it ready once its memory image
  was decoded (`agentrun_startup_fill_checkpoints{state="ready"}` 1).
- What stays open moved out:
  - a disk chain's read record is issue 0045;
  - the settling loop that lays a pushed disk out, and the API's default flat disk, are issue 0046;
  - the holdings' readiness flags are issue 0044.
- The jobs a startup build waits on stay unbuilt: no build on this node asks for a fill, since every image is decoded by
  its pull first (issue 0011).

## Acceptance criteria

- [x] A checkpoint distributed `hot` warms its disk record's blocks and its memory playback plan into the sparse cache,
      within `hydration.hot_budget_bytes`, and a restore of it reads them from the cache (`hot::tests` of the remote and
      of the node, `hydration::tests`; a second warm finds every byte held and fetches none. Real backend:
      `r2.startup.hot`, 2026-12-06: the node that did not build the checkpoint warmed its memory plan, 9,388,032 bytes in one
      range, and reported 2 hot entries holding them; its startup restore then prefaulted 25.2 MB in 260 ms. The disk
      record's blocks are proved by unit tests only: no real chain records them yet, issue 0045.)
- [x] A held checkpoint whose flat forms are settled is reported *ready* (`hydration::tests`, `startups::tests`; the flat disk
      is settled only where there is no disk chain, issue 0046. Real backend: see the resolution.)
- [x] A waiting job keeps its place across passes, and the jobs of a sandbox that just started go first
      (`hydration::tests`: `the_queue_puts_the_waited_first_then_the_just_started_then_the_rest_in_derivation_order`,
      `a_job_that_waited_keeps_its_place_ahead_of_one_derived_before_it`,
      `a_sandbox_that_starts_running_is_taken_by_the_next_pass_with_its_chain_s_job`,
      `passes_are_spaced_while_a_create_runs_and_for_100_ms_after_the_last_ends`. No build waits on a fill yet, so no job is
      put first for a build.)

## References

- `docs/node/remote-process.md` ("The hydration pass", "Pushed startup checkpoints", "Hot data")
- Issue 0040 (the hydration pass's jobs, budget, metrics and the distribution owner)
