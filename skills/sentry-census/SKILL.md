---
name: sentry-census
description: Run the sentry's census (97 workloads, each natively and then in the confined sentry, in one QEMU guest) with scripts/sentry-census/run.sh and hold it to its gate, compare.py. Use for the census parts of the final regression, a census of one workload or a few, the soak of a changed workload, a seed of the fuzz to replay, or a census regression to explain.
argument-hint: "[label=NAME] [workloads=\"NAME...\"] [modes=native,sentry] [rounds=N] [proxy=URL] [fuzz-seconds=N]"
---

# The sentry's census

The census, its verdicts and the steady-usage check are designed in `docs/sentry/gates.md` ("The census"); the
workloads are listed in `docs/sentry/census/workloads.tsv`, their lines in `docs/sentry/census-probes.md` and its
family pages, and the allowed differences in `docs/sentry/census/known-differences.tsv` (copied to
`scripts/sentry-census/known-differences.tsv`). **Where this skill and the design differ, the design wins**: change the
design first, then the scripts and this skill.

A census run is a functional result only: it yields no latency, memory or throughput number. Numbers come from
`skills/sentry-perf-compare`. The regression's parts `census`, `census-fuzz`, `census-one-user` and `census-soak` run
through `skills/sentry-regression`, which calls this runner with the flags below.

Arguments (each optional):

| Argument | Meaning | Default |
|---|---|---|
| `label` | the report directory's name under `runs/census/` | `<YYYYmmdd-HHMM>-<10-hex commit>` |
| `workloads` | `--workloads "NAME..."`, in order | every `w/*.sh` by name, `fuzz` last |
| `modes` | `--modes` | `native,sentry` |
| `rounds` | `--rounds` | 1 |
| `proxy` | `--proxy URL` (and `--no-proxy HOSTS`) for the eight workloads that reach the internet | none |
| `fuzz-seconds` | `--fuzz-seconds` | 120 (the regression gives 600) |
| `rebuild-image` | build a new image | no |

## 1. The host

```sh
scripts/sentry-test-host.sh --kernel "$KERNEL" --sentry "$SENTRY" --fuzzer "$FUZZER" --busybox "$BUSYBOX" \
  --census-image "$CENSUS" --smoke
```

Add `--build` before a build. The smoke boot fails in seconds a sentry of another switcher revision than the kernel's.
The guest takes 4 vCPUs and 8 GiB (`--cpus`, `--memory-mib`), not pinned and not preallocated.

## 2. The image

Build a new one only when a workload needs a tool the image lacks (such a change builds the image in the same commit),
always into a new directory: the census image is also the root of gVisor's syscall tests, so never replace one in place.

```sh
scripts/sentry-census/build-image.sh --work-dir "$W/census-$(date -u +%Y%m%d)"
# built .../census.ext4: N packages, manifest .../census.manifest
```

The manifest records every package and global npm module (pnpm, Claude Code and Codex are not pinned); a run cites it.

## 3. The builds

```sh
CARGO_TARGET_DIR="$W/target" CC_x86_64_unknown_linux_musl=musl-gcc cargo build --locked --profile release-sentry \
  -p agentrun-sentry -p agentrun-sentry-fuzz -p agentrun-sentry-oci --target x86_64-unknown-linux-musl
for b in agentrun-sentry agentrun-sentry-fuzz agentrun-sentry-oci; do
  objcopy --strip-debug "$W/target/x86_64-unknown-linux-musl/release-sentry/$b" "$W/$b"
done
```

Run the stripped copies; keep the full files for `scripts/sentry-symbolize.sh`, which reads a sentry's backtrace.

## 4. The kernel

The guest kernel carries the switcher (`CONFIG_ASPACE_SWITCHER=y`) of the same revision as the sentry. Its command
line is fixed by the runner: `console=ttyS0 rdinit=/init aspace=on ia32_emulation=off panic=1 oops=panic loglevel=5`,
so an oops ends the guest and reaches the log.

## 5. The run

In the background, with a log and an exit file:

```sh
R=runs/census/$LABEL
setsid nohup bash -c "scripts/sentry-census/run.sh --image $CENSUS --kernel $KERNEL --sentry $W/agentrun-sentry \
  --busybox $BUSYBOX --report-dir $R --fuzzer $W/agentrun-sentry-fuzz --oci $W/agentrun-sentry-oci \
  --fuzz-seconds 600 --nas-tools $NAS ${PROXY:+--proxy $PROXY}; echo \$? > $R.exit" > "$R.log" 2>&1 < /dev/null &
```

- The whole census takes up to `((900 × modes × workloads) + fuzz seconds) × rounds + 600` seconds as its limit;
  most workloads end in seconds.
- `--one-user`: the census of a tenant with no root. `--tenant-user 1000:1000` replaces `--uid --gid`, the 26 root
  workloads print `=== SKIP`, and each sentry run's identity lands in `res/out/<w>.sentry.<n>.identity`.
- `--nas-tools DIR` gives `rclone` and `fusermount3` to `nas-probe` and `nas-rw`; without it both print
  `no NAS server in this guest` in both modes.
- `--extra DIR` adds `DIR/*.sh`, each replacing a workload of the same name: a probe of one question starts there.
- A fuzz seed to replay: `--workloads fuzz --modes sentry --fuzz-seed N` (or an `--extra` copy of `fuzz.sh` with the
  seed written in). The first output line names the seed: `fuzz: seed N`.

## 6. Watching

`grep '^=== RESULT' $R/run.log | tail`; a failed run prints its first 30 and last 10 lines after its `RESULT`.
`=== AGAIN <name>` is the one round more of a network workload whose run failed in the last round.

| Exit | Meaning |
|---|---|
| 0 | the guest finished; judge with compare.py |
| 2 | usage, a missing input, or `--nas-tools` without its two tools |
| 3 | the guest never booted (six attempts, each from a fresh overlay and results disk) |
| 4 | the guest did not finish (no `GUEST_DONE`): read the end of `run.log` |
| 6 | the guest's kernel reported a fault (`Kernel panic`, `Oops:`, `BUG:`, `WARNING: CPU:`, a call trace, an OOM kill): nothing of the run counts; never retried |

## 7. Judging

```sh
python3 scripts/sentry-census/compare.py "$R/res" scripts/sentry-census/known-differences.tsv
```

One line per workload (verdict, then `<m><round>:<status> <seconds>s` cells), indented notes, then
`workloads N, regressions M`. Exit 1 on any `REGRESSION`.

- **REGRESSION**: native passed (or has no run) and the sentry never did; a native-only workload failed; a
  sentry-only workload failed; an output line differs that no known difference excuses; steady use grew. Each one
  blocks the change. Read the diff lines under it, then `res/out/<w>.sentry.<n>.out`.
- **flaky**: the sentry passed in some rounds only. It does not fail the gate but is named in the record; run that
  workload again with `--rounds 10` before calling it noise.
- **native-fail**: neither mode ever passed: no answer about the sentry. A network workload's `native-fail` is rerun
  with more rounds or a proxy; any other means the image or the workload is broken.
- **The native output of round N differs**: the workload's own output moves on Linux. A new or changed output
  workload runs 30 rounds (`--rounds 30 --workloads NAME`, the regression's `census-soak`) before it lands.
- **A sentry death**: `grep -l 'agentrun-sentry:' $R/res/out/*.sentry.*` finds the runs where the sentry itself
  reported; symbolize its backtrace with the unstripped build.
- **Steady usage** (`soak-probe`): the notes name the counter that grew; `res/out/<w>.<m>.<n>.usage` holds the
  samples (`mark processes fds threads rss_kib avail_kib held_kib`).
- **Remote files**: `res/out/<w>.<m>.<n>.observe` holds the exit counts and the raw results of waiting calls; the gate
  never reads it.

A known difference is added only with its reason, in the design's copy first; compare.py refuses a line without one.

### Statuses

| Status | Meaning |
|---|---|
| 124, 137 | the workload's time limit (`timeout -k 10 900`) |
| 77 | a call refused by a build with `report-refused-calls` |
| 97 | a one-user sentry whose identity was not the tenant's user with no capability |
| 159 | 128 + `SIGSYS`: the sentry killed by its own filter |

A hang is diagnosed from the console and the sentry's log (`--log-fd`), and with a build that traces its calls where
the tree carries such a feature.

## 8. Recording

In the change's issue: the commit, the kernel's digest (`$R/digests`), the image's manifest, the label, the verdict line
of every workload that is not `pass`, and the fuzz's line `fuzz: finished ...` with its call count.

## Traps

- A server in a workload must be the shell's own job, never a job of a shell function: the trap's `kill %1` ends only
  the job (Gitea once outlived its native run and kept its port).
- The image's devpts uses the kernel's defaults (not `gid=5,mode=0620`), the kernel has no PSI, there is no iputils
  `ping`, and `bwrap` is only Codex's copy below the global npm modules.
- compare.py reads a workload's modes from `w/` beside it, else from the run's staged `init/sentry/w/`: an `--extra`
  native-only workload is judged as one. The regression judges `agent-drills` from its own output, never through
  compare.py.
- The sampler matches processes by their first `cmdline` argument (`/sentry/agentrun-sentry`) and forks nothing, so it
  does not perturb the counts it reads.
- A run overwrites its report directory's `init/`, overlay and results: give each run its own directory.
