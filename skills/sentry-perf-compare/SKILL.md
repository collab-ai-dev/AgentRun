---
name: sentry-perf-compare
description: Measure the sentry against native and gVisor with scripts/sentry-perf/ (one QEMU microvm, pinned vCPUs, 320 cases in 12 groups) and read, judge and record the report. Use for a performance number of a sentry change, an A/B of two sentry builds, a new baseline that the owner ordered, or a question about the cost of a call, a server, a start or an idle sandbox.
argument-hint: "[label=NAME] [commit=REF] [only=REGEX] [arms=LIST] [rounds=N] [baseline=DIR]"
---

# The sentry's performance comparison

The method, the cases and the baseline rules are designed in `docs/implementation/benchmarks.md` ("Sentry
performance comparison"); the cases are `docs/sentry/bench-cases.toml`, copied to `scripts/sentry-perf/cases.toml`;
the numbers and what they chose are in `docs/sentry/costs.md`. **Where this skill and the design differ, the design
wins**: change the design first, then the scripts and this skill.

The comparison is performance, never the functional gate: a change of the sentry lands on `skills/sentry-regression`,
whatever this run says. Never compare absolute values across runs or hosts; compare arms of one boot.

Arguments (each optional):

| Argument | Meaning | Default |
|---|---|---|
| `label` | the report directory's name under `runs/perf/` | `<YYYYmmdd-HHMM>-<10-hex commit>` |
| `commit` | the tree the sentry is built from | `HEAD` |
| `only` | `--only REGEX` over case names and groups | every case |
| `arms` | `--arms` | `sentry` against a baseline, else `native,sentry,gvisor` |
| `rounds`, `warmup` | `--rounds`, `--warmup` | 3, 1 |
| `append` | `--append` (part of the baseline key) | none |
| `sentry-alt` | a second sentry build, arm `sentry_alt` | none |
| `sample-ms` | `--sample-ms` | 200 |
| `work-disk` | `--work-disk ram` or a directory on a local disk (O_DIRECT) | `ram` |
| `baseline`, `baseline-kernel` | the kept store, and the kernel whose baseline this run reuses | `runs/perf/baseline` |
| `gvisor-bench`, `call-sweep`, `nas-tools` | the three optional inputs; without one its group leaves the plan | none |
| `rebuild-image` | build the image even when one exists | no |

## 1. The host

- Linux x86_64 with `/dev/kvm`, `qemu-system-x86_64` (microvm with `pcie=`), `docker`, `debugfs`, `taskset`, `flock`,
  `cpio`, `python3`; a static busybox; a switcher kernel (6.18, `CONFIG_ASPACE_SWITCHER=y`).
- Room: the work file is 32 GiB in `/dev/shm` (`--work-disk ram`) and the guest's 8 GiB are preallocated. Check
  `df -h /dev/shm` and `free -g` first.
- Load: `cat /proc/loadavg`, `pgrep -a qemu-system`. A run saves a baseline only when the host is at most 20 % busy at
  its start and its end; a run beside another heavy job measures that job. The CPU pick avoids cores another run
  holds (`/run/lock/sentry-perf-cpu-N.lock`) and CPU 0's core.

## 2. The inputs

**The image** (once per change of the tools, about 15 minutes, needs the proxy):

```sh
scripts/sentry-perf/build-image.sh --out "$W/bench.ext4" --work-dir "$W/image-work"
```

It verifies gVisor's archive by its pinned SHA-512 (release 20261109) and writes `bench.ext4.manifest`, which is the
image's identity in the baseline key: a new image re-measures native and gVisor.

**gVisor's benchmark programs** (2a), at the commit of `cases.toml`:

```sh
scripts/sentry-perf/build-gvisor-bench.sh --gvisor ~/src/gvisor --work-dir "$W/gvb" --jobs 16
# built 26 benchmark binaries in $W/gvb/bin
```

Fewer than 26 means a failed target: read `make.log` before using the directory.

**The sweep of calls** (2b): `cc -O2 -static -o "$W/call-sweep" scripts/sentry-perf/call_sweep.c`. The run refuses a
build whose `list` is not the `call_` cases of `cases.toml` in order; a new case raises `VERSION` in the source.

**The sentry** of a committed tree, in a tree and a target directory of its own, never the working tree another agent
writes:

```sh
git archive "$COMMIT" | tar -x -C "$W/src"
cd "$W/src" && CARGO_TARGET_DIR="$W/target" CC_x86_64_unknown_linux_musl=musl-gcc \
  taskset -c "$BUILD_CPUS" cargo build --locked --profile release-sentry -p agentrun-sentry \
  --target x86_64-unknown-linux-musl
objcopy --strip-debug "$W/target/x86_64-unknown-linux-musl/release-sentry/agentrun-sentry" "$W/agentrun-sentry"
```

Build away from the CPUs of a running comparison (`taskset`). Never measure a build with `report-refused-calls` or
`lock-order`: both cost time on every call.

## 3. The smoke pass

One round, no warmup, nine cases that cover every kind:

```sh
scripts/sentry-perf/run.sh --image "$W/bench.ext4" --kernel "$KERNEL" --sentry "$W/agentrun-sentry" \
  --busybox "$BUSYBOX" --report-dir "runs/perf/$LABEL-smoke" --rounds 1 --warmup 0 \
  --only '^(null_call|fork_exec|fio_randread_4k|fio_write_4k_fdatasync|redis_get|python_start|stat_4threads|start_20_at_once|idle_1)$'
```

Check:

- `cpus.txt`: one vCPU a physical core, all of one NUMA node, none on CPU 0's core; the thread affinities after the
  run match.
- The `SANITY` lines of `run.log`: every arm answers; gVisor's `uname -r` is `4.19.0-gvisor`. An arm that fails its
  sanity run is dropped (`ARMS FAILED SANITY`).
- `res/environment.json`: `work_mount` is `/dev/vdc ext4` (else a `WARN` line).
- `report.md`: `results N of N`; no `INCOMPLETE`.

## 4. The run

In the background, with a log and an exit file, so a closed terminal does not end it:

```sh
R=runs/perf/$LABEL
setsid nohup bash -c "scripts/sentry-perf/run.sh --image $W/bench.ext4 --kernel $KERNEL \
  --sentry $W/agentrun-sentry --busybox $BUSYBOX --report-dir $R --arms sentry \
  --baseline runs/perf/baseline --gvisor-bench $W/gvb/bin --call-sweep $W/call-sweep --nas-tools $NAS; \
  echo \$? > $R.exit" > "$R.log" 2>&1 < /dev/null &
```

### The baseline rules

- **Native and gVisor are a saved baseline** of another boot. A later run measures the sentry's arms and `native_now`
  (the four calibration cases `null_call`, `stat`, `open_close`, `fork_exec`, run natively in this boot).
- A changed key (kernel, image manifest, measures' version, guest size, rounds, warmup, sample period, `--append`,
  work disk, CPU model, host name, host kernel, QEMU; for gVisor its flags and the benchmark programs' digest)
  re-measures every arm. **Only the owner orders that.** Ask before any run of every arm.
- A run on a newer switcher kernel may name the baseline's kernel: `--baseline-kernel <the old bzImage>`.
- A run saves its fresh native and gVisor arms only when it finished and the host was at most 20 % busy at both
  ends (`--baseline-max-busy`). A case that failed every round in an arm keeps that failure as the arm's answer.
- `scripts/sentry-perf/baseline.py list --dir runs/perf/baseline` shows what is kept; `import` takes a finished run made
  before the store existed, with its own key.

## 5. Watching

Every 5 minutes: `grep -c '^RESULT' $R/run.log` against the `PLAN` line (cases × arms × (rounds + warmup)), and
`tail -3 $R/run.log`. A sentry-only run of the 320 cases takes about 54 minutes; the four arms of a baseline about
3 h 24 min; `native_now` about 12 s.

## 6. Reading `report.md`

1. **`native_now` first**: the two control rows (`control_cpu`, `control_mem`) must agree with the saved ones within
   3 %, else repeat the run; `native_now` off the saved native by more than 3 % is reported beside every ratio.
2. **Results** by group: arm medians, `<arm> ×` slowdowns, `gVisor ÷ sentry`, `sentry_alt ÷ sentry`. A `*` marks a
   spread above 10 %; `(1)` a median of one round.
3. **Calls by the time past native**: a call the sentry answers itself costs about one round trip (≈500 ns) past
   native whatever it is, so its ratio says nothing. A call far above that floor goes to a tracer.
4. **Geometric means by group** over the cases every arm finished, without the controls, the two direct-I/O fio cases,
   the two zero sleeps of `calls` and `native_now`. Compare means of equal `n` only.
5. **CPU time** of each arm's processes (`cpu / wall` cores) for the timed cases, **peak memory**, **idle sandboxes**
   (memory MiB, CPU µs/s, wakeups/s, threads, guest and host CPUs), **CPU and memory sampled**, **start of a sandbox**
   as its time minus native's.

### Controls when a number looks wrong

- gVisor spinning: run `gvisor_nofp` beside `gvisor`.
- A disk-bound workload: `--work-disk <dir>` on a local disk (O_DIRECT) against `ram`.
- The switcher's cost to native itself: one run with `--append aspace=off` (its own baseline key).
- An A/B of two builds stays in one boot (`--sentry-alt`), with an even number of rounds read by which arm ran first:
  16 rounds bound the arm bias at about 1 %, 48 resolve about 0.3 %. Two switcher revisions cannot share a guest.

## 7. A failed run

| Exit | Meaning | What to do |
|---|---|---|
| 1 | bad input or a held CPU | read the message; another run holds the cores |
| 2 | usage | |
| 3 | the guest never booted (six attempts, each from fresh disks) | `run.attempt-*.log`; the kernel, the initramfs |
| 4 | the bench did not finish: partial results, no baseline save | `run.log`'s last lines, `GUEST_FAILED` |
| 5 | the vCPUs could not be pinned | QEMU's thread names, `taskset` |
| 6 | a kernel fault on the guest's console | the `KERNEL_FAULT` lines in `run.log`; nothing of this run counts |

A case's failure is in `report.md` ("Failed runs") with its status and the first lines of its output in `run.log`
(`FAILOUT`). `cgroup-busy` is a process that outlived the cgroup's kill: the next case is not trusted either.

## 8. Judging

- Controls within 3 %; spreads under 10 % for a claimed difference; a rate's p99 and maximum beside it.
- The host's load at start and end (`host-start.txt`, `host-end.txt`) and its sampled CPU (`host-cpu.tsv`).
- No absolute comparison across runs or hosts. Direct-I/O rows compare the sentry with native only (gVisor goes
  through its page cache).
- Means of equal `n`; the CPU of timed cases beside their time; a start as minus native; idle wakeups per instance.

## 9. Recording

In the change's issue: the commit, the sentry's SHA-256 (`inputs.txt`), the kernel's recipe digest and command line
(`qemu-cmdline.txt`), the image manifest, gVisor's version and flags, the host's CPUs and load, and `report.md`,
`inputs.txt`, `host.txt`, `cpus.txt`, `qemu-cmdline.txt`, `res/environment.json`.

## Traps that already cost a run

- **bash execs a lone command**: `bash -c 'cmd'` replaces itself, so a case measuring "a shell" measures the command.
- **lmbench's `hello`**: `lat_proc exec` needs `/var/tmp/lmbench/hello`; without it the row measures a fork and a
  failed exec. The image makes it.
- **perf's wrapper**: Ubuntu's `/usr/bin/perf` refuses a kernel without its package; the image links the real one.
- **io_uring**: the sentry refuses it (ENOSYS); a tool that falls back measures its fallback.
- **IPv6 proxies**: Node 18 tries only the first address of a name; an IPv6-only proxy hangs npm until address-family
  autoselection is on. A docker layer cache hides such a hang.
- **`runsc do`** makes its own overlay and network namespace: the bench runs `runsc run` with its own bundle.
- **`AI_ADDRCONFIG`** with no global address finds no IPv4 name; the guest gives `lo` a /32.
- fio's `invalidate=1` and `filestat` change what a file case measures; keep the cases' flags.
- `perf bench` pins its own CPUs; keep its `-c`/`--cpu` out of a case.
- A container probe (docker, podman) beside a run moves its numbers.
- **Initramfs hangs** and **MSI-X disks**: a boot that hangs is retried from fresh disks; a disk with too few vectors
  stalls I/O (`num-queues`).
- **Arm order**: the order rotates and reverses by round; read an A/B by which arm ran first.
- **Pipes hide failures**: a case's command checks every stage (`set -o pipefail` or `PIPESTATUS`).
- **Samples of setups**: the sampler opens its window at the measured command, not at the setup.
- **`--gvisor-flags` replaces the whole set**: give every flag, not the one to change.
