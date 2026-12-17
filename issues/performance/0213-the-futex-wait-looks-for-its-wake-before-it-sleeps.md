---
id: 213
title: "The futex wait looks for its wake before it sleeps"
type: performance
labels: [type/performance, area/sentry, priority/p2, needs/x86-kvm]
status: in-progress
opened: 2026-12-17
milestone: S9
---

## Summary

Two threads handing one futex word back and forth (`gv_futex_roundtrip`, gVisor's
`BM_FutexRoundtripDelayed/0`) were slower under this sentry than under the reference sentry (sandbox-lab
`68803deb47`), while this sentry did less work per round trip by every count taken: the time went into waiting,
not working. At `50f1417e` a queued `FUTEX_WAIT` slept at once: the look before the sleep that the design asks for
(`docs/sentry/signals-and-time.md`, "Futexes", wait step 4) was never built. With no look the round trip is 4.66
times the reference's.

The fix adds the look, for 5 µs where the design says 3 µs (see "Departure from the design"), only when the sentry
thread may run on more than one CPU, and a `parked` mark on the waiter token so a wake of a waiter that is still
looking takes no thread reference and makes no host call. The round trip is level (0.996 over five idle-host runs,
build `w105`). The record stays in-progress: the length is settled and the round trip is level, but the margin
(5 µs sits near a cliff) and the root cause of the cascade of sleeps are open.

## Environment

The x86_64 bare-metal KVM lab host, one QEMU guest of 4 vCPUs running the switcher kernel. Both sentries ran in
the same guest on the same pinned host CPUs (`scripts/sentry-perf/run.sh` with `--sentry` and `--sentry-alt`).
Branch `feat/sentry`, builds `w105` to `w116`; the reference is sandbox-lab's sentry at `68803deb47`.

## Workload and method

- Found by the benchmark's A/B of all 69 cases against the reference. Every family came within 3 % except
  `gv_futex_roundtrip`: 1.029 over three rounds and 1.056 over seven (2,903 against 2,750 ns a round trip).
- A window sweep: seven builds of one tree differing only in the look's length, each against the reference's 3 µs
  build; ten cases, three rounds, one guest a build.
- The two lengths that mattered (5 µs and 3 µs) as the two arms of one guest: seven rounds, fourteen cases, with a
  floor run (the 3 µs build against itself) beside it.
- The `futex-histogram` record of arrival times on `BM_FutexRoundtripDelayed/0` itself, in two guests (`narrow`:
  4 host CPUs; `wide`: 14), with sleeps counted as context switches over iterations.
- A `futb.c` probe (two threads, two million handoffs) for switch counts, and `itrace` instruction traces
  (200,000 single-stepped instructions, the last 60,000 kept) for the locked-instruction counts.
- Five idle-host placements against the reference, on two sets of host CPUs (1–7 and 61–67).

## Measurements

Work per round trip before the fix, against the reference:

| Case | Measured | Baseline or budget | Ratio |
|---|---|---|---|
| user instructions an iteration (`perf stat`, with the look) | ~140 | ~1,068 (reference) | — |
| locked instructions a wake | 9 | ~10.3 (reference) | — |
| allocator share of instructions | 5.2 % | 32 % (reference) | — |

The sweep (`gv_futex_roundtrip` against the reference's 3 µs; the reference held 2,729–2,818 ns throughout):

| Case | Measured | Baseline or budget | Ratio |
|---|---|---|---|
| no look (the base tree) | 12,930 ns | reference | 4.664 (worst other case `messaging_threads` 1.106) |
| 1 µs look | 9,557 ns | reference | 3.469 (`pipe_latency_4proc` 1.034) |
| 2 µs look | 4,622 ns | reference | 1.694 (`nginx_keepalive` 1.040) |
| 3 µs look | 2,821 ns | reference | 1.021 (`pipe_latency_4proc` 1.032) |
| 5 µs look | 2,713 ns | reference | 0.963 (`nginx_keepalive` 1.025) |
| 10 µs look | 2,695 ns | reference | 0.972 (`pipe_latency_4proc` 1.030) |
| 20 µs look | 2,855 ns | reference | 1.024 (`nginx_keepalive` 1.049) |

The regime record (`futex-histogram`):

| Guest, look | ns an iteration | Sleeps, share of iterations | Waits whose wake missed the look |
|---|---|---|---|
| `narrow`, 3 µs | 3,211 | 11.2 % | 47.1 % |
| `narrow`, 5 µs | 2,823 | 0.029 % | 0.27 % |
| `narrow`, 50 µs | 2,809 | 0.010 % | 0.009 % |
| `wide`, 3 µs | 3,130 | 6.5 % | 63.6 % |
| `wide`, 5 µs | 2,874 | 0.031 % | 0.094 % |
| `wide`, 50 µs | 2,851 | 0.007 % | 0.001 % |
| reference, 3 µs (three readings) | 2,773–2,894 | 1.08–2.79 % | — |

`futb` switch counts: at 3 µs 1,089 / 887 (reference 440, 232, 246 / 182, 437, 112); at 5 µs 132 / 116; at
50 µs 64 / 44.

## Target

`gv_futex_roundtrip` level with the reference on two sets of host CPUs, with the cause of the extra sleeps located
and a margin that does not depend on one look length. The first part is met; the second and third are not.

## Analysis

- **No look at all.** In the base tree a queued waiter slept at once (`futex::wait` went straight to
  `Thread::block_until`), although `docs/sentry/architecture.md` ("Constants": "Futex wait spin | 3 us, only with
  more than one CPU"), `docs/sentry/platform.md` ("The futex waiter count") and `docs/sentry/signals-and-time.md`
  (wait step 4) all specify one. The "none" row of the sweep is 4.66 times the reference.
- **At an equal 3 µs look this sentry still lost.** With the look built at the design's 3 µs, it slept 3.6 times as
  often as the reference: in `futb`, 1,089 / 887 switches against the reference's means of 306 / 244.
- **The look's length decides a regime, not a last few wakes.** Undisturbed (a 50 µs look), 92.7 % of wakes arrive
  within 1 µs, 98.7 % within 2 µs and 99.45 % within 3 µs, so a 3 µs look should miss about 0.5 %. It actually
  missed 47 % (`narrow`) and 64 % (`wide`). Each sleep takes the thread off its CPU, which starts the next handoff
  out of phase, which earns another sleep: a cascade with a gain above one. At 3 µs the sentry settles at 11.2 % /
  6.5 % of iterations sleeping, at 5 µs at 0.029 % / 0.031 %. A sleep costs 3 to 4.5 µs once its effect on the next
  handoff is counted (361 ns excess over 11.2 % of iterations), so a look of up to about 4 µs is free in expectation
  whenever it saves one sleep. Why the cascade starts is not located.
- **Every wake paid for the thread, even when the waiter was still spinning.** `futex::table::take_waiters` pushed
  every taken waiter's thread: an `Arc::clone` under the shard lock (`lock inc`), a `lock dec` at the drop, and an
  `xchg` on the thread's park word in `Thread::wake`, three of the nine locked instructions a wake. The trace listed
  the nine, each once a wake: an `xchg` and a `lock inc`/`lock dec` in `futex::table::take_waiters`; a `lock add` in
  `SpaceFutex::futex_waiters`; an `xchg` and a `lock cmpxchg` in `futex::futex`; an `xchg` and a `lock dec` in
  `ipc::wake`; an `xchg` in `run::run`. The design's token is "woken, parked, its current key", but the base
  `Waiter` had no `parked` field; the reference's token has one, which the wake reads first.
- In `futb`'s quiet distribution the arrivals have two humps: a main mode at 375–1,125 ns and a fixed second hump at
  1,625–1,875 ns holding about a tenth of them. The second hump is unexplained.

### Departure from the design

The look is `WAIT_SPIN_NS = 5_000` ns. `docs/sentry/architecture.md` ("Constants": "Futex wait spin | 3 us, only
with more than one CPU"), `docs/sentry/platform.md` ("The futex waiter count": "A wait spins for 3 us before it
parks") and `docs/sentry/signals-and-time.md` ("Futexes", wait step 4: "spin up to 3 us") say 3 µs; `docs/sentry/costs.md`
says 3 µs too ("The round trip and the switcher": "Futex look before sleeping", "Futex look's clock read"; "The
timed waits"). The branch's commit changed no `docs/` page; the rebuild follows the branch, sets those pages to 5 µs
(the two sentences of sandbox-lab's timed-wait evidence keep its 3 µs, marked "5 us since") and records the deviation
from sandbox-lab as D-66 in `docs/decisions/register.md`. The evidence for 5 µs is the same-guest pair: 5 µs over
3 µs is 0.964 (2,804 against 2,907 ns) against a floor of 1.000 (8–9 % spread inside each arm); the boot-to-boot
drift (about 3.5 points) was as large as the difference between the two sweep rows, so the sweep alone could not
settle them.

## Fix

Rules that must not change: a waiter woken during the look answers 0; an interrupt ends the look, and the block that
follows sees `interrupted`, dequeues and answers `ERESTARTSYS` or `ERESTART_RESTARTBLOCK` as before; the look
ignores the deadline (a wait whose end has passed still looks, then sleeps the slack once, as step 4 says). The
`parked` mark is a Dekker pair: the waiter stores `parked = true` (`SeqCst`) before its block loads `woken`
(`SeqCst`); the waker stores `woken = true` (`SeqCst`) before it loads `parked` (`SeqCst`). The two PI hand-overs
follow the same rule with `pi` and `woken` as the condition words; the PI lock does not look first.

All in `crates/sentry/sentry-kernel/src/futex/`:

1. `mod.rs`: `pub const WAIT_SPIN_NS: u64 = 5_000`, its doc comment carrying the regime argument; a private
   `looked_for()` that returns it (in a `futex-histogram` build it reads `AGENTRUN_SENTRY_FUTEX_LOOK_NS` instead).
2. `mod.rs` `KernelPart`: a field `spin: OnceLock<u64>` and `wait_spin_ns(&self, host: &dyn Host) -> u64`. At the
   first wait it reads the calling sentry thread's affinity (`host.sched_getaffinity(host.gettid(), …)`, the mask
   sized `host.cpu_mask_size().clamp(8, 1024)`) and counts the set bits: more than one CPU gives `looked_for()`,
   otherwise 0; a failed read counts 0 CPUs. The value is cached for the sentry's life.
3. `mod.rs`: a private `look_for_wake(ctx, waiter, ns) -> bool`. It borrows the host, takes a start time, and loops
   while the thread is not interrupted: on `waiter.woken` it answers true; otherwise `spin_loop()`, and every 8th
   look reads the clock and stops at `>= ns`.
4. `mod.rs` `wait`: after the queueing, `if spin != 0 && look_for_wake(ctx, &waiter, spin) { return Ok(0); }`, then
   `waiter.park()`, then `block_until(ctx.kernel.host(), …)` with the host borrowed, not cloned (issue 0214).
5. `table.rs` `Waiter`: a field `parked: AtomicBool` and `park()`, a `SeqCst` store of true.
6. `table.rs` `take_waiters`: after `woken.store(true)` and `uncount`, push `Arc::clone(&w.thread)` only if
   `w.parked.load(SeqCst)`; the waiter is counted woken and dequeued either way. Every waker (`wake`, `wake_key`,
   `requeue`, `wake_op`) goes through it.
7. `pi.rs`: `lock` drops its host clone and calls `waiter.park()` before `block_until`; `unlock` and `retry_one`
   wake the handed or told waiter's thread only if `w.parked`.
8. `mod.rs`: `wake_room(n) -> Vec<Arc<Thread>>`, `Vec::with_capacity(n.clamp(1, 8))`, in place of `Vec::new()` in
   `wake`, `wake_key`, `requeue` and `wake_op`, so the first push no longer allocates under the shard lock.

The measurement feature `futex-histogram` (measurement builds only, in use by this issue):
`crates/sentry/sentry-kernel/Cargo.toml` gets `[features] futex-histogram = []` and `crates/sentry/sentry/Cargo.toml`
`futex-histogram = ["agentrun-sentry-kernel/futex-histogram"]`. The new `futex/histogram.rs` (compiled in every
build; only its call sites are cfg-gated) keeps process-wide `Relaxed` statics: `WIDTH_NS = 125` and `BUCKETS = 128`
(the first 16 µs), `CAUGHT`, `OVER`, `MISSED` and `LOOK_NS`, with `set_look`, `caught`, `missed`, `counts` and
`report`. `wait_spin_ns` calls `set_look`; `look_for_wake` calls `caught(elapsed)` on a wake and `missed()` when the
time runs out (not on an interrupt). In `crates/sentry/sentry/src/linux/start.rs`, `open_wake_log()` opens the file
named by `AGENTRUN_SENTRY_FUTEX_WAKE_LOG` (create and append) right after the `close_range` sweep and before the
confinement, and `run()` writes `histogram::report()` to it after the application has gone; both are empty without
the feature. The record never goes to the application's stdout or stderr, which the benchmark reads. Its report
lines are `FUTEXWAKE look_ns=… width_ns=125 waits=… caught=… over=… missed=…`, the running share below each mark of
500, 1,000, 2,000, 3,000, 5,000, 10,000 and 16,000 ns, the missed share, and one line per non-empty bucket.

Tests, in `crates/sentry/sentry-kernel/src/futex/mod.test.rs`:

- `a_waiter_looks_for_its_wake_only_with_more_than_one_cpu`: the test host's 4-CPU mask gives `WAIT_SPIN_NS`; a
  host thread pinned to CPU 0 gives 0.
- `the_look_ends_at_a_wake_an_interrupt_or_its_time`: with no wake a 50 µs look is false after at least 50 µs and
  the host's `parks` is unchanged; a wake stored after 5 ms ends a 10 s look true; with `interrupted` set the look
  answers false at once.
- `a_wake_takes_the_thread_of_a_sleeping_waiter_and_not_of_a_looking_one`: both waiters are marked woken, dequeued
  and counted; only the parked one's thread is in the output.
- `a_wake_during_the_look_makes_no_call`: up to 200 rounds of a real private `FUTEX_WAIT` and `FUTEX_WAKE`; at least
  one round leaves both `parks` and `unparks` unchanged.

And in `crates/sentry/sentry-kernel/src/futex/histogram.test.rs` (the tests share the statics, so each compares
before and after): `an_arrival_lands_in_the_bucket_of_its_time`, `an_arrival_past_the_last_bucket_is_counted_apart`,
`a_look_that_ended_unwoken_is_counted_apart`, `the_report_names_the_look_and_every_bucket_that_holds_something`.

Pitfalls:

- The mark makes 3 µs worse. The removed `xchg` had left `PARK_NOTIFIED` on the thread, which made the next block's
  CAS fail and gave it one free extra look; without it, at 3 µs the switches rise from 297,902 to 387,340 and the
  time from 3,414 to 3,702 ns. Ship the mark only together with the 5 µs look.
- Rejected: a cheaper deadline read. The look reads the clock through `platform::monotonic_ns(&dyn Host)` (1.81 % of
  cycles); a raw `u64` read gave 1.041 against a floor of 1.012, worse, apparently because denser looks contend on
  the waiter's flag. Reverted.
- Rejected: yielding the CPU once and looking again before the sleep. At 3 µs it cut sleeps 4.3-fold (269,151 to
  63,426) and time 11.3 % (3,392 to 3,009 ns), still 5.1 % behind the reference; at 5 µs it changed nothing (1.007
  against a floor of 1.000). A stronger form (two turns, or a turn plus a second look) is untried.
- Excluded: the shard table. The round trip hammers one shard, so false sharing between shards cannot reach it.
- `wake_room` always allocates (capacity at least 1), even when no waiter is parked, which with the mark is the common
  case; the base `Vec::new()` allocated only on a push. A small inline buffer would avoid it; no gain was measured
  either way.
- `wait_spin_ns` is cached from the first waiting thread's affinity for the sentry's life; a later affinity change
  does not re-read it.
- The histogram's `(past the look)` suffix means past the record's 16 µs, not past the configured look; its statics
  (about 1 KiB) exist in every build, so "a build without the feature carries nothing" holds for the counting, not
  for the symbols. In control mode the histogram is never written.

## Proposed next steps

- The chief risk is the cliff: 0.55 % of undisturbed arrivals lie past 3 µs and 0.375 % past 5 µs, and that
  difference is the whole gap between 11 % and 0.03 % sleeping. A guest with more vCPUs or another scheduler could
  move the edge. The durable fix is a lower gain (a waiter that does not sleep on its first miss, or a cheaper sleep
  and wake than `FUTEX_WAIT`/`FUTEX_WAKE` on the park word), not a longer look.
- Measure 4, 5, 6 and 8 µs and a wider guest.
- Bound the CPU the look spends (`control_cpu` with the two lengths as arms).
- Name the second hump of `futb`'s arrivals.
- Prove each `itrace` unit holds one wake and one wait before comparing counts.
- If the cascade's gain is lowered, measure 3 µs again and move the design pages and D-66 with the result.

Measurement rules this issue leaves: no placement against the reference from a single run (one identical pair of
binaries read 0.972 and 1.017 in two runs); no product of two runs; a run's case list is part of its conditions
(`nginx_keepalive` moved four points when the list changed, and was withdrawn as a finding).

## Acceptance criteria

- [x] The look is built, only with more than one CPU, and the `parked` mark spares a looking waiter's wake its thread
  reference and host call (the four tests above).
- [x] `gv_futex_roundtrip` level with the reference: `w105` (5 µs and the mark), five idle-host runs on CPUs 1–7 and
  61–67, **0.996** (0.974, 0.997, 0.990, 1.007, 1.010); with the host passed by reference (issue 0214), 0.986 and
  0.996 in two runs. The two CPU sets do not read alike (0.982 on 1–7 against 1.005 on 61–67); the reference's own
  round trip spans 2,714–2,821 ns over twenty runs.
- [x] The mark alone, the two arms of one guest over seven rounds: 0.979 (2,695 against 2,754 ns), every other case
  within 1.3 %, family geomeans 0.992–1.007. A direct probe read it neutral (2,977.1 against 2,978.3 ns) but cannot
  see 2 %: the same binary drifts 5.5 % between boots, so the benchmark is the gate.
- [x] `wake_room`: 1.004 against a floor of 1.012, no measurable gain; kept because the hot lock no longer holds the
  allocator.
- [x] The mark's full regression against the reference passed every part but one: Go's
  `net/http/pprof::TestDeltaProfile` was skipped ("mutex profile is not working") in one run; it ran in all nine
  reruns (six with the mark, three without), so it is read as a load-sensitive flake of a busy run.
- [ ] The margin: 5 µs is shown to hold on a wider guest and other look lengths, or the gain of the cascade is
  lowered.
- [ ] The root cause of the cascade is located.
- [x] The design pages and the code agree on the look's length (5 µs; D-66).

## References

- Code: `crates/sentry/sentry-kernel/src/futex/mod.rs` (`WAIT_SPIN_NS`, `looked_for`, `KernelPart::wait_spin_ns`,
  `look_for_wake`, `wait`, `wake_room`), `futex/table.rs` (`Waiter::parked`, `Waiter::park`, `take_waiters`),
  `futex/pi.rs` (`lock`, `unlock`, `retry_one`), `futex/histogram.rs`, `crates/sentry/sentry-kernel/src/wait.rs`
  (`Thread::block_until`), `crates/sentry/sentry/src/linux/start.rs` (`open_wake_log`, `report_wake_arrivals`).
- Design: `docs/sentry/signals-and-time.md` ("Futexes", wait step 4), `docs/sentry/architecture.md` ("Constants";
  "Waiting, waking and interruption"), `docs/sentry/platform.md` ("The futex waiter count"), `docs/sentry/costs.md`
  ("The round trip and the switcher", "Measurement rules").
- Issue 0214 (the host borrowed at the futex waits; the futex shards' `CachePadded`), issue 0218 (the early `EAGAIN`
  path), issue 0212 (`futex_wait_changed`), issue 0210 (the gate and the perf harness).
- Builds: `w105` (5 µs and the mark), `w116`.
