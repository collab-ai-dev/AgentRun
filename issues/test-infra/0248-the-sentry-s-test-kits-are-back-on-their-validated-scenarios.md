---
id: 248
title: "The sentry's test kits are back on their validated scenarios"
type: test-infra
labels: [type/test-infra, area/sentry, area/harness, priority/p0, needs/x86-kvm]
status: in-progress
opened: 2026-12-19
milestone: S10
---

## Summary

The census, perf, runtime and syscall kits, the regression driver and gate, the test-host check and their skills had
been rewritten on main `d64df7e6`: 51 census workloads lost cases, 13 changed in one place, the harness changed its
default order, markers, meta and verdict wording, and the perf, runtime and syscall kits changed measured setups and
result rules. A judge does not rewrite itself, and the kits' data files (known-differences.tsv, both
known-failures.tsv, python-test-data.tsv, cases.toml) were tuned on the validated kits' output. The kits are restored
to the validated scenarios in this tree; the restored kits have not run yet.

## What is not validated

- No restored workload, harness or kit script has run in a guest. Native steadiness (two native rounds printing the
  same lines), the known-differences match, and the 30-round runs of each restored or changed compare=output
  workload are all pending.
- The native and gVisor perf baselines and the runtime baselines must be made again: the perf baseline key's
  `work_disk` form changed back (`<as given> <N>G cache <mode>`), call_sweep's `VERSION` is 2 (every calls case
  `needs` `/opt/bench/call-sweep/v2`), and the runtime runner and services are part of the runtime baseline key.

## Current environment and why it falls short

The development host has 2 CPUs and no KVM: only static checks ran (`bash -n`, `py_compile`, C compiles of the probe
sources, synthetic tests of compare.py, guest_bench.py, parse.py, report.py, baseline.py and the runtime/syscall
runners on hand-made inputs, the gate's own tests 34 → 38, and `verify.py` gates shell, code-rules, doc-references,
sentry-lists, view-matrix).

## Required environment

The KVM test host with the census image, the perf image and the runtime and syscall images.

## Evidence

Choices where the validated kit and main differed and the owner was not asked ("decide" rows) follow one rule:
restore the validated form where it changes what a judge compares or measures; keep main's where it is purely
stricter and changes no compared line or measured value; the perf report's display stays main's. The census skill's
"Changes kept over the validated kit" and the perf skill's "Kit notes" list what was kept and why. Notable readings:

- Boot and end markers are matched anywhere in a console line again (a kernel message sharing the line cannot hide
  them); the census fuzz runs under `WORKLOAD_SECONDS`; census `/run` is tmpfs's 1777 and `/etc/hosts` the image's.
- limits-probe: `ulimit -t 1` in bash sets the hard limit too, and Linux sends `SIGKILL` at the hard limit first
  (status 137, checked natively); the validated "SIGXCPU kills it, status 152" needs the soft limit under a higher hard
  one, so the probe sets `ulimit -t 3; ulimit -S -t 1`.
- netns-probe and pidns-probe call `codex sandbox linux` (the short form prints usage); redis-server runs with
  `--enable-debug-command local` so the validated `DEBUG RELOAD` happens.
- The A/B bound figures of the perf skill (16 rounds about 1 %, 48 about 0.3 %) stay: the design backs them with
  measured A/A runs.
- gvisor-excludes.tsv was regenerated with the fixed generator: lines 150, 157, 162 and 163 changed only.

Main's added census cases ("may stay once steady natively") were left out, because nothing here can show them steady.
They are in main `d64df7e6` and come back one by one after two steady native rounds: among them apt's installed-set
checks and purge, attach-probe's forked target and jcmd, bwrap-probe's extra sandbox and bwrap cases, bytes-probe's
twelve extra names, chroot-probe's extra paths, conc-probe's variants, dotdot-probe's extra walks, edge-probe's
extra links and launchers, envoy-http3's client cases, exec-probe's extra exec cases, exit-probe's /proc details and
holders, gcc-make's `-O0` build, gitea's API reads, kafka's group check, lazy-probe's trailing-slash stat,
limits-probe's extra limits, mariadb's extra checks, mosquitto's queued phase, netns-probe's six launchers,
nginx's 404 and worker checks, node's stream checks, pidns-probe's nested namespace and socket filter,
portmap-probe's table, postgres's history checks, proc-tools' extra sections, pty-jobs-probe's extra steps, python's
module checks, redis's restart, shell's and shell-root's extra checks, signal-probe's, soak-probe's, thread-probe's,
timer-probe's and xattr-probe's "+" rows, and userns-probe's two extra steps.

## Proposed next steps

1. Two native rounds of the restored compare=output workloads in the default order (`--modes native --rounds 2`):
   no "the native output of round 2 differs" note; fix any workload that moves.
2. `--modes native,sentry --rounds 2` with the known differences: every differing line excused by its own workload's
   entry; only abi-probe and abi-probe-root have entries in this slice.
3. 30 rounds alone for each restored or changed compare=output workload; net=yes regressions by the 3-round rule.
4. Remake the perf baselines (native, gVisor) and the runtime native baselines on a quiet host.
5. The full regression and the perf comparison of the done criteria.

## Acceptance criteria

- [ ] Steps 1 to 3 pass for the census (97 workloads plus the fuzz; the one-user census 71).
- [ ] gVisor's syscall tests: 14,753 cases recorded, no case failing that passes under the reference.
- [ ] Runtimes: no regression against the reference (java21 7,137, go1.22 12,028, nodejs22.2.0 3,964, php8.5.11
  21,872, python3.12.3 42,141).
- [ ] Perf: both control rows within 3 % of native in every arm; the targets of the fix guide met or their gaps located.

## References

- `scripts/sentry-census/`, `scripts/sentry-perf/`, `scripts/sentry-runtime-tests/`, `scripts/sentry-syscall-tests/`,
  `scripts/sentry-regression.sh`, `scripts/sentry-regression-gate.py`, `scripts/sentry-test-host.sh`
- `skills/sentry-census/`, `skills/sentry-perf-compare/`, `skills/gvisor-syscall-tests/`,
  `skills/gvisor-runtime-tests/`, `skills/sentry-regression/`, `skills/aspace-fuzz/`
- `docs/sentry/gates.md`, `docs/sentry/census-probes.md`; issues 0210, 0242 to 0245
