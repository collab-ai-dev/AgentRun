---
name: gvisor-runtime-tests
description: Run one or all of the five runtime test suites (java21, go1.22, nodejs22.2.0, php8.5.11, python3.12.3) alone against the sentry in a QEMU guest, classify each test against a native baseline and the known list, and run regressions again. Use to chase an rt-<runtime> failure of the regression, to build a runtime image, or to make a native baseline.
argument-hint: "[runtime=NAME|all] [label=NAME] [tests=REGEX] [modes=sentry] [jobs=16] [rerun=yes] [rebuild=no]"
---

# The runtime suites

A run of one suite alone is no regression (`skills/sentry-regression`). The suites, their images (gVisor's
runtime images at `9ee2906f5` plus the runner's additions), their units, limits and list are designed in
`docs/sentry/gates.md` ("The runtime suites"); where they differ from this skill, the design wins.

Arguments:

| Argument | Default | Meaning |
|---|---|---|
| `runtime` | all five | `java21`, `go1.22`, `nodejs22.2.0`, `php8.5.11` or `python3.12.3` |
| `label` | `$(date +%Y%m%d-%H%M)` | The report directory's name |
| `tests` | all | A regular expression over unit and test names (`--tests`); a filtered run passes no gate |
| `modes` | `sentry` | `native` or `sentry`, one per guest |
| `jobs` | 16 | vCPUs and workers (PHP's `-j16`) |
| `rerun` | yes | Run the failed units again with fewer workers (`--no-rerun` for no) |
| `rebuild` | no | Build the image again even when it exists |

## 1. The host

```sh
cd "$REPO"
G=/srv/runtime-tests; RT=$G/images
bash scripts/sentry-test-host.sh --work-dir "$G" --kernel "$BZIMAGE" --busybox "$BUSYBOX" \
  --runtime-image "$RT/$RUNTIME.ext4"
```

## 2. The image

Build it when `$RT/<runtime>.ext4` is missing or `rebuild=yes` (the builder refuses an existing image: move it
aside first). It needs Docker and a gVisor checkout at the images' pin:

```sh
git -C "$GVISOR" checkout 9ee2906f5
bash scripts/sentry-runtime-tests/build-image.sh --gvisor "$GVISOR" --runtime "$RUNTIME" --work-dir "$RT"
# Java behind a slow or blocked github.com: jtreg's tools and the JDK's tag through a mirror
bash scripts/sentry-runtime-tests/build-image.sh --gvisor "$GVISOR" --runtime java21 --work-dir "$RT" \
  --env CODE_TOOLS_URL_BASE=https://github.com/openjdk --mirror https://gh-proxy.com/
```

Docker Hub may reset the connection while resolving `ubuntu:jammy`: retry in a loop
(`until bash scripts/sentry-runtime-tests/build-image.sh ...; do sleep 30; done`, after moving a partial image aside).
A mirror is a third party: the archive's commit check proves the version, not the content. Read
`$RT/<runtime>.manifest` after each build. The Python image's test data come from
`scripts/sentry-runtime-tests/python-test-data.sh`; it can also write them into an existing image
(`--into-image "$RT/python3.12.3.ext4"`).

## 3. The sentry

The release build, as the regression's `sentry` role:

```sh
CARGO_TARGET_DIR=$G/target cargo build --locked --profile release-sentry -p agentrun-sentry \
  --target x86_64-unknown-linux-musl
SENTRY=$G/target/x86_64-unknown-linux-musl/release-sentry/agentrun-sentry
```

To name a call the sentry's filter refuses, build a second one with `--features report-refused-calls` in its own
target directory: such a call then prints `agentrun-sentry: refused call <n>` and exits 77.

## 4. The kernel

The switcher kernel under test, smoked with this sentry:
`bash scripts/sentry-test-host.sh --kernel "$BZIMAGE" --sentry "$SENTRY" --busybox "$BUSYBOX" --smoke`.

## 5. The native baseline

`$G/native-<runtime>.tsv` holds the native results of this kernel, this image and this memory. Make it again when
one of those changed. It runs in a guest of its own (one mode per guest), beside the suite's sentry run where the
host holds both guests.

**Quiet host.** A native baseline made on a loaded host fails more cases natively, and the gate holds such a case in
neither direction, so make each native baseline on a quiet host: no guest of another run, no build and no benchmark
beside it. Runs in the sentry need no quiet host: no part records a latency.

```sh
bash scripts/sentry-runtime-tests/run.sh --image "$RT/$RUNTIME.ext4" --kernel "$BZIMAGE" --sentry "$SENTRY" \
  --busybox "$BUSYBOX" --report-dir "$G/runs/native-$RUNTIME-$LABEL" --modes native --jobs 16
cp "$G/runs/native-$RUNTIME-$LABEL/res/native.tsv" "$G/native-$RUNTIME.tsv"
```

## 6. Run and watch

```sh
D=$G/runs/$RUNTIME-$LABEL
setsid nohup bash scripts/sentry-runtime-tests/run.sh --image "$RT/$RUNTIME.ext4" --kernel "$BZIMAGE" \
  --sentry "$SENTRY" --busybox "$BUSYBOX" --report-dir "$D" --modes sentry --jobs 16 \
  ${TESTS:+--tests "$TESTS"} > "$D.out" 2>&1 < /dev/null &
grep -a -E '^runtime |progress|first pass done|recorded|RUNNER_EXIT' "$D/run.log" | tail -n 5
debugfs -c -R 'ls -l /' "$D/res.ext4"      # a live run's results disk, read-only (-c)
```

run.sh exits 0 (ran), 2 (usage), 3 (never booted), 4 (no `GUEST_DONE`), 5 (the runner failed: `RUNNER_EXIT` not
0, a service that did not answer, or a suite that listed no unit) or 6 (a kernel fault).

Timing on 2026-11-13, minutes in the sentry / natively: Python 2/2, PHP 3/2, Node.js 12/8, Go 28/2.

## 7. Gate

```sh
python3 scripts/sentry-runtime-tests/gate.py "$G/native-$RUNTIME.tsv" "$D/res/sentry.tsv"
```

| Category | A test that |
|---|---|
| `pass` | passes natively and in the sentry |
| `ran-in-sentry` | skips natively and passes in the sentry |
| `skip-both` | skips in both |
| `fail-natively` | fails natively: no verdict about the sentry |
| `known` | fails or skips in the sentry alone and is listed (`known-failures.tsv`, a test or a whole runtime) |
| `regression` | fails, or skips in the sentry alone, and is not listed (a test that skips natively and fails in the sentry too) |
| `sentry-only` | has no native result: no verdict, no regression |

A unit's own line (a Python module's, a Go package's) whose failed cases are all `known` is `known`. Each
category's count also says how many tests gVisor's own exclude lists name; those lists only label.

## 8. Chase what fails

1. **Status 124 first.** Run each timed-out unit alone, and count it only if it fails again.
2. **Run the regressions again**, alone and without the retry pass:
   ```sh
   RE=$(python3 scripts/sentry-runtime-tests/regressions.py "$G/native-$RUNTIME.tsv" "$D/res/sentry.tsv" --regex)
   bash scripts/sentry-runtime-tests/run.sh ... --report-dir "$D-again" --tests "$RE" --no-rerun
   ```
3. **Remove the lines that now pass** (`now passes, remove from the list: ...`) from the design's
   `docs/sentry/known-failures/runtimes.tsv` first, then from `scripts/sentry-runtime-tests/known-failures.tsv`.
4. **Status 159** (128 + 31) is a sentry that died of `SIGSYS`: its own filter killed it. Rebuild with
   `report-refused-calls` to name the call.
5. **Sentry deaths**: the sentry's own lines start `agentrun-sentry:`; find the units that kept one with
   `grep -rl 'agentrun-sentry:' "$D/res/out-sentry"`.
6. **After a broad change**, diff two runs test for test:
   `python3 scripts/sentry-syscall-tests/diff-runs.py "$BEFORE/res/sentry.tsv" "$D/res/sentry.tsv"`.
7. **Read what fails natively**: `gate.py ... --list fail-natively` lists each with its statuses; a jump there is a
   broken native guest, not a better sentry. Read each one: a cause of the image or of the guest goes in the
   evidence; a cause of the runner gets a fix of the runner.
8. **A pin move** of the images: regenerate the exclude labels, never edit them by hand:
   `python3 scripts/sentry-runtime-tests/gvisor-excludes.py --gvisor "$GVISOR" > scripts/sentry-runtime-tests/gvisor-excludes.tsv`.

Where the run keeps failure output: `res/out-<mode>/<unit>` (the first 20,000 characters, the failure lines of the
middle and the last 8,000), `res/out-<mode>/php/` (`.diff` and `.out` of each failed `.phpt`) and
`res/out-<mode>/jtr/` (each failed test's `.jtr`).

**Finding a hang.** `agentrun-sentry` has no `trace-calls` feature yet. Run the unit alone, find the serving
sentry's process, dump it and expand the dump against the full build:

```sh
agentrun-sentry --dump "$PID" > dump.txt                       # inside the guest
bash scripts/sentry-symbolize.sh dump.txt "$SENTRY_FULL"       # the unstripped release-sentry build
```

## 9. Record

The kernel's and the sentry's SHA-256, the image's manifest, the label, gate.py's output, each regression with
its cause, and each list change with its reason.

## Rules

- Keep each run in `$G/runs/`, a new report directory each time.
- Never stop or remove another run's processes or files.
- A functional result gives no latency number.
- A suite passes only with no regression.
- Never edit `gvisor-excludes.tsv` by hand: regenerate it (step 8, item 8).
- Never add a test to `known-failures.tsv` without its reason in the evidence: a decision or a limit of the test
  guest. A defect is fixed, never listed.

## Units at `9ee2906f5`

| Runtime | Units | Tests | Unit limit |
|---|---|---|---|
| Python | 488 modules | about 41,000 | 1,200 s |
| Go | 373 units (347 packages and 26 testdir batches) | about 12,000 | 1,200 s |
| Node.js | 3,964 files | 3,964 | 300 s (the file's `--timeout` + 60) |
| PHP | 110 batches | 21,872 files | 1,800 s, one unit at a time |
| Java | 71 batches | 7,079 tests | 5,400 s |

## Traps

- **Shared process ids.** Sentries reuse process ids, so scratch named by a pid is shared between units; the
  runner names each unit's `TMPDIR` by the SHA-1 of its name (`/tmp/rt/u<12 hex>`).
- **No `PATH` search inside the sentry.** The runner resolves `cmd[0]` itself; a hand-run command needs an
  absolute path after `--exec`.
- **`NODE_TEST_DIR`.** Node's tests write to it; the runner points it at the unit's scratch.
- **jtreg tool downloads.** jtreg is built from source in the image and fetches its tools from
  `CODE_TOOLS_URL_BASE`, then each mirror; without `-L` in `CURL_OPTIONS` an archive downloads as its empty redirect.
- **regrtest exit 4** ("no tests ran") is a skip, not a failure.
- **Node's `No tests to run.`** is a skip.
- **Fixed ports of `sequential/`.** Those files run serially after the others; never run them side by side.
- **PHP's `WARN`** is a pass, as `PASS` and `XFAIL`; `SKIP` alone is a skip.
- **The jtreg version** is the one the test tree's `TEST.ROOT` requires (8.2.1+1 for 21.0.13); a source build
  calls itself `8.2.1-dev+0`, which satisfies it. jtreg finds java only through `JTREG_JAVA` or `JAVA_HOME`.
- **The guest network** mimics Docker's default bridge: IPv4 out, QEMU's resolver, `/etc/hosts`, a default route
  (multicast joins answer `ENODEV` without one), `accept_dad=0` on eth0.
- **`O_DIRECT`.** Java works in `/var/tmp/jtreg` on the image's disk: on tmpfs `DirectIOTest` failed natively.
- **Tests run as root**, natively and in the sentry.
- **`/etc/services`.** The guest copies the host's where the image's is empty.
- **Filtering before batching.** `--tests` filters PHP and Java files before they are cut into batches, so a
  filtered batch is not the batch of the whole run.
- **`pkill -f` self-matching.** A pattern on a command line matches the `pkill` itself and the shell that runs it;
  end processes by pid, or by the exact binary path with `pgrep -x`.
