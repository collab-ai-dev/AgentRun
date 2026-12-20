---
id: 237
title: "A node process stopped while a create is in flight panics in tokio's timer: 'A Tokio 1.x context was found, but it is being shutdown'"
type: bug
labels: [type/bug, area/node, priority/p3]
status: closed
opened: 2026-12-12
milestone: M3
closed: 2026-12-17
resolution: fixed in 2e15b4b, 0b2b5df and 22fe87e (the stop cancels every start in flight and waits, for what is left of its drain and at least a second, until no call holds a lane, before the runtime shuts down); the lab check, `v03.cancellation` on both backends, is carried by issue 0235
---

## Summary

`agentrund`'s control process sometimes ended its stop with a panic on a runtime worker thread, at
`tokio-1.54.1/src/runtime/time/entry.rs:534`: "A Tokio 1.x context was found, but it is being shutdown." Each case was a node
stopped while a create of its was still running.

## Environment

The x86_64 KVM acceptance host, runs `al4` (tags `-p` and `-q`), feat/align; the hooked template, whose readiness is held 6 s.

## Steps to reproduce

Start a node with the hooked template (its readiness held 6 s), admit a direct create, and stop the node 100 ms later, as
`v03.cancellation` does.

## Expected behavior

The stop drains, writes its exit metrics to `<run_dir>/metrics/exit.prom` and ends without a panic
(`docs/node/control-process.md`: a stop gives exchanges in flight `node.stop_drain_secs` before it ends them, then writes its
metrics); the VMMs run on, and the next start adopts them (`docs/lifecycle/failure-matrix.md`: an orderly stop ends no guest).

## Actual behavior

After "the slot stock is recorded for the next process" a worker thread panicked. The process still exited and the next start
adopted its VMMs, but a crash collector counted a crash and the stop's last log lines, the exit metrics among them, were lost.

## Logs and evidence

3 of 351 node logs of runs `al4` `-p` and `-q`, each the stop of a node with a create held at its guest's readiness:

| Log | Text |
|---|---|
| The stop's last line before the panic | the slot stock is recorded for the next process |
| The panic's location, on a runtime worker thread | `tokio-1.54.1/src/runtime/time/entry.rs:534` |
| The panic's message | A Tokio 1.x context was found, but it is being shutdown. |

## Analysis

The located cause: `ControlProcess::stop` (`crates/runtime/daemon/src/control.rs`) aborted the server tasks after the drain,
stopped the background loops, recorded the slot stock and called `Engine::halt`, which closes the lanes but lets calls that hold a
place run on. Then `serve_control` returned and the runtime was dropped. A create still running on a blocking thread (`Lane::run`
uses `spawn_blocking`) waited for its guest's readiness in `LinkedGuest` (`crates/runtime/node/src/subsystems/link.rs`), which
calls `self.runtime.block_on(..)` with `tokio::time::sleep` and `wait_ready(.., deadline)`. A timer registered after the
runtime's time driver shut down panics. Aborting the server task does not stop the blocking call.

The fix keeps the stop's order and the VMMs running for adoption:

- `Attempts::cancel_all` (`crates/runtime/node/src/engine/attempts.rs`) cancels every running attempt, so each wait of its start
  sees the cancel at its next poll; `Lanes::busy` counts the calls that hold a lane's place (2e15b4b).
- `Engine::halt_and_drain(until)` (`crates/runtime/node/src/engine/mod.rs`) cancels the starts in flight, halts, and waits until
  no call holds a place or `until` passes, answering the calls still in flight (0b2b5df).
- `ControlProcess::stop` runs it from `spawn_blocking` for what is left of the drain and at least a second, and warns of the calls
  that still run (22fe87e); `agentrund`'s `main` shuts the runtime down with `shutdown_timeout(1 s)`, so a blocking call still
  running holds the exit for a second at most (2e15b4b).

## Proposed next steps

None in the code. `v03.cancellation` exercises the stop on both backends in the repair's lab run, which issue 0235 carries; in
main's run of 2026-12-17 it failed on a harness fault of its request body (`$.limits: not object`), before the stop.

## Acceptance criteria

- [x] A node stopped while a create waits at its guest's readiness cancels it, waits for its lane, and ends without a panic
      (`a_stop_cancels_a_create_held_at_readiness_and_waits_for_its_lane`, `crates/runtime/node-api/tests/control.rs`).
- [x] `cancel_all` cancels every running attempt (`cancel_all_cancels_every_running_attempt`).
- [ ] `v03.cancellation` passes on both backends, with no panic in any node log of the run.

## References

- Design: `docs/node/control-process.md` (the stop), `docs/lifecycle/failure-matrix.md` (an orderly stop ends no guest).
- Code: `crates/runtime/daemon/src/control.rs` (`ControlProcess::stop`), `crates/runtime/daemon/src/main.rs`,
  `crates/runtime/node/src/engine/mod.rs` (`Engine::halt_and_drain`), `crates/runtime/node/src/engine/attempts.rs`,
  `crates/runtime/node/src/engine/lanes.rs`, `crates/runtime/node/src/subsystems/link.rs`.
- Scenarios: `v03.cancellation`.
- Found during the acceptance runs on feat/align, where it was issue 0202; restored on 2026-12-17 under its new number.
