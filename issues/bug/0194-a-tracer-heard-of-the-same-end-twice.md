---
id: 194
title: "A tracer heard of the same end twice and then waited for ever (strace never returned)"
type: bug
labels: [type/bug, area/sentry, priority/p2, needs/x86-kvm]
status: closed
opened: 2026-12-17
milestone: S10
closed: 2026-12-17
resolution: "fixed in the commit that adds this file (one report per end; a traced child is eligible whatever its exit signal; the report unlinks the tracee)"
---

## Summary

A process that was both the parent and the tracer of a child had two records of one end (the child's zombie and the
trace's kept `exit_status`), so `wait` reported the end twice and then blocked for ever on a tracee that could not be
reaped: `strace <prog>` never exited. A tracer that is not the parent (`strace -p`) heard of the end once, but kept the
tracee on its list and blocked too. The census workload `proc-tools` hung in every `strace` until its timeout, and
`set -e` lost the other 44 compared lines.

## Environment

Branch `feat/sentry` on base `50f1417e`. The x86_64 KVM lab host, a QEMU guest on the switcher kernel, the census image.

## Steps to reproduce

1. Run the census workload `proc-tools`, or `timeout 30 strace -qq -e trace=openat -o t.txt /bin/true`.
2. For the waits alone: a probe of a tracer's waits, native against the sentry (table below).

## Expected behavior

Linux `do_wait` walks the caller's children, then its ptraced list:

- `eligible_child`: after the PID selection, `if (ptrace || (wo_flags & __WALL)) return 1;`, else the clone test. A
  child the caller traces is waited for whatever its exit signal.
- A zombie reported to a tracer that is also the real parent goes `EXIT_DEAD` and is released (`release_task`, which
  calls `__ptrace_unlink`): one end gives exactly one report, and the next wait answers `ECHILD` when nothing is left.
- A zombie leader reported to a tracer that is not the parent goes `EXIT_TRACE`: `ptrace_unlink`, then
  `do_notify_parent` to the real parent. Taking the report unlinks the tracee from the tracer.
- With `WNOWAIT`, nothing is consumed or unlinked.

The design already says "A parent that traces its child hears as a parent" (`docs/sentry/signals-and-time.md`,
"ptrace", table "Traced ends and their bound").

## Actual behavior

| Wait | Native | Sentry before |
|---|---|---|
| `wait(-1)` with no child | `ECHILD` | `ECHILD` |
| the traced child's end | code 5 | code 5 |
| `wait(-1, WNOHANG)` after it | `ECHILD` | the same end again |
| `wait(-1)` after it | `ECHILD` | blocks for ever |

`strace -p` of a sibling was told of the end once, but the tracee stayed on its list, so its next wait found "a child"
and blocked.

## Logs and evidence

`strace` wrote the two native lines of its trace and then hung until `timeout`. `proc-tools` compared one of its 45
lines.

## Analysis

- `crates/sentry/sentry-kernel/src/ptrace/stop.rs`, `exit_event`, recorded `trace.state.exit_status` for every traced
  end. When the tracer's process was also the parent, the zombie (the children walk of `proc/wait.rs`, `look`) and the
  kept `exit_status` (`wait_tracees`) both reported the same end.
- After either report the tracee stayed on `tracer_process.ptrace.tracees`; `look` set `any = true` whenever that list
  was non-empty, so a wait never answered `ECHILD` and, without `WNOHANG`, blocked for ever.
- `eligible` applied the clone test (`exit_signal != SIGCHLD` needs `__WCLONE`) to a child the caller traces, so a
  traced child cloned with another exit signal could lose its single report.

## Fix

Paths under `crates/sentry/sentry-kernel/src/`.

- `ptrace/stop.rs`, `exit_event`: when the ending thread is the first thread and the tracer's process is alive and is
  the parent, keep no `exit_status` (`as_tracee = false`): the parent's ordinary zombie wait is the only report and
  reaps the child with its times. Otherwise `held_for_tracer` is set as before (tracer not the parent) and
  `exit_status` stored. The tracer's waiters are still woken.
- `ptrace/stop.rs`: new private `tracee_gone(t)` (the process cannot be upgraded or is `reaped`), and new
  `pub fn forget_reaped(process) -> bool`, re-exported from `ptrace/mod.rs`, which drops gone tracees from the list and
  answers whether any are left. It works in two phases (clone the list under its lock, test each tracee under its
  process state lock, lock again and `retain`), so the tracee-list lock is never held across a process state lock.
- `ptrace/stop.rs`, `wait_tracees`: skips gone tracees. On an end report without `WNOWAIT` it clears `exit_status`, sets
  `ended`, drops the trace-state lock before taking the tracer's list lock (`release_tracer` takes them in the other
  order), removes the tracee from the list, empties its `ptrace.trace` slot and clears its `WORK_TRACE_MASK`, then, as
  before, `release_held` lets the parent hear of a first thread's end.
- `proc/wait.rs`, `eligible`: a new `traced: bool`; `if traced || options & WALL != 0 { return true; }` comes before the
  clone test.
- `proc/wait.rs`, `look`: collects the IDs of the tracee list at its start and passes `traced.contains(&c.id())`; before
  the tracee walk, `ptrace::forget_reaped(&ctx.process)` replaces `!tracees.is_empty()`, so a reaped tracee neither
  counts nor is reported again.

Not part of this issue but in the same file: `wait_child` answers `ECHILD` at once when the process has no children and
no tracees, before registering as a waiter (a cost change for `wait4_nochild`, likely issue 0212).

Tests:

- `proc/mod.test.rs`: `the_end_of_a_traced_child_is_told_to_its_tracing_parent_once` (the first `wait4(-1)` answers the
  child with status `5 << 8` and leaves it `reaped`; then `wait4(-1, WNOHANG)` and `wait4(-1, 0)` answer `ECHILD`, and
  the tracee list is empty).
- `ptrace/mod.test.rs`: `the_end_of_a_tracee_of_another_parent_is_told_once_and_leaves_the_tracer` (after `PTRACE_SEIZE`
  and `exit_event`, `held_for_tracer` is set; `wait_tracees(.., WEXITED)` gives `9 << 8` and `CLD_EXITED`, a second
  call `None`; the list is empty, the tracee's slot `None`, `held_for_tracer` cleared).

Pitfalls:

- Two lock orders: never hold the tracee list while taking a process state lock (hence the two phases of
  `forget_reaped`), and drop the trace-state lock before locking the tracee list.
- In the commit, `wait_tracees`'s doc comment ended up above `tracee_gone`'s, so `wait_tracees` has none and
  `tracee_gone` has both. Cosmetic: give each function its own.

## Proposed next steps

Open, a reading of the code not tested on the lab: a **non-leader** traced thread keeps `exit_status` for its tracer.
If the whole process ends and its parent reaps it before the tracer waits, `tracee_gone` makes the tracer skip and
forget that thread's report. Linux delays the leader's reap until traced threads are reaped (`delay_group_leader`).
`strace -f` waits promptly, so this did not show in the census.

## Acceptance criteria

- [x] `strace`, `strace -f` and `strace -c` run and exit with the native trace and status.
- [x] The probe's four waits match the native column.
- [x] All 45 lines that `proc-tools` compares are reached (before, one).
- [ ] A traced non-leader thread's end is reported to its tracer when the parent reaps the process first (the open point
  above).

## References

- Issue 0189 (the umbrella), issue 0212 (the early `ECHILD`).
- Design: `docs/sentry/signals-and-time.md` ("ptrace", "Traced ends and their bound"),
  `docs/sentry/memory-and-processes.md` ("Exit and wait").
- Code: `crates/sentry/sentry-kernel/src/ptrace/stop.rs` (`exit_event`, `tracee_gone`, `forget_reaped`,
  `wait_tracees`), `crates/sentry/sentry-kernel/src/ptrace/mod.rs`, `crates/sentry/sentry-kernel/src/proc/wait.rs`
  (`eligible`, `look`, `wait_child`).
