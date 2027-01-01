---
id: 60
title: "Workspace tests fail on a root x86_64 host with a tmpfs /tmp and 240 CPUs: six tests assume the development host and one Linux-only test never ran"
type: test-infra
labels: [type/test-infra, area/harness, area/node, area/guest, platform/x86_64, priority/p2]
status: closed
opened: 2026-12-08
closed: 2027-01-01
milestone: none
resolution: "fixed in 056a524b and e69344ae"
---

## Summary

`cargo test --workspace --no-fail-fast` on the bare-metal x86_64 KVM host failed five test targets.
The host runs as root, its `/tmp` is tmpfs (Ubuntu 26.04), and it has 240 CPUs. None of the failures
is a product defect: each test assumed a property of the development Mac or its Lima VM. Fixed in
the working tree by the agent that ran the x86_64 regression; three load flakes are recorded below
and not fixed.

Items 5 to 7 were found on 2026-12-16 (branch `feat/sentry`), when the Linux/KVM host's `verify.py`, as root
with `/tmp` on tmpfs, first reached the `tests` gate:

- The gate had never reached `tests` on that host. `verify.py` there ended at `upstream-series`, which reads the
  subtree import commits that a tree synced without its `.git` lacks, and every later gate was reported "not run".
  With the history in place the run reaches `tests`.
- `cargo test --workspace` stops at the first failing binary, so each `verify.py` run shows one failure; one
  `cargo test --workspace --no-fail-fast` run as root listed every failure at once (5 tests in 3 binaries).
- A fourth failure of that day was a product defect, tracked in issue 0217.
- Not a failure: `agentrun-bench`'s `r2.e2b.sdk` fails in a bare `cargo test` with "no pinned E2B SDK". The `tests`
  gate builds the pinned SDK and sets `AGENTRUN_E2B_SDK_PYTHON` itself, and under the gate the case passes.

## What is not validated

Until the fixes land, the `tests` gate of `scripts/verify.py` fails on any host with these
properties, which hides real regressions behind known failures.

## Current environment and why it falls short

1. **tmpfs has no extent map.** `agentrun-cow`'s `crash` test
   (`a_writer_that_allocates_ahead_recovers_from_a_death_at_every_call`) and six
   `agentrun-node` `entry::maintenance` tests made their scratch directory with a plain
   `tempfile::tempdir()`. A writer that allocates ahead, and the cut of a root drive, read the
   written allocation with `FS_IOC_FIEMAP`, which tmpfs refuses (`EOPNOTSUPP`; the maintenance
   tests surface it as `cut_root failed (not_applied): the drive update failed`).
   `FakeNode` already used an extent-capable directory (`extent_dir`), but only for a local
   assembly.
2. **Root ignores directory permissions.** `agentrun-chains`'s model test
   (`tests/model.rs`, `capture_with_failing_fold`) made a fold fail by `chmod 0500` on the
   `merging` directory. Root writes there anyway, so no fold failed and the model's
   `refused_folds > 0` assertion failed.
3. **Per-CPU RSS counters are not summed in `/proc/<pid>/stat`.** `agentrun-guest-linux-agent`'s
   `a_look_over_a_real_kernel_s_files_reads_every_field` compared the RSS of
   `/proc/thread-self/stat` with `VmRSS`. On 240 CPUs the kernel's stat read leaves each CPU's
   batch unsummed, so a small test process reads far less there (3.8 MiB against 23 MiB).
4. **A fast fill ends inside the pass.** `agentrun-node`'s
   `entry::hydration::tests::a_job_that_waited_keeps_its_place_ahead_of_one_derived_before_it`
   paused fills only in its first pass. On tmpfs the second pass's fill finished before the pass
   ended, so two jobs started in the order `(3, 2, 1)` rather than `(3, 1, 2)`. It failed 2 of 3
   runs on tmpfs and 0 of 4 on ext4.

## Required environment

None beyond the host. The tests must hold on a root host, a tmpfs `TMPDIR` and many CPUs.

## Evidence

```text
FS_IOC_FIEMAP on /tmp (tmpfs): EOPNOTSUPP; /var/tmp: ext4
/proc/<pid>/stat rss 70696 KiB, VmRSS and statm 76384 KiB (a process that touched 70 MiB, 240 CPUs)
node lib on tmpfs /tmp after the fixes: 714 passed, three runs in a row
```

## Proposed next steps

Working tree (not committed):

1. `crates/runtime/cow/tests/crash.rs`: an `extent_dir` helper picks the first of the
   temporary directory, `/var/tmp` and the test binary's directory where
   `FileMapping::check_dir` answers. `crates/runtime/node/src/testing.test.rs`: every
   `FakeNode` uses `extent_dir`.
2. `crates/runtime/chains/tests/model.rs`: the failing fold moves `merging` aside and puts a file
   in its place, which refuses a fold whatever the user.
3. `crates/guest/linux-agent/src/diagnostics.test.rs`: the test touches 64 MiB before it reads,
   so the per-CPU slack is small against the total.
4. `crates/runtime/node/src/entry/hydration.test.rs`: the second pass pauses fills too, then
   releases them before it waits for the pass to settle.

Product note (inferred, not tracked separately): the guest diagnostics' per-process RSS read from
`/proc/<pid>/stat` can be short by tens of MiB on a guest with many vCPUs.

Seen once under full-workspace load and not reproduced in 3 to 17 reruns each, not fixed:
`agentrun-owner-ingress` `an_unreachable_owner...` (400 instead of 200), the linux-agent
mount-namespace tests (`EBUSY`), and `agentrun-cow` `crash`
`a_writer_recovers_from_a_death_at_every_call` (`locked by another writer`; the engine opens
with `lock_wait` zero, so a dead writer's descriptor that closes a moment late is refused).

## Acceptance criteria

- [x] `cargo test --workspace` passes as root on the x86_64 host with `/tmp` on tmpfs (the
      `tests` gate of `scripts/verify.py`, 2026-12-08, with the working tree of issues 0053 to 0070).
- [x] The four tests still pass on the development Mac and on the bare x86_64 host run the way
      sandbox-lab runs its Linux suites (`scripts/linux-suites.sh`: root, `TMPDIR` on ext4).
      (Mac, 2026-12-08: `agentrun-cow --test crash` 4 passed, `agentrun-node` `entry::maintenance` 12
      and `entry::hydration` 26, `agentrun-chains --test model` 3, `agentrun-linux-agent`
      `diagnostics` 17, the real-kernel one being Linux-only. Bare host: see "Bare-host run" below.
      The Lima VM is no longer a target.)
- [x] Items 5 to 7: `verify.py --skip cargo-deny,e2b-conformance,doc-commands,store-postgres`, as root on the
      Linux/KVM host with `TMPDIR` unset (`/tmp` on tmpfs), passes every gate (2026-12-16): `tests` 7,988 passed,
      and `formats-differential`, `persistence-boundaries` and `deployment-configurations` ran on Linux for the
      first time. (The commit that adds these items reports 7,990 for its final tree.)

## Bare-host run (2026-12-08)

The bare x86_64 KVM host (240 CPUs, kernel's `/tmp` on tmpfs), the working tree of issues 0053 to
0077. The four tests' binaries were run three times each under `taskset -c 0-3`, in four settings:

| User | `TMPDIR` | `crash` | `model` | `diagnostics` | `entry::maintenance` | `entry::hydration` |
| --- | --- | --- | --- | --- | --- | --- |
| root | ext4 (`/data/nvme1/ar/t`) | 4 ×3 | 3 ×3 | 18 ×3 | 12 ×3 | 28 ×3 |
| root | tmpfs (`/tmp`) | 4 ×3 | 3 ×3 | 18 ×3 | 12 ×3 | 28 ×3 |
| `nobody` | ext4 | 4 ×3 | 3 ×3 | 18 ×3 | 12 ×3 | 28 ×3 |
| `nobody` | tmpfs | 4 ×3 | 3 ×3 | 18 ×3 | 12 ×3 | 28 ×3 |

No failure. `diagnostics` counts the real-kernel test. The `nobody` rows cover a host where
directory modes hold, which the failing fold of `model` and the scratch search of `extent_dir`
both depend on.

The `tests` gate of `scripts/verify.py` as root with `TMPDIR=/data/nvme1/ar/t` (ext4) also passes:
`ok tests`, 7712 tests passed, none failed.

## Review against sandbox-lab (2026-12-08)

- tmpfs and FIEMAP: sandbox-lab makes the operator choose an ext4 `TMPDIR` (`scripts/linux-suites.sh:52-91`) and
  its own allocate-ahead tests would fail on tmpfs too. AgentRun's probe-and-fall-back (`extent_dir`) is
  better. Recommendation: share one helper (two copies now: `cow/tests/crash.rs`, `node/src/testing.test.rs`).
- Root ignores modes: no counterpart; the fix holds for any user.
- RSS: sandbox-lab's guest diagnostics read `/proc/<pid>/stat` too (`crates/guest/linux-agent/src/diagnostics.rs`);
  see issue 0020 for the product change.
- Hydration fill order: no counterpart.

## Fix (2026-12-08)

- One helper: `agentrun_block_sys::test_support::extent_scratch_root()` (feature `test-support`,
  new `crates/runtime/block-sys/src/test_support.rs`) answers the first of the temporary directory,
  `/var/tmp` and the test binary's directory where `FileMapping::check_dir` answers, or every
  refusal. Its callers keep a two-line `extent_dir` over it: `cow/tests/crash.rs`,
  `cow/src/testkit.test.rs`, `node/src/testing.test.rs` and block-sys's own `mapping.test.rs`
  (four copies of the search gone). `agentrun-cow` and `agentrun-node` dev-depend on block-sys
  with the feature.
- `scripts/verify.py`'s `tests` gate prints `TMPDIR <dir> is on <filesystem type>` first (from
  `/proc/self/mountinfo` on Linux, `mount` elsewhere), as sandbox-lab's `linux-suites.sh` does.
- Item 3 is now a product change (issue 0020): a diagnostics row reports `statm`'s resident count,
  and the real-kernel test compares that with `VmRSS` without touching 64 MiB first.

Readings: block-sys is the one crate both may dev-depend on: `agentrun-cow`'s closure, dev
dependencies included, is block-sys and the error stack, so a shared helper elsewhere breaks the
layering check. The helper answers a directory rather than a `tempfile::TempDir` so block-sys, which
the upstream VMMs link through the COW engine, gains no dependency; the feature names none, so their
lock files do not change, and their builds never turn it on.
`crates/runtime/chains/tests/model.rs` keeps its own copy: it is not this work's file (its swap is
the same two lines and the dev-dependency's feature).

Tests: on the x86_64 VM as root with `/tmp` on tmpfs: `agentrun-block-sys` 23, `agentrun-cow`
148 + 4 (`crash`) + 7 + 8 + 4, `agentrun-linux-agent` 210 (five runs), `agentrun-node` lib 713; on
macOS: `agentrun-block-sys` 22, `agentrun-cow` (with `crash`), `agentrun-node` lib 712 and
`agentrun-linux-agent` lib 204 pass. Clippy clean on both. The verify gates `code-rules`,
`doc-references`, `dependency-policy`, `unused-dependencies`, `anyhow-boundary` and `shell` pass;
`format` fails only on files of other agents. The Lima VM was not run.

## Items 5 to 7 (2026-12-16)

Found by the Linux host's first `tests` gate (see the summary). Each test held on the Mac only.

5. **The reach sweep's loopback ping.** `crates/tools/bench-guest/src/reach.test.rs`,
   `a_sweep_names_what_answered_and_a_datagram_ask_its_answer`. `Swept::reached()` (`reach.rs`) is
   `tcp == "connected" || udp == "answered" || icmp == "answered"`, and `sweep_icmp` sends a real ICMP echo through a
   `SOCK_DGRAM`/`IPPROTO_ICMP` socket on Linux only (off Linux it answers `"unsupported"`). On the host, as root,
   the socket opens and loopback answers the ping, so after the listener is dropped the address is still reached
   (`tcp: "refused", udp: "refused", icmp: "answered"`); the old assertion `closed.reached.is_empty()` held only on
   the Mac. Fix: the second sweep runs with `keep_all = true`; the test asserts `closed.swept == 1`, takes the single
   row from `reached` chained with `all` (the unreached rows), and asserts what it meant: `row.tcp == "refused"` and
   `row.udp != "answered"`. ICMP is not asserted. Results: 17 of 17 on the Mac and on the host as root.
6. **The Cloud Hypervisor driver's stand-in virtiofsd sockets.** `crates/vmm/cloud-hypervisor/tests/driver.rs`:
   `filesystems_attach_and_detach` and `a_guest_with_no_baseline_takes_no_rounds` failed as root with `No such file
   or directory`, and `a_guest_with_a_filesystem_is_restored_by_a_copy_and_its_device_added_after` with
   `work.sock is not a socket`. The tests stood in for a virtiofsd's socket with an empty regular file or no file.
   `Inner::lend_sockets` (`crates/vmm/cloud-hypervisor/src/ops.rs`) does nothing unless `geteuid()` is root; as root
   it calls `LentSockets::lend` (`crates/vmm/driver/src/jail/sockets.rs`), which refuses a non-socket with
   `InvalidInput` (`"{path} is not a socket"`) before it records gid and mode and lends the socket to the VMM's
   group. On the Mac nothing was lent, so the stand-ins passed. Fix: a helper `Node::socket(name) -> (PathBuf,
   UnixListener)` binds a real listening Unix socket at `node.path(name)`, and every filesystem socket of the file
   uses it: `work.sock` in the three failing tests, and `data.sock`, `other.sock` and `x.sock`, whose stand-ins held
   only because of the order of the checks. The listener is bound to a named variable (`_work`, `_data`, …), not
   `_`, so the path stays a socket; as root the tests now run the lending path they had skipped. Results: Mac 57 of
   57; host as root, `--test driver` 56 passed, 20 times.
7. **The Firecracker exit watch's task spawned outside its runtime.** `crates/vmm/firecracker/src/host.test.rs`,
   `the_exit_watch_reaps_a_killed_child`, is `#[cfg(target_os = "linux")]`, so it never compiled on the Mac. It came
   with the replay `9ea620b` and had never run, because the host's `tests` gate always stopped at an earlier binary.
   It ended with `runtime.block_on(tokio::spawn(async { 7 }))`: the argument is evaluated on the test thread before
   `block_on` enters the runtime, so `tokio::spawn` panics with "there is no reactor running" on every run. Fix:
   `runtime.block_on(runtime.spawn(async { 7 }))`; `Runtime::spawn` places the task on the one-worker runtime from
   outside it, which is what the comment meant (the reap held no worker, so the one worker runs another task).
   Results: `agentrun-vmm-firecracker --lib` 114 passed, 20 times as root.

The issue stays in progress for its older load flakes.

## References

- `crates/runtime/cow/tests/crash.rs` (`Disk::new`, `extent_dir`)
- `crates/runtime/node/src/testing.test.rs` (`extent_dir`, `FakeNode::build_with`)
- `crates/runtime/chains/tests/model.rs` (`capture_with_failing_fold`)
- `crates/guest/linux-agent/src/diagnostics.test.rs`
- `crates/runtime/node/src/entry/hydration.test.rs`
- Issue 0017
- Items 5 to 7: `crates/tools/bench-guest/src/reach.test.rs` (`Swept::reached`, `sweep_icmp`),
  `crates/vmm/cloud-hypervisor/tests/driver.rs` (`Node::socket`), `crates/vmm/cloud-hypervisor/src/ops.rs`
  (`Inner::lend_sockets`), `crates/vmm/driver/src/jail/sockets.rs` (`LentSockets::lend`),
  `crates/vmm/firecracker/src/host.test.rs` (`the_exit_watch_reaps_a_killed_child`); issue 0217 (the product
  defect the same run found)
- `agentrun-cow` `crash`, `locked by another writer`: `scripts/privileged-tests.sh` on the x86_64
  host (2026-12-08) failed it on each of its ext4, XFS and btrfs loop mounts (two tests:
  `a_writer_recovers_...` and `a_page_cache_writer_recovers_...`), and a loop of eight reruns on
  NVMe ext4 failed once; about 100 further reruns, some with `/proc` fd readers beside them, did
  not. Every reopen of the test is the open of a process that starts after the last died, but it
  tried the lock once (`lock_wait` zero), where the node's own writer opens wait up to 1 s
  (`agentrun_chains::writer::LOCK_WAIT`, the node's `WRITER_LOCK_WAIT`) because the kernel may
  release a closed descriptor's lock a moment late. `Disk::open` now waits as long; a writer the
  test leaks still fails the open, since it never releases.
