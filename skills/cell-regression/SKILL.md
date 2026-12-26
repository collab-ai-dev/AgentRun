---
name: cell-regression
description: Run AgentRun's drills on a Linux/KVM host with scripts/regression.sh, compare a commit with its base, and say what a failure means - the change, the base or the host. Use before a branch lands, before a release, to run one drill alone, or to read the report of a run.
argument-hint: "[commit=COMMIT] [base=COMMIT] [drills=all|NAME,...]"
---

# The regression of the nodes and the cell

What a verdict means and which steps may be `UNPORTED` is designed in `docs/implementation/test-strategy.md`
("Levels"). Where this skill differs, the design wins. `scripts/regression.sh --list` names the drills and the
nodes each takes; the head of the script explains every option.

The first run of the whole list from this text was on 2026-12-26, on one shared host that is itself a virtual machine (12 CPUs, 62 GB,
one virtual disk); the times here are of that host. Four of the 44 drills could not run there, for the two reasons section 1 gives. Two
parts of the text were not done there: `--setup-host` (the host had run it before), and the scripts of busybox, bubblewrap, the base
image and envd (files of an earlier build served). A step that is wrong is a defect of this file: correct it with the run.

## 1. The host

It needs Linux on hardware with `/dev/kvm`, root, bash 5, and a disk of its own for the scratch images: a drill makes images of
tens of GiB, and three drills run at once. Then:

```sh
sudo scripts/doctor.sh                 # each check: PASS, WARN or FAIL, with what is missing
sudo target/release/agentrund --setup-host   # accounts, /dev/userfaultfd, sysctl, udev and ublk files
```

- A `FAIL` of the doctor stops here. A `WARN` of `load`, `gc_thresh` or `ublks_max` will be met again as a failure of a drill.
- A reboot undoes what is only in `/proc` and `/sys`: loaded modules and limits that no file under `/etc` sets. Run the doctor again.
- Two things of a shared host leave drills out, and the report names each as `SKIP`: another program on port 443 (`cell-e2b*`, whose SDK
  dials that port), and active swap (`paged-*-cloudhv`, whose captures are refused beside it). Do not take either from another person.
- A slow or shared disk shows as time: a capture writes memory to the disk while its guest stands still. A disk that others use can also
  stop for them: on a virtual disk, one drill's image of 8 GB kept every program of the host from its files for six minutes. There, run
  one lane, leave `aio` for last and alone, and end the batch when `/proc/diskstats` shows requests waiting and none finishing. Images in a
  `tmpfs` (`--images`) spare the disk, but not for drills whose guests write hundreds of megabytes (`capture-trim`, `scratch-disk`): the
  kernel charges what a guest writes to a `tmpfs` image to the memory of its VMM, whose limit then ends it.
- A drill claims planes (`ACC_SLOT=auto`) and stops before it touches anything when it finds none free. Another person's drill on the
  host is no obstacle, but it shares the CPU, the disks and the `rtnl` lock.

## 2. The inputs

The VMMs and the guest kernels are built from the commit's own `upstream/` and recipes, and their names carry its digests: a drill refuses
others. So build them from the tree under test, once for each change of `upstream/` or `scripts/guest/kernel/`.

```sh
scripts/guest/build-busybox.sh --arch x86_64 --work /srv/ar/work --out /srv/ar/kit/busybox
scripts/guest/build-bubblewrap.sh --arch x86_64 --work /srv/ar/work --out /srv/ar/kit/bwrap
scripts/guest/build-base-rootfs.sh --arch x86_64 --out-dir /srv/ar/kit/base --packages python3    # several drills run python3
scripts/guest/build-envd.sh --arch x86_64 --out /srv/ar/kit/envd                                   # for the e2b drills alone
scripts/install-cloud-hypervisor-build.sh --install-dir /srv/ar/bin
scripts/prepare-agentrun-runtime.sh --firecracker-install-dir /srv/ar/bin --kernel-install-dir /srv/ar/kernels \
  --runtime-dir /srv/ar/runtime --work-dir /srv/ar/work --kernel-version 6.18 --kernel-tag "$TAG" --kernel-commit "$SHA" \
  --rootfs /srv/ar/kit/base/base-rootfs.ext4 --busybox /srv/ar/kit/busybox \
  --probe-v4 HOST:443 --probe-v6 '[ADDR]:443' --dns-resolver ADDR:53
```

- The last script prints the path of a profile. Copy it to a file of your own, add `AGENTRUN_BWRAP=` and `AGENTRUN_CLOUD_HYPERVISOR=` (the name
  the installer printed), and give the file to every run as `--source`.
- The probes are two addresses that guests of this host can reach, and a DNS server that answers them. A drill's network checks fail with
  addresses that the host's own network filters.
- Both VMMs and both kernels need crates and packages from the network. On a host that reaches the registries badly, fetch first (`cargo fetch
  --locked` in each staged upstream tree) and build offline afterwards: the installers never ask again for what the cache holds.

## 3. The run

Test a commit, not a working tree: a file that changes during the run leaves a verdict that belongs to nothing.

```sh
git clone --no-hardlinks . /srv/ar/head && git -C /srv/ar/head checkout -q "$COMMIT"
cd /srv/ar/head
sudo -E env PATH="$PATH" scripts/regression.sh --source /srv/ar/profile --envd /srv/ar/kit/envd --lanes 2 \
  --report-dir /srv/ar/reports/head --images /disk1/ar,/disk2/ar
```

- The run builds the release binaries, the tools drive and the sentry itself, as root into the tree's `target/`. Build as yourself first and
  give `--no-build` to keep root's files out of it.
- `--drills NAME,...` runs a part, `--changed COMMIT` what the files changed since then can break. Neither stands for the whole list
  before a branch lands.
- `cell-postgres` and `cell-store` need a PostgreSQL of yours: `--store-postgres FILE --postgres-stop CMD --postgres-start CMD`. Without
  them they are `SKIP`, and the report says why.
- `--strict` before a release: a step that AgentRun cannot take yet fails then.
- On a small or shared host: `--lanes 1`, and nothing of yours beside it. Each node keeps 8 VMM processes ready (`--pool-stock 8,64`), so a
  drill of three nodes has 24 idle ones; `--pool-stock shipped` gives each node over two thousand, about 5.6 GB, which only a measurement on
  a large host needs. Watch the count while a drill runs: `pgrep -cf '^firecracker '` (the
  process has another name than its command line). Leave out what loads the host for long:
  `cell-burst`, `cell-renewals`, `aio` and the soaks, unless the host's owner agrees.
- Lanes cost accuracy: `ci` takes every CPU it finds, and a drill with bounds in seconds beside it can miss one. A failure in a lane is
  read only after the drill ran alone (`--drills NAME --lanes 1`).
- `ci` runs tests under other accounts: `--ci-tmpdir`, where given, is a directory that every account can enter.
- Times of the host above: the 39 drills it can run beside others, in two lanes, 1 h 32 min; the longest are `cell-renewals` (17 min),
  `cell-host-loss` (12 to 18 min), `cell-join` (11 min) and `cell-warm` (10 min), and most take 1 to 8 min. `aio` alone takes 27 min,
  half of it to write and encode its image, and `ci` alone 55 min, of which the tests are 34. Before the drills: the release build 10
  to 20 min, the sentry and the tools drive about 1 min each.

The report directory holds `summary.txt`, `regression.tsv` (a row for each drill: status, seconds, slot, counts, its result),
`<drill>.log` and `<drill>/` with the processes' logs and their metrics at exit.

## 4. A failure

Run the same drill at the base commit, on the same host, and give its report as `--base`. The steps that fail here and did not fail
there are the regression; the counts are not. A drill without such a step prints nothing, and one that the base did not run prints a `NOTE`.

```sh
git clone --no-hardlinks . /srv/ar/base && git -C /srv/ar/base checkout -q "$BASE"
sudo -E /srv/ar/base/scripts/regression.sh --drills cell-migration --lanes 1 --report-dir /srv/ar/reports/base
sudo -E /srv/ar/head/scripts/regression.sh --drills cell-migration --lanes 1 --report-dir /srv/ar/reports/again --base /srv/ar/reports/base
```

| Here | Base | Meaning |
|---|---|---|
| Fails | Passes | The change broke it |
| Fails | Fails in the same steps | A defect of the base: open an issue under `issues/`, and name it in the report |
| Fails | Fails in other steps | Read both logs; often the host |
| Passes once, fails once | Any | Not a pass. Keep both reports: the order of events that differs between them is the lead |

Never run a drill again until it passes and then report the pass.

## 5. What the text of a failure points at

| The report says | Look at |
|---|---|
| `RESULT` is missing: `no RESULT line (exit N)` | The drill ended before its first step. The last lines of `<drill>.log`: mostly an input that `acc_die` refused |
| `was built from source …, not this tree's …` or `was built from recipe …` | The published VMM or guest kernel is of another commit. Publish it from this tree with the script the line names |
| `terminated:` before the result | The run was stopped from outside. Not a verdict |
| `its teardown left … mounted` | A process of the drill holds its scratch. The line before names it; no later drill may use that mount |
| `did not end within … s of SIGTERM and was killed` | A process hung at its stop. Its log's end, and the open requests it states |
| `log ends in a panic` | The product. The panic's place is in the message |
| `baseline missed beside another node` | The latency drill was not alone. Run `linux-kvm` again on a quiet host; it is a warning, not a regression |
| `did not listen` | The process refused its configuration, or its port is taken: `config/` in the report holds the file, `ss -ltnp` the port |
| Creates answer `503` in many drills at once | The host is full: `neighbour table overflow` or `ublk` refusals in `dmesg`, memory, or another node on the host |
| A wait that ended (`… within 120 s`) in a lane, and passes alone | Load. Compare with `--lanes 1` before you call it flaky, and say so in the report |
| `UNPORTED` that was `PASS` in the base | A step was taken off the list of the ported ones: `scripts/unported-steps.tsv` and its issue |

## 6. The report

State these, in this order: the commit and the base; the host, and whether another run or user shared it; the VMM and kernel names (they
carry their digests); the counts of `PASS`, `FAIL`, `PARTIAL` and `SKIP`, each `SKIP` with its reason; every failed step by its name, with
its row of the table in section 4; and what was run again, how often and with which result. A drill that did not run is `SKIP`
with its reason, never `PASS`.
