---
id: 210
title: "The sentry's gate had no runner in this tree: driver, gate and suites ported"
type: test-infra
labels: [type/test-infra, area/sentry, area/harness, priority/p2, needs/x86-kvm]
status: in-progress
opened: 2026-12-16
milestone: S10
---

## Summary

The tree held the design of the sentry's final regression (`docs/sentry/gates.md`) and no code for it
(issue 0095). Every earlier regression result was obtained by driving AgentRun's builds through
sandbox-lab's scripts at `68803deb47`. This issue ports that scaffolding into `scripts/`:

- the driver `scripts/sentry-regression.sh`, the gate `scripts/sentry-regression-gate.py` and its 34 tests
  (`scripts/sentry-regression-gate.test.py`), the host check and smoke boot `scripts/sentry-test-host.sh`;
- gVisor's syscall-test build and runner (`scripts/sentry-syscall-tests/`: `build.sh`, `generate_makefile.py`,
  `shim/`, `run.sh`, `guest_runner.py`, `compare.py`, `diff-runs.py`, `known-failures.tsv`);
- the runtime-suite image builder and runner (`scripts/sentry-runtime-tests/`: `build-image.sh`,
  `java-tests.sh`, `php-extensions.sh`, `python-modules.sh`, `python-test-data.sh`, `services.sh`, `run.sh`,
  `guest_runner.py`, `gate.py`, `regressions.py`, `gvisor-excludes.py` and its lists);
- the lock-order reader `scripts/sentry-lock-order.py`, both bind helpers (`scripts/sentry_binds.py`,
  `scripts/sentry-binds.sh`) and the symbolizer `scripts/sentry-symbolize.sh`;
- `scripts/verify.py`'s gates `sentry-lists` (each script-side copy of a design list holds the design's
  entries in order; each census workload's header matches its row of `docs/sentry/census/workloads.tsv`) and
  `view-matrix` (each call of the sentry's table is made by the census's mount-rule matrix or exempt);
- four skills under `skills/`: `sentry-regression`, `gvisor-syscall-tests`, `gvisor-runtime-tests`,
  `aspace-fuzz`.

The census half (`scripts/sentry-census/`, its workloads, `known-differences.tsv`, the view-matrix check and
its exemptions) and the performance comparison (`scripts/sentry-perf/`), with the skills `sentry-census` and
`sentry-perf-compare`, are ported beside this work under the same issue.

## What is not validated

- `census-soak` has never run: every run so far used `--soak ""`.
- `--reference-ref` (the base branch built and run as the reference) has never run. It needs a checkout whose
  history holds the base commit; a lab checkout is prepared with `0dd9c4b` (the tree of `50f1417e`) and
  `3bf2a81`. The plan is to soak the thirteen probes changed by issue 0202, 30 rounds each.
- The `aspace-fuzz` skill has not run from its ported form.
- The performance comparison ran only as a smoke: one round, 9 cases, 27 of 27 results, on a host 95 % busy.

## Current environment and why it falls short

The development Mac can check what needs no KVM: `bash -n` of every script, the gate's 34 tests, and
`python3 scripts/verify.py --only code-rules,doc-references,shell,sentry-lists,view-matrix,format`. Every part of
the regression itself runs on the x86_64 lab host only.

## Required environment

The x86_64 lab host with KVM, a 6.18 kernel with switcher revision 30 (its `config` beside the bzImage), a
static busybox, the census, gVisor (`gv.ext4`, pin `f146ea385`) and five runtime images (pin `9ee2906f5`), the
native baselines, Docker for the image builds, and a checkout whose history holds the base commit for
`--reference-ref`.

## Evidence

**Equivalence with sandbox-lab's scripts.** Lab host: 240 CPUs at about load 200, switcher revision 30,
`--soak ""`, `--max-guests 6`, native baselines taken as files.

- `ar8`: sandbox-lab's scripts, patched to export both lock-order variable names, driving AgentRun's `w36`
  builds.
- `pt1`: the port building the snapshot, 7 minutes of build and 53 minutes in all. The crates were
  byte-identical to `w36`'s; the digests differed (another path and builder).
- `pt2`: the port given `pt1`'s six builds as files.
- Every part gave the same counts: gVisor 14,753 recorded, 530 still failing, 1,349 skipped; java21 7,137
  tests, 15 failing; nodejs 3,964, 8 failing; php 21,872, 17 failing; python 42,141, 119 failing; go1.22
  12,028, 2 failing. Python skipped 1,221 tests against 1,223 and Go 676 against 677; each test that skipped
  in `ar8` and ran in `pt1` passed. The census fuzz is seeded per run and bounded by time, so its counts always
  differ (`calls` 342,336 against 311,507).
- Only two verdict lines differed. `pt1` failed `lock-order` ("no order was read") because the port exported
  sandbox-lab's `SENTRY_LOCK_ORDER_LOG`; fixed to `AGENTRUN_SENTRY_LOCK_ORDER_LOG`, with
  `AGENTRUN_SENTRY_DRILL_BINARY` for the drills, and an A/B on `pipe_test` with the ported runner wrote the log
  with both builds. The `TestDeltaProfile` skip, a known Go timing flake, was absent. In `pt2`, curl's sentry
  run timed out once (status 28) and passed in its second round: the gate named it `flaky`.
- The ported gate over `ar8`'s own results reproduces `ar8`'s verdict line for line, plus one more failure:
  `census-fuzz` "the fuzz had no recorded seconds, not 600". The rule is the design's; sandbox-lab's guest
  records no `fuzz_seconds`.

**What failed at first** (`pt55`, snapshot `w55`), each fixed in its own issue:

- `cgroup-probe`: `confine::empty_root` mounted on a `--confine` directory that did not exist ("mount the empty
  root: errno 2"). It now makes the directory, mode 0700.
- `obs-probe`, `obs-oci-probe`, `oci-spec-probe` and the drills: rustix's `socket_peercred` read a peer of pid 0
  (another PID namespace) as an error. `control::server::peer_uid` now reads `SO_PEERCRED` into a plain
  `libc::ucred`.
- `obs-probe`: a reuseport filter with no effect was logged as a refused request; it is now recorded with
  `no_effect`.
- `obs-oci-probe`: the runtime now prints `nothing stuck`, and the probe uses `agentrun_sentry_exits_total` and
  `agentrun_sentry_descriptors`.
- `oci-spec-probe`: a masked directory now lists as an empty read-only directory on a device of its own (it
  answered `EACCES`).
- `agent-drills`: written (issue 0190).
- `pt55`'s gate then passed every part but go1.22: `syscall (status 1)` and `syscall::TestAmbientCaps (skips)`.
  Both are shared with sandbox-lab's sentry: `TestUnshare` reads `/proc/net/dev` after `unshare(CLONE_NEWNET)`
  and gets `ENOENT`, and `capset` answers `EPERM` under the reduced capability set. Without a reference every
  failure counts. `pt59` (`w59`) gave the same result.

**`pt97`: the gate passes with sandbox-lab's sentry as the reference** (`--reference-sentry`,
`--reference-gvisor-sentry`, no soak). The first gate failed `java21` on
`java/util/concurrent/ExecutorService/CloseTest.java (status 1)`, a JDK 21 `ForkJoinPool` race: the test alone
passed 3 of 3 runs on both sentries; in a reproduction with forced ordering about 1,475 of 1,500 rounds were lost
natively too; under load AgentRun lost 17 of 12,000 rounds against sandbox-lab's 8 (a hypothesis not located to a
line: a new thread's task starts sooner). `rt-java21` ran again with the same builds and the gate passed, with the
note `ran again with the same builds: rt-java21`. The run again was first given the wrong native-baselines
directory, so the gate was re-made over the same results with the correct files. The failures of `pt88` that
preceded `pt97` were sentry defects, fixed in that round:

- gVisor `PIWaiters/0` and `/1`: the PI waiter count rose after the `FUTEX_WAITERS` mark;
- `PayloadTooLarge/0` and `/1`: a send that faults now answers the length-first error;
- census `cputime-probe`: ended threads keep their precise run time (`ended_run_ns`);
- nodejs `test-worker-prof.js` (`SIGABRT`): the carried-call rule;
- in `spawn.rs`, a spawned `Job` held its first address space, so the space an exec left was never freed; idle
  anonymous memory dropped from 4,358,144 to 1,372,160 bytes;
- in `linux/pool.rs`, `give` stops touching the idle list once reuse has stopped.

**`pt99`.** The next round took three locks off the fault path and two allocations off the pipe path. It
regressed `pidfd_test PidfdTest.WaitMultipleStates (status 1)`. Cause: the loop of `deliver` skipped the
process-state lock when neither attention nor a pending stop was set, and with it the read of `continue_seq`;
the skip fabricated a 0, so `take_group_stop` treated every stop after a continue as overtaken and dropped it.
Fix: `continue_seq` moves to `process.signals.continue_seq`, an atomic raised only under the state lock, read
lock-free in the loop and re-read inside the hold. Test:
`signals/mod.test.rs::a_stop_signal_after_a_continue_holds_the_process_again`, which fails on the old code.
`w99` failed 20 of 20 rounds; `w100` and sandbox-lab failed 0.

The commit message records `ptw116` (as `ptw115`): every part passes against sandbox-lab `68803deb47`.

**2027-01-02, a census in one guest.** A smaller run than the gate's, on a virtual x86_64 host with nested KVM and
12 CPUs, with no network: of the census, the 76 workloads that need neither the network nor an image, each in the modes
that it names, the fuzz for 60 seconds. 75 pass. `timer-probe` needs `go`, which that host lacks. Two failures were
faults of the scripts, repaired and run again: `conc-probe` gave `wait -n` a job that could end before the wait, and
`pty-jobs-probe` lost text that came in one read with the word it waited for. The agent's five drills pass. The gate
itself, the soak, gVisor's suite and the runtime images did not run there.

## Proposed next steps

- A regression with `--reference-ref` and the soak.
- From then on, `--soak-since` the last passing commit.
- A full performance comparison on a quiet host.
- A first run of the `aspace-fuzz` skill on the current switcher revision.

## Acceptance criteria

- [x] The driver builds the tree and runs every part; the gate prints a verdict for each.
- [x] The same verdicts and counts as sandbox-lab's scripts on the same crates (`pt2`).
- [x] `agent-drills` 5 of 5 (`pt55`).
- [x] `census` passes with all 97 workloads (`pt55`).
- [ ] The gate passes in full with `--reference-ref` and a soak. (`pt97` passed with sandbox-lab's builds as the
  reference, without a soak; the commit message records the same for `w116`.)
- [x] `python3 scripts/verify.py --only sentry-lists,view-matrix` and the gate's tests pass on the Mac and on
  the lab host. (2027-01-02: both, with the gate's 38 tests.)

## References

- Issue 0095: the gate's tooling was not ported; this issue ports it. Issue 0190: the agent's drills. Issue 0202:
  the census probes to soak first.
- Design: `docs/sentry/gates.md` (the parts, the harness, the gate's acceptance rules, the driver, the procedure),
  `docs/sentry/known-failures/gvisor-syscalls.tsv`, `docs/sentry/known-failures/runtimes.tsv`,
  `docs/sentry/census/workloads.tsv`, `docs/sentry/census/known-differences.tsv`,
  `docs/sentry/census-probes-mount-rules.md` ("The static check of coverage").
- Code: `scripts/sentry-regression.sh`, `scripts/sentry-regression-gate.py`, `scripts/sentry-test-host.sh`,
  `scripts/sentry-syscall-tests/`, `scripts/sentry-runtime-tests/`, `scripts/verify.py` (`gate_sentry_lists`,
  `gate_view_matrix`), `skills/`.
- Sentry side of the lock-order log: `open_lock_order_log()` in `crates/sentry/sentry/src/linux/start.rs`.
