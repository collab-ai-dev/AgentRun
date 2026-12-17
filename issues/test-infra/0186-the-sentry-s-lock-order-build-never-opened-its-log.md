---
id: 186
title: "The sentry's lock-order build never opened its log"
type: test-infra
labels: [type/test-infra, area/sentry, area/harness, priority/p2, needs/x86-kvm]
status: closed
opened: 2026-12-17
milestone: S10
closed: 2026-12-17
resolution: "fixed in the commit that adds this file (the start opens the lock-order log after its descriptor sweep)"
---

## Summary

The `lock-order` build of the sentry recorded every lock order in its in-process graph (its unit tests check that)
but wrote none to a file. The regression's `lock-order` part failed apart ("no order was read") on every run,
because nothing in the sentry binary ever installed the record's log sink. A defect of the test-guest build, not of
the release build.

## What is not validated

The order of the sentry's locks over a regression run (`docs/sentry/gates.md`, the `lock-order` part): no cycle
and no re-take could be found, or ruled out, outside the unit tests.

## Current environment and why it falls short

`agentrun_sentry_kernel::lockorder::set_log(sink: LogSink)` (`crates/sentry/sentry-kernel/src/lockorder.rs`) had
no caller. `LogSink` is `Box<dyn Fn(&str) + Send + Sync>`, kept in a `OnceLock`, and `lockorder::log` drops every
line while no sink is set. The design (`docs/sentry/architecture.md`, "The lock-order record", item 4) says the
binary opens the file named by `AGENTRUN_SENTRY_LOCK_ORDER_LOG`, create and append, at start and before the
confinement.

## Required environment

The x86_64 lab host with KVM and the switcher kernel; the `lock-order` build of the sentry run in a test guest with
the variable set (the harnesses use `/res/lock-order.log`).

## Evidence

- Before any fix the log file did not exist.
- After the first placement (below) it was created and stayed empty.
- After the fix, in a bench guest on the switcher kernel with the `lock-order` build and the variable set: 18 orders,
  no cycle, no re-take.
- In the gate, `pt2` and `pt55`: `pass lock-order orders 76 between 61 classes of locks` (87,762 lines in `pt55`);
  `pt97`: 75 orders, 118,283 lines.

## Fix

Rule:

- Only a build with the feature `lock-order` opens anything; without it the function is empty.
- The variable unset, or an open that fails, leaves the record with no sink, as before; not an error.
- Each record line is written as one line, then flushed. The sink is shared by every sentry thread, so it is
  serialized by a `parking_lot::Mutex<File>`.
- The open goes after the start's descriptor sweep and before the confinement. The sweep is step 5 of
  `start_sentry`: `close_range` over `plan::close_gaps(&named)`, every descriptor no argument names. The
  confinement takes the path away.

Changes:

1. `crates/sentry/sentry/src/linux/start.rs`: a new `open_lock_order_log()` under `#[cfg(feature = "lock-order")]`,
   with an empty `#[cfg(not(feature = "lock-order"))]` twin. It reads `AGENTRUN_SENTRY_LOCK_ORDER_LOG`, opens it
   create and append, and installs with `lockorder::set_log` a sink that writes the line and flushes under the
   mutex.
2. Same file, `start_sentry`: calls `open_lock_order_log()` immediately after the `close_range` loop of step 5, before
   step 6 (the console and the binds) and so before every confinement step. (Issue 0213's `open_wake_log()` follows it
   by the same rule.)
3. The `lock-order` feature (`lock-order = ["agentrun-sentry-kernel/lock-order"]`) and `parking_lot` were already in
   the sentry crate.

Tests: `cargo build -p agentrun-sentry` with and without `--features lock-order`, and clippy on both; the gate's
`lock-order` part on the lab host.

Pitfalls:

- The first placement was wrong: the open sat right after `install_fault_handlers()`, before step 5. The file was
  created, then the `close_range` sweep closed its descriptor (its number was not in `named`), and every later write
  went to a closed number, which the sink ignores. Open after the sweep.
- Use the right variable name: the gate's first ported run (`pt1`, issue 0210) also failed this part because its
  scripts exported the reference's `SENTRY_LOCK_ORDER_LOG` instead of `AGENTRUN_SENTRY_LOCK_ORDER_LOG`.

## Proposed next steps

None.

## Acceptance criteria

- [x] `cargo build -p agentrun-sentry` with and without `--features lock-order` builds clean; clippy is clean on both.
- [x] In a bench guest with the `lock-order` build and the variable set, the log holds orders (18), with no cycle and
  no re-take.
- [x] The gate's `lock-order` part passes: `pt2` and `pt55` 76 orders between 61 classes, `pt97` 75 orders.

## References

- Design: `docs/sentry/architecture.md`, "The lock-order record" (item 4); `docs/sentry/gates.md` (the
  `lock-order` part and its reader).
- Code: `crates/sentry/sentry/src/linux/start.rs` (`open_lock_order_log`, `start_sentry`),
  `crates/sentry/sentry-kernel/src/lockorder.rs` (`set_log`, `log`), `scripts/sentry-lock-order.py`.
- Issue 0210 (the runner, and the variable name its first run got wrong), issue 0213 (the wake-arrival log opened at
  the same place).
