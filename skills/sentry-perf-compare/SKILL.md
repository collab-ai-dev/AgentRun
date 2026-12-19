---
name: sentry-perf-compare
description: Measure the sentry against native and gVisor with scripts/sentry-perf/ (one QEMU microvm, pinned vCPUs, 320 cases in 12 groups) and read, judge and record the report. Use for a performance number of a sentry change, an A/B of two sentry builds, a new baseline that the owner ordered, or a question about the cost of a call, a server, a start or an idle sandbox.
argument-hint: "[label=NAME] [commit=REF] [only=REGEX] [rounds=N] [baseline=DIR|none] [nas-tools=DIR]"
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
| `label` | the report directory's name under `$P/runs/` | `<date>-<short commit>`: `$(date +%Y%m%d)-$(git rev-parse --short "$COMMIT")` |
| `commit` | the tree the sentry is built from | `HEAD` |
| `only` | `--only REGEX` over case names and groups | every case |
| `rounds`, `warmup` | `--rounds`, `--warmup` (both part of the baseline key) | 3, 1 |
| `append` | `--append` (part of the baseline key) | none |
| `sentry-alt` | a second sentry build, arm `sentry_alt` (add it to `--arms`) | none |
| `sample-ms` | `--sample-ms` | 200 |
| `work-disk` | `--work-disk ram` or a directory on a local disk (O_DIRECT) | `ram` |
| `baseline` | the kept store of native and gVisor; `none` runs every arm in the guest | the host's kept store, `$P/baseline` |
| `baseline-kernel` | the kernel whose baseline this run reuses | none |
| `gvisor-bench` | `--gvisor-bench`, gVisor's benchmark programs (group `gvisor`) | yes: `$P/gvb/bin` |
| `call-sweep` | `--call-sweep`, the sweep of calls (group `calls`) | yes: `$P/call-sweep` |
| `nas-tools` | `--nas-tools DIR`, a static rclone and fusermount3 (group `nas`) | none: the 16 nas cases are out of the plan |
| `rebuild-image` | build the image even when one exists | no |

The documented run passes no `--arms`: the arms are the default `native,sentry,gvisor`, with `--baseline`. Extra arms
(`gvisor_nofp`, `sentry_alt`, `sentry_ibpb`, `sentry_nolocks`) are controls, named with `--arms` beside the three.

## 1. The host

```sh
P=/srv/sentry-perf   # this skill's work directory: the image, the builds, the kept store, the runs
```

- Linux x86_64 with `/dev/kvm`, `qemu-system-x86_64` (microvm with `pcie=`), `docker`, `debugfs`, `taskset`, `flock`,
  `cpio`, `python3`; a static busybox; a switcher kernel (6.18, `CONFIG_ASPACE_SWITCHER=y`).
- Room: the work file is 32 GiB in `/dev/shm` (`--work-disk ram`) and the guest's 8 GiB are preallocated. Check
  `df -h /dev/shm` and `free -g` first.
- **Quiet host.** Every number of this run is a latency or a rate, so run it on a quiet host: no guest of another run,
  no build and no benchmark beside it (`cat /proc/loadavg`, `pgrep -a qemu-system`). A run saves its native and gVisor
  arms only when the host is at most 20 % busy at its start and its end; a run beside another heavy job measures that
  job. The CPU pick avoids cores another run holds (`/run/lock/sentry-perf-cpu-N.lock`) and CPU 0's core.

## 2. The inputs

**The image** (once per change of the tools, about 15 minutes, needs the proxy):

```sh
scripts/sentry-perf/build-image.sh --out "$P/bench.ext4" --work-dir "$P/image-work"
```

It verifies gVisor's archive by its pinned SHA-512 (release 20261109) and writes `bench.ext4.manifest`, which is the
image's identity in the baseline key: a new image re-measures native and gVisor.

**gVisor's benchmark programs** (group `gvisor`, 46 cases), at the commit of `cases.toml`:

```sh
scripts/sentry-perf/build-gvisor-bench.sh --gvisor ~/src/gvisor --work-dir "$P/gvb" --jobs 16
# built 26 benchmark binaries in $P/gvb/bin
```

Fewer than 26 means a failed target: read `make.log` before using the directory. The programs' digest is part of
gVisor's baseline key.

**The sweep of calls** (group `calls`, 139 cases): `cc -O2 -static -o "$P/call-sweep" scripts/sentry-perf/call_sweep.c`.
`call-sweep version` prints 2, and the run puts the marker `/opt/bench/call-sweep/v2` beside the program, which every
calls case `needs`. The run refuses a build whose `list` is not the `call_` cases of `cases.toml` in order. A new case
or a changed call raises `VERSION` in the source and every calls case's `needs` marker (the design's copy first), so
the kept baselines of the old calls never answer the new ones.

**The sentry** of a committed tree, in a tree and a target directory of its own, never the working tree another agent
writes:

```sh
git archive "$COMMIT" | tar -x -C "$P/src"
cd "$P/src" && CARGO_TARGET_DIR="$P/target" CC_x86_64_unknown_linux_musl=musl-gcc \
  taskset -c "$BUILD_CPUS" cargo build --locked --profile release-sentry -p agentrun-sentry \
  --target x86_64-unknown-linux-musl
objcopy --strip-debug "$P/target/x86_64-unknown-linux-musl/release-sentry/agentrun-sentry" "$P/agentrun-sentry"
```

Build away from the CPUs of a running comparison (`taskset`). Never measure a build with `report-refused-calls` or
`lock-order`: both cost time on every call.

## 3. The smoke pass

One round, no warmup, nine cases that cover every kind, every arm in the guest:

```sh
scripts/sentry-perf/run.sh --image "$P/bench.ext4" --kernel "$KERNEL" --sentry "$P/agentrun-sentry" \
  --busybox "$BUSYBOX" --report-dir "$P/runs/$LABEL-smoke" --rounds 1 --warmup 0 \
  --only '^(null_call|fork_exec|fio_randread_4k|fio_write_4k_fdatasync|redis_get|python_start|stat_4threads|start_20_at_once|idle_1)$'
```

Check:

- `cpus.txt`: its first line names the picked host CPUs and their idle hyperthreads; one vCPU a physical core, all of
  one NUMA node, none on CPU 0's core; the thread affinities after the run match.
- The `SANITY` lines of `run.log`: every arm answers; gVisor's `uname -r` is `4.19.0-gvisor`. An arm that fails its
  sanity run, or cannot even start its probe, is dropped (`ARMS FAILED SANITY`).
- `res/environment.json`: `work_mount` starts with `/dev/vdc ext4` and holds its mount options (else a `WARN` line).
- `report.md`: `results N of N`; no `INCOMPLETE`.

## 4. The run

In the background, with a log and an exit file, so a closed terminal does not end it:

```sh
R=$P/runs/$LABEL
setsid nohup bash -c "scripts/sentry-perf/run.sh --image $P/bench.ext4 --kernel $KERNEL \
  --sentry $P/agentrun-sentry --busybox $BUSYBOX --report-dir $R \
  --baseline $P/baseline --gvisor-bench $P/gvb/bin --call-sweep $P/call-sweep; \
  echo \$? > $R.exit" > "$R.log" 2>&1 < /dev/null &
```

With `nas-tools=DIR` add `--nas-tools DIR`. With `baseline=none` leave `--baseline` out: every arm runs in the guest and
nothing is kept (only the owner orders such a run; see below).

### The baseline rules

- **Native and gVisor are a saved baseline** of another boot. `baseline.py plan` lists, for native and gVisor, every
  case the store holds whole for the run's key (or keeps as failed under the same case digest). The guest skips those,
  runs the sentry for every case, runs native and gVisor only for the cases the store lacks (saved at the end), and runs
  the four calibration cases (`null_call`, `stat`, `open_close`, `fork_exec`) natively as the arm `native_now`.
  `baseline.py take` then brings the kept native and gVisor rows into the report.
- **Never `--arms sentry` with a baseline**: `plan` considers only the baseline arms named in `--arms`, so it lists
  nothing, the guest runs no `native_now`, and the report has no gVisor column and no ratio but for four cases.
- A changed key (kernel, image manifest, measures' version, guest size, rounds, warmup, sample period, `--append`,
  work disk as given with its size and cache mode, CPU model, host name, host kernel, QEMU; for gVisor its flags and
  the benchmark programs' digest) re-measures every arm. **Only the owner orders that.** Ask before any run of every
  arm.
- A changed case (any field but `calibration`, `geomean`, `more` and `client_timeouts`) has a new digest: native and
  gVisor measure it again in the next run, alone. The rows a run saves carry the digests of the run's own copy of the
  cases (`init/bench/cases.toml`), so a run made before a case changed never answers the changed case.
- A run on a newer switcher kernel may name the baseline's kernel: `--baseline-kernel <the old bzImage>`.
- A run saves its fresh native and gVisor arms only when it finished and the host was at most 20 % busy at both ends
  (`--baseline-max-busy`). A failed save ends `run.sh` with the save's status after `report.md` is written.
- **A kept failure**: a case that ran every round in a baseline arm and failed is kept under `failed` in that arm's
  `.meta.json` and is not measured again; the report says "failed in the baseline, not measured again". Delete the
  entry to measure it again.
- **`gvisor_nofp` and the group oversubscribe**: the store holds the group oversubscribe for `gvisor` alone; no row of
  `gvisor_nofp` is needed there.
- `scripts/sentry-perf/baseline.py list --dir $P/baseline` shows what is kept; `import` takes a finished run made before
  the store existed, with its own key (run it on the run's host).

## 5. Watching

Every 5 minutes: `grep -c '^RESULT' $R/run.log` against the `PLAN` line (cases × arms × (rounds + warmup)), and
`tail -3 $R/run.log`. A sentry-only run of the 320 cases takes about 54 minutes; the four arms of a baseline about
3 h 24 min; `native_now` about 12 s.

## 6. Reading `report.md`

1. **The controls first.** The two control rows, `control_memory_bandwidth` (`bw_mem -N 3 64m rd`, MB/s, higher
   better) and `control_cpu` (`sysbench cpu --threads=4 --time=10`, events/s, higher better), must each be within 3 % of
   native in every arm: each other arm's `×` column of both rows lies between 0.97 and 1.03. With a baseline, native
   comes from the store. If either row is off by more than 3 % in any arm, the host or the guest disturbed the run:
   **discard the whole run** and run it again, not only the arm that is off. Both rows have `geomean = false`.
2. **`native_now`** (a rule of its own): the column `native_now ×` is this boot's native against the kept native for
   the four calibration cases, 1.00 where the boots agree. Off by more than 3 %: every ratio against the baseline is off
   by as much. Report the column beside the ratios, and ask the owner before a run of every arm (`baseline=none`).
3. **Results** by group: arm medians, `<arm> ×` slowdowns, `gVisor ÷ sentry`, `sentry_alt ÷ sentry`. A case that never
   succeeded keeps its row (`-` cells), and an arm that never succeeded its column.
4. **Noise.** A `*` marks a spread above 10 % over the measured rounds and `(1)` a cell of one round: report such a row
   as noisy, or rerun its group with `--only '^<group>$'`. A failure in every arm is the case's: fix `cases.toml` (the
   design's copy first) and rerun the case alone with `--only '^<case>$'`.
5. **Calls by the time past native**: a call the sentry answers itself costs about one round trip (≈500 ns) past
   native whatever it is, so its ratio says nothing. A call far above that floor goes to a tracer.
6. **Geometric means by group** over the cases every arm finished, without the controls, the two direct-I/O fio cases,
   the two zero sleeps of `calls` and `native_now`. Compare means of equal `n` only.
7. **CPU time** of each arm's processes for the timed cases (CPU ms, and in parentheses the median of each round's
   CPU over its wall time; a start row has none), **peak memory** of the timed cases, **idle sandboxes** (memory MiB an
   instance, CPU µs/s, wakeups/s and threads an instance, guest CPUs, and QEMU's host CPUs over the idle window), **CPU
   and memory sampled**, **start of a sandbox** as its time minus native's, and **failed runs** (each measured round that
   is not ok: its out file or its error, after `server died;` and the client's error lines).

### Known failures

- A failure in gVisor only is gVisor's: record it, never work around it in the case. `tcp_bandwidth` (lmbench `bw_tcp`)
  exits 0 with no output in gVisor: gVisor's hostinet returns a short write on a blocking TCP socket and the `bw_tcp`
  server stops at the first one. The kept baseline holds it as gVisor's failure.
- `context_switch` (`lat_ctx`) gives no output in the slow arms: `gvisor_nofp`, `sentry_ibpb`, and a guest with
  `spectre_v2_user=on`.
- A kept failure reads "failed in the baseline, not measured again" (above).
- A failure in the sentry only: rerun the case alone with a sentry built with `--features report-refused-calls`, which
  names the calls the sentry refused (never measure that build).

### Controls when a number looks wrong

- gVisor spinning: run `gvisor_nofp` beside `gvisor` (`--arms native,sentry,gvisor,gvisor_nofp`). It adds
  `--systrap-disable-fast-path` to the flags in use, `--gvisor-flags` included.
- The agent's own launch: `sentry_nolocks` (`--arms native,sentry,gvisor,sentry_nolocks`) runs the same sentry with
  `--no-guest-record-locks`, as the agent launches it; `sentry` keeps the guest record locks, as the OCI runtime and
  every gate do. A lock-heavy case (`sqlite_transactions`) must be at or below 1.03 against the reference in both
  arms; report the guest `fcntl` calls a transaction costs (a perf trace of the sentry arm).
- A disk-bound workload: `--work-disk <dir>` on a local disk (O_DIRECT) against `ram`.
- The switcher's cost to native itself: one run with `--append aspace=off` (its own baseline key).
- An A/B of two builds stays in one guest (`--sentry-alt`, with `sentry_alt` among the arms); read it with an even
  count of rounds, by the parts of its rounds that each arm ran first in: the arm that runs first differs by 1 to
  2 %; 16 rounds, eight in each order, bound that bias at about 1 %, and 48 resolve about 0.3 % (measured A/A runs of
  one binary). Two switcher revisions cannot share a guest.

## 7. A failed run

| Exit | Meaning | What to do |
|---|---|---|
| 0 | done; with a baseline, the save ran | `report: …` is the last line |
| 1 | bad input or a held CPU; or, after `report.md` was written and with no closing `report:` line, a failed baseline save | read the message; another run holds the cores; a save's error is in `host-end.txt` and nothing new is kept |
| 2 | usage | |
| 3 | the guest never booted (six attempts, each from fresh disks) | `run.log`: it holds the console of the last attempt (each attempt truncates it); the kernel, the initramfs |
| 4 | the bench did not finish: partial results, no baseline save | `run.log`'s last lines, `bench exit <rc>`, `GUEST_FAILED` |
| 5 | the vCPUs could not be pinned | QEMU's thread names, `taskset` |
| 6 | a kernel fault on the guest's console | the fault lines `run.sh` printed and `run.log`; nothing of this run counts |

A case's failure is in `report.md` ("Failed runs") with its status, and the last lines of its output in `run.log`
(`FAILOUT <case> <arm> | <line>`). `cgroup-busy` is a process that outlived the cgroup's kill (`WARN cgroup still busy`):
only that run is marked, and the next case is not trusted either.

## 8. Judging

**A change of the sentry against the reference** (the base branch's sentry):

- All three arms (native, sentry, gvisor), seven rounds per run, two runs on different host CPU windows, the reference
  in the same guest: `--arms native,sentry,gvisor,sentry_alt --rounds 7 --sentry <reference> --sentry-alt <the build
  under test>`, without `--baseline` (every arm in the guest), the second run's `--cpus` on other physical cores than
  the first's.
- The ratio is the build under test over the reference, the column `sentry_alt ÷ sentry`; above 1 is slower. The floor
  (the same binary in both arms) reads about 1.003, and one run resolves about ±1 point a case.
- A spread above 10 % or a median of one round proves nothing: measure again. Both control rows must be within 3 % of
  native in every arm, or the run is void.
- Compare numbers only from the same host, guest kernel and image.
- For any case above its target, attach the instruction, cycle and locked-instruction difference per call that explains
  it, from a perf trace (a run of 2N turns less a run of N, over N).

| Case | Target against the reference | Earlier read | What it watches |
|---|---|---|---|
| Every single-call case of the sweep (`calls`) | Not above 1.03 by both time and cycles (the two zero sleeps excepted) | Met but for the zero sleeps (issue 0212) | Any new cost on a served call |
| One served null call | User instructions within +3 % | +1.73 %, then 14.9 fewer (issue 0204) | The memcpy dispatch order; the fast path's count of the call |
| `null_call`, `null_call_4proc` | At or below 1.005 | 0.997 and 1.005 (issue 0216) | The memcpy dispatch order; cache-line alignment |
| `pipe_latency_4proc` | At or below 1.01 | 0.986 and 0.987 (issue 0214) | A readv of several ranges on a blocking pipe; the wait path |
| `unix_latency` | At or below 1.01 | 0.998 and 1.007 (issue 0215) | The look for an error after a blocking socket write waited |
| `gv_futex_roundtrip` | Level (about 1.00) | 0.996 over five runs (issue 0213) | A futex waiter's look of 5 µs |
| `futex_1thread` | At or below 1.005 | 1.014 and 1.009, not met (issue 0218, open) | A futex waiter's look of 5 µs |
| `messaging_threads` | No worse than the earlier read | 0.984 and 1.002 (issue 0214) | The futex shards' padding |
| `call_fstat_file` | Not above 1.03; no exits per call in steady state | — | An fstat that no longer counts toward the switcher's file slot |
| A multi-range readv of a blocking pipe | Exits per call equal to a single-range read | — | The readv of several ranges, carried |
| `sqlite_transactions` | At or below 1.03, with and without `--no-guest-record-locks`; report the guest fcntl calls per transaction | — | The guest record-lock mirror |

Beside those rules:

- The host's load at start and end (`host-start.txt`, `host-end.txt`: date, load, QEMU processes, available memory,
  busy share) and its sampled CPU (`host-cpu.tsv`).
- No absolute comparison across runs or hosts. Direct-I/O rows compare the sentry with native only (gVisor goes
  through its page cache).
- Means of equal `n`; the CPU of timed cases beside their time; a start as minus native; idle wakeups per instance; a
  rate's p99 and maximum beside it.

## 9. Recording

In the change's issue: the commit, the sentry's SHA-256 (`inputs.txt`), the kernel's recipe digest and command line
(`qemu-cmdline.txt`), the image manifest, gVisor's version and flags, the host's CPUs and load, and `report.md`,
`inputs.txt`, `host.txt`, `cpus.txt`, `host-start.txt`, `host-end.txt`, `qemu-cmdline.txt`, `res/environment.json`.

## Traps that already cost a run

- **bash execs a lone command**: `bash -c 'cmd'` replaces itself, so a case measuring "a shell" measures the command.
- **lmbench's `hello`**: `lat_proc exec` needs `/var/tmp/lmbench/hello`; without it the row measures a fork and a
  failed exec. The image makes it.
- **perf's wrapper**: Ubuntu's `/usr/bin/perf` refuses a kernel without its package; the image links the real one and
  runs it once at build time.
- **io_uring**: the sentry refuses it (ENOSYS); a tool that falls back measures its fallback.
- **IPv6 proxies**: Node 18 tries only the first address of a name; an IPv6-only proxy hangs npm until address-family
  autoselection is on. A docker layer cache hides such a hang.
- **`runsc do`** makes its own overlay and network namespace: the bench runs `runsc run` with its own bundle.
- **`AI_ADDRCONFIG`** with no global address finds no IPv4 name; the guest gives `lo` a /32.
- fio's `invalidate=1` and `filestat` change what a file case measures; keep the cases' flags.
- `perf bench` pins its own CPUs; keep its `-c`/`--cpu` out of a case.
- A container probe (docker, podman) beside a run moves its numbers.
- **Initramfs hangs** and **MSI-X disks**: a boot that hangs is retried from fresh disks; a disk with too few vectors
  stalls I/O (`num-queues` follows `--smp`).
- **A full host file system**: every drive reports write errors to the guest (`werror=report`), so a full `/dev/shm`
  fails cases instead of pausing the guest until `--hours`.
- **Arm order**: the order rotates and reverses by round; read an A/B by which arm ran first.
- **Pipes hide failures**: a case's command checks every stage (`set -o pipefail` or `PIPESTATUS`).
- **Samples of setups**: the sampler opens its window at the measured command, not at the setup.
- **`--gvisor-flags` replaces the whole set**: give every flag, not the one to change.

## Kit notes: forms kept on purpose

These forms differ from the kit of the earlier validated runs; each is stricter or more robust and changes no
measured value, unless the note says so.

| Part | Kept form | Why |
|---|---|---|
| `call_sweep.c` | `buf` is page-aligned: `madvise_normal` measures a real madvise of a whole page (the earlier kit measured its EINVAL path), `mprotect_toggle` toggles buf's second page and `mincore_page` asks about its first; version 2 and the calls cases' marker `v2`; the case is looked up first, and a non-numeric or non-positive count of turns exits 2 | The real call; the new version keeps kept results of the old calls from answering |
| `run.sh` | A kernel fault line on the console (`Kernel panic`, `Oops:`, `BUG:`, `WARNING: CPU:`, `general protection fault`, `KASAN:`, `Call Trace:`) exits 6 with no save | Stricter: a kernel WARN that earlier runs tolerated now voids a run |
| `run.sh` | Each boot attempt makes a fresh root copy, results disk and work file | A half-booted attempt leaves no state for the next |
| `run.sh` | Checks numeric options, host tools, `sentry_alt` against `--sentry-alt`, and the sweep's list against `--cases`; these exit 1 | Earlier refusal |
| `guest_bench.py` | Native steps (setup, cleanup, ready) run with `set -o pipefail`, output interleaved; a timeout gives 124 (`setup-failed`) | Stricter: a failing left side of a pipe fails the setup (the three overlay setups with `find \| xargs cat`) |
| `guest_bench.py` | `WARN` when `/work` is not `/dev/vdc ext4` | A log line |
| `nas.sh` | `stop` adds `fusermount3 -u` before the lazy unmount, and SIGKILL after the 5 s wait | No server outlives its case |
| `build-image.sh` | The manifest names every installed package, the fixtures' digests and the wheels; `--gvisor-url`; `runsc` found anywhere in the archive and linked to `/opt/gvisor/runsc` | A stricter identity (a rebuilt image gets a new key either way); the same runsc |
| `build-gvisor-bench.sh` | Chowns the tree to the caller; exits 1 when no program was built | Cleanup; earlier refusal |
| `baseline.py` | `take` takes only whole sets, and calibration rows only for cases native did not run in this boot; `import` takes the host's facts and the baseline kernel from the run's record and writes `baseline-key.json` into the report | No partial set answers a case; an import names the run's own host |
| `report.py` | The per-call table as a section of its own (names without `call_`, one decimal, the gVisor column always), one geometric-mean row per group and run, a `native_now ×` table, one sampled table, its number format | Display only |
