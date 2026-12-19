---
id: 184
title: "The path walk copied a path several times a call"
type: performance
labels: [type/performance, area/sentry, area/kernel, priority/p2, needs/x86-kvm]
status: in-progress
opened: 2026-12-17
milestone: S9
---

## Status on this tree

This record was closed with "fixed in the commit that adds this file (a plain lookup over borrowed slices of the caller's path, no fstat for a filesystem's magic, answers landed at the enter, the sentry's own memcpy)". The builds and runs it cites are KVM runs of an earlier tree, not of
this one, so they do not validate it. The change it describes is in this tree; the record stays in progress
until runs of this tree meet its acceptance, the perf cases `stat` and `open_close` (instructions and cycles against the reference, user plus kernel), and it is closed again only with those
run IDs.
Reopen it as open if a case misses its target; attach the instruction, cycle and locked-instruction
difference that locates the gap.

## Summary

Against the reference (sandbox-lab's sentry at `68803deb47`, build `sl30`), a `stat` of a short path in a bind cost
+25.4 % instructions and `open`+`close` +14.4 %, user plus kernel. The walk built five owned buffers a call, the
static musl `memcpy` (a `rep movs`) took 22.8 % of the `stat` loop's samples, and each open and close made an extra
`fstat` to learn the filesystem's magic. A plain lookup that borrows slices of the caller's path, a borrowed lexical
path, no `fstat` for the magic, answers that land at the thread's next enter, the sentry's own `memcpy`/`memmove` and
register moves in place bring `stat` to −0.1 % and `open`+`close` to +0.2 % in instructions.

The record's front matter said `status: open`, though its two cost boxes were ticked and its text recorded the fix;
the fix and its acceptance are recorded here and the record is closed.

## Environment

- Base tree `50f1417e`; builds `w31` and `w32` of branch `feat/sentry`.
- One bare-metal x86_64 KVM host (the lab host) and one QEMU guest running the switcher kernel (interface revision
  30). Both sentries ran in the same guest on the same pinned host CPUs, arms rotated between rounds.
- Reference: sandbox-lab's sentry at `68803deb47` (`sl30`).

## Workload and method

Perf case: a per-call loop of `getpid`, `newfstatat` of a short path in a bind (`/var/tmp/pc/f`) and `openat`+`close`
of it. `perf stat` per call: a loop of 1,000,000 calls less a loop of none, user and kernel instructions and cycles,
the median of three rounds. A system-wide `perf record` of the `stat` loop, joined by object and symbol, placed the
samples. Runs `pw32` and earlier.

## Measurements

Before, per call against the reference, user plus kernel:

| Case | Measured (this tree) | Baseline (reference) | Difference |
|---|---|---|---|
| `null` (`getpid`) | 687 user, 1,440 kernel | 426 user, 1,426 kernel | +261 instructions (+14.1 %), +138 cycles (+6.3 %) |
| `stat` | 3,256 user, 7,284 kernel | 2,700 user, 5,715 kernel | +2,137 instructions (+25.4 %), +2,669 cycles (+45.0 %) |
| `open`+`close` | 6,042 user, 13,383 kernel | 4,866 user, 12,083 kernel | +2,442 instructions (+14.4 %), +3,203 cycles (+25.3 %) |

In the `stat` loop's profile `memcpy` took 11,637 of 51,064 samples (22.8 %), against 2,078 of 34,625 (5.9 %) for the
reference's own `sentry_memcpy`. Next: `fs::meta::stat_any` 4,244, `LinuxSpace::path_stat` 2,707, `kernel::run::run`
2,548, `MountTable::holder` 2,501, `fs::path::target_of` 1,940, `fs::path::lexical` 1,791, `linux::copies::lookup`
1,507, `stat_target` 1,449, `malloc` +1,354 over the reference, `proc::userns::ids_for` 1,352,
`drop_glue<fs::path::Target>` 1,349, `splice_top` 930. The reference's path allocates nothing per call. `null` was
only +6.3 % in cycles, so the cost lay in path resolution, not in the round trip.

After the five walk changes (user plus kernel, medians of three rounds):

| Case | Before | After | Cycles after |
|---|---|---|---|
| `null` | +261 (+14.1 %) | +233 (+12.6 %), the dispatch's own entry and exit | +122 (+7.1 %) |
| `stat` | +2,031 (+24.1 %) | +121 (+1.4 %): 2,829 against 2,708 | +584 (+13.6 %) |
| `open`+`close` | +2,379 (+14.1 %) | +385 (+2.3 %): 17,286 against 16,901 | +544 (+5.7 %) |

Two runs, one on the five changes alone and one on the whole branch, agreed within the spread: `stat` +1.8 % and
+1.4 %, `open` +1.7 % and +2.3 %. The rest was user-side: 251 instructions on `stat`, 391 on `open`.

Then the copy routines and the in-place registers (`w31` to `w32`, run `pw32`, user plus kernel):

| Case | Before (`w31`) | After (`w32`), this tree against the reference | Instructions | Cycles |
|---|---|---|---|---|
| `null` | +289 (+15.7 %), +120 cycles (+6.9 %) | 1,992 against 1,838 | +154 (+8.4 %) | +59 (+3.4 %) |
| `stat` | +167 (+2.0 %), +513 cycles (+11.7 %) | 8,407 against 8,414 | −7 (−0.1 %) | +64 (+1.5 %) |
| `open`+`close` | +297 (+1.7 %), +710 cycles (+7.4 %) | 17,072 against 17,039 | +33 (+0.2 %) | +225 (+2.4 %) |

## Target

`stat` and `open` within +10 % instructions of the reference. The rules already in the design:
`docs/sentry/files-and-paths.md` ("Path resolution": a normal absolute path used with no copy),
`docs/sentry/platform.md` ("Results that land at the enter", "Copy routines") and `docs/sentry/costs.md` ("Cost
rules on the hot path": an open asks the type and inode alone).

## Analysis

One `stat("/var/tmp/pc/f")` made five small heap allocations, each with a `memcpy` of a few tens of bytes, on a call
of about 10,540 instructions:

- `View::holder` built `Held { rel: below.to_vec() }` (or `join(inner, below)`).
- `fs::path::lexical` built a fresh buffer of the absolute path, even when the path was already normal.
- `fs::path::target_of` built `Target { path: path.to_vec(), rel: Vec<u8>, .. }`; its drop at the end of the call
  cost the 1,349 samples of `drop_glue<Target>`.
- `splice_top` moved the `Vec` through itself, and a splice built another.
- `read_path` built the path as an owned `Vec` from the argument copy.

Beside the walk:

- `magic_of` made an `fstat` of every opened and closed descriptor to learn its device, though the open's own
  `openat2`+`fstat` already knew it: the kernel-side `__do_sys_newfstat`/`cp_new_stat` rows of the open profile.
- The stat answer was written by a `WRITE` request instead of landing at the next enter.
- musl's `memcpy` paid the start-up of `rep movs` on every short copy, and the enter copied the 160-byte register
  file through a temporary (two `memcpy` of 160 and 152 bytes) with a bounds check on each of its 20 words.

Measured and found not to matter: a `Vec` per copy lookup and the linear scan of the 90-row copy table. Reading the
copy in place and indexing the table moved the three calls by less than the run-to-run spread; both are kept.

Each of these is the base not following the design it implements (the pages under Target); the commit brings it
level.

## Fix

1. **A plain lookup beside the target.** `crates/sentry/sentry-kernel/src/fs/view.rs`: `MountTable::real_dir` and
   `View::real_dir(path, anchor) -> Option<Plain<'a>>`, where `Plain { path, mount: Arc<Mount>, dir: i32, rel }`
   borrows `path` and `rel` from the caller's path and `Plain::at_mount_root()` tells whether the path is its mount's
   root. It answers only for a path whose first visible holder is a real mount of a directory
   (`Source::Real { file: None, .. }`), and refuses a tree, a one-file mount, and a path below an anchor whose mount a
   newer mount covers above it (`holder_id(at) != recorded`). With the anchor's mount as holder and the anchor not
   its root, `dir` is the anchor's descriptor and `rel` the part below the anchor; otherwise `dir` is the mount
   root's descriptor.
2. `fs/path.rs`: `resolve_plain(ctx, dirfd, path, follow, plain, op)`, where `plain` is an
   `Option<impl FnOnce(&ThreadContext, &Plain) -> Option<SysResult<T>>>`; `resolve` is `resolve_plain` with `None`.
   On the fast attempt it asks `state.view.real_dir(&lex, anchor)` and runs `plain`; `None` from either falls back to
   `target_of` + `op`, which keeps every anchor rule of the target. New helpers take `(dir, rel)` in place of a
   `Target`: `stat_below` (from `stat_target`), `readlink_below` (from `readlink_target`), `open_below` (from
   `open_target`).
3. `fs/meta.rs` `stat_any` passes a closure that calls `path::stat_below(ctx, p.dir, p.rel, follow)` and reports
   `p.mount.id` and `p.at_mount_root()`. `fs/open.rs` `resolve_open` passes `open_plain`, which returns `None` (the
   target's path) for an open that writes, truncates, makes an `O_TMPFILE` or creates on a mount the view holds
   read-only, for an access-mode-3 open on a read-only superblock (issue 0204), and for `ENXIO` (a FIFO with no
   reader yet).
4. **The lexical path is borrowed.** In `resolve_plain` an absolute path that `is_normal` is its own lexical path,
   held as `Cow::Borrowed(path)`; any other is built with `lexical`. `splice_top(ctx, view, lex) -> Option<Vec<u8>>`
   answers `None` where no top-link hint applies (the common case); when it splices it builds the path with one
   `Vec::with_capacity` and normalizes it through `normal_form`, which copies only a path that is not normal.
5. **No stat of a descriptor to learn its filesystem.** `HostFs::runs_direct(fd, dev: Option<u64>)` and
   `HostFs::flushes_at_close(fd, dev: Option<u64>)` take the device the caller knows (`fs/mod.rs`, a trait signature
   change). `OpenFile::known_dev()` (`fs/fd.rs`) answers `Some(self.id.dev)` where the open's stat named one.
   `LinuxHost::magic_of(fd, dev)` (`crates/sentry/sentry/src/linux/host.rs`) makes an `fstat` only for `None`.
   Callers: `fs/slots.rs` `runs_direct`, `fs/fd.rs` `owes_flush` and `end_file`. One host call fewer on every open
   and every close.
6. **Answers land at the thread's return.** The stat (`fs/meta.rs` `write_stat`), `statx`, `readlink`, `getcwd`
   (`fs/cwd.rs`), `capget` (`proc/creds.rs`), `uname`, the resource limits (`proc/limits.rs` `write_limit`),
   `sched_getaffinity` (`proc/sched.rs`), `getsockname`, `getpeername` and `getsockopt` (`net/calls.rs` `land_mem`,
   `land_name`) write through `io::user::land`, which defers the bytes to page 1 for the switcher to copy out at the
   next enter. A traced thread still writes at once.
7. **Cheap page copies.** `crates/sentry/aspace-sys/src/device.rs`: `PageMapping::holds_words(offset, len)` (an
   8-aligned offset and whole words inside the mapping), `store_bytes` and `load_bytes` check the range once and move
   whole words with relaxed atomic stores and loads; the last partial word is zero-padded on a store and cut on a
   load. Issue 0204's later steps replaced their production uses, so in the final tree only tests call
   `store_bytes`/`load_bytes`.
8. **The sentry's own copy routines.** `crates/sentry/sentry/src/linux/mem.rs` (declared
   `#[allow(unsafe_code)] mod mem;` in `linux/mod.rs`): `global_asm!` definitions of `sentry_memcpy` and
   `sentry_memmove`, SSE2 only. Under `#[cfg(target_env = "musl")]` a second `global_asm!` aliases `memcpy` and
   `memmove` to them (`.set memcpy, sentry_memcpy`), so the static link resolves the binary, the allocator and musl
   itself to these routines and leaves musl's two objects out; `memcpy` and `sentry_memcpy` share one address in the
   build. Length classes of `sentry_memcpy`: 0 returns; 1 to 3 the first byte and a word at `n - 2`, both loaded
   before any store; 4 to 7 two overlapping dword moves; 8 to 16 two overlapping qword moves; 17 to 32 two
   overlapping 16-byte `movdqu`; 33 to 64 four overlapping 16-byte moves; 65 to 512 the last 64 bytes held in
   `xmm4`..`xmm7`, 64 bytes a step, then the held tail; above 512 the last 8 bytes held, `rep movsq` of `n / 8` words,
   then the held tail. `sentry_memmove` copies forward (jumps to `sentry_memcpy`) when `dst - src` (unsigned) is at
   least `n` or when `n <= 64`; otherwise it holds the first 64 source bytes, copies 64 bytes a step from the end
   down, then stores the held head. This is the table of `docs/sentry/platform.md` ("Copy routines").
9. **The registers move in place.** The enter stopped copying the register file through a temporary; issue 0204
   finished the step with `RegisterFile::store`/`load` over the unchecked `head_words::<23>()`.

Smaller changes of the same work: `copies::descriptor(nr)` reads `static BY_CALL: [u16; DESCRIBED_CALLS]`, built
from `TABLE` by a `const` block (`linux/copies.rs`); `LinuxSpace::with_copy(addr, string, want, read)` hands the page
and `(off, len)` to a closure, so no `Vec` is built; `proc::userns::ids_for` returns `(uid, gid)` before any lock
when `!thread.creds.in_child_userns()`; `linux::sys::with_cpath(path, f)` puts a path shorter than `SMALL_PATH` (256)
on the stack as a `CStr` (a NUL inside answers `EINVAL` on both sides of the limit), used by `sys::openat2` and every
path request of `LinuxSpace`.

Tests:

- `fs/path.test.rs` `the_plain_lookup_answers_as_the_target_does`: for nine paths (`/`, `/etc`, `/etc/passwd`,
  `/mnt`, `/mnt/sub/g`, `/a/b`, `/a/b/c`, `/nothing/x`, `/a`), with and without the anchor of an
  `O_PATH|O_DIRECTORY` descriptor of `/a/b`, `real_dir` answers the same `(dir, rel, mount.id, at_mount_root)` as
  `target_of`; where it answers `None`, the target is an error, a tree or a one-file mount.
- `fs/path.test.rs` `a_normal_absolute_path_is_used_as_given`.
- `linux/copies.test.rs` `the_index_holds_the_table_and_nothing_else`, `bytes_go_into_and_out_of_the_page_by_words`
  (Linux; two thread pages over `memfd_create` + `ftruncate(THREAD_PAGES_SIZE)`, lengths 0, 1, 7, 8, 9, 16 and 37,
  no pass of the end, no offset off a word, a refused load or append leaves its buffer) and
  `word_arrays_are_the_pages_words_checked_once`.
- `linux/mem.test.rs` `a_copy_moves_its_bytes_and_no_other` (every length 0 to 300 plus 511 to 4099 at the class
  edges, alignments 0 to 8 each, guard bytes untouched, the destination returned) and
  `a_move_takes_ranges_that_overlap` (the result equals `copy_within`).
- `linux/sys.test.rs` `a_path_on_the_stack_is_the_string_an_owned_one_is`.

The tests of `crates/sentry/sentry/src/linux` run only on Linux x86_64, where the module is built.

Pitfalls:

- The record says that `stat`, `access`, `readlink`, `listxattr` and `open` pass a plain closure; in the code only
  `stat_any` and `resolve_open` do. `access`, `readlink` and `listxattr` still go through `resolve` and build a
  `Target`; `splice_last` (issue 0204) also uses `real_dir`. The code is the record of what was built.
- The plain lookup must refuse wherever the target's anchor rules could answer differently (a tree, a one-file
  mount, a path below a covered anchor); the first test above pins the two lookups against each other.
- `plain` is consumed at its one call site; the shape of `resolve_plain`'s generic copies moves LLVM's inlining of
  the fast path (issue 0204).
- The `.set` aliasing works only in the static musl build; other builds keep the C library's routines, and the tests
  call `sentry_memcpy`/`sentry_memmove` by name.

## Proposed next steps

None for the targets. Left open by the record:

- `read_path` still returns an owned buffer (it could borrow a buffer kept beside the context).
- `Held.rel` and `Target.rel` could hold an inline buffer that spills to the heap, paid only on the paths the plain
  lookup refuses.
- `access`, `readlink` and `listxattr` could pass a plain closure as `stat` and `open` do.

## Acceptance criteria

- [x] `stat` and `open` within +10 % instructions of the reference: +1.8 % and +1.7 % after the walk changes, then
  −0.1 % and +0.2 % after the copy routines (`pw32`).
- [x] `malloc` and `drop_glue` leave the top rows of the `stat` profile; `drop_glue<Target>` is gone with the target.
- [ ] The sentry's regression on the change. The run had 148 regression lines against 688 before; the rest were the
  behaviour gaps of issues 0185 to 0189. Not ticked in the record; the commit message records the full regression of
  the final tree (`w116`) passing.

## References

- Code: `crates/sentry/sentry-kernel/src/fs/view.rs` (`View::real_dir`, `Plain`), `crates/sentry/sentry-kernel/src/fs/path.rs`
  (`resolve_plain`, `stat_below`, `readlink_below`, `open_below`, `splice_top`, `normal_form`),
  `crates/sentry/sentry-kernel/src/fs/meta.rs` (`stat_any`), `crates/sentry/sentry-kernel/src/fs/open.rs`
  (`resolve_open`, `open_plain`), `crates/sentry/sentry-kernel/src/fs/mod.rs` (`HostFs`),
  `crates/sentry/sentry-kernel/src/fs/fd.rs` (`OpenFile::known_dev`), `crates/sentry/sentry-kernel/src/io/user.rs`
  (`land`), `crates/sentry/sentry-kernel/src/proc/userns.rs` (`ids_for`), `crates/sentry/sentry/src/linux/mem.rs`,
  `crates/sentry/sentry/src/linux/copies.rs` (`BY_CALL`), `crates/sentry/sentry/src/linux/space.rs` (`with_copy`),
  `crates/sentry/sentry/src/linux/sys.rs` (`with_cpath`), `crates/sentry/sentry/src/linux/host.rs` (`magic_of`),
  `crates/sentry/aspace-sys/src/device.rs` (`holds_words`, `store_bytes`, `load_bytes`).
- Design: `docs/sentry/files-and-paths.md` ("Path resolution"), `docs/sentry/platform.md` ("The Linux address
  space", "Results that land at the enter", "Copy routines"), `docs/sentry/costs.md` ("Cost rules on the hot path").
- Related: issue 0204 (the served call; finishes the registers and the remaining `null` cost), issue 0212 (the single
  calls), issues 0185 to 0189 (the behaviour gaps left in the regression), issue 0210 (the gate).
- Builds and runs: `w31`, `w32`, `pw32`; reference `sl30`.
