---
name: gvisor-syscall-tests
description: Run gVisor's Linux syscall tests alone against the sentry in a QEMU guest (natively and/or in the sentry), compare with a native baseline and the known-failures list, and sort what fails. Use to chase a gVisor-test failure of the regression, to check a change against gVisor's cases before the full regression, or to make a native baseline.
argument-hint: "[label=NAME] [binaries=REGEX] [modes=sentry] [jobs=32] [case-seconds=30] [rebuild=no]"
---

# gVisor's syscall tests

A run of these tests alone is no regression (`skills/sentry-regression`); it is how one part of it is chased.
The suite, its pin (gVisor `f146ea385`), its guest and its list are designed in `docs/sentry/gates.md`
("gVisor's syscall tests"); where they differ from this skill, the design wins.

Arguments:

| Argument | Default | Meaning |
|---|---|---|
| `label` | `$(date +%Y%m%d-%H%M)` | The report directory's name under `$G/runs/` |
| `binaries` | all | A regular expression over the test binaries' names (`--binaries`); a filtered run passes no gate |
| `modes` | `sentry` | `native` or `sentry`: one mode per guest, never both |
| `jobs` | 32 | vCPUs and workers |
| `case-seconds` | 30 | The first pass's limit a case (the regression's value; the runner's own default is 60) |
| `rebuild` | no | Build the test image again even when it exists |

## 1. The host

```sh
cd "$REPO"
G=/srv/gvisor-tests            # this skill's work directory: the image, the baseline, the runs
bash scripts/sentry-test-host.sh --work-dir "$G" --kernel "$BZIMAGE" --busybox "$BUSYBOX" \
  --gvisor-dir "$G" --gvisor-rootfs "$CENSUS"
```

## 2. The test image

Build it when `$G/gv.ext4` is missing, when `rebuild=yes`, or when the pin, the shims or the Makefile generator
moved. It needs Docker and a gVisor checkout at the pin:

```sh
git -C "$GVISOR" checkout f146ea385
bash scripts/sentry-syscall-tests/build.sh --gvisor "$GVISOR" --work-dir "$G" --jobs "$(nproc)"
# expect: built 262 test binaries; image: .../gv.ext4
```

Fewer than 262 means a binary failed to build (`make -k` went on past it): read `$G/make.log`. The one source
that never compiles, `pointer_auth.cc`, is an arm64 test.

## 3. The sentry

Build the sentry with `report-refused-calls` in a build directory of its own (a feature build and a plain one
would rebuild each other). A call the sentry's own filter refuses then prints `agentrun-sentry: refused call <n>`
and ends the sentry with status 77, so the case fails and names the call.

```sh
CARGO_TARGET_DIR=$G/target-gv cargo build --locked --profile release-sentry -p agentrun-sentry \
  --features report-refused-calls --target x86_64-unknown-linux-musl
SENTRY=$G/target-gv/x86_64-unknown-linux-musl/release-sentry/agentrun-sentry
cp "$SENTRY" "$G/agentrun-sentry-gv.debug" && objcopy --strip-debug "$G/agentrun-sentry-gv.debug" "$G/agentrun-sentry-gv"
SENTRY=$G/agentrun-sentry-gv
```

For the lock order add `--features lock-order,report-refused-calls` (own target directory, not stripped) and run
with `--lock-order`; read the log with `python3 scripts/sentry-lock-order.py "$G/runs/$LABEL"`.

## 4. The kernel

The switcher kernel under test (`scripts/guest/build-kernel.sh --recipe firecracker-x86_64 ...`), with its
`config` beside it. Smoke it with the sentry first:

```sh
bash scripts/sentry-test-host.sh --kernel "$BZIMAGE" --sentry "$SENTRY" --busybox "$BUSYBOX" --smoke
```

## 5. The native baseline

`$G/native-baseline.tsv` holds the native results of this kernel, this image and this job count. Make it again
when one of those changed (about 20 minutes), on a quiet host: a loaded host fails cases natively.

```sh
bash scripts/sentry-syscall-tests/run.sh --image "$G/gv.ext4" --kernel "$BZIMAGE" --sentry "$SENTRY" \
  --rootfs "$CENSUS" --busybox "$BUSYBOX" --report-dir "$G/runs/native-$LABEL" \
  --modes native --jobs 32 --case-seconds 30
cp "$G/runs/native-$LABEL/res/native.tsv" "$G/native-baseline.tsv"
```

## 6. Run

About 30 minutes on 32 vCPUs. A fresh report directory each time: `res/` of an old run would be read as this one's.

```sh
LABEL=${LABEL:-$(date +%Y%m%d-%H%M)}
setsid nohup bash scripts/sentry-syscall-tests/run.sh --image "$G/gv.ext4" --kernel "$BZIMAGE" \
  --sentry "$SENTRY" --rootfs "$CENSUS" --busybox "$BUSYBOX" --report-dir "$G/runs/$LABEL" \
  --modes sentry --jobs 32 --case-seconds 30 ${BINARIES:+--binaries "$BINARIES"} \
  > "$G/runs/$LABEL.out" 2>&1 < /dev/null &
```

## 7. Watch

```sh
grep -a -E 'cases [0-9]+ binaries|progress|first pass done|recorded' "$G/runs/$LABEL/run.log" | tail -n 5
cat "$G/runs/$LABEL/exit-status" 2> /dev/null   # present once run.sh ended
```

| run.sh exit | Meaning |
|---|---|
| 0 | The suite ran; results in `res/` |
| 2 | A usage error |
| 3 | The guest never booted (6 attempts) |
| 4 | The guest did not finish (no `GUEST_DONE`) |
| 6 | The guest's kernel reported a fault (the lines are on stderr and in `run.log`) |
| 129, 130, 143 | A hang-up, an interrupt or a termination ended run.sh |

## 8. Gate and sort

```sh
R=$G/runs/$LABEL/res
python3 scripts/sentry-syscall-tests/compare.py "$G/native-baseline.tsv" "$R/sentry.tsv" \
  scripts/sentry-syscall-tests/known-failures.tsv
```

| Case status | Meaning |
|---|---|
| 0 | Pass (a skip is status 0 too, written apart in `<mode>-skipped.tsv`) |
| 124 | The time limit killed it |
| negative | The signal that ended the test's process |
| other | The test's own exit status (77 from the sentry: a refused call) |

Then, in order:

1. **Status 124 first.** Run each timed-out case alone (`--binaries '^<binary>$'` and a longer `--case-seconds`)
   before calling it a failure: a loaded guest ends timed cases at their limit.
2. **Read the output** the run kept of each still-failing case, `$R/out-sentry/<binary.case>` (its status, the
   first 6,000 bytes and the last 2,000). Sentry deaths: `grep -l 'agentrun-sentry:' "$R"/out-sentry/*`.
3. **Remove the lines that now pass** (`now passes, remove from the list: ...`) from the design's list
   `docs/sentry/known-failures/gvisor-syscalls.tsv` first, then from the script copy. `compare.py --write` rewrites
   the copy; use it only while the list holds no single cases, or to follow fixes, never to excuse a new failure.
4. **After a change that reaches every binary**, diff two runs case for case:
   `python3 scripts/sentry-syscall-tests/diff-runs.py "$BEFORE/res/sentry.tsv" "$R/sentry.tsv"`. A hand `join` of two
   TSVs needs `LC_ALL=C sort` on both.

Sort the failures by their first failure site, so one cause reads as one line:

```sh
python3 - "$R" <<'PY'
import collections, glob, os, re, sys
site = re.compile(rb"(test/syscalls/linux/[^:\s]+:\d+): Failure")
by = collections.defaultdict(list)
for path in sorted(glob.glob(os.path.join(sys.argv[1], "out-sentry", "*"))):
    with open(path, "rb") as f:
        m = site.search(f.read())
    by[m.group(1).decode() if m else "(no failure site)"].append(os.path.basename(path))
for where, cases in sorted(by.items(), key=lambda kv: (-len(kv[1]), kv[0])):
    print(f"{len(cases)}\t{where}\t{' '.join(cases[:4])}{' ...' if len(cases) > 4 else ''}")
PY
```

## 9. Record

Record the kernel's SHA-256, the sentry's SHA-256, the label, compare.py's output, and a per-binary table
`gvisor-by-binary.tsv`: scope `outside` for a binary the list names whole, else `P0`.

```sh
python3 - "$G/native-baseline.tsv" "$R/sentry.tsv" scripts/sentry-syscall-tests/known-failures.tsv \
  > "$G/runs/$LABEL/gvisor-by-binary.tsv" <<'PY'
import collections, csv, sys
def results(path):
    with open(path, newline="") as f:
        return {(r[0], r[1]): int(r[2]) for r in csv.reader(f, delimiter="\t") if len(r) >= 3}
native, sentry = results(sys.argv[1]), results(sys.argv[2])
whole = set()
with open(sys.argv[3]) as f:
    for line in f:
        parts = line.rstrip("\n").split("\t")
        if line.strip() and not line.startswith("#") and len(parts) == 2 and parts[1] == "*":
            whole.add(parts[0])
rows = collections.defaultdict(lambda: [0, 0, 0, 0, 0])
for (binary, case), status in sentry.items():
    row = rows[binary]
    row[0] += 1
    if native.get((binary, case)) == 0:
        row[1] += 1
        if status == 0:
            row[2] += 1
        else:
            row[3] += 1
            row[4] += status == 124
print("binary\tscope\tcases\tnative_pass\tboth_pass\tgap\tgap_timeouts")
for binary in sorted(rows):
    print("\t".join([binary, "outside" if binary in whole else "P0"] + [str(n) for n in rows[binary]]))
PY
```

## Traps

- **absl.** Ubuntu 24.04's absl is too old for the tests: the build runs in `ubuntu:26.04`.
- **Shims.** `shim/` (runfiles map to `/gv/bin/<name>`; Google Benchmark as no-ops) and the Makefile generator
  target the pin. A pin move needs both checked again, and the build's count must stay 262.
- **Initramfs hangs.** A boot can hang in the initramfs before any use of the switcher; run.sh retries 6 times.
  A kernel fault is no hang and is not retried (exit 6).
- **`ia32_emulation=off`.** The switcher refuses `CREATE` while the kernel offers 32-bit entries; every guest
  line holds it.
- **Stale `res/`.** Always a new report directory; never read `res/` of a run whose `exit-status` is not 0.
- **virtio-mmio stalls.** The disks are `virtio-blk-pci` with MSI-X: with virtio-mmio disks the I/O-APIC's level
  interrupt went undelivered and the guest's journal waited forever.
- **Slow serial retries.** A loaded host can print `guest-ready` past the 60 s poll; a `the boot hung on attempt N`
  line followed by a good attempt is no failure.
- **Mixed modes.** One mode per guest. In one guest the native pass's connections in `TIME_WAIT` used up the ports,
  and about 1,600 TCP cases of the sentry pass failed with `EADDRINUSE`.
- **Network-namespace cases.** The binaries the runner starts under `unshare --net` (`_isolated_test`,
  `proc_net_test`, `socket_stress_test`, `socket_inet_loopback_nogotsan_test`, the UDP unbound loopback tests,
  `socket_ip_unbound_netlink_test`, `socket_netlink_route_test`) spoil the cases after them in a shared namespace,
  natively too: one native baseline kept about 1,800 failures that way, another 338. A native baseline whose
  failures jump is broken; make it again.
