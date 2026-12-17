---
id: 212
title: "51 of 139 single calls cost more than the reference"
type: performance
labels: [type/performance, area/sentry, area/kernel, priority/p2, needs/x86-kvm]
status: in-progress
opened: 2026-12-17
milestone: S9
---

## Summary

A sweep of 139 single calls (`scripts/sentry-perf/call_sweep.c`) found 51 that cost more than the reference
(sandbox-lab's sentry at `68803deb47`, build `sl30`) in both time and cycles. The located causes: results and
argument reads each made by a request of their own; space requests sent as `ioctl` instead of through the page; calls
the switcher could carry served by the sentry instead; a clock call that fails once before it succeeds; per-call
allocations and atomic reference counts. After `w82` the only dearer cases are the two zero-length sleeps, which
sleep Linux's timer slack as Linux does.

Status: in progress on branch `feat/sentry`. The record carries the fixes through `w82`, but neither acceptance box
is ticked (below); the commit message records the full regression of the final tree (`w116`) passing.

## Environment

- Base tree `50f1417e`; builds `w64` to `w82` of branch `feat/sentry`.
- One bare-metal x86_64 KVM host and one QEMU guest running the switcher kernel `g40z` (interface revision 30), CPUs
  216 to 219 pinned for both arms.
- Reference: sandbox-lab's sentry at `68803deb47` (`sl30`).

## Workload and method

`scripts/sentry-perf/call_sweep.c` is a static C program (`cc -O2 -static -o call-sweep
scripts/sentry-perf/call_sweep.c`). It runs one common call, or one small pair of calls that undoes its first, N
times and prints `SWEEP <case> <turns> <ns a turn>`; `call-sweep list` names the cases and `call-sweep version` prints
`VERSION` ("1"), raised by a change of any case. `setup()` opens one file, `/dev/null`, `/dev/zero`, `/tmp` as a
directory, a pipe, a stream and a datagram `socketpair`, an epoll on the pipe, a non-blocking eventfd and timerfd,
and a listening Unix socket. It runs `min(N, 1000)` warm-up turns, then times N turns with
`clock_gettime(CLOCK_MONOTONIC)`. The harness runs it with `scripts/sentry-perf/run.sh --call-sweep` (the group
`calls` of `cases.toml`).

This issue's reading: per call, the run of 101,000 turns less the run of 1,000, the lower of two rounds, with the
guest's `perf stat` user and kernel instructions beside the program's own time (first sweep `swall1`: `w64` against
`sl30`). Locked instructions (`lock`-prefixed, `xchg` with memory, `mfence`) were counted by tracing each case
instruction by instruction in both sentries with issue 0204's single-step tracer. The serving thread's host calls
came from a system-call tracer (the switcher's enter is no system call and does not show).

## Measurements

Selected rows of the first sweep (per call: ns; user instructions; kernel instructions):

| Case | Measured (this sentry) | Baseline (reference) | Ratio (time) |
|---|---|---|---|
| `nanosleep_0`, `clock_nanosleep_0` | 86,972; 1,138; 5,136 | 706; 952; 1,483 | 123 |
| `prctl_set_name` | 2,259; 987; 10,138 | 991; 1,064; 2,846 | 2.28 |
| `capget` | 1,256; 872; 4,467 | 689; 683; 1,575 | 1.82 |
| `clock_thread_cpu`, `clock_process_cpu` | 1,615; 1,062; 5,414 | 940; 643; 2,589 | 1.72 |
| `eventfd_write_read` | 2,373; 2,145; 7,976 | 1,510; 1,512; 4,202 | 1.57 |
| `sock_sendto_recvfrom`, `dgram_…` | 3,219; 3,587; 10,154 | 2,103; 1,747; 6,723 | 1.53 |
| `getdents_end` | 2,566; 4,503; 7,212 | 1,821; 1,773; 5,213 | 1.41 |
| `readv_file` | 1,234; 1,546; 4,341 | 888; 1,234; 2,571 | 1.39 |
| `access_path` | 1,692; 2,308; 6,423 | 1,255; 2,484; 3,907 | 1.35 |
| `sock_sendmsg_recvmsg`, `sock_sendmmsg_recvmmsg` | 4,868; 5,837; 18,106 | 3,658; 3,987; 13,148 | 1.33 |
| `recv_nothing` | 1,007; 1,085; 2,826 | 761; 746; 2,044 | 1.32 |
| `getgroups` | 805; 515; 2,255 | 611; 519; 1,412 | 1.32 |
| `timerfd_settime` | 1,415; 802; 4,743 | 1,138; 880; 3,286 | 1.24 |
| `fstat_sock`, `fstat_pipe` | 942; 823; 2,638 | 770; 737; 2,204 | 1.22 |
| `sock_write_read`, `sock_writev_readv` | 2,223; 2,048; 7,697 | 1,826; 1,662; 5,947 | 1.22 |
| `utimensat_now`, `chmod_path` | 2,750; 2,596; 11,522 | 2,258; 3,011; 8,998 | 1.20 |
| `fchmod` | 1,138; 728; 4,249 | 943; 677; 3,346 | 1.21 |
| `getrandom_16` | 1,022; 609; 3,805 | 851; 488; 3,313 | 1.20 |
| `read_zero_1` | 1,034; 1,317; 3,074 | 884; 739; 2,511 | 1.17 |
| `wait4_nochild`, `waitid_nochild` | 720; 840; 1,413 | 626; 652; 1,427 | 1.15 |
| `fstatfs` | 1,339; 856; 4,249 | 1,180; 872; 3,641 | 1.14 |
| `mprotect_toggle` | 1,877; 1,944; 7,051 | 1,684; 1,329; 6,544 | 1.11 |
| `prctl_get_name`, `getcpu` | 973; 664; 3,089 | 880; 627; 2,510 | 1.11 |
| `mkdir_rmdir`, `rename_pair` | 5,063; 4,975; 20,743 | 4,623; 6,624; 18,115 | 1.05 to 1.10 |
| `munmap_nothing`, `mmap_munmap`, `sysinfo_call` | 1,116; 674; 3,168 | 1,045; 692; 2,527 | 1.05 to 1.07 |
| 14 cases (`epoll_wait_0`, `getsockname`, `dup3`, `fcntl_*`, `statx_fd`, `writev_file_2`, `sched_getaffinity`, `futex_wait_changed`, `prlimit_get`, ...) | user side only | | 1.03 to 1.07 |

The comparison harness agreed (`ab3`, `w64` against the reference, three rounds): group `calls` 1.100 (50 slower, 31
faster of 139), micro 1.013, server 1.103 (`redis_get` 1.09, `nginx_keepalive` 1.15), workload 1.035
(`ls_long_recursive` 1.34), start 0.994, concurrency 1.012.

Progress, cases dearer than the reference by both time and cycles:

| Sweep | Dearer | Cheaper | Notes |
|---|---|---|---|
| `swall1` (`w64`) | 51 | | |
| `swall-w65` | 41 | 24 | kernel instructions level for `getcpu`, `prctl_get_name`, `prctl_set_name`, `capget`, `sysinfo_call`, `fstatfs`, `munmap_nothing`, `mmap_munmap`, `mprotect_toggle`, `read_zero_1` |
| `swall-w76` | 3 | 33 | the two sleeps and `fcntl_dupfd_close` (1.038); geomean time 1.036 and cycles 0.985 with the sleeps, about 0.965 without; the reference dearer in 34 |
| `swall-w79`, `swall-w79b` | 2 (the sleeps) | 36, 41 | the reference dearer in 37 and 42; geomean time 1.032, cycles 0.983 with the sleeps |
| `swall-w82`, `swall-ab8182` | 2 (the sleeps) | 38, 34 | the reference dearer in 37; `fcntl_dupfd_close` 0.997 and 0.993, `read_zero_1` 0.999 and 1.005, `lgetxattr_selinux` 1.005 and 1.012; `w82` against `w81` geomean 0.997 |

Locked instructions per call, this sentry against the reference (`itsx-w73`, `itsy-w75`; the base in brackets where
it differed): `getppid` 1/1, `dup3` 6/8, `dup2_same` 6/8, `prlimit_get` 3/5, `fcntl_setfd` 5/5, `epoll_wait_0` 5/5,
`read_zero_1` 3/3, `fstatfs` 5/5 (19), `statx_fd` 5/5 (13), `fchmod` 5/5 (13), `getsockname` 3/3,
`futex_wait_changed` 9/9, `sock_sendto_recvfrom` 6/6 (22), `sock_sendmsg_recvmsg` 10/10, `sock_sendmmsg_recvmmsg`
10/10, `clock_thread_cpu` 3/3 (5), `sched_getaffinity` 1/1 (3). Every enter has one `xchg` (the `SeqCst` store of the
progress word) in both sentries.

## Target

No case of the sweep costs more than the reference by both time and cycles, above 3 %; the regression gate holds.
The zero sleeps are not counted (below).

## Analysis

The serving thread's host calls per guest call:

| Cause | Cases | This sentry | Reference |
|---|---|---|---|
| A result written by a request of its own (`ioctl 0xae06`, `WRITE`), not landed at the return | `read_zero_1`, `getcpu`, `getgroups`, `prctl_get_name`, `fstatfs`, `sysinfo_call`, `getdents_end`, the read half of `eventfd` and of the socket pairs | one `ioctl` a call | none |
| An argument read by a request (`0xae05`, `READ`) though the switcher had copied it at the exit | `capget`, `timerfd_settime`, the write half of `eventfd` and of the socket pairs | one `ioctl` a call | none |
| A descriptor the switcher could answer for, served by the sentry | `eventfd_write_read`, the socket pairs, `recv_nothing`, `fstat_sock`, `fstat_pipe` | `write`/`read`, `sendmsg`/`recvmsg`, `fstat` | none |
| A memory call by an `ioctl`, not through the page | `mprotect_toggle` (`0xae03`), `munmap_nothing` (`0xae04`), `readv_file` (`0xae0f`) | one `ioctl` a call | none (page request) |
| A clock read that fails first | `clock_thread_cpu`, `clock_process_cpu` | `clock_gettime` = `ENOSYS`, then `clock_gettime` | one `clock_gettime` |
| A sleep of no time that sleeps | `nanosleep_0`, `clock_nanosleep_0` | 87 µs a call | returns at once |
| A name read byte by byte | `prctl_set_name` | 15 × `ioctl 0xae05` | one |
| Random bytes from the host each call | `getrandom_16` | `getrandom` | none (carried) |
| A second host call | `fstatfs`, `sysinfo_call`, `timerfd_settime`, `getdents_end` | the call and an `ioctl` | the call (none for `getdents_end`) |
| More work inside the request | `access_path`, `utimensat_now`, `chmod_path`, `fchmod`, `mkdir_rmdir`, `rename_pair` | +900 to +2,900 kernel instructions | |
| User side only | `wait4_nochild`, `waitid_nochild`, `epoll_wait_0`, `getsockname`, the `dup` and `fcntl` calls | +100 to +500 user instructions or cycles | |

Each row is the base deviating from the design: routing through the page, landed results, argument copies and
carried calls are prescribed by `docs/sentry/platform.md` ("The Linux address space", "Argument copies", "Results
that land at the enter", "Carried calls") and `docs/sentry/costs.md`. The base's `LinuxSpace::via()` always answered
the ioctl, so the design's routing rule was not implemented.

The zero sleeps are not a defect. `nanosleep({0, 0})` and `clock_nanosleep(.., {0, 0})` sleep the thread's timer
slack on Linux: with a slack of 50,000 ns one guest measured native at 52.7 µs, this sentry at 54.1 µs and the
reference at 0.71 µs (`slp-w72`). The reference build `sl30` predates the reference's own change to sleep the slack.
`docs/sentry/costs.md` ("Cost rules on the hot path", "A timed wait") defines the rule this sentry follows.

Savings, from most to least time: a request the switcher can avoid is a whole host round trip of about 300 ns; a
request through the page skips the descriptor lookup and the ioctl dispatch; a locked instruction is about 20 cycles
alone and more on a shared line; heap allocations and frees; and a loop whose cost followed code alignment.

## Fix

**`w65`: the space's requests through the page; two argument reads.**

- `crates/sentry/sentry/src/linux/space.rs`: `LinuxSpace::via()` answers `Via::Page` when
  `BOUND.get() == self.first.serial`, else `Via::Ioctl(self.fd())`. The new `by_ioctl()` always answers the ioctl;
  `SpaceCore::read` (`READ`) and `SpaceFutex::futex_atomic` (`ATOMIC`) use it, as the design requires (through the
  reference, a futex compare by the page made an 8-thread mutex slower). `WRITE` (the flush included), `MMAP`,
  `MUNMAP`, `MPROTECT`, `MADVISE`, `MREMAP` and `IO` keep `self.via()`. A loader's requests on a new image and a
  fork's on its copy still take the ioctl, since the thread has not bound that space.
- `proc/creds.rs` `cap_header`: the header's two words come in one 8-byte `io::user::read`, served by the switcher's
  copy (row `(125, f(0, 0))`); where that read fails the version alone is read, and the thread word by `cap_pid` only
  once the version is known, so an unknown version answers `EINVAL` (after writing the newest version back) before
  the thread word is read, as Linux does. Issue 0202 covers the ordering.
- `proc/prctl.rs` `set_name`: one 15-byte `ctx.space.read`; only when it faults is the name read byte by byte up to
  its NUL or the fault.

**`w66` to `w76`: host calls, allocations and locked instructions.**

- Calls the switcher carries (`io/carry.rs`; `docs/sentry/platform.md`, "Carried calls"): `read` of a guest-owned
  socket and of an eventfd or timerfd as its 8-byte count; `write` of a non-blocking guest-owned socket and of an
  eventfd's count; `readv`/`writev` (one filled vector as the plain read or write, more as the call itself where not
  positioned, the target a file, a non-blocking pipe or a guest-owned socket, and no `RLIMIT_FSIZE` for a write;
  `Filled::{None, One, More}`); `sendto`/`recvfrom` with no address, with `MSG_DONTWAIT` (and `MSG_NOSIGNAL`), a
  carried failure standing for the first attempt's answer through `ctx.carry.standing_error`; `fstat` of a real
  descriptor that is not `O_PATH`, outside a child user namespace; `getdents64` of a real directory into a buffer the
  application may write whole (`AddressMap::writable`, `mm/record.rs`); `getrandom` of more than 0 bytes
  (`arm_plain`). `may_carry` uses `asyncio::may_signal`. `SpaceIo` gains `net_send` and `net_recv` (`io/mod.rs`,
  default `None`, with `Received`); `LinuxSpace` implements them by `device::sendmsg`/`device::recvmsg` on
  `self.via()` after a flush, and `net/calls.rs` `send_one`/`recv_one` use them within `IO_MAX_RANGES` and
  `IO_MAX_BYTES`, falling back to the host's `net_sendmsg`/`net_recvmsg`.
- Clocks: `CLOCK_THREAD_CPUTIME_ID` of the caller is one `clock_gettime` plus a base the thread keeps
  (`Host::thread_runtime`, `LinuxHost::thread_runtime`, `OWN_CLOCK_BASE`); `Thread::runtime` keeps `run_ns` so no
  read goes back; a CPU clock is a direct `SYS_clock_gettime` in `host.rs` `clock()` (the vDSO would call from outside
  the sentry's text, which its filter refuses with `ENOSYS`, and the C library then retried); `sched_getaffinity` of
  the caller asks for thread 0.
- Allocations: `io/user.rs` `Ranges { One([(u64, u64); 1]), Many(Vec<..>) }` and the allocation-free
  `Vectors::window_iter`; the receive's control room, the socket name (`Host::net_name_into`), the message header, a
  socket option, the affinity mask and `/dev/urandom`'s bytes on the stack; `/dev/zero` and `/dev/full` fill their
  sink in place (`Sink::take_zeros`); `epoll_wait` keeps its buffer in `ctx.io.epoll_events`; `with_iovecs` (issue
  0214).
- Reference counts: the thread's credentials are kept between calls while their generation stands
  (`ThreadContext::creds_kept`, `creds() -> CredsRef`, `keep_creds()` in `context.rs`; `serve::settle_identity` and
  `wear_identity` refresh and store them); 129 call sites moved from `ctx.thread.creds.get()` to `ctx.creds()`.
  Borrowed, not cloned: the descriptor table (`fd::table_ref`, `take_number`), the filesystem state
  (`fs::fs_state_lent`, `fs_state_ref`), the mount of a stat or `statfs` (`View::mount_with`), the host, the thread of
  a scheduling call. `ByFd` (`fs/meta.rs`) reads the descriptor and path from the file. `fd::install` and
  `install_naming` move the caller's `Arc` in and give the cache a `Weak` (`Cache::remember_weak`); `fd::end_file`
  clones the real file only on the last owner's path. `prlimit64` reading the caller's own limit takes only the
  process's state lock.
- `fchmod` of an open file: `HostFs::chmod_open(fd, mode)` (`fs/mod.rs`, default `chmod_fd`), a plain `fchmod` on
  `LinuxHost`, in place of `fchmodat2(fd, "", AT_EMPTY_PATH)`.
- Result writes: `recvmsg_at(.., last)` lands `msg_namelen` (only when the header has a name, as Linux does; the base
  did not) and `msg_controllen` + `msg_flags` as one 12-byte write at the return; `getsockname`/`getpeername` land the
  name with its length (`land_name`).
- `mprotect`: `MemLimits::of` is built lazily and only when the process has a soft data limit (`mm/calls.rs`
  `protect`); `AddressMap::change` changes a whole record in place, `split_at` keeps the lower part in place, and the
  walk counts splits within one lookup (`mm/record.rs`).
- Taken back: keeping the thread's address map between calls held the old map across an `exec` and a process's end
  (an `aio` context then outlived its page), and the reference takes its map the same way. Removed.

**`w77` to `w80`: the last user-side gaps.**

- `capget` reads the caller's credentials borrowed and lands its at most two words of three sets from a `[u8; 24]`
  on the stack: 1 locked instruction a call against the reference's 5, no allocation.
- Argument copies by one plain copy: `unsafe fn PageMapping::load_private(offset, buf)`
  (`crates/sentry/aspace-sys/src/device.rs`) and `copies::read` (`linux/copies.rs`);
  `LinuxSpace::copied_bytes` reads through it.
- `mprotect_toggle` now has 7 locked instructions a call, as the reference does, and 822 user instructions against
  1,329.
- `prctl(PR_GET_NAME)`: `task/thread.rs` `ThreadPart::name: Lock<[u8; 16]>`; each thread holds its own `comm` (a
  spawn names it, a clone and a fork give the caller's, an exec the program's); `PR_SET_NAME` and a write of
  `/proc/<pid>/comm` change it, `/proc/<pid>/task/<tid>/comm` shows the thread's own; `PR_GET_NAME` lands the 16 bytes
  at the return. This also fixed two differences from Linux: an exec kept a name the thread had given itself, and a
  thread made by a renamed thread took the process's name.

**`w81` and `w82`: the four cases between 1.01 and 1.03.**

- `lgetxattr_selinux` (`fs/xattr.rs` `get_path`/`get_file`): the value's room is made only for a get the host answers.
- `read_zero_1` (`io/rw.rs` `sentry_read`): a read of a sentry file into one range of at most `SMALL_READ` (256) bytes
  goes through a stack buffer and one `io::user::write`; `/dev/zero` and `/dev/full` answer from the zeroed buffer; a
  failed write of a stream read gives the bytes back (`object.unread(n)`).
- `dgram_sendto_recvfrom` (8 locked instructions against 6): `net/socket.rs` `Socket::shut_read` is an `AtomicBool`
  loaded with `Acquire` in `recv_one`.
- `fcntl_dupfd_close` (the same 4,259 user instructions in `w79` and `w81`, 219 cycles more in `w81`): `fs/fd.rs`
  `Entries::take` removing the last slot finds the slot before it with one `rposition(Option::is_some)` and truncates
  once, in place of popping about 97 empty slots one at a time.

Tests:

- `serve.test.rs` `the_kept_credentials_give_way_to_a_change_before_the_next_call`.
- `linux/copies.test.rs` `a_copy_is_read_where_it_lies` (the `load_private` read; see issue 0204).
- `io/user.test.rs`: the two existing tests compare `*v.ranges` and build ranges with `.into()`.
- The fixes outside these files carry their own tests (`net/mod.test.rs`, `io/carry.test.rs`, `mm/calls.test.rs`,
  `proc/mod.test.rs`, `io/rw.test.rs`, `time/usage.test.rs`, `fs/fd.test.rs`); the record names none as failing
  without the fix.

Pitfalls:

- `READ` and `ATOMIC` must stay on the `ioctl`; everything else goes through the page only for the bound space.
- Do not cache the address map across calls: it outlives an `exec`.
- The kept credentials are correct only because a commit publishes the credentials before raising the generation;
  keep that order in `thread.creds.commit`.
- The send and receive loops must take `ctx.carry.standing_error` as the first attempt's answer, so a connection
  error the enter met is reported once.

## Proposed next steps

- Tick the two acceptance boxes on a sweep of the final tree and the gate's run of it.
- `access_path`, `utimensat_now`, `chmod_path`, `mkdir_rmdir` and `rename_pair` still had 2,500 to 2,800 more kernel
  instructions inside their requests in `w65`. Later sweeps no longer list them as dearer, and the record names no
  fix of their own; confirm on the next sweep.

## Acceptance criteria

- [ ] No case of the sweep costs more than the reference by both time and cycles, above 3 %. Met at `w82` except the
  two zero sleeps, which match Linux.
- [ ] The regression gate holds on the tree with the fixes. The commit message records the full regression passing
  on the final tree (`w116`).

## References

- Code: `scripts/sentry-perf/call_sweep.c`, `scripts/sentry-perf/run.sh`, `crates/sentry/sentry/src/linux/space.rs`
  (`via`, `by_ioctl`, `net_send`, `net_recv`, `copied_bytes`), `crates/sentry/sentry/src/linux/copies.rs` (`read`),
  `crates/sentry/sentry/src/linux/host.rs` (`clock`, `thread_runtime`, `chmod_open`),
  `crates/sentry/aspace-sys/src/device.rs` (`load_private`), `crates/sentry/sentry-kernel/src/context.rs`
  (`creds`, `CredsRef`), `crates/sentry/sentry-kernel/src/serve.rs` (`settle_identity`),
  `crates/sentry/sentry-kernel/src/io/carry.rs`, `crates/sentry/sentry-kernel/src/io/user.rs` (`Ranges`,
  `window_iter`), `crates/sentry/sentry-kernel/src/io/rw.rs` (`sentry_read`), `crates/sentry/sentry-kernel/src/proc/creds.rs`
  (`cap_header`), `crates/sentry/sentry-kernel/src/proc/prctl.rs` (`set_name`, `thread_name`),
  `crates/sentry/sentry-kernel/src/net/calls.rs` (`send_one`, `recv_one`, `land_name`),
  `crates/sentry/sentry-kernel/src/net/socket.rs` (`shut_read`), `crates/sentry/sentry-kernel/src/mm/calls.rs`
  (`protect`), `crates/sentry/sentry-kernel/src/mm/record.rs` (`AddressMap::change`, `writable`),
  `crates/sentry/sentry-kernel/src/fs/fd.rs` (`Entries::take`, `install`, `end_file`),
  `crates/sentry/sentry-kernel/src/fs/xattr.rs`, `crates/sentry/sentry-kernel/src/task/thread.rs` (`ThreadPart::name`).
- Design: `docs/sentry/platform.md` ("The Linux address space", "Argument copies", "Results that land at the enter",
  "Carried calls"), `docs/sentry/costs.md` ("Cost rules on the hot path", "The timed waits").
- Related: issue 0184 (landed answers), issue 0204 (the single-step tracer, `copy_private`), issue 0214
  (`with_iovecs`), issue 0202 (the `capget` header's order), issue 0210 (the perf harness and the gate).
- Builds and sweeps: `w64` to `w82`, `swall1`, `swall-w65`, `swall-w76`, `swall-w79`, `swall-w79b`, `swall-w82`,
  `swall-ab8182`, `ab3`, `itsx-w73`, `itsy-w75`, `slp-w72`; reference `sl30`.
