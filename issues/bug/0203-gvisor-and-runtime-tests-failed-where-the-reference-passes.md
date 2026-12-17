---
id: 203
title: "gVisor and runtime tests failed where the reference sentry passes"
type: bug
labels: [type/bug, area/sentry, priority/p2, needs/x86-kvm]
status: closed
opened: 2026-12-17
milestone: S10
closed: 2026-12-17
resolution: "fixed in the commit that adds this file (/proc/sys access, one epoll take, /proc/<pid> as a pidfd, CPU itimer signals to a running thread, mincore carried)"
---

## Summary

The regression gate `ar7` (build `w35`) failed five groups of gVisor and runtime tests that pass natively and in the
reference sentry (run `rg1206g`): 37 gVisor socket and `/proc/sys` cases, one Python selectors test, one Python signal
test, two Go `runtime` profiling tests and one Java direct-I/O test. Each is a separate rule; all five are fixed.

## Environment

Branch `feat/sentry` on base `50f1417e`, build `w35` (failing, gate `ar7`) and `w36` (passing, gate `ar8`). The x86_64
KVM lab host, a QEMU guest on the switcher kernel, gVisor's syscall tests and the runtime images. Reference:
sandbox-lab's sentry at `68803deb47`.

## Steps to reproduce

1. Run the regression (`scripts/sentry-regression.sh`, issue 0210), or the named tests alone: gVisor
   `socket_stress_test`, `socket_ipv4_udp_unbound_loopback_nogotsan_test`, `socket_inet_loopback_nogotsan_test`,
   `proc_net_test`; Python `test_selectors` and `test_signal`; Go `runtime`; Java
   `FileChannel/directio/DirectIOTest.java`.

## Expected behavior

| Tests | Native |
|---|---|
| gVisor `socket_stress_test` (30), `socket_ipv4_udp_unbound_loopback_nogotsan_test` (4), `socket_inet_loopback_nogotsan_test` (2), `proc_net_test` `ProcSysNetPortRange.CanReadAndWrite` | `access(W_OK)` of a read-only `/proc/sys` setting gives `EACCES` even for root |
| Python `test_selectors` `EpollSelectorTestCase.test_above_fd_setsize` | one `epoll_wait` returns every ready event up to `maxevents` |
| Python `test_signal` `PidfdSignalTest.test_pidfd_send_signal` | an open `/proc/<pid>` directory works as a pidfd |
| Go `runtime` `TestCgoPprofThread`, `TestCgoPprofThreadNoTraceback` | `SIGPROF` reaches the thread that spends the CPU |
| Java `FileChannel/directio/DirectIOTest.java` | after an `O_DIRECT` write, `mincore` shows no page cached |

## Actual behavior

| Tests | Before |
|---|---|
| the gVisor socket and `/proc/sys` cases | `access` succeeded through `CAP_DAC_OVERRIDE`, then the open gave `EACCES` |
| `test_above_fd_setsize` | at most 1,024 events a take |
| `test_pidfd_send_signal` | `EBADF` |
| `TestCgoPprofThread*` | the signal went to the process and was taken by the main thread sleeping in a futex |
| `DirectIOTest` | every page resident |

## Logs and evidence

Gate `ar7` (build `w35`): 53 `regression:` lines. Gate `ar8` (build `w36`): 7.

## Analysis

1. **`access` below `/proc/sys`.** `proc_sys_permission` (`fs/proc/proc_sysctl.c`): `MAY_EXEC` on a regular file gives
   `EACCES`; the `/proc/sys` root allows read and search and refuses a write; any other entry is `test_perm(mode, op)`
   with no capability override. The sentry's open for writing already followed this rule; its `access` let
   `CAP_DAC_OVERRIDE` pass, so the gVisor helpers believed the port range writable.
2. **One epoll take.** `crates/sentry/sentry/src/linux/host_io.rs`, `HostIo::epoll_take`, clamped `max` to `1..=1024`.
   Splitting a take into two host calls would report a level-triggered event twice.
3. **`pidfd_send_signal` on `/proc/<pid>`.** `pidfd_to_pid` (`kernel/signal.c`) accepts a pidfd's own file or a file
   with `proc_tgid_base_operations`, that is a `/proc/<id>` directory (a top-level `/proc/<tid>` signals that thread's
   group), and answers `EBADF` for any other file, `/proc/<pid>/task/<tid>` included. The sentry accepted only its
   pidfds.
4. **CPU itimers.** `crates/sentry/sentry-kernel/src/time/timers.rs`, `tick_process`, sent `ITIMER_PROF` and
   `ITIMER_VIRTUAL` to the process (`send_process`). The kernel's tick runs `run_posix_cpu_timers` on the task it
   interrupted, and `complete_signal` picks the current task, so the signal lands on the thread spending CPU. The design
   already says so (`docs/sentry/signals-and-time.md`, "The CPU tick": "round-robin to a running thread that does not
   block them, else to the process"). Go's main thread sleeps in a futex and drops `SIGPROF`; a C thread that spins and
   makes no call must receive it.
5. **`mincore`.** Only the guest kernel knows from the application's page tables whether a page is resident. The
   design's carried-call table (`docs/sentry/platform.md`, "Carried calls") lists `mincore` with pass `EFAULT`, and the
   switcher runs it (`docs/sentry/switcher.md`, "The call slot"); the base did not carry it and wrote all ones.

## Fix

Paths under `crates/sentry/sentry-kernel/src/` unless named.

1. `fs/meta.rs`, `access`: the `check` closure gains `overrides: bool`; the `mode_right(.., root)` fallback uses
   `real_root && overrides`. By path, `overrides` is false for a `Tree::Proc` target whose first real component is
   `sys` (new `in_proc_sys`); by descriptor (`AT_EMPTY_PATH`), false for `SentryKind::Proc { sysctl: true }`; a
   descriptor reached through a magic link (issue 0197) passes true. The gVisor helpers then keep the guest's
   `ip_local_port_range`, as in the reference.
2. `crates/sentry/sentry/src/linux/host_io.rs`: `HostIo::epoll_take` delegates to a new free `epoll_take(epfd, out, max)`
   with `max` clamped to `1..=i32::MAX / size_of::<epoll_event>()`. Up to 1,024 events use a stack array of
   `MaybeUninit<epoll_event>` (no longer zeroed each take); above, a heap `Vec` of `max` uninitialized events. One
   `epoll_pwait(.., max, 0, ..)` and one `extend` of the `n` events the kernel wrote (`// SAFETY:` on the read). The
   caller (`io/epoll.rs`, `wait`) already bounds `max` by the epoll's interests.
3. `pseudo/trees.rs`: new `process_dir_of(file)`, a `PseudoDir` of `Tree::Proc` with `Dir::Pid(p, t)`, accepted when
   `t` is none or the path has no `task` component. `proc/pidfd.rs`: new `signal_target_of(file)` = `target_of(file)` or
   `process_dir_of`. `signals/send.rs`, `pidfd_target`, uses it, `EBADF` otherwise.
4. `time/timers.rs`: `Timers` gets `turn: usize`; `tick_process` sends each itimer signal through new
   `send_cpu_signal`, which collects the process's threads that are `in_application()` and do not block the signal,
   falls back to `send_process` when there are none, and otherwise `queue_thread`s to
   `running[turn % len]` after a `wrapping_add` of `turn` under the timers lock. POSIX timers and `RLIMIT_CPU` are
   unchanged.
5. `io/carry.rs`: new `PASS_EFAULT` (14), `arm_plain` (arms a call that names no sentry descriptor, still behind
   `may_carry` and `arm_call`) and `mincore(ctx, addr, len, vec)`. `mm/calls.rs`, `mincore`: the sentry's own checks
   first (alignment `EINVAL`, a range past the mappings `ENOMEM`, holes), then the carry; otherwise all ones, written
   4,096 pages at a time. Only an unwritable vector passes as the call's own `EFAULT`; any other guest error comes back
   "failed" and the redo answers all ones, as do a traced thread and a space that cannot carry.

Tests:

- `fs/meta.test.rs`: `access_rules` (as root, `/proc/sys/kernel/ostype` `W_OK` `EACCES` and `R_OK` ok; `/proc/sys`
  `W_OK` `EACCES`; `/proc/sys/kernel/hostname` `W_OK` ok; `/proc/version` `W_OK` ok; the same through
  `faccessat2(fd, "", W_OK, AT_EMPTY_PATH)`).
- `crates/sentry/sentry/src/linux/host_io.test.rs` (Linux only):
  `a_take_answers_every_ready_event_past_the_stack_buffer` (1,500 ready eventfds: a take of 2,000 returns 1,500
  distinct events, a take of 10 returns 10).
- `proc/pidfd.test.rs`: `a_process_directory_of_proc_takes_a_signal_as_a_pidfd` (`/<pid>` takes `SIGUSR1`;
  `/<pid>/task/<tid>` and `/<pid>/fd` give `EBADF`).
- `time/mod.test.rs`: `the_profiling_signal_goes_to_a_thread_that_runs_in_its_application` (`SIGPROF` pending on the
  running thread only; once it blocks the signal, the process receives it).
- `io/carry.test.rs`: `mincore_of_a_mapped_range_is_left_to_the_guest_kernel` (armed as
  `(MINCORE, [a, 2*PAGE-1, 0x9000, 0, 0, 0], 14, 0)`; 3 pages `ENOMEM` with nothing armed; with `serve_yourself` the
  sentry writes `[1, 1]`).

Pitfalls:

- Item 2: do not loop two takes to reach `maxevents`; a level-triggered event would be reported twice. Size one buffer
  to the request.
- Item 5: the sentry's own checks (range, alignment, holes) run before arming; a carried call returns no `ENOMEM` of
  the sentry's.
- Go `syscall::TestUnshare` reads `/proc/net/dev` after `unshare(CLONE_NEWNET)` and gets `ENOENT`: a namespace a
  process made shows an empty `net` directory. Fixing it needs a reader inside that namespace; the reference fails it
  too.

## Proposed next steps

None: fixed in the commit that adds this file. `TestUnshare` and `TestAmbientCaps` stay shared with the reference.

## Acceptance criteria

- [x] Build `w36`: gVisor run `g36` (the four binaries; `mount_test` keeps its earlier 40 failures), Python `py36`
  (`test_selectors` and `test_signal` whole), Go `go36b` (`runtime` whole) and Java `jv36` all pass.
- [x] Gate `ar8` (build `w36`): 7 `regression:` lines, down from 53 in `ar7`. The rest: four census probes that fail
  natively in the lab runner, Go `TestUnshare` and `TestAmbientCaps` (as in the reference), a load-dependent
  `TestDeltaProfile` skip, and the agent drills (issue 0190).

## References

- Issues 0189 (the umbrella: java21 `DirectIOTest`, Go `TestCgoPprofThread*`), 0190 (agent drills), 0197 (magic-link
  descriptors), 0210 (the gate), 0212 (the other carried calls in `io/carry.rs`).
- Design: `docs/sentry/signals-and-time.md` ("The CPU tick"), `docs/sentry/platform.md` ("Carried calls"),
  `docs/sentry/switcher.md` ("The call slot"), `docs/sentry/io-and-pseudo-files.md` ("epoll", "/proc").
- Code: `crates/sentry/sentry-kernel/src/fs/meta.rs` (`access`, `in_proc_sys`),
  `crates/sentry/sentry/src/linux/host_io.rs` (`epoll_take`), `crates/sentry/sentry-kernel/src/pseudo/trees.rs`
  (`process_dir_of`), `crates/sentry/sentry-kernel/src/proc/pidfd.rs` (`signal_target_of`),
  `crates/sentry/sentry-kernel/src/signals/send.rs` (`pidfd_target`), `crates/sentry/sentry-kernel/src/time/timers.rs`
  (`send_cpu_signal`, `Timers::turn`), `crates/sentry/sentry-kernel/src/io/carry.rs` (`arm_plain`, `mincore`),
  `crates/sentry/sentry-kernel/src/mm/calls.rs` (`mincore`).
