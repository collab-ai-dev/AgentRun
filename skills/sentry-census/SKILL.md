---
name: sentry-census
description: Run the sentry's census (97 workloads, each natively and then in the confined sentry, in one QEMU guest) with scripts/sentry-census/run.sh and hold it to its gate, compare.py. Use for the census parts of the final regression, a census of one workload or a few, the soak of a changed workload, a seed of the fuzz to replay, or a census regression to explain.
argument-hint: "[label=NAME] [workloads=\"NAME...\"] [modes=native,sentry] [rounds=N] [proxy=yes] [fuzz-seconds=N]"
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

**A result** is a run where `run.sh` exited 0 (its `run.log` holds `GUEST_DONE`), `res/results.tsv` has a line for each
workload in each of its modes, and the gate (step 7) ran on it. Anything less is no result, whatever it printed.

Arguments (each optional):

| Argument | Meaning | Default |
|---|---|---|
| `label` | the report directory's name under `$C/runs/` | `<date>-<short commit>`: `$(date +%Y%m%d)-$(git rev-parse --short HEAD)` |
| `workloads` | `--workloads "NAME..."`, in order | every `w/*.sh` in the order `ls` prints them (`.sh` kept, the caller's locale), `fuzz` last |
| `modes` | `--modes`, in the order they run | `native,sentry` |
| `rounds` | `--rounds` | 1 |
| `proxy` | `yes`: the host's proxy for the eight workloads that reach the internet, `--proxy "${https_proxy:-$http_proxy}" --no-proxy registry.npmjs.org` | no |
| `fuzz-seconds` | `--fuzz-seconds` | 120 (the regression gives 600) |
| `rebuild-image` | build a new image | no |

## 1. The host

```sh
C=/srv/sentry-census   # this skill's work directory: the images, the builds, the runs
scripts/sentry-test-host.sh --kernel "$KERNEL" --sentry "$SENTRY" --fuzzer "$FUZZER" --busybox "$BUSYBOX" \
  --census-image "$CENSUS" --smoke
```

Add `--build` before a build. The smoke boot fails in seconds a sentry of another switcher revision than the kernel's.
The guest takes 4 vCPUs and 8 GiB (`--cpus`, `--memory-mib`), not pinned and not preallocated.

## 2. The image

Build a new one only when a workload needs a tool the image lacks (such a change builds the image in the same commit),
always into a new directory: the census image is also the root of gVisor's syscall tests, so never replace one in place.

```sh
scripts/sentry-census/build-image.sh --work-dir "$C/census-$(date -u +%Y%m%d)"
# built .../census.ext4: N packages, manifest .../census.manifest
```

The manifest records every installed package and global npm module (pnpm, Claude Code and Codex are not pinned); a run
cites it. The script refuses a directory that already holds a `census.ext4` (exit 2), and passes the host's
`http_proxy`, `https_proxy` and `no_proxy` to the build.

## 3. The builds

```sh
CARGO_TARGET_DIR="$C/target" CC_x86_64_unknown_linux_musl=musl-gcc cargo build --locked --profile release-sentry \
  -p agentrun-sentry -p agentrun-sentry-fuzz -p agentrun-sentry-oci --target x86_64-unknown-linux-musl
for b in agentrun-sentry agentrun-sentry-fuzz agentrun-sentry-oci; do
  objcopy --strip-debug "$C/target/x86_64-unknown-linux-musl/release-sentry/$b" "$C/$b"
done
```

Run the stripped copies; keep the full files for `scripts/sentry-symbolize.sh`, which reads a sentry's backtrace.

## 4. The kernel

The guest kernel carries the switcher (`CONFIG_ASPACE_SWITCHER=y`) of the same revision as the sentry. Its command
line is fixed by the runner: `console=ttyS0 rdinit=/init aspace=on ia32_emulation=off panic=1 oops=panic loglevel=5`,
so an oops ends the guest and reaches the log.

## 5. The run

First check that no guest of a run with the same label runs (`pgrep -af "qemu-system-x86_64.*$C/runs/$LABEL/"` prints
nothing): two runs in one report directory overwrite each other. Then, in the background, with a log:

```sh
LABEL=${LABEL:-$(date +%Y%m%d)-$(git rev-parse --short HEAD)}
R=$C/runs/$LABEL
PROXY_ARGS=()   # proxy=yes: PROXY_ARGS=(--proxy "${https_proxy:-$http_proxy}" --no-proxy registry.npmjs.org)
mkdir -p "$C/runs"
setsid nohup scripts/sentry-census/run.sh --image "$CENSUS" --kernel "$KERNEL" --sentry "$C/agentrun-sentry" \
  --busybox "$BUSYBOX" --report-dir "$R" --fuzzer "$C/agentrun-sentry-fuzz" --oci "$C/agentrun-sentry-oci" \
  --fuzz-seconds 600 --nas-tools "$NAS" "${PROXY_ARGS[@]}" > "$R.log" 2>&1 < /dev/null &
```

`$R/exit-status` holds run.sh's exit status once it ended (129, 130 or 143 when a signal ended it).

- The whole census takes up to `((900 × modes × workloads) + fuzz seconds) × rounds + 600` seconds as its limit;
  most workloads end in seconds. Every workload, the fuzz included, has the same limit of `--workload-seconds` (900):
  keep `--fuzz-seconds` below it.
- `--one-user`: the census of a tenant with no root. `--tenant-user 1000:1000` replaces `--uid --gid`, the 26 root
  workloads print `=== SKIP` in every round, and each sentry run's identity lands in `res/out/<w>.sentry.<n>.identity`.
- `--nas-tools DIR` gives `rclone` and `fusermount3` to `nas-probe` and `nas-rw`; without it both print
  `no NAS server in this guest` in both modes.
- `--extra DIR` adds `DIR/*.sh`, each replacing a workload of the same name: a probe of one question starts there.
- A fuzz seed to replay: `--workloads fuzz --modes sentry --fuzz-seed N` (or an `--extra` copy of `fuzz.sh` with the
  seed written in). The first output line names the seed: `fuzz: seed N`.

## 6. Watching

`grep '^=== RESULT' $R/run.log | tail`; a failed run prints its output after its `RESULT`, whole up to 40 lines, else
its first 30 and last 10, each line cut to 200 characters.
`=== AGAIN <name>` is the one round more of a network workload whose run failed in the last round.

| Exit | Meaning |
|---|---|
| 0 | the guest finished; judge with compare.py |
| 2 | usage, a missing input, or `--nas-tools` without its two tools |
| 3 | `the guest never booted`: six attempts, each from a fresh overlay and results disk, each `the boot hung on attempt N` |
| 4 | `the guest did not finish its list (qemu rc=N)` (no `GUEST_DONE`): read the end of `run.log`, which ends with `qemu rc=N` |
| 6 | the guest's kernel reported a fault (`Kernel panic`, `Oops:`, `BUG:`, `WARNING: CPU:`, `general protection fault`, `KASAN:`, `Call Trace:`): nothing of the run counts; never retried |

## 7. Judging

```sh
python3 scripts/sentry-census/compare.py "$R/res" scripts/sentry-census/known-differences.tsv
```

A title line (`workload`, `verdict`, `runs (mode round: status seconds)`), then one line per workload: its verdict and
`<m><round>:<status> <seconds>s` cells, the seconds rounded to a whole number; notes indented four spaces; last
`workloads N, regressions M`. Exit 1 on any `REGRESSION` and on a malformed line of `results.tsv` (named by its
number), 2 with no result.

- **REGRESSION**: native passed (or has no run) and the sentry never did; a native-only workload failed; a
  sentry-only workload failed; `round N: the output differs from the native one:` with up to 20 lines that no known
  difference excuses; `round N: an output is missing`; `round N: the sentry's use of the guest grew between marks:`.
  Each one blocks the change. Read the diff lines under it, then `res/out/<w>.sentry.<n>.out`.
- **flaky**: the sentry passed in some rounds only. It does not fail the gate but is named in the record.
- **native-fail**: neither mode ever passed: no answer about the sentry; outside the network workloads it means the
  image or the workload is broken.
- **`the native output of round N differs from that of round M: the workload's own output is not steady:`**: the
  workload's own output moves on Linux (native rounds that passed, known differences applied). It changes no verdict.

### 7.1 A network workload's REGRESSION

The workloads with `net=yes` are curl, git-https, apt, python, node, go, claude-code and codex. A REGRESSION of one is
run again alone with `rounds=3`, and with `proxy=yes` if the first run had none. It counts only if the sentry fails in
every round while native passes.

### 7.2 A native-fail

A native-fail is run again the same way (alone, `rounds=3`, `proxy=yes` if the first run had none), and reported if it
never passes natively.

### 7.3 A new or changed output workload

A new or changed `compare=output` workload runs 30 rounds alone (`--rounds 30 --workloads NAME`, the regression's
`census-soak`) with no regression and no native note before it lands.

### More notes

- **A sentry death**: `grep -l 'agentrun-sentry:' $R/res/out/*.sentry.*` finds the runs where the sentry itself
  reported; symbolize its backtrace with the unstripped build.
- **Steady usage** (`soak-probe`, `usage=steady`): each cycle writes its number to `/tmp/census-mark` and waits for
  it in `/tmp/census-ack`; the guest samples 3 s after each new mark. The gate takes the last sample of each mark. From
  the third mark to the last the sentry's descriptors may grow by 2, its threads by 8, its resident memory by 8 MiB
  plus a tenth of the third mark's; the least-squares slope of the cgroup's held memory may exceed
  `max(native slope, 0)` by 512 KiB a cycle, and the fall of available memory may exceed native's by 32 MiB a cycle. A
  sentry run with fewer than eight marks, a native run with fewer than six from the third on, or a mark with no
  cgroup sample fails. The notes name what grew; `res/out/<w>.<m>.<n>.usage` holds the samples
  (`mark processes fds threads rss_kib avail_kib held_kib`).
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

- Without a proxy, git-https failed in about half the censuses and curl timed out at its 20 seconds, natively too:
  rerun a network workload with `proxy=yes` (7.1) before reading anything into it.
- A helper of the sentry sets `lo` up, so under `unshare -rn` `/proc/net/route` prints its header where natively it
  prints nothing.
- Mosquitto's default queue of 1,000 messages dropped a publisher's 2,000.
- The sentry made the view's mounts `nodev` and `nosuid` in the guest's namespace, so the guest restores the flags
  after each sentry run (`=== the flags of M stay` when it cannot).
- `/srv/repo.git` is made again before each run, for git-ssh.
- A server in a workload must be the shell's own job, never a job of a shell function: the trap's `kill %1` ends only
  the job (Gitea once outlived its native run and kept its port).
- The image's devpts uses the kernel's defaults (not `gid=5,mode=0620`), the kernel has no PSI, `ping` is busybox's
  (no iputils), and `bwrap` is only Codex's copy below the global npm modules.
- compare.py reads a workload's modes from `w/` beside it, else from the run's staged `init/sentry/w/`: an `--extra`
  native-only workload is judged as one. The regression judges `agent-drills` from its own output, never through
  compare.py.
- The sampler matches processes by their first `cmdline` argument (`/sentry/agentrun-sentry`) and forks nothing, so it
  does not perturb the counts it reads.
- A run overwrites its report directory's `init/`, overlay and results: give each run its own directory.

## Rules

- Check that no guest of a run with the same label runs before starting one.
- Never stop a process or remove a file that this run did not make.
- Never add a known difference without its reason.

## Changes kept over the validated kit

The harness and the workloads print what the validated kit printed; these changes of a later tree were kept because
they are stricter or more robust and change no compared line. Anything else that differs from the validated kit is a
defect of the kit.

| Where | Kept | Why |
|---|---|---|
| `run.sh` | Argument checks (numbers, host tools, `--extra` holds `*.sh`, the `--modes` form, `--fuzz-seconds` below `--workload-seconds` when the fuzz runs, as it runs under the workload limit), `run.attempt-N.log` of a hung boot, QEMU stopped on a signal, `--fuzz-seed` (`FUZZ_SEED`), the line `census: N workloads, modes M, R rounds, at most S s` | Earlier refusal, evidence of a hung boot, no stray guest, a fuzz seed that can be repeated |
| `run.sh`, `guest.sh` | `LOCK_ORDER` and `ONE_USER` written and read as `yes`/`no`; the NAS tools staged in `/sentry/nas/` | Both sides agree; no line changes |
| `guest.sh` | `/etc/hosts` written with `127.0.0.1 localhost census` and `::1 localhost ip6-localhost ip6-loopback` (tab separated) after `hostname census` | `docker export` leaves the image's `/etc/hosts` empty, so `localhost` resolved only where the host's resolver answered it; no known difference names a host's address |
| `guest.sh` | The wait of up to 50 × 0.1 s for `eth0`; `kernel.sysrq=1`; a missing script skipped with `=== the workload NAME: no script`; the fuller `meta` (fuzz_seed, workload_seconds, nas_tools, lock_order, sentry_md5 from the binary in the guest), with the proxy as `yes`/`no` | A network workload never starts before its link; the power-off works; a record of the run's inputs |
| `compare.py` | A bad expression refused with its line; modes from the run's staged `init/sentry/w/` when `w/` lacks the workload; `round N: an output is missing` as a REGRESSION; the known-differences file beside the script by default | No silent pass; an `--extra` native-only workload judged as one |
| `build-image.sh` | Tool checks; the manifest's installed-only package list read from the root tree | Earlier refusal; the image's real contents |
| Skill | Statuses 97 (identity) and 159 (SIGSYS) in the status table | They occur |
| answer-probe | Rows 8 and 9: a non-blocking read end, and waits that end when the writer stopped | A write that went elsewhere shows as `EAGAIN` instead of hanging until the limit |
| claude-code, codex | claude-code rows 1–4, codex rows 2–5; codex in a fresh empty working directory | Status-only workloads; both runs start alike |
| inflight-probe | Row 1: the child's line, rounds counted from 1 | Clearer, same answers |
| kernel-rules2-probe | Row 5: the timed-join watchdog | A stuck join ends the round instead of the run |
| mem-probe | Row 19: the child-data/from-parent form | Same answers, no race |
| git-https, git-ssh, gcc-make | The clone's failure message; equal HEAD ids, `cmp` and `fsck -q` after the push; `-Werror` and the cleanup trap | Status-only or no printed change |
| mount-args-probe | The `child error` line | Names a failure the validated form hid |
| nas-rw | Exit 1 on a failed program run; the stop handshake | A failure is not a pass |
| net-probe | Rows 15 and 18 mechanics; strict X.509 checking off and the warnings filter | Same lines; Python's multi-threaded fork warning names a pid |
| proc-args-probe, rw-args-probe | Their "keep (fix)" rows | Same answers, more robust |
| pty-jobs-probe | The reset of signal dispositions | The driver's own dispositions do not reach the shell |
| shell-pty | Terminal feeding; busybox `vi` when the image has no `vi` | Same lines |
| sysinfo-probe | Rows 11 and 13 | Same lines, more robust |
| thread-probe | Row 18: `another pid` unless the only task entry is the old pid | Stricter |
| timer-churn | The cleanup trap of its temporary directory | No output changes |
