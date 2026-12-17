---
name: sentry-regression
description: Run the sentry's final regression (every part, one kernel, one set of builds) with scripts/sentry-regression.sh and read its gate. Use before a change of the sentry, its switcher or the crates they share lands, to run a part again after a cause outside the change, or to record a regression's result.
argument-hint: "[label=NAME] [reference=BASE-COMMIT]"
---

# The sentry's final regression

The rule, the parts, the gate's acceptance rules and the driver are designed in `docs/sentry/gates.md`. This
skill is the operator's procedure for the scripts that implement it. **Where this skill and
`docs/sentry/gates.md` differ, the design page wins**: change the design first, then the scripts and this skill.

A change lands only when the gate prints `SENTRY REGRESSION PASSES` for one run of every part. Never call a
change regression-free on a subset of the parts, on gVisor's tests alone, or on a run of other builds. The
regression gives no latency number: the performance comparison is `skills/sentry-perf-compare`.

Arguments:

- `label=NAME`: the run's directory name under `runs/`. Default `<YYYYmmdd-HHMM>-<10-hex commit>[-dirty]`.
- `reference=BASE-COMMIT`: the base branch's commit, built and run as the reference (`--reference-ref`). Without
  sandbox-lab's binaries the reference is the base build. Without any reference every regression line counts.

## The parts

| Part | What runs | Procedure of its own | Report directory |
|---|---|---|---|
| `gvisor` | gVisor's syscall tests in the `gvisor-sentry` build, against a native baseline | `skills/gvisor-syscall-tests` | `runs/<label>/gvisor` |
| `lock-order` | gVisor's full run again with the `lock-order-sentry`; the gate reads `res/lock-order.log` with `scripts/sentry-lock-order.py` | `skills/gvisor-syscall-tests` (`--lock-order`) | `runs/<label>/lock-order` |
| `census` | Every census workload in both modes, with a 600 s fuzz on a new seed | `skills/sentry-census` | `runs/<label>/census` |
| `census-fuzz` | The fuzz workload alone, 600 s, the fuzzer's default seed (`extra-fuzz/fuzz.sh`) | `skills/sentry-census` | `runs/<label>/census-fuzz` |
| `census-one-user` | The census of a tenant with no root (`--one-user`) | `skills/sentry-census` | `runs/<label>/census-one-user` |
| `census-soak` | Each changed workload that compares its output, 30 rounds (only with a non-empty soak list) | `skills/sentry-census` | `runs/<label>/census-soak` |
| `rt-<runtime>` | The suite of `java21`, `go1.22`, `nodejs22.2.0`, `php8.5.11`, `python3.12.3`, against its native baseline | `skills/gvisor-runtime-tests` | `runs/<label>/rt-<runtime>` |
| `agent-drills` | The census workload `agent-drill` (`extra-agent/agent-drill.sh`), with the agent's test binary given in the place of the OCI runtime | this skill | `runs/<label>/agent-drills` |

The agent's drills are the five ignored tests of `agentrun-linux-agent` that start the real sentry as the agent
starts it. The workload copies the sentry under test where the agent looks for it, names it in
`AGENTRUN_SENTRY_DRILL_BINARY`, and runs each by its exact name with a limit of 120 s:

- `sentry::tests::a_dead_sentry_leaves_no_bind_and_no_control_directory`
- `sentry::tests::a_sentry_that_closes_its_connection_is_ended_and_cleared`
- `sentry::launch::tests::a_launch_into_the_sentry_keeps_its_oom_score_adj`
- `sentry::tests::a_mount_reaches_the_sentry_below_the_bind_point_and_leaves_it_strictly`
- `sentry::tests::a_tenant_with_no_root_runs_in_a_sentry_of_its_one_user_with_no_capability`

A drill the binary no longer lists (renamed or removed) fails by name: rename it here, in the workload and in
the design together.

## A new host

Do these once per host, in order. Every path below is an example; keep them in shell variables.

```sh
cd "$REPO"                     # a checkout of the tree under test
W=/srv/sentry-regression       # the work directory: 60 GiB free or more
mkdir -p "$W"

# 1. The host and its build tools: Linux x86_64, /dev/kvm, QEMU 6.0+ with microvm pcie=,
#    debugfs, mkfs.ext4, qemu-img, cpio, flock, python3, cargo, a musl C compiler, Docker.
bash scripts/sentry-test-host.sh --build --work-dir "$W"

# 2. The guest kernel: the default recipe with the switcher under test. Its resolved
#    configuration, written beside it as `config`, is what the host check reads.
scripts/guest/build-kernel.sh --recipe firecracker-x86_64 --source "$LINUX" --out "$W/kernel"
#    (or --recipe cloud-hypervisor-x86_64)
BZIMAGE=$W/kernel/firecracker-x86_64/bzImage

# 3. A static busybox: Ubuntu's busybox-static.
sudo apt-get install -y busybox-static
BUSYBOX=/bin/busybox

# 4. A smoke of the kernel with a sentry of this tree (the driver repeats it for each build).
cargo build --locked --profile release-sentry -p agentrun-sentry --target x86_64-unknown-linux-musl
bash scripts/sentry-test-host.sh --kernel "$BZIMAGE" --busybox "$BUSYBOX" \
  --sentry target/x86_64-unknown-linux-musl/release-sentry/agentrun-sentry --smoke

# 5. gVisor's sources at their two pins: the syscall tests and the runtime images.
git clone https://github.com/google/gvisor "$W/gvisor-tests" && git -C "$W/gvisor-tests" checkout f146ea385
git clone https://github.com/google/gvisor "$W/gvisor-images" && git -C "$W/gvisor-images" checkout 9ee2906f5

# 6. The images. The census image is also gVisor's root image (it holds bash, python3 and ip).
bash scripts/sentry-census/build-image.sh --work-dir "$W/census"
bash scripts/sentry-syscall-tests/build.sh --gvisor "$W/gvisor-tests" --work-dir "$W/gv"   # "built 262 test binaries"
for rt in java21 go1.22 nodejs22.2.0 php8.5.11 python3.12.3; do
  bash scripts/sentry-runtime-tests/build-image.sh --gvisor "$W/gvisor-images" --runtime "$rt" --work-dir "$W/rt"
done
CENSUS=$W/census/census.ext4 GV=$W/gv/gv.ext4 RT=$W/rt

# 7. The host check with every input, then the driver (below).
bash scripts/sentry-test-host.sh --build --work-dir "$W" --kernel "$BZIMAGE" --busybox "$BUSYBOX" \
  --census-image "$CENSUS" --gvisor-image "$GV" --gvisor-rootfs "$CENSUS" \
  $(for rt in java21 go1.22 nodejs22.2.0 php8.5.11 python3.12.3; do printf -- '--runtime-image %s ' "$RT/$rt.ext4"; done)
```

The NFS and FUSE workloads need a static `rclone` and `fusermount3` in one directory (`$NAS`), given with
`--nas-tools`; without them those two workloads say so in both modes.

## Run

Start the driver in a session of its own, so that closing the terminal stops nothing:

```sh
setsid nohup scripts/sentry-regression.sh --work "$W" \
  --kernel "$BZIMAGE" --busybox "$BUSYBOX" \
  --census-image "$CENSUS" --gvisor-image "$GV" --runtime-dir "$RT" \
  --reference-ref "$BASE" --nas-tools "$NAS" \
  ${LABEL:+--label "$LABEL"} \
  > "$W/regression.out" 2>&1 < /dev/null &
echo "driver pid $!"
```

Options worth knowing (each count must be a positive integer):

| Option | Use |
|---|---|
| `--sentry --gvisor-sentry --lock-order-sentry --fuzzer --oci --agent-drills` | Builds as files: all six or none. With none, the driver snapshots the checkout and builds it (tests, lint, six binaries) |
| `--reference-sentry B --reference-gvisor-sentry B` | The reference as two files (both or neither, never with `--reference-ref`). A reference by files has no commit: give `--soak-since` or `--soak` |
| `--gvisor-baseline TSV`, `--runtime-native NAME=TSV` | Native results made elsewhere |
| `--gvisor-reference TSV`, `--runtime-reference NAME=TSV` | Reference results made elsewhere |
| `--max-guests N` | Guests at once; default `min(MemAvailable MiB / (runtime MiB + 2048), nproc / 16)`, at least 1 |
| `--gvisor-jobs N`, `--runtime-memory-mib N`, `--fuzz-seconds N` | Defaults `min(nproc, 32)`, 32768, 600 |
| `--proxy URL`, `--no-proxy HOSTS` | The census workloads' proxy |
| `--soak-since GIT-REF` or `--soak "NAME..."` | The soak list by commit (default: the reference's) or by name; `--soak ""` soaks nothing |
| `--soak-rounds N` | Default 30 |

**Watch** every 5 minutes, never more often than you need:

```sh
L=$(ls -1t "$W/runs" | head -1)
tail -n 20 "$W/runs/$L/regression.log"         # HH:MM:SS lines: each part's rc and recorded line
grep -a -c 'progress' "$W/runs/$L/gvisor/run.log" 2> /dev/null
```

**Stop** with `kill <driver pid>` (a TERM). The driver ends only the processes whose arguments name this work
directory's `runs`, `baselines` or `references`, then its own process group. Never `pkill -f qemu`: other runs
on the host are not yours.

**Read** `runs/<label>/gate.txt`. One `pass` or `FAIL` line per part, notes indented by 6 under it
(`regression: ...`, `fails in the reference too: ...`, `flaky: ...`, `no answer: ...`), a `note` line after a run
again, and last `SENTRY REGRESSION PASSES` or `SENTRY REGRESSION FAILS`. The driver's exit status is the gate's: 0
pass, 1 a part failed or is missing, 2 a usage error; the driver's own 1 (`die`) is a failed host check, build,
smoke boot, gVisor baseline or run-again guard, and its own 2 is bad arguments or a busy work directory.

## A failing part

Read the cause from the part's own `run.log`, `<part>.out` and `res/`, never guess it. **Only these causes allow
a run again** of that part with the same builds (`docs/sentry/gates.md`, "A run again of one part"):

| Cause | How it is read |
|---|---|
| The guest was stopped from outside | The gate names the signal and its sender (`signal N from process P ended its QEMU`) |
| A workload that reaches the network failed in both of its rounds | It passes alone in three rounds natively and in the sentry |
| A runtime test at status 124, or a soft lockup or an RCU stall | The host was loaded by another run |
| A test of a suite or a line of a probe that fails once | The same binary passes it in three runs of the part, and the reference or the native run shows the same failure once: a defect of the test, which gets its own fix or its line in the suite's list |

Any other failure is a defect of the change: fix it with a failing test, then run everything again. A part that
fails again after a run again is a defect too, whatever the first cause was. The driver does not check the cause:
that is yours.

```sh
setsid nohup scripts/sentry-regression.sh --work "$W" --rerun "$L" --parts "rt-java21" \
  --kernel "$BZIMAGE" --busybox "$BUSYBOX" \
  --census-image "$CENSUS" --gvisor-image "$GV" --runtime-dir "$RT" \
  --reference-ref "$BASE" --nas-tools "$NAS" \
  > "$W/rerun.out" 2>&1 < /dev/null &
```

A run again takes the run's own tree, scripts, builds and soak list, refuses `--label`, `--soak` and
`--soak-since`, and refuses a kernel or a build whose digests differ from `inputs.txt` role by role. It keeps the
first runs as `<part>.before-rerun-<n>` and `gate.before-rerun-<n>.txt`, and the gate prints
`note  ran again with the same builds: <parts>; ...` before its verdict.

## Record

For each regression, record: the commit (`inputs.txt`'s `commit` line), `inputs.txt` itself (the kernel's
SHA-256, each build's SHA-256 and MD5 with its role, the images, the reference), the kernel recipe's digest
(`scripts/guest/build-kernel.sh --recipe firecracker-x86_64 --recipe-digest`), the label, `gate.txt`, and each
failure the reference excused. Of a run again: the parts, the cause of the first failure with the lines that show
it, and both outputs of the gate. Of a census: each workload the gate names as `flaky` or with `no answer`.

## Beside the gate

The design's lists have script-side copies that must hold the same entries in the same order, and the sentry's
call table must stay covered by the census's mount-rule matrix. Both are checked by the repository's
verification, not by the gate:

```sh
python3 scripts/verify.py --only sentry-lists,view-matrix
```

A list changes in the design first (`docs/sentry/known-failures/*.tsv`, `docs/sentry/census/*.tsv`), then in its
copy under `scripts/`. A known failure is added only with its reason, in the commit that shows it is a decision or a
limit of the test guest; a defect is fixed, never listed.
