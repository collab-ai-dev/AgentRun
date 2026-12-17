---
id: 237
title: "A node process stopped while a create is in flight panics in tokio's timer: 'A Tokio 1.x context was found, but it is being shutdown'"
type: bug
labels: [type/bug, area/node, priority/p3]
status: open
opened: 2026-12-17
milestone: M8
---

## Summary

`agentrund`'s control process sometimes ends its stop with a panic on a runtime worker thread, at
`tokio-1.54.1/src/runtime/time/entry.rs:534`: "A Tokio 1.x context was found, but it is being
shutdown." Each case is a node stopped while a create of its was still running.

## Restored from feat/align

This record was issue 0202 on feat/align (`d520c429`). The rebuild of feat/align onto main (`3d02b73`) dropped
the file, and another branch has since taken its number, so it is restored here as 0237.

What main carries (`a8188cb6`, branch `feat/vmtest`): the fault, unchanged. The main repair is fixing it on this branch
(the stop cancels the engine's attempts and waits for its lanes to drain before the runtime shuts down).

## Environment

The x86_64 KVM acceptance host, runs `al4` (tags `-p` and `-q`).

## Steps to reproduce

Start a node with the hooked template (its readiness held 6 s), admit a direct create, and stop the node 100 ms later,
as `v03.cancellation` does.

## Expected behavior

The stop drains, writes its exit metrics and ends without a panic; the next start adopts the VMMs.

## Actual behavior

After "the slot stock is recorded for the next process" a worker thread panics. The process still exits and the next
start adopts its VMMs, but a crash collector counts a crash and the stop's last log lines are lost.

## Logs and evidence

The panic's location and message, as the record quoted them (the full lines did not survive the rebuild):

```text
tokio-1.54.1/src/runtime/time/entry.rs:534
A Tokio 1.x context was found, but it is being shutdown.
```

3 of 351 node logs of runs `al4` `-p` and `-q`.

## Analysis

`ControlProcess::stop` (`crates/runtime/daemon/src/control.rs`) aborts the server tasks after `stop_drain`, stops the
background loops, records the slot stock and calls `Engine::halt`, which closes the lanes but lets calls that hold a
place run on. Then `serve_control` returns and the runtime is dropped. A create still running on a blocking thread
(`Lane::run` uses `spawn_blocking`) waits for its guest's readiness in `LinkedGuest`
(`crates/runtime/node/src/subsystems/link.rs`), which calls `self.runtime.block_on(..)` with `tokio::time::sleep`. A
timer registered after the runtime's time driver shut down panics. Aborting the server task does not stop the blocking
call.

## Proposed next steps

- End the start's waits on the node's stop token, and have the stop wait for the lanes to drain before the runtime
  shuts down. Keep the stop's order and the VMMs running for adoption.

## Acceptance criteria

- [ ] A node stopped 100 ms after admitting a create whose readiness is held 6 s ends without a panic and writes its exit
      metrics.
- [ ] Workspace tests and `python3 scripts/verify.py` stay green.

## References

- Design: `docs/node/control-process.md` (the stop), `docs/lifecycle/failure-matrix.md` (an orderly stop ends no guest).
- Code: `crates/runtime/daemon/src/control.rs` (`ControlProcess::stop`), `crates/runtime/daemon/src/main.rs`
  (`serve_control`), `crates/runtime/node/src/engine/mod.rs` (`Engine::halt`), `crates/runtime/node/src/engine/lanes.rs`.
- Scenarios: `v03.cancellation`.
