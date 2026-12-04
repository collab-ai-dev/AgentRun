---
id: 10
title: "Sentry dump: list parking_lot lock waits, and write the fault handler's frames"
type: feature
labels: [type/feature, area/sentry, priority/p3]
status: open
opened: 2026-12-04
milestone: S8
---

## Summary

Two gaps in the sentry's diagnostics:

1. **Lock list.** The dump's `locks waited for` list keys a waiting thread on the standard
   library's contended lock (the `futex` word the thread waits on). The sentry's own locks are
   `parking_lot`'s (the workspace's code rules forbid `std::sync::Mutex`), whose waits park on a
   word of the waiting thread, not of the lock. Such a wait shows its frames but joins no lock line,
   so the list misses the locks that matter most.
2. **Fault frames.** The fault handler writes a `fault` record but not the `fault frames` record:
   walking the stack needs the thread's stack bounds, and the C library's call for them allocates
   and may lock, which is not safe in a signal handler on the alternate stack.

## Motivation

A hung or crashed sentry in production is diagnosed from its dump and its log. Without lock
attribution a deadlock on a `parking_lot` lock reads as threads parked somewhere; without fault
frames a fault gives one instruction pointer, not a stack.

## Current behavior

- `crates/sentry/sentry-control/src/dump/mod.rs`: the dump reader and its lock list (standard
  library locks only).
- `crates/sentry/sentry/src/linux/platform.rs`, `on_fault`: writes the `fault` record (signal,
  address, instruction pointer, image offset, thread), then runs the default action.
- `crates/sentry/sentry/src/linux/frames.rs`: the panic record's unwound frames (a hook, not a
  signal handler).

## Proposed solution

1. Key a `parking_lot` wait by the first frame past `parking_lot`'s slow path (the caller that
   locks), as the open question suggests, or by a lock address the sentry records in a per-thread
   slot before it parks.
2. Record each thread's stack bounds at the thread's start (a thread-local the handler reads
   without a call), and have the fault handler walk `.eh_frame` from the signal context within
   those bounds, as the panic record does.

## Alternatives considered

- Swap the sentry's hot locks to the standard library's: conflicts with the code rules.
- Scan the stack for return addresses without bounds: unsafe past the stack's end.

## Acceptance criteria

- [ ] A test dump of a thread blocked on a contended `parking_lot` mutex lists it under a lock line.
- [ ] A fault in a sentry thread writes a `fault frames` record whose first frame is the faulting
      function; the handler does no allocation and takes no lock (checked by a test).
- [ ] Both run on a real x86_64 sentry (see issue 0020).

## References

- `crates/sentry/sentry-control/src/dump/mod.rs`, `crates/sentry/sentry/src/linux/platform.rs`,
  `crates/sentry/sentry/src/linux/frames.rs`
- `docs/sentry/confinement.md` ("Dumps"); `docs/decisions/open-questions.md`: "The dump's lock list
  and the sentry's own locks", "Smaller readings of the dump and the panic record"
- Commits `01da38c`, `47f4a9f`
