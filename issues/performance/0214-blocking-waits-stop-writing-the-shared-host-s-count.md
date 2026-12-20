---
id: 214
title: "Blocking waits stop writing the shared host's count; the pipe round trip's allocations go"
type: performance
labels: [type/performance, area/sentry, priority/p2, needs/x86-kvm]
status: in-progress
opened: 2026-12-17
milestone: S9
---

## Status on this tree

This record was closed with "fixed in the commit that adds this file (blocking waits borrow the host; up to four I/O ranges on the stack; the wait's poll list kept on a line of its own; futex shards CachePadded)". The builds and runs it cites are KVM runs of an earlier tree, not of
this one, so they do not validate it. The change it describes is in this tree; the record stays in progress
until runs of this tree meet its acceptance, the perf cases `pipe_latency_4proc` (at or below 1.01) and `messaging_threads` (no worse than 0.984 and 1.002), and it is closed again only with those
run IDs.
Reopen it as open if a case misses its target; attach the instruction, cycle and locked-instruction
difference that locates the gap.

## Summary

With several processes doing pipe round trips at once, user code under this sentry stalled: `pipe_latency_4proc`
read 1.017 to 1.040 of the reference sentry (sandbox-lab `68803deb47`) in seven runs, while one pair read 1.008.
`io::rw::wait_fd` and eight other blocking-wait sites cloned the one `Arc<dyn Host>` every sentry thread shares, so
each blocking read or write did a `lock incq` and a `lock decq` on one shared cache line. Removing the clone took
`pipe_latency_4proc` to 0.995 and 0.997. Two allocations per blocking round trip then went too: `LinuxSpace::io`
describes up to four ranges on the stack, and `wait_fd` keeps its poll list in a thread-local on a cache line of its
own (`pipe_latency_4proc` 0.986 and 0.987 at `w115`).

The futex shards also moved from `#[repr(align(64))]` to `CachePadded` (128 bytes), from the padding review this
issue made (`w116`).

Criteria 1 (at or below 1.01) and 2 (the line named) are met. Criterion 3, user IPC level at four pairs, is open:
0.875 against 0.991, with memory-ordering clears not located.

## Environment

The x86_64 bare-metal KVM lab host, one QEMU guest of 4 vCPUs running the switcher kernel, both sentries (and, for
the A/B builds, both builds) in the same guest on the same pinned host CPUs. Branch `feat/sentry`, builds `w105` to
`w116`; the reference is sandbox-lab's sentry at `68803deb47`.

## Workload and method

- Found by five idle-host A/B runs of `w105` against the reference, seven rounds each on two sets of host CPUs:
  `pipe_latency_4proc` (`lat_pipe -P 4 -N 3`) read 1.024, 1.026, 1.033, 1.035 and 1.040 (mean 1.032); two later
  runs with another case list read 1.030 and 1.017.
- Localization runs of 21 cases cut three axes at once: four processes without a pipe cost nothing
  (`null_call_4proc` 1.008/1.009, `fork_exec_4proc` 1.001/1.005, `open_close_4proc` 0.983/0.982, `stat_4proc`
  0.963/0.963); bytes through a pipe cost nothing (`pipe_bandwidth` 0.975/0.972); servers are level. So the cost is
  in the round trip, the blocking wait and its wake. `unix_latency` (1.032/1.033) was split off to issue 0215.
- The `pp` probe: four pairs of processes ping-ponging a byte over two pipes, counted at two loop lengths, 9 readings
  a number. `pp` is a cost probe, not a latency probe (its wall time includes the pairs' waiting).
- `perf record` of user cycles at four pairs and `perf annotate` of `wait_fd`; `mem_inst_retired.lock_loads`.
- Site-by-site counters (`pp3 pipe4`: two lengths, counters in groups of four so none is multiplexed, five rounds in
  one guest; stalls sampled on their own event with DWARF call chains, flattened by symbol).

## Measurements

The `pp` probe, per round trip, this sentry (base) / reference:

| Case | 1 pair | 4 pairs | 16 pairs |
|---|---|---|---|
| user instructions | 5,922 / 5,508 | 4,387 / 4,449 (0.986) | 5,868 / 5,470 |
| user cycles | 6,330 / 5,900 | 5,047 / 4,603 (**1.096**) | 8,950 / 8,042 |
| kernel instructions | 24,092 / 24,072 | 21,093 / 21,083 | 28,844 / 28,891 |
| kernel cycles | 28,405 / 28,332 | 22,625 / 22,594 | 27,904 / 27,986 |
| user IPC | 0.936 / 0.934 | **0.869 / 0.966** | 0.656 / 0.680 |

Total cycles over the reference grow with the width: 1.015, 1.017 and 1.023 at 1, 4 and 16 pairs.

Host by reference (`w105` → `w107`), per round trip at four pairs, all three sentries in one guest:

| Case | Measured (`w105` → `w107`) | Baseline or budget (reference) | Ratio |
|---|---|---|---|
| user instructions | 3,938 → 3,931 | 4,447 | — |
| user cycles | 4,791 → **4,418** | 4,402 | — |
| user IPC | 0.822 → 0.890 | 1.010 | — |
| kernel cycles | 22,407 → 22,342 | 22,376 | — |
| total cycles | — | — | 1.016 → **0.999** |

At one pair, user cycles go 5,927 → 5,882 (1.0074 → 1.0042 of the reference's total); at sixteen pairs 8,248 →
8,015.

Site by site, per round trip at four pairs, each column a different guest:

| Count | `w110` | `w113` | `w114` | `w115` | reference |
|---|---|---|---|---|---|
| user instructions | 3,895 | 3,814 | 3,786 | 3,789 | 4,441 |
| user cycles over the reference | 0.998 | 0.950–0.989 | 0.967 | **0.966** | 1 |
| user IPC | 0.869 | 0.859–0.876 | 0.871 | 0.875 | 0.991 |
| mispredicted indirect calls | 17.13 | 15.06 | 13.03 | **13.03** | 13.19 |
| mispredicted indirect branches, all kinds | 19.14 | 17.06 | 16.06 | 16.07 | 16.32 |
| `l1d.replacement:u` | 136.5 | 129.4–132.4 | 125.9 | **119.9** | 114.7 |
| `machine_clears.count:u` | 0.47 | 0.68 | 0.91 | 0.88 | 0.31 |

L1D refills sampled at `w113`, this sentry / reference: `sdallocx` (the free of the poll list) 8.45 / 1.37;
`carry::write_range` and `read` 9.2 / 3.7; `sys_write` 9.3 / 4.3; `Thread::poll_once` 10.5 / 6.8;
`LinuxSpace::enter` 10.3 / 6.7.

## Target

1. `pipe_latency_4proc` at or below 1.01 against the reference.
2. The shared line named.
3. User IPC level with the reference at four pairs.

## Analysis

- **The profile.** `perf record` of user cycles at four pairs puts 67.5 % of the user cycles in the sentry's own
  object for both sentries. `io::rw::wait_fd` holds **10.78 %** of all user cycles, against **3.47 %** for the
  reference's `wait_ready`. `perf annotate` of `wait_fd` shows one instruction pair holding a third of the symbol:

  ```text
   0.03 : 1843e3: lock incq (%rax)
  34.62 : 1843e7: jle    ...
  ```

  Without a precise event a locked instruction's cost lands on the next instruction (skid). The `jle` is
  `Arc::clone`'s overflow check, so the 34.62 % is the `lock incq` of `std::sync::Arc::clone(ctx.kernel.host())`;
  the matching `lock decq` is in the caller.
- **Why one count is so expensive.** With four pairs, eight threads write the host's one count line on every round
  trip. `mem_inst_retired.lock_loads` is equal between the sentries (82.6 M against 83.2 M over 604,000 round
  trips): not more locked operations, but the same ones made dearer by the shared line. LLC misses are negligible
  (0.28 against 0.14 a round trip). The host does the same work for both (kernel instructions within 0.2 %); at four
  pairs this sentry runs fewer user instructions in more cycles, so the extra cycles are stalls.
- The same `let host = Arc::clone(ctx.kernel.host()); … block_until(&host, …)` shape stood at `io::rw::wait_fd`,
  `io::poll::wait`, `io::epoll::wait`, `net::calls::wait_for`, `pseudo::pty::wait_mirror`, `fs::fifo::nap`,
  `time::sleep_until`, `futex::wait` and `futex::pi::lock`. `docs/sentry/architecture.md` ("Cache lines") already
  lists "the host's reference count" as a shared line to avoid writing.
- **Two more per-round-trip allocations**, found site by site: `wait_fd` made its poll list with `vec![…]`, which
  `poll_once`'s push of the wake entry then grew; `LinuxSpace::io` collected a heap `Vec<Iovec>` on every request.
  In a static-pie binary `malloc` and `sdallocx` are reached through the GOT, so each is an indirect call. Both
  sentries install their seccomp filter with `SECCOMP_FILTER_FLAG_TSYNC` and no `SPEC_ALLOW`, and the switcher
  changes address space at each enter and exit, whose conditional mitigation issues an IBPB: a one-target indirect
  call site still mispredicts on its first execution after each enter, so every avoidable indirect call costs a
  misprediction a round trip.

## Fix

1. **The host by reference at every blocking wait on a hot path:** `ctx.thread.block_until(ctx.kernel.host(), …)`
   (or `ctx.host()`) in place of a cloned `Arc`. `block_until` keeps its `&Arc<dyn Host>` parameter, which the first
   `wake_fd` creation needs. The nine sites: `io::rw::wait_fd` (blocking read and write, splice, sendfile),
   `net::calls::wait_for`, `io::epoll::wait` (the blocking branch borrows the host; the non-blocking take calls
   `ctx.kernel.host().epoll_take(…)` directly), `io::poll::wait`, `pseudo::pty::wait_mirror`, `fs::fifo::nap`,
   `time::sleep_until`, `futex::wait` and `futex::pi::lock` (issue 0213). About a hundred other clones of the host
   remain on once-per-object paths (aio, fcntl locks, SysV IPC, clone, `wait4`, ptrace stops, signal waits, exec) and
   are left alone.
2. **Up to `FEW_IOVECS = 4` ranges on the stack** (`w112`): in `crates/sentry/sentry/src/linux/space.rs`, a new
   `with_iovecs(ranges, request)` builds the `Iovec` list in a stack array up to four ranges and in a `Vec` beyond;
   `LinuxSpace::io` calls `device::io_file` through it, as do `net_send` and `net_recv` (issue 0212).
3. **`wait_fd` keeps its poll list between waits** (`w114`), in `crates/sentry/sentry-kernel/src/io/rw.rs`: a
   thread-local `WAIT_LIST: Cell<Vec<PollEntry>>`. The wait takes it, clears it, reserves `WAIT_LIST_ROOM`, pushes
   the descriptor's entry, blocks and sets it back; a nested wait would take the empty `Vec` and make its own.
4. **The list gets a cache line of its own** (`w115`): `WAIT_LIST_ROOM = 8`, so eight 8-byte entries make a 64-byte
   allocation, which the allocator's 64-byte class places on a line of its own. The `w114` two-entry list was a
   16-byte allocation sharing a line with other threads' small allocations.
5. **`Thread::block_until`** (`crates/sentry/sentry-kernel/src/wait.rs`) calls `fds.reserve(1)` once before its loop
   for `Watch::Fds`, so `poll_once`'s push of the wake entry never grows the caller's list. The same change is listed
   under issue 0210's `pt97` round ("two allocations off the pipe path").
6. **The futex shards on cache lines of their own** (`w116`, from the padding review below):
   `crates/sentry/sentry-kernel/Cargo.toml` adds `crossbeam-utils.workspace = true` (already declared in the root
   `[workspace.dependencies]`, so no new workspace entry). In `futex/table.rs`, `Shard` loses `#[repr(align(64))]`,
   and `Table.shards` and `Table.pi` become `Box<[CachePadded<Shard>]>`; `shard()`, `pi_shard()` and `lock_two()`
   are unchanged through `Deref`. The doc comments give the reason for 128 rather than 64 bytes: the adjacent-line
   prefetcher pulls 128-byte pairs of lines. The table grows from 2 × 64 × 64 to 2 × 64 × 128 bytes, about 16 KiB,
   once per sentry.

Tests:

- `crates/sentry/sentry/src/linux/space.test.rs`,
  `a_request_takes_its_ranges_in_order_from_the_stack_up_to_a_few_and_from_the_heap_beyond`: for 0, 1, `FEW_IOVECS`,
  `FEW_IOVECS + 1` and 9 ranges, the list the closure sees equals the input ranges in order.
- No dedicated test for the borrowed host, the kept list or the shards' padding; the existing blocking pipe, socket
  and poll tests cover their behaviour. Suggested, not written: two consecutive `wait_fd` calls leave `WAIT_LIST`
  with capacity at least `WAIT_LIST_ROOM`; `align_of::<CachePadded<Shard>>() == 128` with a size that is a multiple
  of 128 on x86_64.

The padding review against the reference found these items alike: the record-lock shards (`io/locks.rs`,
`repr(align(128))`), `fs::KernelPart.moves` (16 `Padded` at 128), `View.top: Box<TopLinks>`, the unpadded view-table
lock and refusal counts, `ContextPart::hold` with `KEEPS_HELD`. The differing items were the futex shards (step 6)
and the thread's enter state (issue 0216). Checked on the pipe path and ruled out: the kernel's statistics (added once
in 256 calls), the call table (read-only), the pipe ends' `FdNumber` holds, `LinuxHost::poll` (one `ppoll`, no locked
operation), the open files' typed objects (borrowed). Rule kept: nothing more is padded until a measurement names a
line (`docs/architecture/workspace.md`, "Cache lines").

Pitfalls:

- The kept list must be large enough to stand alone on a line: a two-entry kept list is worse than the per-wait
  allocation for L1D refills (`poll_once` rose to 20.1 refills at `w114`).
- All nine wait sites change from the base tree; the original record counts `futex::wait` and `poll` as already done
  and seven as new.
- The socket wait `net::calls::wait_for` still builds its one-entry poll list with `vec![…]` each time: this issue
  removed the allocation for the pipe wait only.

## Proposed next steps

Criterion 3 stays open. At `w115` every user machine clear is `machine_clears.memory_ordering` (0.65 against 0.26 a
round trip; `machine_clears.smc` 0.00 in both): a load that lost its line to another core's store before it retired,
cross-core, the same class as the remaining L1D refills. At about 100 cycles each it is about 1 % of user cycles.
Sampled on the event, the clears land on the kernel's entry, and with a small period the kernel throttles the samples
to a few dozen, nearly all at the sentry's start; the guest's PMU has neither `cycle_activity.stalls_mem_any` nor
`xsnp_hitm`. The kept list added about 0.2 (0.69 → 0.91 at `w114`), and its line of its own did not take that back.
The remaining +5 L1D refills over the reference are spread over `sys_read`, `direct`, `fd::file` and the enter, where
the two sentries do the same work.

## Acceptance criteria

- [x] `pipe_latency_4proc` at or below 1.01 against the reference: `w107` **0.995** and **0.997** (two sets of host
  CPUs, seven rounds each); `w115` **0.986** and **0.987** (seven rounds, auto-picked windows), beside `pipe_latency`
  0.991/0.995, `sched_pipe` 0.993/0.979, `null_call_4proc` 0.999/0.999. `w107` against `w105` in one guest:
  `pipe_latency_4proc` 0.959 (6.365 against 6.638 µs), no case worse beyond its spread.
- [x] The shared line named: the `lock incq` of the host's `Arc` count in `wait_fd` (34.62 % of the symbol).
- [x] Mispredicted indirect calls level with the reference: 17.13 → 13.03 against 13.19; L1D refills +12 to +15
  over the reference → +5 (119.9 against 114.7).
- [ ] User IPC level at four pairs: 0.875 against 0.991. This sentry is level in cycles only because it runs about
  15 % fewer user instructions.
- [x] The full regressions of `w107`, `w115` (`ptw115`) and `w116` (`ptw116`) against the reference pass: gVisor's
  14,753 cases, the census (97 workloads) with its fuzz and census-one-user (71), java21 7,137, go1.22 12,028,
  nodejs22.2.0 3,964, php8.5.11 21,872, python3.12.3 42,141, the lock order (75 orders between 61 classes) and the
  agent drills (5 of 5). `scripts/verify.py` on the host passes every gate it runs (tests: 7,990 passed).
- [x] The futex shards' `CachePadded` (`w116`): `messaging_threads` against `w115` 0.944, 0.930, 0.939 (three runs of
  seven rounds); the hash cases about 1 % worse (`futex_4threads` 1.010, 1.012, 1.009; `futex_16threads` 1.006,
  1.008, 1.007; `futex_1thread` 1.002, 1.001, 1.000; inverted throughputs, above one is fewer operations). Against
  the reference in two windows: `messaging_threads` 0.984, 1.002; `futex_4threads` 1.009, 1.006; `futex_16threads`
  0.998, 0.995; `futex_1thread` 1.014, 1.009 (issue 0218). The gVisor futex cases and `threads_yield` are level. The
  trade, about 6 % on the many-thread case for about 1 % on the hash, was taken: it matches the reference's padding
  and the design's rule.

## References

- Code: `crates/sentry/sentry-kernel/src/io/rw.rs` (`wait_fd`, `WAIT_LIST`, `WAIT_LIST_ROOM`),
  `crates/sentry/sentry-kernel/src/wait.rs` (`Thread::block_until`, `poll_once`),
  `crates/sentry/sentry/src/linux/space.rs` (`with_iovecs`, `FEW_IOVECS`, `LinuxSpace::io`),
  `crates/sentry/sentry-kernel/src/futex/table.rs` (`Shard`, `Table`), and the wait sites `io::poll::wait`,
  `io::epoll::wait`, `net::calls::wait_for`, `pseudo::pty::wait_mirror`, `fs::fifo::nap`, `time::sleep_until`,
  `futex::wait`, `futex::pi::lock`.
- Design: `docs/sentry/architecture.md` ("Cache lines"; "Waiting, waking and interruption"), `docs/sentry/platform.md`
  ("Two interfaces", "I/O that moves once"), `docs/sentry/io-and-pseudo-files.md` ("Reads and writes", "How data
  moves"), `docs/sentry/costs.md` ("Padding to cache lines"), `docs/architecture/workspace.md` ("Cache lines").
- Issues 0213 (the futex look; the futex waits borrow the host), 0215 (`unix_latency`, split off from this issue),
  0216 (the thread's enter state aligned to 128), 0218 (`futex_1thread`), 0210 (`pt97`; the perf harness).
- Builds: `w105`, `w107`, `w110`, `w112` to `w116`; regression runs `ptw115`, `ptw116`.
