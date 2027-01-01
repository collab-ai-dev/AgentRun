---
id: 211
title: "A census fuzz seed drove the sentry to the guest's OOM killer"
type: bug
labels: [type/bug, area/sentry, priority/p2, needs/x86-kvm]
status: closed
opened: 2026-12-17
closed: 2027-01-01
milestone: S10
resolution: "fixed in e69344ae"
---

## Summary

With seed `1797044677`, the census dispatch fuzz (`agentrun-sentry-fuzz`) grew the sentry to about 8 GB of anonymous
memory in about 228 s, and the guest's OOM killer killed it. One fuzzer call, `process_vm_writev` with 25 remote vectors
of random 64-bit lengths, made `ptrace/vm.rs` build a list of every 4 KiB piece of every range before copying a byte. The
copy now walks both vector lists with two cursors and one 4 KiB buffer, and the vectors are checked as the kernel checks
them. Four lists that grew without limit and one loop that a fatal signal did not end were bounded in the same commit.

The record says `in-progress`: its three acceptance criteria are checked, and the follow-ups under "Proposed next steps"
are open.

## Environment

Branch `feat/sentry` on base `50f1417e`. Regression run `ar14`; builds `w39`, `w44`, `w50` (before), `w51` (the `vm.rs`
fix) and `w59` (with the four lists and the loop). The x86_64 KVM lab host, a QEMU guest on the switcher kernel, the
census image. Reference: sandbox-lab's sentry (`sl30`).

## Steps to reproduce

Each regression draws a new seed (`ar11` passed with another one). `scripts/sentry-census/run.sh` passes no
`CENSUS_FUZZ_SEED` into the guest, so pin the seed through `--extra`, which copies `DIR/*.sh` over the default
workloads:

1. Copy `scripts/sentry-census/w/fuzz.sh` into a directory of its own, its `seed=...` line replaced by
   `seed=1797044677`.
2. Run the fuzz alone and read `DIR/run.log` (the OOM line, `RESULT fuzz sentry 1 rc=137`, the seed, the sentry's
   `signal=9`):

```sh
scripts/sentry-census/run.sh --image census.ext4 --kernel bzImage --sentry agentrun-sentry \
  --busybox busybox --report-dir DIR --fuzzer agentrun-sentry-fuzz --fuzz-seconds 600 \
  --workloads fuzz --modes sentry --extra EXTRA_DIR
```

3. To bisect inside the seed, a scratch patch of the fuzzer (not committed) that prints each child's number and logs
   each call before making it, with the sentry's anonymous RSS sampled once a second. The growth starts at about 219 s,
   in child 835; child 835 alone reproduces it in 8 s, children 833 and 834 alone do not. Its call that never returns is
   `process_vm_writev` (311) with 1 local vector and 25 remote vectors drawn from random words.

## Expected behavior

Linux `process_vm_rw`, in order:

1. `flags != 0`: `EINVAL`.
2. The local vectors with `import_iovec`: more than 1,024 `EINVAL`; the array copy `EFAULT`; any negative length
   `EINVAL` (all entries read before any range is checked); each range past user space `EFAULT`, even an empty one or
   one the copy never reaches; the total capped at `MAX_RW_COUNT` (`0x7fff_f000`).
3. An empty local total answers 0, before the remote array is read.
4. The remote vectors with `iovec_from_user`: more than 1,024 `EINVAL`; the copy `EFAULT`; a negative length `EINVAL`.
   No range check: a bad remote range is found when its page is pinned.
5. No remote byte answers 0, before the PID lookup.
6. The target (`ESRCH`) and the access check (`EPERM`).
7. The copy moves what fits in both sides, stops at the first page that cannot be pinned on either side, and answers
   the bytes moved, else the error.

The reference sentry ran the full 600 s with status 0.

## Actual behavior

The sentry grew to about 8 GB of anonymous memory and was killed at 228 to 230 s. The growth was identical, to within a
few hundred kB, in every AgentRun run (`w39` and `w44`, so not caused by issue 0204's changes).

## Logs and evidence

```text
anon-rss:7827720kB
fuzz status 137; run.sh exited 6 ("the guest's kernel reported a fault")
```

## Analysis

`crates/sentry/sentry-kernel/src/ptrace/vm.rs`, `transfer`, built `pieces(&lv)` and `pieces(&rv)` before copying a
byte: one `(u64, u64)` per 4 KiB piece of every range. A length that is a random 64-bit word made up to 2^51 entries of
16 bytes. The local vectors also skipped the kernel's checks: no negative-length `EINVAL`, no range-past-user-space
`EFAULT`, no `MAX_RW_COUNT` cap.

After the call was found, the sentry was read for allocations sized by a guest's argument. A `Weak<T>` pins its `Arc`'s
whole allocation block until the last `Weak` goes, so a list of dead `Weak`s leaks the blocks as well as its own slots.
That read found four unbounded lists and one loop (Fix, items 2 to 6).

## Fix

Paths under `crates/sentry/sentry-kernel/src/`.

1. **`ptrace/vm.rs`, `transfer`.** `flags != 0` is the only check before the local vectors, which are read with
   `io::user::read_vectors` (the reader `readv` uses: count, `EFAULT`, `EINVAL`, `check_range` against `USER_TOP`,
   `MAX_RW_COUNT`); an empty local total answers 0. `read_iovecs` becomes `read_remote` (at most 16 KiB after the
   `rcount > IOV_MAX` refusal, preallocated, `EINVAL` on a negative length); the empty-remote test is
   `rv.iter().all(|v| v.1 == 0)`. `pieces()` and `total()` are removed; new `step(local, left_local, remote,
   left_remote)` answers the minimum of both remainders and of both addresses' bytes to the end of their page, always 1
   to 4,096 while bytes are left on both sides. The copy loop keeps two cursors, skips finished and empty ranges,
   checks a pending `SIGKILL` between two turns, forms addresses with `wrapping_add` (a remote range is never
   range-checked and may wrap; a wrapped address faults), moves bytes through one `vec![0u8; 4096]`, and ends at the
   first failed read or write. Nothing moved answers `ESRCH` for a zombie target, else `EFAULT` (unchanged).
   **The bound:** per call at most 16 KiB of local vectors, 16 KiB of remote vectors and a 4 KiB buffer; time bounded by
   the local total (at most `MAX_RW_COUNT` bytes, about 524,000 turns), with a `SIGKILL` check every turn; a fault costs
   only the bytes of its own page.
2. **`change.rs`, `ChangeSource::watch`.** Every open of a `/proc/sys` file and of `/proc/<pid>/mounts` or `mountinfo`
   pushed a `Weak<ChangeWatch>`, pruned only by `changed()`, so a sysctl that never changes kept them all. Before the
   push, when `len >= max(capacity, PRUNE_FROM)` (`PRUNE_FROM = 16`), keep the live entries and
   `shrink_to(max(live * 2, PRUNE_FROM))`.
3. **`signals/signalfd.rs`, `make`.** Each signalfd pushed a `Weak<SignalFd>` pruned only by a send. Under the same
   lock, when `len >= 16 && len == capacity`, keep the live ones before the push.
4. **`fs/fifo.rs`, `Fifos`** (rewritten). The map of write opens kept one entry per FIFO ever opened for writing. It now
   keeps `waited: FastMap<(dev, ino), Waited { waits, write_opens }>` with the guard `Wait` (`Drop` removes the last
   waiter's entry, also on the `ERESTARTSYS` path), `written(&Wait)`, and `opened_for_write` counting only where a wait
   exists. The meaning is unchanged: a write open through the sentry since the wait began.
5. **`signals/deliver.rs`, `slow`.** A signal the tracer named that the thread now blocks was pushed with
   `push(info, u64::MAX, true)`, a new entry outside every limit, one per stop. It is now
   `push(info, send::queue_limit(&ctx.process, &info), false)` (`queue_limit` made `pub(super)`), as Linux
   `ptrace_signal` requeues through `send_signal_locked`; `MARK_TRACED` is still set.
6. **`io/aio.rs`, `sys_io_submit`.** A request runs at once inside `submit_one`, so a list ran to its end after a
   `SIGKILL`. At the top of each turn, `if done > 0 && io::rw::fatal_pending(ctx) { break; }`; the first request always
   runs. A liveness bound, not a memory one; Linux checks no signal here because its requests are asynchronous.

Leads from the same read left unchanged, because the reference holds the same size and the kernel's own limits bound
them: the whole rendering of `/proc/<pid>/maps` at its open, the System V semaphore total `SEMMNS`, the message queues
of a guest root, the count of terminals of a devpts instance, and the count of mounts of a namespace.

Tests:

- `ptrace/vm.test.rs` (new; drives `serve` with `nr::PROCESS_VM_WRITEV` into the caller's own process, faults injected
  with the test host's `fault_at` and `clear_fault`): `a_step_ends_at_the_end_of_either_range_and_of_either_page`,
  `a_range_far_longer_than_any_memory_moves_what_the_other_side_holds` (fails without the fix, by allocation),
  `a_fault_costs_the_bytes_of_its_own_page_alone`, `vectors_are_refused_as_the_kernel_refuses_them`.
- `ptrace/mod.test.rs`: `a_blocked_signal_the_tracer_names_waits_once` (the queue stays at 1 entry over three rounds).
- `change.test.rs`: `watches_that_went_leave_a_source_that_never_changes` (100,000 create-and-drop cycles leave at most
  64 entries).
- `signals/mod.test.rs`: `signalfds_that_went_leave_a_process_that_no_signal_reaches` (5,000 pairs leave at most 64).
- `fs/fifo.test.rs`: `a_wait_sees_the_write_opens_of_its_own_fifo_since_it_began` and
  `a_fifo_nobody_waits_on_has_no_entry` replace `write_opens_count_by_device_and_inode`.
- `io/aio.test.rs`: `a_fatal_signal_ends_a_list_of_requests_between_two` (three writes with `SIGKILL` pending answer 1).

Pitfalls:

- Never size an allocation by a guest's length word: walk ranges with cursors, and bound work by the local total, not by
  the remote lengths.
- Keep the check order exactly as above; the tests pin it (an empty local side answers 0 before the remote array is
  read, even when it holds a negative length).

**Design text.** The design text for `process_vm_readv` and `process_vm_writev` (`docs/sentry/signals-and-time.md`,
end of "ptrace") listed only the count checks for the vectors, and the branch's commit did not update it. The rebuild
follows the branch: that paragraph and row 310 of `docs/sentry/system-calls.md` now give the vectors' checks above, the
walk by pieces that cross no page, and the bound on what a call allocates.

## Proposed next steps

- Add seed `1797044677` to a fixed regression list; the regression's census fuzz still draws a seed per run.
- The five leads above stay unbounded below the kernel's own limits.

## Acceptance criteria

- [x] Child 835 alone, `w51`: the call answers `EINVAL`, the child ends, the sentry stays near 1 MB of anonymous memory
  (`w50`: killed after 8 s, the call never returns).
- [x] Seed `1797044677`, 600 s, `w51`: status 0, `finished=1907 timed_out=300 asleep=299 calls=335489 ok=27432`;
  `w59` (with the four lists and the loop): status 0, `calls=335170 ok=27455`. The reference (`sl30`) also gives status 0.
- [x] Regression `pt55` (issue 0210): both census fuzz parts pass.

## References

- Issue 0210 (the census runner and `fuzz.sh`), issue 0212 (`ctx.creds()` and the `Ranges` type in the same hunks),
  issue 0204 (ruled out as a cause).
- Design: `docs/sentry/signals-and-time.md` ("ptrace", the `process_vm_readv` and `process_vm_writev` paragraph),
  `docs/sentry/system-calls.md` (rows 310 and 311), `docs/sentry/files-and-paths.md` ("Opens", the FIFO row),
  `docs/sentry/gates.md` (the fuzzers).
- Code: `crates/sentry/sentry-kernel/src/ptrace/vm.rs` (`transfer`, `read_remote`, `step`),
  `crates/sentry/sentry-kernel/src/change.rs` (`ChangeSource::watch`, `PRUNE_FROM`),
  `crates/sentry/sentry-kernel/src/signals/signalfd.rs` (`make`), `crates/sentry/sentry-kernel/src/fs/fifo.rs`
  (`Fifos`, `Wait`), `crates/sentry/sentry-kernel/src/signals/deliver.rs` (`slow`),
  `crates/sentry/sentry-kernel/src/signals/send.rs` (`queue_limit`), `crates/sentry/sentry-kernel/src/io/aio.rs`
  (`sys_io_submit`).
