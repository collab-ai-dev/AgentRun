---
id: 199
title: "A process took the PID of the one that had just ended in its PID namespace"
type: bug
labels: [type/bug, area/sentry, priority/p2, needs/x86-kvm]
status: closed
opened: 2026-12-17
milestone: S10
closed: 2026-12-17
resolution: "fixed in the commit that adds this file (an end gives no PID namespace ID back; only a failed clone or spawn does)"
---

## Summary

In a PID namespace, the end of a process gave its local ID back when it was the last one handed out, so the next
process reused the number of the one that had just ended. Linux allocates cyclically and never moves the cursor back at
a process's end. The census probe `pidns-probe` showed it once issue 0198 let `bubblewrap --unshare-pid` run.

## Environment

Branch `feat/sentry` on base `50f1417e`. The x86_64 KVM lab host, a QEMU guest on the switcher kernel, the census image.

## Steps to reproduce

1. In a namespace made by `bubblewrap --unshare-pid`, run a shell that runs `ls /proc` and then
   `grep … /proc/self/status` (the census probe `pidns-probe`).

## Expected behavior

`ls` is PID 3 and `grep` PID 4. Linux `alloc_pid` takes each level's number with `idr_alloc_cyclic`; the cursor moves
past the last number given, and `free_pid` only removes it and never moves the cursor back.

## Actual behavior

`grep` was PID 3 again.

## Logs and evidence

None beyond the PIDs above.

## Analysis

`crates/sentry/sentry-kernel/src/task/pidns.rs`, `detach_here`, gave the local ID back (`next = local`) whenever it was
the last one handed out (`next == local + 1`). `detach` is what `proc::exit::reap` calls at a process's end, so a
process ended and reaped before any other ID was taken returned its number. The first namespace (the task table's own
IDs, `task/table.rs`) already gave IDs back only for a failed clone.

## Fix

Paths under `crates/sentry/sentry-kernel/src/`.

- `task/pidns.rs`: `detach(global)` keeps its signature and gives no ID back (`detach_all(global, false)`); it serves a
  process's end, a thread's end and an exec's old thread ID.
- `task/pidns.rs`: new `give_back(global)` (`detach_all(global, true)`) and the private `detach_all`, the body of the
  old `detach`.
- `task/pidns.rs`, `detach_here(global, give_back)`: the cursor moves back only when `give_back && s.next == local + 1`;
  the map removal and the `init_ended` mark for local ID 1 are unchanged.
- `task/pidns.rs`, `attach`: the rollback of the lower levels after an ancestor refuses uses `detach_here(global, true)`.
- The two undo paths call `give_back`: the `undo` closure of `proc/clone.rs`, `do_clone`, and that of `spawn.rs`,
  `Kernel::make_process`.

Tests:

- `task/pidns.test.rs`: `an_ended_process_gives_no_id_back` (new; fails without the fix): attach 30, 31, 32 (locals 1,
  2, 3), `detach(32)`, attach 33: its local ID is 4.
- `task/pidns.test.rs`: `a_failed_clone_gives_its_ids_back` now calls `ns.give_back(21)`; 22 still takes local 2.

**Departure from Linux, kept deliberately.** Linux moves the cursor back only when the first PID of a new namespace
fails (`idr_set_cursor(&ns->idr, 0)` while `PIDNS_ADDING`); a later failure in `copy_process` frees the PID with the
cursor left past it. The sentry keeps its design's rule ("A clone that fails before its task is in the table gives its
PID namespace IDs back", `docs/sentry/memory-and-processes.md`, "Processes and threads"): any failed clone's ID that was
the last one given is given back. It shows only after a failed clone. `docs/sentry/memory-and-processes.md` ("Known
differences") now records it as a difference from Linux.

## Proposed next steps

None: fixed in the commit that adds this file. Left as is: `proc::exit::end_unstarted` (a spawn whose job failed after
the process joined the table) reaps through `reap`, so its namespace ID is now not given back while it still calls the
table's `give_back`. That matters only for a spawn into a made namespace.

## Acceptance criteria

- [x] `pidns-probe` matches native.

## References

- Issue 0198 (`bubblewrap --unshare-pid` runs), issue 0189 (the umbrella).
- Design: `docs/sentry/memory-and-processes.md` ("Processes and threads", "Namespaces").
- Code: `crates/sentry/sentry-kernel/src/task/pidns.rs` (`detach`, `give_back`, `detach_all`, `detach_here`, `attach`),
  `crates/sentry/sentry-kernel/src/proc/clone.rs` (`do_clone`), `crates/sentry/sentry-kernel/src/spawn.rs`
  (`Kernel::make_process`), `crates/sentry/sentry-kernel/src/proc/exit.rs` (`reap`, `end_unstarted`).
