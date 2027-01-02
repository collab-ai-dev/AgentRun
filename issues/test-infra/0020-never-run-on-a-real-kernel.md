---
id: 20
title: "Code never run on a real kernel: guest DAMON reclaim, fstrim, /proc diagnostics, sentry dump and file answers"
type: test-infra
labels: [type/test-infra, area/guest, area/sentry, area/kernel, priority/p2, needs/real-kernel, needs/x86-kvm]
status: closed
opened: 2026-12-04
closed: 2027-01-02
milestone: none
resolution: "each row ran against a real kernel; the sentry's dump named no caller of a contended lock, repaired"
---

## Summary

Several kernel-facing paths are covered only by unit tests against fakes (files laid out as the
kernel lays them out, recorded answers). They have not run against a real kernel, so differences
between the fakes and the kernel would be found in production.

## What is not validated

| Path | Code | Kernel interface |
|---|---|---|
| Guest DAMON reclaim context and pacer | `crates/guest/linux-agent/src/damon.rs`, `crates/guest/linux-agent/src/reclaim.rs` | DAMON sysfs (`paddr`, `pageout` scheme, quotas, watermarks, `anon` filter), `damon_reclaim` module |
| `ReclaimGuest` steps | `crates/guest/linux-agent/src/reclaim.rs` | `drop_caches`, `compact_memory`, `FITRIM` ioctl over the writable `/dev` filesystems |
| Guest diagnostics recorder | `crates/guest/linux-agent/src/diagnostics.rs` | `/proc/<pid>/stat`, `memory.stat`, `memory.events`, `/proc/meminfo` |
| Sentry dump of a real sentry | `crates/sentry/sentry-control/src/dump/` | `/proc/<pid>/task/*/stat`, `.eh_frame` unwinding of a real x86_64 sentry image |
| Sentry file answers | `crates/sentry/sentry/src/linux/answers.rs` | the switcher kernel's published answers (`read`, `pread64`, `lseek`, `fstat` with no exit), on real hardware rather than TCG |

## Current environment and why it falls short

- The guest code runs in the guests the nested aarch64 host boots, but the acceptance scenarios
  that would exercise reclaim and trims (`further.02-service-classes`, `further.04-capture-trims`,
  `further.09-startup-hinting`) are `needs-linux` on the simulated backend; the real-backend
  runs on the nested host covered R1 and R2 only.
- The sentry runs only in an emulated (TCG) x86_64 guest.

## Required environment

- A Linux guest kernel with DAMON sysfs and `damon_reclaim` built in (the boot contract's kernel),
  on Firecracker or Cloud Hypervisor, for the guest rows.
- An x86_64 host with KVM and the patched switcher kernel for the sentry rows (issue 0017).

## Evidence

`docs/decisions/open-questions.md`, "Readings of `ReclaimGuest`" and "Readings of the diagnostics
recorder" record readings taken without a run against the kernel. Commit `1a7bf44` added the DAMON
context and pacer with unit tests only.

## Proposed next steps

1. Add a guest self-test (or acceptance scenario) that starts reclaim in a real guest, reads the
   DAMON sysfs state back, runs `ReclaimGuest` with every step, and checks the given-back memory.
2. Run the sentry dump against a sentry blocked in a known lock on the switcher host and compare
   the frames with `gdb`'s.

## Acceptance criteria

- [x] Each row of the table has a run against a real kernel, its result linked here.
- [x] Differences found are fixed or recorded in the design's open questions.

## Review against sandbox-lab (2026-12-08)

Per-CPU RSS: sandbox-lab's guest diagnostics and its OOM guard read `/proc/<pid>/stat` RSS too
(`crates/guest/linux-agent/src/diagnostics.rs`, `guard.rs`); its host side reads `statm` and a cached
`smaps_rollup` (`crates/vmm/cloudhv/src/driver/reporting.rs`, `crates/runtime/remote/src/server/metrics.rs`, cached
because one read cost about 1/7 s at 41,000 mappings). AgentRun's guard already reads `statm`; only its
diagnostics read `stat`.

Recommendation (p3): keep `stat` for the walk and the ranking, and read `statm`'s resident field for the rows
that make the top list (at most two small reads per row, only when a sample is recorded). Diagnostics and the
guard then agree; `rss_bytes` keeps its meaning (no wire change); the diagnostics test can compare with
`statm` and drop its 64 MiB workaround. Avoid `smaps_rollup`. The gap is about vCPUs x max(32, 2 x vCPUs) pages
a counter: 0.25 MiB at 2 vCPUs, 2 MiB at 16, 32 MiB at 64.

## Fix (2026-12-08)

Per-CPU RSS (review above): `crates/guest/linux-agent/src/diagnostics.rs` keeps `/proc/<pid>/stat`
for the walk and the ranking, and a row of the top list now reports `rss_bytes` from the resident
field of its `/proc/<pid>/statm` (one small read a row, only when a sample is taken), with the
`stat` count kept where the process ended between the two reads; the list is ordered by the
reported count. The parse is the memory guard's, moved out of its `candidate` into
`guard::statm_resident_pages` so both read `statm` alike. `rss_bytes` keeps its meaning; no wire
change. `diagnostics.test.rs`: the fake `/proc` carries `statm` files (a new test,
`the_walk_ranks_by_stat_and_each_row_reads_its_statm`, shows a process ranked out by its `stat`
count staying out, one ranked in leading by its `statm` count, and a row without `statm` keeping its
`stat` count); the real-kernel test compares this process's `statm` count with `VmRSS` and no longer
touches 64 MiB first.

Design page: `docs/decisions/open-questions-vmm-guest.md` ("Readings of the diagnostics recorder")
records the reading and the size of the gap. `docs/guest/linux-agent.md` names no source for the
field and is unchanged; `smaps_rollup` is not read.

Tests: `cargo test -p agentrun-linux-agent --lib` on the bare-metal x86_64 VM (240 CPUs, kernel
7.0, root): 210 passed, five runs in a row, the real-kernel test among them; on macOS the
diagnostics and guard tests pass (the real-kernel test is Linux only). Clippy clean on both.

## References

- `docs/guest/linux-agent.md`, `docs/guest/boot-contract.md`, `docs/sentry/confinement.md` ("Dumps"),
  `docs/sentry/io-and-pseudo-files.md`, `docs/sentry/switcher-kernel.md`
- Issues 0010, 0017

## Progress

Two rows have a run against a real kernel: the Lima VM's own, `7.0.0-44-generic` (aarch64),
at `9172e0d` plus the tests below. That kernel is a host's, not the boot contract's guest kernel,
but these rows read and write only the kernel's ordinary files and ioctls, which are the same.

| Row | Test | Result |
|---|---|---|
| Guest diagnostics recorder | `diagnostics::tests::a_look_over_a_real_kernel_s_files_reads_every_field` (Linux only, no root; runs in every Linux test run): one look over the real `/proc`, `/sys/devices/system/cpu/online`, `/` and the test's own cgroup v2 directory, at a watermark of 0 | Passes. The cgroup was `user.slice/user-501.slice/session-4.scope`, whose `memory.max` reads `max`, so the fall back to `MemTotal` ran too. The test's own `/proc/self/stat` line parses to its `comm`, state `R`, the real parent and an RSS within a factor 2 of `VmRSS` (a wrong page size would be 4 or more) |
| `ReclaimGuest` steps | `reclaim::tests::the_steps_run_over_a_real_kernel` (Linux only, `#[ignore]`: needs root and drops the host's page cache, compacts its memory, trims its filesystems): `Sync`, `DropCaches`, `CompactMemory`, `Fstrim` through `KernelReclaim` | Passes as root: every step `ran` (370 ms, 1,284 ms, 2,309 ms, 424 ms); file pages 11,607,646,208 to 127,983,616 bytes; the trim took `/`, `/boot` and `/boot/efi` (ext4, ext4, vfat) and discarded 29,423,772,160 bytes |

The whole `agentrun-linux-agent` lib suite also ran natively on that kernel: 154 passed, the one
ignored above. `cargo clippy -p agentrun-linux-agent --all-targets -- -D warnings` there is clean.

The guest DAMON row ran on 2026-12-06, at `80b4c7b` plus the scenario. It used the boot contract's
guest kernel (the kit's 6.18.48, with `CONFIG_DAMON_SYSFS`, `_PADDR` and `_RECLAIM`) on real
Firecracker in the Lima VM, with a tools drive built from the tree.

| Row | Test | Result |
|---|---|---|
| Guest DAMON reclaim context and pacer | Acceptance scenario `r1.guest.damon-reclaim` (real backends only): a best-effort guest whose memory grows (1,024 to 1,280 MiB), read through exec | Passes in 132 s. The agent's context runs at once (`kdamonds/0/state` `on`) with `paddr` operations, a `pageout` scheme of `nr_accesses` max 0, `age/min` 50 (5 s in 100 ms intervals), quota 20 ms, watermark low 200, and at least one region. The pacer stops it within its third look, which needs the scheme's stats (`update_schemes_stats`, `sz_applied`) to read on the real kernel. 48 MiB of new file pages start it again at the next look. The same scenario's fixed-memory guest runs the kernel's `damon_reclaim` instead, `enabled` `Y` at its class's age (issue 0029) |

The `ReclaimGuest` steps also ran inside a real guest on 2026-12-06: the acceptance scenario
`r1.startup.shed` names `drop_caches` and `compact_memory` as a startup build's reclaim steps, on
real Firecracker with the kit's 6.18.48 guest kernel. A build fails unless every step and the stop
answer `ran`; it passes, and the checkpoint's memory holds 53 MiB of data against 109 MiB without
the steps (issue 0011).

The first run failed for a stale kit, not the code: the tools drive in `/opt/acceptance-kvm/tools`
predates the agent's DAMON context. The drive built from the tree is at
`/opt/acceptance-kvm/tools-current/tools.erofs`. No difference between the fakes and the kernel
was found.

On 2026-12-08 the same rows ran on a bare-metal x86_64 KVM host (kernel 7.0, 240 CPUs) with the
x86_64 guest kernel: `r1.guest.damon-reclaim` and `r1.startup.shed` pass on Firecracker. The
diagnostics test failed there at first. On 240 CPUs the kernel leaves each CPU's RSS batch unsummed
in `/proc/<pid>/stat`, so a small process read 3.8 MiB against 23 MiB of `VmRSS`. The test now
touches 64 MiB first (issue 0060). The product reads the same field: a guest with many vCPUs may see
per-process RSS short by tens of MiB.

On 2027-01-02 the two sentry rows ran in a guest of the switcher kernel (revision 30, x86_64, nested KVM on a virtual
machine of 12 processors that others use too):

| Row | Test | Result |
|---|---|---|
| Sentry dump | A sentry whose eight threads wait for a lock that a debugger holds, dumped and read by `gdb` at once | The first comparison found a defect. The waiters stand in the C library's `syscall`, which has no unwind tables and uses `rbp` for itself; the walk past it began with no base pointer, ended at the contended lock's own frame, and the list of locks said `from ?` for every waiter. The walk now takes the caller's `rbp` from the word below the first return address, where it names a frame of the same stack (`first_caller` in `crates/sentry/sentry-control/src/scan.rs`). After it every frame of all 10 threads is `gdb`'s (7 to 9 frames a thread), the known lock is listed with its 8 waiters, and each names the function that takes the lock |
| Sentry file answers | The census's `answer-probe`, and a program that makes each call 200,000 times | The probe's output is the native one. `/proc/self/io` counts each of the program's 800,000 reads. One call took, native and in the sentry: `pread64` 270 and 241 ns, a seek with a `read` 315 and 376, `lseek` 91 and 112, `fstat` 190 and 214. Calls of the same kind that always go to the sentry took 1,588 ns (`preadv`), 1,749 (a seek with a `readv`) and 1,701 (`statx`) there |

