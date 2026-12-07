---
id: 10
title: "Sentry dump: list parking_lot lock waits, and write the fault handler's frames"
type: feature
labels: [type/feature, area/sentry, priority/p3]
status: closed
opened: 2026-12-04
milestone: S8
closed: 2026-12-05
resolution: fixed in the commit on branch worktree-agent-aac6161366cc7d647 (parking_lot waits listed by the place that takes the lock; fault frames walked on a last-words stack)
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

- [x] A test dump of a thread blocked on a contended `parking_lot` mutex lists it under a lock line.
- [x] A fault in a sentry thread writes a `fault frames` record whose first frame is the faulting
      function; the handler does no allocation and takes no lock (checked by a test).
- [ ] Both run on a real x86_64 sentry (see issue 0020). Not met: no x86_64 host with KVM was at
      hand. The fault test ran on x86_64 code under Rosetta in the Lima VM only; the lock list was
      checked on a synthetic dump (a live dump under Rosetta reads the VM's aarch64 registers).

## Resolution

**Lock list.** A `parking_lot` wait is keyed by the place that takes the lock, not by a slot. The
dump already has every frame it needs: a chain holding `parking_lot::parking_lot::park` under a lock
slow path (`lock_slow`, `lock_exclusive_slow`, `lock_shared_slow`, `lock_upgradable_slow`,
`upgrade_slow`) is a lock wait, and the return address into the first frame past the code of
`parking_lot`, `parking_lot_core` and `lock_api` names the place. It is printed
`lock at <frame>: <n> threads` beside the futex-word lines. A per-thread slot was rejected: a store
on every contended take, a wrapper at every lock of the sentry, and a slot the dump could find only
through each thread's thread pointer, which `/proc` does not give. Condition-variable waits are not
lock waits and are not listed. `crates/sentry/sentry-control/src/dump/mod.rs`; tested by
`threads_parked_on_a_parking_lot_mutex_are_listed_by_the_place_that_takes_it`, which uses the real
v0-mangled names of `parking_lot` 0.12 and lists two places of one function and a std lock word.

**Fault frames.**

- Every sentry thread now starts through one helper, `crates/sentry/sentry/src/spawn.rs`. The
  helper records the thread's stack bounds (`pthread_getattr_np`, at the start, never in the
  handler) in a constant thread-local of a type with no destructor, which the handler reads with no
  call. The first thread records its own bounds before the filter, so it now gets fault and panic
  frames too.
- `fault_frames` (`linux/frames.rs`) reads the stack in place within the recorded bounds. It walks
  `.eh_frame` from the interrupted `rip`, `rsp` and `rbp`, with the scan fallback, into fixed
  buffers, and formats the offsets with no allocation. The faulting instruction is the first frame.
- In `sentry-control`, the unwinder's remembered-state stack is a fixed array of 16. A `Frames`
  iterator, a borrowed `StackView`, `scan::best_into` and `scan::offsets_into` make the walk free of
  allocation.

Running the real fault found two defects that a unit test could not:

1. **The walk overflowed the alternate stack.** The standard library's alternate stack is 8 KiB,
   much of it taken by the kernel's signal frame, and a debug build's walk outgrew it: the handler
   faulted in the guard page and wrote nothing. The first fault now runs its records on a static
   64 KiB stack, switched to by a small `asm!` call. The stack lives in `.bss`, so it costs no
   memory until a fault. A concurrent fault of another thread uses its own alternate stack.
2. **Rosetta ignored `SA_RESETHAND`,** so the fault ran again for ever. The handler now puts back
   the default action itself with `rt_sigaction`, which the sentry's filter allows, before it
   returns.

**Tests.**

- `a_fault_writes_its_frames_with_no_allocation_and_no_lock` re-runs the test binary as a child.
  The child installs the sentry's fault handlers and faults in a thread started by the helper. That
  thread holds every lock of the log and forbids itself any allocation; a counting global allocator
  exits 99 on one. The test checks:
  - the child dies by `SIGSEGV`
  - the `fault frames` record's first offset is the `fault` record's offset, and its names (from
    the binary's symbols) start with `fault_here` and include `fault_child`
- Each check was confirmed to fail when broken on purpose: an allocation in the handler ends the
  child with 99; a record with a limit (a lock) ends it the same way, because the first park
  allocates; a hang is bounded at 60 s.
- Also added:
  - `the_fault_frames_name_the_function_and_its_callers_with_no_allocation` (in process)
  - `a_thread_the_sentry_starts_records_its_stack`
  - `a_record_with_no_limit_is_written_while_every_limit_is_held` (portable)
  - unwinder, scan and offset-field equivalence tests in `sentry-control`

**Where it ran.**

- macOS: both crates' tests, clippy and fmt.
- Lima aarch64 (native): tests and clippy.
- Lima x86_64 under Rosetta: tests and clippy. All pass except the three known Rosetta failures of
  issue 0005 in `linux::host` and `linux::sysfs`.
- `cargo check --target x86_64-unknown-linux-musl` passes for both crates.

**Readings** are recorded in `docs/decisions/open-questions-sentry.md`: "The dump's lock list and
the sentry's own locks" and "Smaller readings of the dump and the panic record".

## References

- `crates/sentry/sentry-control/src/dump/mod.rs`, `crates/sentry/sentry/src/linux/platform.rs`,
  `crates/sentry/sentry/src/linux/frames.rs`
- `docs/sentry/confinement.md` ("Dumps"); `docs/decisions/open-questions.md`: "The dump's lock list
  and the sentry's own locks", "Smaller readings of the dump and the panic record"
- Commits `01da38c`, `47f4a9f`
