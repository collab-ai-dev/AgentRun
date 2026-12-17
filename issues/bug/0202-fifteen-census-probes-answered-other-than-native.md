---
id: 202
title: "Fifteen census probes answered other than native"
type: bug
labels: [type/bug, area/sentry, priority/p2, needs/x86-kvm]
status: closed
opened: 2026-12-17
milestone: S10
closed: 2026-12-17
resolution: "fixed in the commit that adds this file (each probe follows the kernel's own rule)"
---

## Summary

The census of 17 workloads, compared with `compare.py` and its known differences, failed 15 of them with build `w32`.
The reference sentry passes all 17 on the same guest (6.18.48), image and options. The fifteen are small, separate
differences: an errno order, a parser, a rendering, a carried call, the end of a table. Each is fixed by the kernel's own
rule.

## Environment

Branch `feat/sentry` on base `50f1417e`, builds `w32` (failing, run `c32`) and `w34` (passing, run `c34b`). The x86_64
KVM lab host, a QEMU guest on the switcher kernel (guest kernel 6.18.48), the census image. Reference: sandbox-lab's
sentry at `68803deb47`.

## Steps to reproduce

1. Run the census (`scripts/sentry-census/run.sh`, issue 0210) with the 17 workloads below, native and sentry arms.
2. Compare with `compare.py` and `docs/sentry/census/known-differences.tsv`.

## Expected behavior

| Probe | Native |
|---|---|
| `callargs-probe` | `capget` with an unknown version and an unreadable pid word writes `_LINUX_CAPABILITY_VERSION_3` back and answers `EINVAL` (or 0 with no data) |
| `mount-args-probe` | `oom_score_adj` writes `0x-5`, `+-5`, `-` answer `EINVAL`; 20 digits answer `ERANGE` |
| `fd-args-probe` | `FIONREAD` on a `/proc` file: 0, then -5 after reading 5 bytes |
| `create-order-probe` | `link` of a directory to an existing `f/` or `f` gives `EEXIST`; to a missing parent `ENOENT`; across mounts `EXDEV`; only then `EPERM` |
| `kernel-rules2-probe` | `access(W_OK)` of `/proc/<pid>/task/<tid>` and `/proc/thread-self` gives `EPERM` |
| `exit-probe` | a zombie's `/proc/<pid>/cwd` and `root` give `ENOENT` |
| `waits-probe` | `select` / `ppoll` with a timeout and unwritable sets give `EFAULT`, the time left still written |
| `bytes-probe` | `maps` shows the path's bytes, a newline as `\012` |
| `mem-probe` | a mapping split by `mprotect` and made whole again is one line |
| `sysinfo-probe` | `VmExe` / `VmLib` per `task_mem` |
| `bind-lock-probe` | `O_CREAT` below a read-only bind, through a descriptor whose place a later mount covered, gives `EROFS` |
| `mount-probe` | a launcher-made mount shows its type (`ext4`) as source |
| `sockwrite-probe` | a blocking TCP write cut by a reset answers its partial count; the next write gives `ECONNRESET` with no `SIGPIPE` (or `SO_ERROR` reads it once) |
| `async-probe` | a write to a file watched by an inotify instance with `O_ASYNC` has `SIGIO` pending when the write returns |
| `nas-probe` | a killed process whose read waits on a stopped FUSE daemon ends only after the daemon answers |

## Actual behavior

| Probe | Sentry before |
|---|---|
| `callargs-probe` | read both header words first, `EFAULT` |
| `mount-args-probe` | accepted a sign after the base, overflowed silently |
| `fd-args-probe` | the text's remaining bytes |
| `create-order-probe` | `EPERM` first |
| `kernel-rules2-probe` | `EPERM` only for `/proc/<pid>` |
| `exit-probe` | the old places |
| `waits-probe` | the count |
| `bytes-probe` | U+FFFD replacement characters |
| `mem-probe` | two lines |
| `sysinfo-probe` | other sizes |
| `bind-lock-probe` | `ENOENT` |
| `mount-probe` | the host path `/` |
| `sockwrite-probe` | the next call got `EPIPE` and `SIGPIPE` |
| `async-probe` | the signal came late |
| `nas-probe` | ended at once |

## Logs and evidence

- Run `c32` (build `w32`): 15 of the 17 probes differ from native. The reference passes all 17 on the same guest.
- Run `c34b` (build `w34`): all 17 pass.

## Analysis

Each cause, by probe (paths under `crates/sentry/sentry-kernel/src/` unless named):

1. `callargs-probe`: `proc/creds.rs` read the header's version and pid words together and answered `EFAULT` before
   looking at the version (`kernel/capability.c`: `cap_validate_magic` reads the version first).
2. `mount-args-probe`: `pseudo/proc.rs` parsed with `from_str_radix`, which accepts its own sign in the digits; that is
   how `0x-5` and `+-5` parsed (`kstrtoint(s, 0)` allows no sign after a base prefix and no second sign).
3. `fd-args-probe`: `io/ioctl.rs`, `fionread_of`, used `size.saturating_sub(pos)` over the content's length; the kernel
   answers `i_size - f_pos` as an int, and a `/proc` file has `i_size` 0.
4. `create-order-probe`: `fs/names.rs`, `link`, answered `EPERM` for a directory source before the new name's checks
   (`do_linkat`: `filename_create`, `EXDEV`, `may_create`, and only then `EPERM`).
5. `kernel-rules2-probe`: `fs/meta.rs`, `immutable_proc_dir`, knew only `<pid>`; the kernel instantiates every pid and
   tid directory with `S_IMMUTABLE`.
6. `exit-probe`: `pseudo/trees.rs` showed a zombie's old places; `exit_fs` drops `task->fs` before the task becomes a
   zombie.
7. `waits-probe`: the sets land at the thread's return (a deferred write), so the call answered the count and the fault
   showed only later.
8. `bytes-probe`: `pseudo/proc.rs`, `maps`, built a `String` with `from_utf8_lossy`; `seq_file_path` prints the bytes,
   escaping only `\n` as `\012`.
9. `mem-probe`: the sentry keeps split records (safe) and showed each; the kernel merges agreeing VMAs.
10. `sysinfo-probe`: `vm_lines` used `code.1 - code.0` for `VmExe` and only file-backed executable mappings for
    `VmLib`; `task_mem` counts `exec_vm` over every `VM_EXEC` mapping that is neither writable nor stack, vDSO included.
11. `bind-lock-probe`: `fs/open.rs`, `read_only_checks`, looked up a missing name's parent by the target's view path,
    which the cover above the descriptor hides, so it answered `ENOENT`.
12. `mount-probe`: `crates/sentry/sentry/src/linux/start.rs`, `launcher_bind`, gave a launcher mount its destination
    as source.
13. `sockwrite-probe`: `net/calls.rs`, `send_one`, waited for `POLLOUT` and sent again; that guest `sendmsg` consumed
    the reset, leaving `EPIPE` and `SIGPIPE` for the tenant's next call.
14. `async-probe`: `io/carry.rs`, `may_carry`, tested `file_kinds & kinds == 0` and ignored the "every" bit; an inotify
    instance with `O_ASYNC` has kind "every", a regular file's write kinds 0, so the write was carried and ran after the
    call's look.
15. `nas-probe`: `fs::end_thread_files` ended the table only if `Arc::try_unwrap` succeeded; the sleeping thread's own
    `ThreadContext` cache held a strong `Arc`, so no file was closed and the end showed at once.

## Fix

1. **capget and capset read the version first.** `proc/creds.rs`: `cap_header` returns `(Option<usize>, Option<i32>)`;
   it tries one 8-byte read of both words (served from the exit's argument copy, the issue 0212 part), and on a fault
   reads the 4-byte version alone (`EFAULT` if that faults) with the pid `None`. An unknown version writes `CAP_V3`
   back. New `cap_pid` reads the pid at `hdr + 4` (`checked_add`, `EFAULT`) only after a known version. `capget`: an
   unknown version answers `Ok(0)` with no data, else `EINVAL`; a known version with no data `Ok(0)` without reading
   the pid; a negative pid `EINVAL`. `capset` keeps the same order.
2. **`oom_score_adj` parses with base 0.** `pseudo/proc.rs`: new `base0_magnitude` (no sign; `0x`/`0X` radix 16, a
   leading `0` radix 8 when longer than one character, else 10; empty digits and foreign digits `EINVAL`; growth by
   `checked_mul`/`checked_add`, `ERANGE`). `parse_unsigned` strips one optional `+` (`ERANGE` above `u32::MAX`);
   `parse_signed` strips one `-` or else one `+`, then checks the `i64` and `i32` ranges (`ERANGE`).
3. **`FIONREAD` is `i_size - f_pos`.** `io/ioctl.rs`, `fionread_of`: `(size as i64).wrapping_sub(pos as i64) as i32`;
   also used by `pseudo/mem.rs` with size 0. `pseudo/trees.rs`, `PseudoFile`'s `ioctl` takes the node's stat size
   (without a stat, `SeekEnd::Page` 4096, `Zero`/`Invalid` 0).
4. **A directory's link answers for its new name first.** `fs/names.rs`, `link`: the old-name resolution returns
   `(Source, dir_source)` and no longer answers `EPERM`; the tree-source branch calls `new_name` before `EXDEV`; after
   `new_name` and the mount comparison, a directory source answers `EEXIST` for an existing name, `ENOENT` for a removed
   parent (`nlink == 0`), `EACCES` from `access_at(dir, W_OK | X_OK)`, then `EPERM`. The same hunk carries issue 0193's
   `AT_SYMLINK_FOLLOW` through a magic link.
5. **A thread's directories are immutable too.** `fs/meta.rs`, `immutable_proc_dir`: `[id]` is immutable when
   `process(id) || id == "thread-self"`, `[id, "task", tid]` when `process(id) && number(tid)`; `access` still requires
   a directory, so an unfollowed `self` is a link and answers no `EPERM`.
6. **A zombie has no cwd and no root.** `pseudo/trees.rs`, `resolve_task`: new `places_of(p, t)` answers `None` for a
   zombie, else the named or first thread if `alive()`; `cwd` and `root` answer `ENOENT` without one. The same hunk
   carries issue 0193's `below_reader_root` and the thread's own `root`.
7. **select and ppoll with a timeout answer `EFAULT` for sets they cannot write.** `io/poll.rs`: new `finish_timed`,
   used by `sys_ppoll`, `sys_select` and `sys_pselect6` with a non-zero deadline: an `Ok(n)` first runs
   `ctx.space.flush_writes()` (a failure is `EFAULT`), then writes the time left; a failed write of it turns only
   `ERESTARTNOHAND` into `EINTR`. Without a timeout nothing is flushed early, and the switcher's failed write at the
   return makes the answer `EFAULT`.
8. **`maps` shows a path in its own bytes.** `pseudo/proc.rs`, `maps`: a `Vec<u8>`; new `seq_path_bytes` escapes `\n`
   as `\012`; names assembled from bytes; padding to column 73 by `resize`; `smaps` splits on `b'\n'`.
9. **`maps` joins a mapping made whole again.** `mm/record.rs`: new `AddressMap::joined()`, the display counterpart of
   `joined_count()`, folds each run of records that `agrees_with` the last. `maps` and `smaps` iterate it.
10. **`VmExe` and `VmLib` follow `task_mem`.** `pseudo/proc.rs`, `vm_lines`: `exec_vm` sums the executable, non-writable,
    non-stack mappings; `VmExe = min(page_round_up(code.1) - (code.0 & !0xfff), exec_vm)`, `VmLib = exec_vm - VmExe`.
11. **A create below a read-only bind through a covered descriptor.** `fs/open.rs`, `read_only_checks`: for a create of
    a missing name, take the target's own real directory and relative path (`t.real(EROFS)`), stat the parent with new
    `fs/path.rs` `stat_below` (its own error), else `EROFS`. `stat_below` is the real-mount tail of `stat_target`;
    `fs_view` is removed.
12. **A launcher's mount has no source.** `crates/sentry/sentry/src/linux/start.rs`, `launcher_bind`:
    `source: Vec::new()`, so the tables show the filesystem type; the `/mnt` line reads `... ext4`, which the
    `mount-probe` known difference accepts.
13. **A partial blocking TCP write leaves a reset for the next call.** `net/calls.rs`, `send_one`: after a wait for
    `POLLOUT` that follows a partial send, poll the real socket with a zero timeout; on `POLLERR`, answer the bytes moved
    and leave the error on the socket (`tcp_sendmsg`'s `do_error: if (copied) goto out`). Writes to a socket reach this
    through `write_as_send`.
14. **No carry while an armed file the call may signal exists.** `io/carry.rs`, `may_carry`:
    `!a.armed() || !super::asyncio::may_signal(ctx.file_kinds, a.kinds())`, the predicate of the look and the guarded
    enter (`docs/sentry/platform.md`, "Kinds, and the look after a call").
15. **The end in a thread's place closes the table it leaves last.** `fs/fd.rs`: `FdTable` gets `users: AtomicUsize`
    (1 in `with_entries`), `joined()` and `left() -> bool`; the count tracks threads, as `files_struct` does.
    `fs/mod.rs`: `ThreadPart::for_clone(share_files: true)` joins; `impl Drop for ThreadPart` leaves; `replace_table`
    (unshare, `close_range(CLOSE_RANGE_UNSHARE)`, exec) leaves the old table; `table_shared` reads `users > 1`
    (`Cache::holds_table` is removed); `end_thread_files` ends the table when `left()` answers true, whatever references
    remain, so each close (a FUSE flush included) happens before the end is visible.

Tests (paths under `crates/sentry/sentry-kernel/src/`):

- `proc/mod.test.rs`: `capget_and_capset` gains the version-first cases; `fork_exit_and_wait` checks a zombie's `cwd`,
  `root` and `exe` answer `ENOENT` while the caller's own `cwd` resolves.
- `pseudo/proc.test.rs`: `the_kernels_base_0_parsers` adds `-2147483648` ok; `-+5`, `+-5`, `0x-5`, `-` `EINVAL`; 20
  nines `ERANGE`; unsigned `0x+5`, `++5`, `0x`, `08` `EINVAL`.
- `io/ioctl.test.rs`: `a_pseudo_file_answers_fionread_and_a_random_device_einval` expects 0 for `/proc/version`, then
  -5 after a 5-byte read.
- `fs/names.test.rs`: `a_directory_s_link_answers_for_its_new_name_first`.
- `fs/meta.test.rs`: `the_directories_of_a_process_and_a_thread_are_immutable` adds `self/task/13`, `thread-self`
  (true) and `thread-self/task` (false); `access_rules` checks `W_OK` `EPERM` and `R_OK|X_OK` ok on the four forms.
- `io/poll.test.rs`: `a_set_it_may_not_write_answers_efault_with_a_timeout_too`.
- `pseudo/trees.test.rs`: `maps_shows_a_files_path_in_its_own_bytes`, `maps_shows_a_mapping_split_and_made_whole_as_one`,
  `the_text_lines_of_status_count_whole_pages_and_the_vdso` (`VmExe` 12 kB, `VmLib` 24 kB).
- `fs/mount.test.rs`: `a_descriptor_meets_the_mounts_below_it_after_a_cover_above` adds a read-only remount of
  `/src/sub` before the bind: `sub/new` `EROFS`, `sub/none/new` `ENOENT`.
- `io/carry.test.rs`: `no_call_is_left_to_the_enter_while_a_file_it_may_signal_has_the_flag`.
- `proc/in_place.test.rs`: `the_end_in_its_place_closes_the_table_the_sleeping_thread_still_caches`; `fs/fd.test.rs`:
  `close_range_unshares_a_shared_table` shares the table through `for_clone(true, true)`.

Pitfalls:

- `nas-probe` asks the control channel for exit counts with a hello version this sentry does not accept (1 to 64), so
  its `.observe` file differs; the census does not compare that file.
- Native, the killed FUSE reader sits in `D` in `request_wait_answer`; an NFS file opened read-only flushes nothing and
  the process is a zombie at once. Count the table's users rather than "wait for the daemon": NFS must still end at once.
- Probe 7: flush only when a non-zero timeout is to be written after the sets; flushing every select costs a request.

## Proposed next steps

None: fixed in the commit that adds this file. The four workloads that failed in `c34g` were fixed under issue 0210.

## Acceptance criteria

- [x] Build `w34`, run `c34b`: all 17 probes pass (`w32`, run `c32`, failed 15).
- [x] The census without the fuzz (96 workloads, run `c34g`) passes 92; the other four (`cgroup-probe`,
  `obs-oci-probe`, `obs-probe`, `oci-spec-probe`) ran only in the native arm and failed on the sentry or the OCI runtime
  they start (fixed later in issue 0210). Run `c29` had 21 regressions.

## References

- Issues 0189 (the umbrella), 0193 (magic links and the reader's root, in the same hunks), 0210 (census runner; the four
  remaining workloads), 0212 (the one-read header and other cost hunks in the same files).
- Design: `docs/sentry/census/known-differences.tsv`, `docs/sentry/files-and-paths.md` ("Name changes"),
  `docs/sentry/platform.md` ("Kinds, and the look after a call"), `docs/sentry/io-and-pseudo-files.md` ("/proc").
- Code (under `crates/sentry/sentry-kernel/src/`): `proc/creds.rs` (`cap_header`, `cap_pid`, `capget`, `capset`),
  `pseudo/proc.rs` (`base0_magnitude`, `parse_signed`, `parse_unsigned`, `maps`, `seq_path_bytes`, `vm_lines`,
  `smaps`), `io/ioctl.rs` (`fionread_of`), `fs/names.rs` (`link`), `fs/meta.rs` (`immutable_proc_dir`),
  `pseudo/trees.rs` (`places_of`, `PseudoFile`), `io/poll.rs` (`finish_timed`), `mm/record.rs` (`joined`),
  `fs/open.rs` (`read_only_checks`), `fs/path.rs` (`stat_below`), `net/calls.rs` (`send_one`), `io/carry.rs`
  (`may_carry`), `fs/fd.rs` (`FdTable::users`, `replace_table`, `table_shared`), `fs/mod.rs` (`end_thread_files`,
  `ThreadPart`); `crates/sentry/sentry/src/linux/start.rs` (`launcher_bind`).
