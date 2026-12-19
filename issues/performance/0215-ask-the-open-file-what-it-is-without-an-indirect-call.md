---
id: 215
title: "A Unix-socket round trip: ask the open file what it is without an indirect call"
type: performance
labels: [type/performance, area/sentry, priority/p2, needs/x86-kvm]
status: in-progress
opened: 2026-12-17
milestone: S9
---

## Status on this tree

This record was closed with "fixed in the commit that adds this file (the open file keeps its object typed beside the dyn handle; fused write looks)". The builds and runs it cites are KVM runs of an earlier tree, not of
this one, so they do not validate it. The change it describes is in this tree; the record stays in progress
until runs of this tree meet its acceptance, the perf case `unix_latency` (at or below 1.01), and it is closed again only with those
run IDs.
Reopen it as open if a case misses its target; attach the instruction, cycle and locked-instruction
difference that locates the gap.

## Summary

A Unix-socket round trip (`unix_latency`, `lat_unix -N 3`) cost 3.3 % more than under the reference sentry
(sandbox-lab `68803deb47`): 1.032 and 1.033, the tightest deficit of 21 cases, while the one-pair pipe and TCP round
trips were level. About 0.9 of the 3.3 points was the locked increment on the shared host `Arc` in the socket wait,
removed by issue 0214. The rest was twelve mispredicted indirect calls a round trip: each read and write asked the
open file "are you a socket?" or "are you a sentry file?" through
`file.object.as_ref()?.as_any().downcast_ref::<T>()`, two calls through vtables and a 128-bit `TypeId` compare,
several times a call, and after a blocking switch the predictor has lost those calls' targets.

The open file now keeps its object typed beside the `dyn` handle (`OpenFile.typed`), computed once when the file is
made, so every later look is a `match`. `unix_latency` reads 0.998 to 1.007 against the reference (`w110`).

## Environment

The x86_64 bare-metal KVM lab host, one QEMU guest of 4 vCPUs running the switcher kernel, both sentries in the same
guest on the same pinned host CPUs (`scripts/sentry-perf/run.sh`, `--cpus auto`). Branch `feat/sentry`, builds
`w107` to `w110`; the reference is sandbox-lab's sentry at `68803deb47`.

## Workload and method

- Found by the performance comparison against the reference (`unix_latency`, seven rounds).
- Sampled user-cycle profiles, which named `type_id` and `as_any`.
- A fixed-count probe `pp2 unixN` (N process pairs, each one `AF_UNIX` stream socketpair and n one-byte round trips)
  beside a pipe probe, both sentries in one guest, two lengths and three rounds: per-round-trip user and kernel
  instructions and cycles.
- Mispredictions by kind (`br_misp_retired.indirect_call`, `.cond`, `.ret`, `br_inst_retired.indirect`), with locked
  loads, machine clears, `l1d.replacement` and LLC misses, each group in a run of its own.
- The samples of `br_misp_retired.indirect` skid too far in the guest to name call sites (90 % land in `sys_write`),
  so the call sites were counted from the code.

## Measurements

| Case | Measured | Baseline or budget | Ratio |
|---|---|---|---|
| `unix_latency`, base, host CPUs 1–7 | 14.81 µs | 14.34 µs (reference) | 1.032 |
| `unix_latency`, base, host CPUs 61–67 | 14.88 µs | 14.40 µs (reference) | 1.033 |
| `unix_latency`, host borrowed alone (issue 0214) | — | reference | 1.024, 1.024 |

Per round trip at one pair, user, `w109` (after the fused looks and a typed `as_io`) against the reference, each event
group in its own run:

| Count | `w109` | Reference | Difference | Pipe control, difference |
|---|---|---|---|---|
| mispredicted branches | 46.1 | 34.1 | +12.0 | +2.0 |
| of them indirect calls | 34.0 | 22.0 | +12.0 | +4.0 |
| of them conditional | 0.1 | 0.1 | 0 | 0 |
| of them returns | 8.0 | 8.0 | 0 | 0 |
| indirect branches retired | 52.0 | 44.0 | +8.0 | −4.0 |
| locked instructions | 28.0 | 26.0 | +2.0 | −2.0 |
| memory-ordering clears | 0.1 | 0.2 | 0 | 0 |
| L1D refills | 154.9 | 125.7 | +29.2 | +19.6 |
| LLC misses | 0.3 | 0.3 | 0 | 0 |

At `w109` the sentry retired fewer user instructions than the reference (5,491 against 5,583, 0.984) but 660 more
user cycles a round trip (user IPC 0.854 against 0.968).

## Target

`unix_latency` at or below 1.01 against the reference over seven rounds, in two runs on different host CPUs, with the
cause located.

## Analysis

- **A locked increment on the shared host (about 0.9 point).** `net::calls::wait_for` did
  `let host = Arc::clone(ctx.host());` before `block_until(&host, …)`. Issue 0214 passes the host by reference at
  every blocking wait.
- **Downcasts through two vtables, several times a call.** The profile at one pair put 6.65 % of user cycles in
  `<Socket as Any>::type_id` and 3.91 % in `<Socket as FileObject>::as_any`; the reference's profile has neither. One
  blocking socket write asked `socket_of` three times before it was carried (`write_needs_send`, `write_too_long`,
  `write_is_one_message`). A read asked whether it is the guest's, whether it is one message, and its wait's receive
  timeout. `io::file::sentry_of` (asked by every read and write of every file: `sys_write`'s look for `/dev/null`,
  `check_end`'s for `/proc/<pid>/mem`) made the same double downcast to `IoObject` and failed for every socket.
- **Why cycles and not instructions.** Every extra misprediction is an indirect call. On both sides three quarters of
  all indirect calls mispredict: the guest kernel reports `IBPB: conditional`, and the predictor keeps no indirect
  targets across the switches a blocking call makes. So an indirect call made once per call after a wait is a
  mispredicted one, whatever the code. Counted from the code at `w109`: each write made two type looks
  (`sentry_of`, then the fused `blocking_write_goes_as_send`); the first trip of each read made one
  (`read_is_guests`); its second trip, after the carried read's `EAGAIN`, made three. With two writes and two reads a
  round trip: 2 × 2 + 2 × (1 + 3) = 12. At about 50 cycles a cold miss that is the 600-odd user cycles. The pipe makes
  none, because its object is `None`.

## Fix

Rule: whether an open file is a socket of the sentry's, or a sentry file of the I/O calls, is decided once, when the
file is made, and stored next to the `dyn` object as a plain enum. Every later "what are you" question is a `match` on
it, never a call through a vtable, with the same answers as the downcasts gave. Other object types (`MqFile`, a
tree's `NodeName`, a test's object) answer `Typed::None`.

1. `crates/sentry/sentry-kernel/src/fs/fd.rs`: `pub enum Typed { None, Socket(Arc<Socket>), Io(Arc<IoObject>) }`
   (`Debug, Clone, Default`, default `None`).
2. `fs/fd.rs` `trait FileObject`: a provided `fn typed(self: Arc<Self>) -> Typed { Typed::None }`. The
   `self: Arc<Self>` receiver is object-safe; the variant holds a second strong count of the same allocation.
3. `net/socket.rs` (`impl FileObject for Socket`) answers `Typed::Socket(self)`; `io/file.rs`
   (`impl FileObject for IoObject`) answers `Typed::Io(self)`.
4. `fs/fd.rs` `OpenFile`: a private field `typed: Typed`, set only by the one constructor (`OpenFile::new_through`;
   `new(init)` calls it with `None`, a rename that is issue 0204's), computed from `init.object` with one indirect
   call per file made. `at_view_path` and `through_mount` move the whole struct, so they keep `typed`.
5. `fs/fd.rs`: `OpenFile::socket()` and `OpenFile::io_object()`, each a `match &self.typed`.
6. `net/tokens.rs` `socket_of` becomes `file.socket()`; `io/file.rs` `sentry_of` becomes
   `file.io_object().map(IoObject::ops)`; `io/asyncio.rs` (the family look) and `io/ioctl.rs` (`socket_ioctl`) call
   `socket_of` in place of their inline downcasts.
7. `net/calls.rs` (`w108`, kept): each public look gets a private form over a socket in hand: `needs_send(&Socket)`,
   `too_long(&Socket, total)`, `one_message(&Socket, total, ranges)` and `as_write(&Socket)` (every socket but a Unix
   one that is not a byte stream). The public `write_needs_send`, `write_too_long`, `write_is_one_message` and
   `sends_as_write` become `socket_of(file).is_some_and(<private>)`. Two fused public looks make one `socket_of`
   call: `blocking_write_goes_as_send(file, total)` and `write_is_guests(file, total, ranges)` (true for a file with
   no socket record).
8. `io/carry.rs` `blocking_socket_write`: the three separate looks become
   `!blocking_write_goes_as_send(file, count)`; the carried non-blocking socket write and `writev` of issue 0212 call
   `write_is_guests`.
9. `net/calls.rs` `wait_for`: `block_until(ctx.host(), …)` borrows the host (issue 0214's change, measured here).

The issue's history passed through `FileObject::as_socket` (`w108`) and `as_io` (`w109`), one vtable call each and no
`TypeId`; `w110` replaced both with `typed`. The commit has neither.

Tests:

- `crates/sentry/sentry-kernel/src/io/file.test.rs`, `a_file_keeps_its_object_typed_from_its_making`: `/dev/null` has
  `io_object()` and no `socket()`, with `sentry_of(..).kind()` `SentryKind::Device(Device::Null)`; a second file made
  with the same object (a reopen through `/proc/<pid>/fd`) is typed the same (`Arc::ptr_eq`); a plain test object and
  no object answer neither; after both files drop, a `Weak` of the object no longer upgrades.
- `crates/sentry/sentry-kernel/src/net/mod.test.rs`,
  `the_write_looks_made_with_one_lookup_answer_as_the_looks_one_by_one`: over a byte-stream pair, a datagram pair, a
  netlink socket and the stream after its peer set `SO_PASSCRED`, for `(total, ranges)` in `(1, 1)`, `(70_000, 1)`
  and `(1, 2_000)`, the fused looks equal the looks one by one; after the peer's `SO_PASSCRED`,
  `blocking_write_goes_as_send(&f, 1)` is false.

Pitfalls:

- The open file grows by 16 bytes (232 to 248). In the `w110` probe the pipe round trip's user cycles rose by 133 over
  `w109` (5,639 to 5,772, still 64 under the reference) for 48 fewer instructions, though the pipe path makes none of
  the changed looks and its hot fields stayed on the same two lines; the issue reads this as code layout. The A/B
  benchmark did not see it (`pipe_latency` 1.009, `sched_pipe` 0.990). Keep `typed` from pushing hot fields onto a
  third line.
- Do not re-introduce `as_socket`/`as_io`: they still made one indirect call per look (`as_socket` stayed at 2.25 % of
  user cycles).
- `typed` must agree with `object` for the file's whole life: keep it private, compute it in the single constructor,
  never build `OpenFile` by literal elsewhere (the commit has exactly one `Arc::new(OpenFile { … })`).
- `as_write`/`sends_as_write` (a Unix socket that is no byte stream is not carried as `sendto`, because its `write`
  ends a record) is not in the base tree; the issue says it existed at `w107`, but no issue records why it was added.
- Three A/B runs were voided because another agent's runs shared the host. The issue replaces the load-average rule
  with the harness's `--cpus auto` (the first SMT thread of each physical core, skipping cores whose sibling is pinned
  or locked, seven consecutive cores of one NUMA node, the least busy window with its siblings), a per-CPU record of
  sibling busy time and run-queue delay (`cpuwatch.py`), and a floor run of one binary against itself.

## Proposed next steps

None for this case. Still open beside it: the socket wait `wait_for` builds its one-entry poll list with
`vec![PollEntry { … }]`, an allocation per wait; issue 0214 removed that allocation for the pipe wait only. The code
count of indirect calls was two too many for a round trip, and which two looks are skipped is not settled.

## Acceptance criteria

- [x] `unix_latency` at or below 1.01 against the reference over seven rounds in two runs on different host CPUs:
  `w110` **0.998** on cores 5–11 (picked by the harness: 14.35 against 14.38 µs) and **1.007** on cores 61–67. Also
  1.011 on CPUs 1–7 (14.51 against 14.35 µs, a window chosen by hand) and 1.010 on cores 23–29 (a run whose SMT
  siblings reached 15.1 % busy and in which every case read 0.6 points high). The floor, the same binary in both arms
  on idle cores 32–38, read 1.003; one run on such a window resolves about ±1 point a case.
- [x] The cause located. Per round trip (one guest, three rounds, `w110` beside `w109` and the reference): indirect
  branches retired 52 → **42** (reference 44), indirect calls mispredicted 34 → **24** (reference 22), all
  mispredicted branches 46.1 → 38.1 (reference 34.1), user instructions 5,491 → 5,237 (reference 5,583), user cycles
  6,378 → **5,898** (reference 5,772). The remaining gap is 126 cycles of a 38,500-cycle round trip, 0.3 %. The steps:
  `w108` took 722 user cycles off a unix1 round trip (7,179 to 6,457), `w109` 491 off the total (39,340 to 38,849),
  `w110` 480 user cycles more.
- [x] No neighbour worse: in the clean 25-case run `pipe_latency` 0.993, `sched_pipe` 0.987, `pipe_latency_4proc`
  0.989, `unix_bandwidth` 1.003, `tcp_latency` 0.997, `tcp_rr` 1.007; group geomeans 0.999 (micro), 0.993
  (concurrency), 1.001 (server), 0.984 (gvisor). `w110` against `w109` (25 cases, quiet host): no case moved more
  than 1.2 %, `unix_latency` 0.993.
- [x] The full regression passes: 14,753 gVisor cases, the five runtime suites, the census and its fuzz, the one-user
  census, the lock order (75 orders between 61 classes) and the 5 agent drills. No `scripts/verify.py` check is
  specific to this issue.

## References

- Code: `crates/sentry/sentry-kernel/src/fs/fd.rs` (`Typed`, `FileObject::typed`, `OpenFile::new_through`,
  `OpenFile::socket`, `OpenFile::io_object`), `net/tokens.rs` (`socket_of`), `io/file.rs` (`sentry_of`, `IoObject`),
  `net/socket.rs` (`Socket`), `net/calls.rs` (`blocking_write_goes_as_send`, `write_is_guests`, `needs_send`,
  `too_long`, `one_message`, `as_write`, `wait_for`), `io/carry.rs` (`blocking_socket_write`), `io/asyncio.rs`,
  `io/ioctl.rs`.
- Design: `docs/sentry/files-and-paths.md` ("Descriptors"), `docs/sentry/architecture.md` ("The thread's context",
  "Cache lines"), `docs/sentry/io-and-pseudo-files.md` ("Kinds of open file", "Reads and writes", "poll and select"),
  `docs/sentry/network-and-ipc.md` ("Sockets", "A write to a socket", "connect, accept, send and receive").
- Issues 0214 (the host borrowed in `wait_for`), 0212 (carried socket calls), 0204 (`new_through`), 0210 (the perf
  harness).
- Builds: `w107` to `w110`.
