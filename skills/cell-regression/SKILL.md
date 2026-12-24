---
name: cell-regression
description: Run AgentRun's drills on a Linux/KVM host with scripts/regression.sh, compare a commit with its base, and say what a failure means - the change, the base or the host. Use before a branch lands, before a release, to run one drill alone, or to read the report of a run.
argument-hint: "[commit=COMMIT] [base=COMMIT] [drills=all|NAME,...]"
---

# The regression of the nodes and the cell

What a verdict means and which steps may be `UNPORTED` is designed in `docs/implementation/test-strategy.md`
("Levels"). Where this skill differs, the design wins. `scripts/regression.sh --list` names the drills and the
nodes each takes; the head of the script explains every option.

Nobody has run the whole of this text yet on a new host. A step that is wrong here is a defect of this file: correct it with the run.

## 1. The host

It needs Linux on hardware with `/dev/kvm`, root, bash 5, and a disk of its own for the scratch images: a drill makes images of
tens of GiB, and three drills run at once. Then:

```sh
sudo scripts/doctor.sh                 # each check: PASS, WARN or FAIL, with what is missing
sudo target/release/agentrund --setup-host   # accounts, /dev/userfaultfd, sysctl, udev and ublk files
```

- A `FAIL` of the doctor stops here. A `WARN` of `load`, `gc_thresh` or `ublks_max` will be met again as a failure of a drill.
- A reboot undoes what is only in `/proc` and `/sys`: loaded modules and limits that no file under `/etc` sets. Run the doctor again.
- A drill claims planes (`ACC_SLOT=auto`) and stops before it touches anything when it finds none free. Another person's drill on the
  host is no obstacle, but it shares the CPU, the disks and the `rtnl` lock.

## 2. The run

Test a commit, not a working tree: a file that changes during the run leaves a verdict that belongs to nothing.

```sh
git clone --no-hardlinks . /srv/ar/head && git -C /srv/ar/head checkout -q "$COMMIT"
cd /srv/ar/head
sudo -E scripts/regression.sh --report-dir /srv/ar/reports/head --images /disk1/ar,/disk2/ar
```

- `--drills NAME,...` runs a part, `--changed COMMIT` what the files changed since then can break. Neither stands for the whole list
  before a branch lands.
- `cell-postgres` and `cell-store` need a PostgreSQL of yours: `--store-postgres FILE --postgres-stop CMD --postgres-start CMD`. Without
  them they are `SKIP`, and the report says why.
- `--strict` before a release: a step that AgentRun cannot take yet fails then.
- Write down how long it took. No time is given here, because none was measured on a known host.

The report directory holds `summary.txt`, `regression.tsv` (a row for each drill: status, seconds, slot, counts, its result),
`<drill>.log` and `<drill>/` with the processes' logs and their metrics at exit.

## 3. A failure

Run the same drill at the base commit, on the same host, and give its report as `--base`. The steps that fail here and did not fail
there are the regression; the counts are not.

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

## 4. What the text of a failure points at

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

## 5. The report

State these, in this order: the commit and the base; the host, and whether another run or user shared it; the VMM and kernel names (they
carry their digests); the counts of `PASS`, `FAIL`, `PARTIAL` and `SKIP`, each `SKIP` with its reason; every failed step by its name, with
its row of the table in section 3; and what was run again, how often and with which result. A drill that did not run is `SKIP`
with its reason, never `PASS`.
