---
id: 204
title: "A served call cost 128 more user instructions than the reference"
type: performance
labels: [type/performance, area/sentry, area/kernel, priority/p2, needs/x86-kvm]
status: in-progress
opened: 2026-12-17
milestone: S9
---

## Status on this tree

This record was closed with "fixed in the commit that adds this file (hot steps inline, one unchecked page head, the thread page behind a raw thread-local pointer, results by one plain copy)". The builds and runs it cites are KVM runs of an earlier tree, not of
this one, so they do not validate it. The change it describes is in this tree; the record stays in progress
until runs of this tree meet its acceptance, the perf case `null` (one served call: user instructions within +3 % of the reference), and it is closed again only with those
run IDs.
Reopen it as open if a case misses its target; attach the instruction, cycle and locked-instruction
difference that locates the gap.

## Summary

A `getppid` that the sentry serves cost +128 user instructions over the reference (sandbox-lab's sentry at
`68803deb47`, build `sl30`); the kernel side matched. The causes were out-of-line calls in the serve and the finish,
four range checks per exit, a `RefCell` borrow of the thread's page, a `Result`-shaped enter answer and register
temporaries. The fix inlines the hot steps and moves the rare paths out of line (`#[cold]`), makes the held-number
check a bit test, reads one unchecked 23-word head of page 0, reaches a boxed page through a raw thread-local
pointer, keeps the bound space and the waiting results in thread-local cells, issues host calls with an inline
`syscall`, builds the copy-descriptor tables at compile time and copies the thread's private page ranges plainly.
Final user instructions against the reference: `null` −3.5 %, `stat` −8 %, `open` −5.5 %.

Two behaviour fixes rode along: an access-mode-3 open on a read-only mount now follows Linux, and a path whose last
name is a link is read once (three lookups) instead of walked.

## Environment

- Base tree `50f1417e`; builds `w36` to `w61` of branch `feat/sentry` (cumulative A/B builds `w37a` to `w37d`).
- One bare-metal x86_64 KVM host and one QEMU guest running the switcher kernel (interface revision 30), CPUs 216 to
  219 pinned for both arms, arms rotated between rounds.
- Reference: sandbox-lab's sentry at `68803deb47` (`sl30`).

## Workload and method

Perf case: per-call loops of `null` (`getppid`, served by the sentry), `stat` and `open`+`close`, and of `stat` and
`open` through a last-name link (`statl`, `openl`: `/var/tmp/pc/l`, a link to `f` in the same directory). `perf stat`
over 1,000,000 calls less none, medians of three rounds (runs `pw32` to `pw39`, `pl44`, `pl61`).

A sampled profile could not place the difference: the guest has no precise sampling, so `instructions:u` samples
skid, and the two binaries inline differently. The remaining +46 was found by an instruction trace: the guest runs
the loop program (`loop2`) under the sentry; after 500 ms a tracer seizes the busiest thread with `PTRACE_SEIZE` (it
lands in the sentry's own frame, since the switcher's enter is no system call) and single-steps it for 60,000 user
instructions, counting a run of steps at one address (a `rep` instruction) once; the addresses are cut into calls at
the enter's `syscall` and symbolized (`addr2line -i` for this sentry, `nm` and `objdump` for the reference). The
trace counts the sentry's instructions alone, 19 fewer a call than `perf stat`.

## Measurements

Run `pw36`, per call:

| Case | Measured (`w36`) | Baseline (reference `sl30`) | Difference |
|---|---|---|---|
| user instructions | 554.1 | 426.0 | +128.1 |
| kernel instructions | 1,439.5 | 1,425.5 | +14.0 |
| user cycles | 401.2 | 377.0 | +24.2 |
| kernel cycles | 1,364.3 | 1,360.7 | +3.6 |

The four first fixes, user instructions per `null` call (`pw37`, exact counts):

| Build | Change | User instructions | Step |
|---|---|---|---|
| `w36` | before | 554.1 | |
| `w37a` | held numbers: a bit test, an early return | 540.1 | −14.0 |
| `w37b` | call layering: cold metrics, inline serve and dispatch, `O_ASYNC` and hangups tested inline | 490.1 | −50.0 |
| `w37c` | one range check per exit | 479.1 | −11.0 |
| `w37d` | the register load inline | 472.1 | −7.0 |

User plus kernel against the reference, `w36` to `w37d`: `null` +142.0 (+7.67 %) to +32.0 (+1.73 %); `stat` −5.0
(−0.06 %) to −82.9 (−0.99 %); `open`+`close` +131.1 (+0.77 %) to −18.8 (−0.11 %). Cycles on `null` did not move
(+33.2 to +40.3): `w36` was already within 2 % of the reference.

One traced `null` call:

| Part | Reference | `w37d` | `w38` | `w39` |
|---|---|---|---|---|
| The enter (`LinuxSpace::enter`, inline parts included) | 136 | 215 | 176 | 154 |
| The run loop, the serve and the dispatch | 191 | 178 | 178 | 178 |
| The finish | 64 | 47 | 47 | 47 |
| `getppid` | 16 | 13 | 13 | 13 |
| All | 407 | 453 | 414 | 392 |

User instructions per call (`pw39`): `null` 411.1 against 426.0 (−14.9, −3.5 %); `open`+`close` 4,498.1 against
4,866.0 (−7.6 %); `stat` 2,380.7 against 2,699.6 (−11.8 %). User plus kernel at `w39`: `null` −1.55 %, `open`+`close`
−2.34 %, `stat` −3.96 %; cycles `null` +10.0, `open`+`close` −41.3, `stat` +9.3.

The last-name link (`pl44`, user plus kernel):

| Case | Reference | `w39` | `w44` | `w44` against the reference |
|---|---|---|---|---|
| `stat` through the link, instructions | 19,506 | 41,120 | 17,614 | −9.7 % |
| `stat` through the link, cycles | 8,227 | 17,196 | 7,911 | −3.8 % |
| `open` through the link, instructions | 28,855 | 50,539 | 27,085 | −6.1 % |
| `open` through the link, cycles | 13,913 | 23,002 | 13,557 | −2.6 % |

The parts still dearer, user instructions per call:

| Build | `stat` | `open` | `statl` | `openl` | What changed |
|---|---|---|---|---|---|
| reference | 2,699.6 | 4,866.0 | 6,756.8 | 8,863.3 | |
| `w44` | 2,387.7 | 4,518.1 | 4,879.0 | 6,990.7 | |
| `w46` | 2,246.7 | 4,373.1 | 4,532.7 | 6,642.3 | top-link hint from one word; one-pass `is_normal`; `append_bytes` |
| `w47` | 2,216.7 | 4,346.1 | 4,260.5 | 6,373.1 | `readlink_below` for the last link; `normal_form` |
| `w48` | 2,111.6 | 4,257.1 | 4,132.5 | 6,262.1 | compile-time copy tables; one range check per lookup and result; `BOUND` and `RESULTS` cells |
| `w49` | 2,076.6 | 4,190.1 | 4,097.5 | 6,195.2 | `own_page` pointer; inline `syscall` |
| `w50` | 2,076.6 | 4,141.6 | 4,097.5 | 6,146.7 | `take_number` by reference; `release_posix` early return |
| `w59` | 2,076.6 | 3,876.6 | 4,097.5 | 5,882.6 | filesystem magics a short list; `through` a plain field |
| `w61` | 2,035.6 | 3,874.6 | 4,056.5 | 5,880.6 | results by one plain copy; `Pending` two words |

`w61` against the reference, user plus kernel (`pl61`): `stat` −8.05 % instructions and −3.34 % cycles; `open`
−5.54 % and −3.08 %; `statl` −13.86 % and −6.75 %; `openl` −10.23 % and −5.70 %.

## Target

`null` within +3 % instructions of the reference, and `stat` and `open` no worse.

## Analysis

One served call read side by side in both sentries (`w36`):

| Step | Reference | This sentry |
|---|---|---|
| Page of the thread | `Cell<*mut Page>`, a constant thread-local | `RefCell<Option<ThreadPage>>` with a destructor: the thread-local's state, the borrow flag set and reset, the `Option` test |
| Registers in and out | 20 volatile word copies each way, inline | 20 atomic stores in; the load out of line (49 instructions with its call); 4 range checks with error paths |
| Held numbers | `matches!(nr, ..)`, a bit test, a clear only when holds are not empty | `u32::try_from`, a scan of the list, then always `drop_held` |
| Metrics test | `metrics_on != 0` inline; the counted path `#[cold]` | `switches == 0`, then a call to `serve_steps` |
| Kinds of the call's files | read inside the handlers that move I/O | a call to `file_kinds` on every call, for the `O_ASYNC` test |
| Dispatch | `match nr`, small handlers inline | a call to `dispatch`, then a call through the arm's function pointer |
| Finish | `account_io`, the `O_ASYNC` test inline, `deliver_hangups` | four nested calls: `account`, `after_call`, `deliver_hangups`, `Hangups::deliver` |

The signal checks and the guarded enter were the same in both. In the enter, instruction by instruction against the
reference: the registers into the page cost 59 against 40 (a temporary array first); the page head's range checks
2 × 7 against none; a canonical test of the GS base at every enter; the enter's answer converted to a `Result` and
compared with `Err(EFAULT)` and the results count (14 against three compares); and `w38` merged every return through
a stack slot (+12). After `w39` the enter was still +18: about 9 for the safe thread-local, about 13 for the page's
bookkeeping, and about −4 for a shorter exit decode; `w48`/`w49` removed the thread-local part.

What stays dearer at `w61` is a check the reference does not make or state it does not keep, none of it an atomic
access of page 0: the enter 142 against 136 (another space's results and FPU part, the copies record); the
write-back of a result 123 against 94 (results of another space never join the waiting ones, two more saved
registers, the plain copy's range check, the slot's length and offset packed, and others). `stat` and `open` cost
less than the reference because the reference spends 524 more instructions on bookkeeping this sentry does not
need: decoding the path to UTF-8 and back (235 + 123), three anchors built per call even for an absolute path
(143), and a scan for `/proc` magic links (23). The kernel side is the reference's (5,714.4 against 5,714.3 for
`stat`).

## Fix

The four first fixes (`pw37`):

1. **Held numbers (`w37a`).** `crates/sentry/sentry-kernel/src/run.rs`: `pub const fn keeps_held(nr: u64) -> bool`,
   a `matches!` over the twelve `KEEPS_HELD` numbers as `u64` constants (a bit test); `syscall_exit` uses it.
   `fs::drop_held` (`fs/mod.rs`, `#[inline]`) returns at once when `ctx.carry.held == [-1, -1]` and every
   `ctx.fs.holds` is `None`.
2. **Call layering (`w37b`).** `serve.rs`: `serve` tests `ctx.switches != 0` and calls the new
   `#[cold] #[inline(never)] serve_counted`; `serve_steps` is `#[inline(always)]`. `io/asyncio.rs`: `file_kinds` is
   `#[inline]` and answers `ALL_KINDS` when not armed, else calls `#[inline(never)] armed_file_kinds`; `after_call`
   likewise with `armed_after_call`. `pseudo/pty.rs`: `Hangups::deliver` tests `queued` inline and moves the work to
   `#[cold] #[inline(never)] deliver_queued`. `sys/table.rs` `CallTable::arm` and `dispatch`, and `account.rs`
   `io_kind` and `IoCounters::account`, are `#[inline]`.
3. **One range check per exit (`w37c`).** `crates/sentry/sentry/src/linux/space.rs`: `HEAD_WORDS = 23` and
   `EXIT_WORD = 20` (20 registers, reason and code as one word, address, error), pinned to page 0's offsets and
   little-endian by a `const` assert.
4. **The register load inline (`w37d`).** `crates/sentry/aspace-sys/src/abi.rs`: `RegisterFile::words` is
   `#[inline(always)]`, and `RegisterFile::load(&mut self, word: impl Fn(usize) -> u64)` sets each field in the
   switcher's order.

From the trace of the remaining +46 (`w38`, `w39`):

5. `RegisterFile::store(&self, put: impl FnMut(usize, u64))`; `store_regs`/`load_regs` move each word straight
   between the registers and the page head (about −19).
6. `PageMapping::head_words::<N>() -> &[AtomicU64; N]` (`aspace-sys/src/device.rs`) does no run-time check;
   `const { assert!(N * 8 <= PAGE_SIZE) }` holds the bound, and its soundness rests on a new rule of
   `PageMapping::map`: a length below `PAGE_SIZE` answers `EINVAL`. A sibling `head_word32::<OFFSET>()` (about −14).
7. `linux/cpu.rs` `set_gs_base(v) -> bool`: true when `rdgsbase` already reads `v`, false with nothing written for a
   non-canonical `v`, else writes; the enter answers `EINVAL` on false (about −5).
8. `device::enter_raw() -> i64` (the raw answer); `enter()` stays as `request::answer(enter_raw())`.
   `LinuxSpace::enter` tests `raw != 0` once and sends every other answer (`EFAULT` with results waiting, `ENTER_FPU`,
   `ENTER_CALL`, an error) to `#[cold] #[inline(never)] other_answer` (about −10).
9. `exit_of_page` is `#[inline(always)]` and returns the `Exit` straight into the caller's slot (no closure).
10. `fs/path.rs` `is_normal` walks the bytes once with a state byte for the current name (0 empty, 1 `.`, 2 `..`,
    3 other); `resolve_plain` asks it first, so `needs_dir` and `has_dotdot` run only for a path that is not normal.

The parts still dearer (`w46` to `w61`):

11. `w46`: `fs/view.rs` `TopLinks::find` reads the first 8 bytes after `/` as one `u64` and finds the first `/` with
    the zero-byte trick; a NUL in the name is refused. `PageMapping::append_bytes(offset, len, out)` and
    `copies::append` append a path argument by words; `LinuxSpace::copied_string` uses them.
12. `w47`: the last-name link reads its text below the directory the fast lookup holds (`readlink_below`), and a
    spliced path is normalized only when it is not normal (`normal_form`).
13. `w48`/`w49`: `linux/copies.rs` builds `static BY_CALL` and `static SERVES` (per call and copy: `NO_COPY`,
    `STRING`, `BYTES`) at compile time; `copies::lookup` takes `words64::<PAGE_WORDS>(0)` once. `ThreadPage` loses
    `bound` and `results`; `copies` and `fpu` become `Cell`s. Three thread-locals sit beside it: `BOUND: Cell<u64>`
    (`SPARE_BOUND` = 0), `RESULTS: Cell<results::Pending>` and `OWN: Cell<*const ThreadPage>`. `PAGE` owns
    `RefCell<Option<Box<ThreadPage>>>` and is touched only at attach (`attach_own`, cold) and at `forget_thread`,
    which nulls `OWN` before it drops the box. `own_page()` is `unsafe { OWN.get().as_ref() }`.
    `Shared::spare_serial` is removed. `linux/sys.rs` `call` is one inline `syscall` on x86_64
    (`clobber_abi("C")`, `options(nostack)`, `-4095..0` mapped to `Errno`).
14. `w50`: `fs/fd.rs` `take_number` uses the cached table by reference; `io/fcntl.rs` `release_posix` and `fs/fd.rs`
    `release_locks` return early while no POSIX lock was ever set (`kernel.io.locks.made()`).
15. `w59`: `LinuxHost::magics` is a `RwLock<Vec<(u64, i64)>>` searched by device in place of a `HashMap`;
    `OpenFile::through` is a plain `Option<view::Through>` in place of a `OnceLock`.
16. `w61`: `unsafe fn PageMapping::copy_private(offset, bytes)` (one `ptr::copy_nonoverlapping` after a range
    check). `results::defer` becomes `unsafe` with that contract: the bytes into page 1 at
    `DATA_PAGE_OFFSET + RESULT_COPY_START + used`, the slot as two words, the count through
    `head_word32::<RESULT_COPY_COUNT>()` with `Release`. `Pending` is `{ count: u32, used: u32, serial: u64 }` with
    `const NONE`. `LinuxSpace::defer_write` calls it under a `// SAFETY:` comment.

The behaviour fixes:

- **An open for `ioctl` only (`w44`, `w45`).** Linux gives access mode 3 (`O_RDWR | O_WRONLY`) neither read nor
  write: it takes no write access to the mount, so a read-only bind of a writable superblock opens it, but
  `sb_permission` answers `EROFS` for a regular file, directory or link on a read-only superblock, after the lookup's
  own answers and `ELOOP`/`EISDIR`. In `fs/open.rs`: `ioctl_only(flags)`; `Mount::sb_read_only()` (`fs/view.rs`);
  `open_plain` gives the open to the target's path when `ioctl_only && p.mount.sb_read_only()`;
  `read_only_checks` answers `EISDIR` for a directory by every way in (including a create that only reads, the `w45`
  fix), `EROFS` for a regular file when it writes or the superblock refuses, and opens FIFO, socket and device nodes
  as a read does. The reference counts mode 3 as a write and answers `EROFS` on any read-only mount; this sentry
  follows Linux. The base opened mode 3 on any mount.
- **A path whose last name is a link (`w44`).** `fs/path.rs` `#[cold] #[inline(never)] last_link` and `splice_last`:
  when the fast attempt answers `ELOOP` for an absolute path whose call follows its last name, the link is read with
  one `PATH_READLINK` under `PROBE_SCOPE` (`readlink_below(ctx, p.dir, p.rel)`), an empty text or one with `..` is
  refused, a relative text is joined to the parent, and the result goes through `normal_form`. A target error is the
  answer; a `/proc/self/fd/N` target, or `ELOOP`/`EXDEV`/`EAGAIN` from `op` (a link to a link), goes back to the walk.
  `op` moves into `last_link` and comes back in the `Err` arm, so the fast path keeps its shape.

Tests:

- `run.test.rs` `the_test_of_a_kept_number_answers_as_the_list`.
- `fs/path.test.rs` `a_normal_path_is_told_in_one_pass_as_by_its_names` (all 3,280 paths of up to seven bytes over
  `/`, `.` and `a`), `a_last_link_is_read_once_and_the_call_goes_on_where_it_leads` (three lookups for a relative or
  absolute text; a link to a link, a `..` text and a loop are the walk's; no lookup follows a link), the extended
  `a_top_link_that_is_no_link_is_forgotten` and the new `a_top_link_hint_is_found_as_its_definition_says` (5,592,404
  paths).
- `aspace-sys/src/abi.test.rs`: `the_register_file_keeps_its_order` (extended) and
  `a_load_sets_each_register_from_its_word`.
- `linux/copies.test.rs` (Linux): `the_head_words_are_the_first_words`, `the_kinds_a_lookup_reads_are_the_descriptors`,
  `a_lookup_answers_a_processed_slot_of_the_address_and_kind_asked`, `a_copy_is_read_where_it_lies`.
- `linux/results.test.rs` `results_kept_are_the_results_that_wait` (Linux).
- `linux/cpu.test.rs` `only_a_canonical_gs_base_is_written` (x86_64) and `canonical_addresses_are_the_two_halves`.
- `fs/open.test.rs`: `an_open_on_a_read_only_mount_answers_its_lookup_first` (extended with a create that only reads
  on a directory) and `an_open_for_ioctl_only_is_refused_by_a_read_only_superblock_alone`.
- Kept passing: `run::tests::held_numbers_stay_only_for_a_call_that_may_name_one` and
  `fs::fd::tests::the_last_owner_of_a_held_number_makes_its_own_flush` (the case the early return of `drop_held`
  must not skip).

Pitfalls:

- Rejected: writing a result's words four per turn (`w56`): `defer_write` rose from 160 to 176 instructions and
  `stat` from 2,076.6 to 2,092.6.
- Rejected: shapes of the last-link retry that cost the fast path (`w40` to `w43`: the fast attempt again out of
  line, a second loop turn, `stat_below` out of line). LLVM's inlining of `resolve_plain`'s generic copies follows the
  cold path's form; keep the retry `#[cold] #[inline(never)]` with `op` passed by value and returned in `Err`.
- `own_page()` is sound only because the page lives in a `Box` that never moves, `forget_thread` nulls `OWN` before
  it drops the box, and no platform method keeps the reference beyond its call or reaches `forget_thread`. Keep
  `ThreadPage`'s mutable state in `Cell`s.
- `copy_private` serves only page 1 from `RESULT_COPY_START`, and `load_private` only page 1's first 2,048 bytes.
  Page 0 stays atomic: the watchdog and the I/O accounting of other threads read it (`host.rs` `page_word` reads with
  `AtomicU64::from_ptr(..).load(Relaxed)`).
- The `PageMapping::map` minimum of `PAGE_SIZE` is what makes `head_words` sound; add no smaller mapping kind.
- Dead code: `fs/utf8.rs` holds a copy of the reference's escape map that only its tests call; `device::enter()` is
  no longer called by the sentry; `store_bytes`/`load_bytes` are used only by tests.

## Proposed next steps

None for the targets. Found beside them, and fixed in this sentry since: a link whose text ends in `/` and names a file
that is not a directory answered the file, where Linux answers `ENOTDIR`. One difference is left: an open with `O_CREAT`
through such a link is refused with `ENOTDIR` or `ENOENT`, where Linux answers `EISDIR`.

## Acceptance criteria

- [x] `null` within +3 % instructions of the reference: +1.73 % (`pw37`), then −14.9 user instructions (`w39`).
- [x] `stat` and `open` no worse: both below the reference from `w37d` on.
- [x] Clippy, the unit tests and the code rules on macOS and on the host's Linux at each step: kernel 827 to 829
  tests, `aspace-sys` 28, the sentry's Linux tests 129 to 132.
- [x] The regression on `w37d`, `w39` and `w44` gives the verdict of the run before it: gVisor 14,753 recorded, 530
  still failing, 1,349 skipped; the lock order 76 orders between 61 classes; the same runtime and census lines. One
  census fuzz seed (`1797044677`) drives the guest's OOM killer to kill the sentry; it does the same to `w39`, so this
  change did not cause it (issue 0211).

## References

- Code: `crates/sentry/sentry/src/linux/space.rs` (`LinuxSpace::enter`, `exit_of_page`, `other_answer`, `own_page`,
  `attach_own`, `forget_thread`, `HEAD_WORDS`), `crates/sentry/sentry/src/linux/results.rs` (`defer`, `Pending`),
  `crates/sentry/sentry/src/linux/copies.rs` (`BY_CALL`, `SERVES`, `lookup`, `append`),
  `crates/sentry/sentry/src/linux/cpu.rs` (`set_gs_base`), `crates/sentry/sentry/src/linux/sys.rs` (`call`),
  `crates/sentry/sentry/src/linux/host.rs` (`magics`), `crates/sentry/aspace-sys/src/abi.rs`
  (`RegisterFile::store`, `RegisterFile::load`), `crates/sentry/aspace-sys/src/device.rs` (`enter_raw`, `head_words`,
  `head_word32`, `copy_private`, `append_bytes`, `words64`, `PageMapping::map`),
  `crates/sentry/sentry-kernel/src/run.rs` (`keeps_held`), `crates/sentry/sentry-kernel/src/serve.rs`
  (`serve_counted`, `serve_steps`), `crates/sentry/sentry-kernel/src/fs/path.rs` (`is_normal`, `last_link`,
  `splice_last`, `normal_form`), `crates/sentry/sentry-kernel/src/fs/view.rs` (`TopLinks::find`,
  `Mount::sb_read_only`), `crates/sentry/sentry-kernel/src/fs/open.rs` (`ioctl_only`, `open_plain`,
  `read_only_checks`).
- Design: `docs/sentry/platform.md` ("Per-thread state", "The enter", "Argument copies", "Results that land at the
  enter", "Held descriptor numbers"), `docs/sentry/switcher.md` ("The shared pages"), `docs/sentry/files-and-paths.md`
  ("Path resolution"), `docs/sentry/costs.md` ("Cost rules on the hot path").
- Related: issue 0184 (the path walk; this issue finishes its in-place registers), issue 0212 (the single calls),
  issue 0216 (aligns the `ThreadPage` this issue boxes), issue 0211 (the fuzz seed's OOM kill).
- Builds and runs: `w36` to `w61`, `w37a` to `w37d`, `pw36` to `pw39`, `pl44`, `pl61`, trace `itl2`; reference
  `sl30`.
