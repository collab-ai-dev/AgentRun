---
id: 235
title: "AgentRun's tests and benches are not copies of sandbox-lab's scenarios, so no number or verdict compares with sandbox-lab's"
type: test-infra
labels: [type/test-infra, area/bench, priority/p1, needs/x86-kvm]
status: in-progress
opened: 2026-12-12
milestone: M8
---

## Summary

The owner's rule: every test and bench of AgentRun is a copy of sandbox-lab's scenario, the same
flags, defaults, steps, assertions, timed intervals and report fields, and AgentRun then does
better than sandbox-lab on it. Today none is. The bench crate's one binary runs CRC cases; the
acceptance harness (`crates/tools/bench/tests/acceptance`) measures and judges in shapes of its
own. Its numbers were compared with sandbox-lab's evidence as though the scenarios matched.

## The performance scenarios

| sandbox-lab | AgentRun today | Differences that move the number |
|---|---|---|
| `sandbox-bench --level template\|snapshot\|warm\|exec` (30 samples, 3 warm-up, 2 vCPU / 2 GiB, native network on every create) | `r1.measure.levels` | network off unless asked; 1,000 exec samples; warm as a tenant create the node refills, not a take of stock nothing refills; waits for a full process pool; no authority or baseline |
| `--level snapshot --samples 256 --concurrency 32 --pool-size 4` (1,909 and 1,943 a second, Firecracker) | the levels' burst | refusals retried and failures tolerated where the first error aborts; the rate window opens at a create's answer, not a completion after its kill; stocks newer than the reference's (refill 8, no ready leaves) |
| `--level density` (one batch of 16, 3 warm-up batches, 20 s sleeps) | the levels' density | 16 single creates, no warm-up, stable-reading waits, no batch time |
| `scripts/origin-populations.sh` reference cell: 1,000 restores at once, 1 to 128 checkpoints, a 1 GiB guest that wrote 128 MiB, heads pushed to the consumer first, a MinIO origin 1 ms away, restores straight to the node's `:restore`, connections opened first, one burst a fresh cell, `restore_us` to the last answer | `r2.cold-restores` | nothing held; 512 MiB guests writing 64 MiB; a filesystem origin; restores through the cell; connections opened in the burst; two bursts on one cell; read-back on; headline "ready" includes a first exec |
| placed bursts, the application burst (`scripts/aio-populations.sh`), churn, sandboxed exec, egress load, local disk and some 55 micro-benches | none, or `r1.burst.1000` as a pass/fail cousin | |

## The acceptance drills

sandbox-lab's verdicts are the 36 drills of `scripts/regression.sh`, each a `*-acceptance.sh` script
on a standalone node or a managed cell. AgentRun's scenarios map to them loosely: most ask
differently, many ask more, several drills have none. Of the twelve scenarios Firecracker fails on
the lab, four record a part they do not run as a fault and so fail on every run
(`r1.burst.1000`, `v05.partial-writes`, `v08.relief-across-filesystems`,
`further.03-guest-health`); five more (the `v03`, `v05`, `v08`, `v09` vectors) are real-guest tests
of what sandbox-lab checks only in crate tests; the rest ask more or differently than the drill they
stand for (`further.02`, `.06`, `.11`, `.12`, `.14`).

## Change

1. Port the benches themselves, not an approximation: `agentrun-bench` takes sandbox-bench's
   levels and flags (the CRC case runner becomes `agentrun-bench-crc`, as sandbox-lab's is), and
   `agentrun-bench-origin-restore` with `scripts/origin-populations.sh` takes the cold
   populations. Then the placed burst, the application burst, churn and the rest of the catalog.
2. Port the 36 drills and `regression.sh` as scripts against AgentRun's node and cell, the same
   steps and assertions; keep AgentRun's scenarios that ask more as its own extensions, outside the
   parity verdict.
3. Run each copy on the lab with sandbox-lab's command lines, quote only like-for-like numbers, and
   improve AgentRun until it beats each.

## The ports (first pass)

`agentrun-bench` (levels `warm`, `snapshot` with its burst, `template`, `exec`, `supply`, `density`,
`arrival`), `agentrun-bench-baseline`, `agentrun-bench-crc` (the former case runner),
`agentrun-bench-origin-restore`, `scripts/origin-populations.sh`, `scripts/host-memory.sh` and
`scripts/lab/levels.sh`: flags, defaults, refusals, statistics, report fields and log lines as
sandbox-lab's, with the environment's names and the API's routes changed. Built, linted and
unit-tested (72 + 28 + 31 tests); no node has run them yet.

Where a copy cannot be exact, because AgentRun lacks what the copy reads:

| What sandbox-lab's bench reads | AgentRun | The copy |
|---|---|---|
| A batch-create route | none | sends `--batch-size` creates at once, timed as one batch |
| Phase timing on a create's answer | none | phases from `/metrics` deltas around a create alone; none for bursts, so no `snapshot` baseline from a burst |
| The guest's boot marks | not exposed | 0 |
| A restore's `:restore` answer, then one read of its operation's disposition (applied by then: polling at 100 ms only where it is not) | `:restore` answers when the guest is ready | `restore_us` ends at the answer, without the one read of the disposition sandbox-lab's took after it |
| The remote process's proportional set; origin, range and playback byte counters; a per-sandbox memory gauge | none | `None` or 0 in the report |
| Checkpoint resolution, closure settling, the VMM's restore, opening and lending the memory layers | declared or not timed | their stages read 0 or the restore phase |
| A rootfs image | templates are remote-root manifests only | `--root-manifest` in place of `--rootfs`; `--disk-gib` only labels |
| A push naming its configured template by name, every checkpoint of a burst under it (128 in one target; its node did not hold a push to its schema's 8) | a target named by its artifact id, at most 8 startups, the schema enforced | each template by a fresh artifact id of the checkpoints' tenant; its checkpoints in targets of at most 8, the consumer filling each startup alike |
| A release before the paused source ends | a release refused while a row stands on the archive | the source ends first; a release still held is asked again for 30 s |
| Its guest root: sandbox-lab's `acceptance-rootfs.ext4`, GNU tools | the kit's acceptance root, busybox tools | the fill's sizes in bytes (busybox `head` takes no `M`); the root is not yet sandbox-lab's image, which the drill runner's ext4-to-overlay step will give it |
| One hot cap per kind | one `hydration.hot_cap_bytes` | both caps given must be equal |

Not yet ported: the levels sandboxed-exec, fs-lifecycle, fanout, resume, paged-resume, restore-nic
and the managed ones; in the cold bench the cold captures, registered templates, the outage and
restart modes, `--publish-beside-mib`, `--verify-recapture`, `--aio-usable`. The levels need the
node sandbox-lab's `linux-kvm` drill sets up (production config, the `acceptance` overlay
template, the default network on every create), which comes with the drills.

### The drill runner and `linux-kvm`

`scripts/regression.sh` (the runner of the 36 drills: flags, drill list, lanes, per-drill node
setup and teardown, verdict table), `scripts/linux-kvm-acceptance.sh`, `scripts/acceptance-env.sh`
and the part of `scripts/acceptance-lib.sh` they use, with `linux-kvm` and `linux-kvm-cloudhv`
wired. Each other drill is recorded FAIL by name, its script not yet in the tree. A step AgentRun
cannot take prints `FAIL  not yet ported: <step>: <why>`, the run carries on, and its verdict is
FAIL until the step exists; today these are:

| Step | What AgentRun lacks |
|---|---|
| The tree's Firecracker and Cloud Hypervisor builds, their source digests, `--tree` | an installer beside `scripts/upstream.py` |
| The guest kernel's recipe digest without a build | a digest mode of `scripts/guest/build-kernel.sh` |
| The address space switcher's self-tests | `scripts/aspace-selftests.sh` |
| The `sandboxed-exec` level | confinement in `ExecRequest` |
| The guest confinement, exec and transfer benches | their binaries |
| The e2b tools drive from `--envd` | its version and commit inputs |
| `ACC_VMM_LANDLOCK` | a per-VMM Landlock setting |

Where the copy differs: AgentRun's names (`agentrund`, `AGENTRUN_*`, tenant `accept01`, node ids
without underscores); the node file written in AgentRun's keys; `agentrund --check` before the
node starts; node info and template registration over the admin routes, the CLI having neither; the
template's ext4 root turned into an OCI layout and encoded as an overlay; host accounts and the
`/dev/userfaultfd` grant made only with `--prepare-host` (off by default: `agentrund --setup-host`
makes them); a Cloud Hypervisor kernel of its own (`--cloud-hypervisor-kernel`), AgentRun building
one per VMM.

### The copied cold cell on the lab

Four faults of the copy kept the first cells from a number, each fixed and on the lab before the
next cell: a forwarding key in hex (the node takes 32 bytes of unpadded base64url), a fill with
busybox `head -c 128M` (the guest's `head` takes bytes), a push naming the template by name and
all of a burst's checkpoints under it (a target is an artifact id of at most 8 startups), and a
release before the paused source ended. Since `j-c20-3` every cell measures (1,000 restores of
20 checkpoints in 1.31 to 1.35 s on J and K, against sandbox-lab's 351 to 370 ms; the counters
and the cause are issue 0236's).

### The copied cold cell is not yet a copy

`scripts/origin-populations.sh` is 1,241 lines against sandbox-lab's 2,017, and names none of
`scripts/acceptance-lib.sh`'s functions, where sandbox-lab's calls them 155 times. Its teardown is
its own: it stops the three processes of each node by pid and unmounts lazily, where sandbox-lab's
stops each node checked, kills what still runs from the scratch filesystem, stops the egress
workers whose units the run's own records name, unmounts and fails if the mount is busy, and
removes the node's cgroup tree and its network names (hub namespace, links, nft tables) as the
node's log names them. Over the 23 cells from `j-c20-1` to `n-c20-1` on the lab that left:

| Left | Count |
|---|---:|
| Egress worker units (about 43 a cell), each holding its cell's lazily unmounted scratch | 988 |
| Node cgroup trees, empty | 60 |
| Hub namespaces made by the first cell and reused by every later one, with each cell's guest links in them | 2, of 52,138 and 49,476 links |

A cell after the first creates its guests' links in a namespace already holding every earlier
cell's, so the later cells' numbers may carry it. The library's own copy of the egress stop would
not have helped: it takes a unit for `agentrun-egress-<uuid with dashes>.service`, where the node
names it `agentrun-egress-<32 hex digits>.service`.

### The second pass: whole-file copies

Each script below now starts as a whole copy of sandbox-lab's file, then takes only the renames
and AgentRun's real names, routes and fields. A step whose subject AgentRun lacks stays in place,
calls `acc_unported` with what is missing, and fails the run, so no drill passes over a gap.

| Area | Files (AgentRun / sandbox-lab lines) |
|---|---|
| Library | `acceptance-lib.sh` 1,915 / 1,803 (all 88 functions), `acceptance-env.sh` 308 / 244, `doctor.sh` 239 / 238 |
| Cold bench | `origin-populations.sh` 2,105 / 2,017 (sandbox-lab's teardown), `host-memory.sh`, `trace-latency.sh`, `origin-population-batch.sh`, `fetch-counters.py`, `external-origin-clean.py`; the bench's restart, publish-beside and verify-recapture modes |
| Memory | `paged-checkpoint-acceptance.sh` 1,467 / 1,365, `hydration-acceptance.sh` 897 / 823 |
| Network | `native-egress-acceptance.sh` 1,510 / 1,532, `native-epoch-acceptance.sh` 586 / 580, the egress protocol, worker and collision probes |
| Node features | class, disk-pressure, guest-health, scratch-disk, capture-trim, sentry, cloudhv, cloudhv-driver drills, `cloudhv-fs-lib.sh`, `install-cloud-hypervisor-build.sh` |
| Templates | overlay-template 822 / 716, oci-template 333 / 310, managed-template 1,097 / 1,060, aio 424 / 390, `aio-templates.sh`, `aio-probe.py`, `aio-business-images.py` |
| Managed cell | `managed-cell-acceptance.sh` 7,129 / 6,869, its warm, e2b, fault, burst and replica sub-drills, `replica-acceptance.sh`, the e2b conformance suite, `agent-exec.py`, `tls-certs.sh`, `validate-exposition.py`, `toolkit-guest-measure.py` |

Still being copied: the deploy examples every drill starts its node from
(`deploy/agentrund.example.toml`, `deploy/deny.always.example`, `deploy/api-server.example.toml`
and the collector, proxy and policy examples), the preparation of an immutable Firecracker and
guest-kernel pair (`install-firecracker-build.sh`, the kernel's recipe digest, the prepare
scripts), and then `regression.sh`, `ci.sh` and `linux-suites.sh` whole.

Product defects the copies found, fixed:

- `agentrun_native_marks_remaining` was never set, so a drill's check of it passed on nothing.
- The tools drive installed the sentry under a name neither the agent nor the OCI runtime looks for.
- `agentrund` wrote terminal colour into its log files and ignored the log settings: it now logs
  through the workspace's one style, the network process and egress workers through the lossy
  writer, as sandbox-lab's do.
- A release of a checkpoint a paused sandbox stands on was refused. As in sandbox-lab, the row
  goes and the files stay with the sandbox until it ends. Custody, replica and memory-encode holds,
  which the blanket refusal had covered, are now checked by name.
- A startup build's image was kept as its chain's flat image only once a publication encoded it
  or after a restart. As in sandbox-lab, it is linked as soon as the build's recording ends.

About 120 smaller gaps (log lines, metrics, CLI commands, wire fields, bench binaries) are each
named where a drill calls `acc_unported`.

### The application burst in the acceptance (`r1.burst.1000`, 2026-12-13)

`r1.burst.1000` is the Rust scenario closest to sandbox-lab's application burst
(`scripts/aio-populations.sh` with `sandbox-bench-aio-burst`, step 1,000). Until
`aio-populations.sh` itself is copied, the scenario is aligned with it as far as it goes. Its
numbers and their gap are issue 0238.

| | Now as sandbox-lab's | Still different |
|---|---|---|
| Arms, templates, guest size | `spread` (twenty templates in turn) and `one`; 2 vCPUs, 4 GiB; checkpoints after the guests settle | none |
| Times | create (API answer), ready (gateway ping through ingress), usable (shell and business id); connections stand before the burst | `--connect-in-burst` is not offered |
| After the burst | 120 s idle, each guest's own mark, 1,000 deletes at once | `--verify-instances` is partly covered by the mark check |
| Disks | two data directories, one on each NVMe (`AGENTRUN_ACCEPTANCE_DATA_DISK`), as `DISKS=2` | none |
| Page cache | each arm runs `cold` and `first-reads`: every file of the node evicted, then for `first-reads` each flat image's `read_first` runs read back in | sandbox-lab drops the host's whole page cache (`drop_caches`); the scenario evicts only the node's own files (`POSIX_FADV_DONTNEED`), because the lab host is shared. The `whole` mode is not offered |
| Starts lane | `node.lanes.starts = 256` | none |
| Per-arm phases | none | sandbox-lab scrapes the control process before and after each arm (`arm_phases`: lane wait, operation and phase histograms, reads ahead) |
| Build | none | sandbox-lab's drills build `--release`. The Rust acceptance runs the `agentrund` beside its test binary, a debug build, because its kill points break on function symbols, which the release profile strips (issue 0137) |

The last row is likely the largest. A burst measured on an unoptimized node compares with no
number of sandbox-lab's (issue 0238).

## Acceptance

- [ ] `agentrun-bench` reproduces sandbox-bench's levels, burst and density flag for flag.
- [ ] `agentrun-bench-origin-restore` and `scripts/origin-populations.sh` reproduce the reference
      cells (1, 4, 8, 20, 128 checkpoints; head, hot, full).
- [ ] The 36 drills run against AgentRun with sandbox-lab's steps and assertions.
- [ ] Each reference number is measured on the lab with the copied command line and beaten.

## Restored from feat/align

This record was issue 0200 on feat/align (`d520c429`). The rebuild of feat/align onto main (`3d02b73`) dropped
the file, and another branch has since taken its number, so it is restored here as 0235. The text above is
feat/align's, word for word, with its own number and its references to issues 0201 and 0203 renumbered (0236 and
0238). It describes feat/align's scripts and benches. Main does not take the second pass's way: its scripts
follow sandbox-lab's scenarios by design, not as whole-file copies (below).

## What main's scripts carry now

Main's scripts follow sandbox-lab's scenarios by design. Each drill takes sandbox-lab's steps, parameters,
flags, defaults and metric definitions, under AgentRun's names (`agentrund`, `AGENTRUN_*`, `ar1-` ids,
`agentrun-vmm`, `agentrun-pop/`; the four `SANDBOX_*_TOKEN` names the binaries read stay). A step AgentRun
cannot take yet stays in place and fails as `acc_unported` with what is missing, never a silent skip, a note
or a PASS. A status check names the one code the API answers. Main's own additions stay: additive checks,
safer host handling, the run's report files. A drill is held to the scenario, not to sandbox-lab's text, so
the second pass's line counts and a per-file diff against sandbox-lab are not this record's measure; the
lab run of `scripts/regression.sh` beside sandbox-lab's is.

The scripts repair of 2026-12-17 brought main's scripts to that:

| Area | What the scripts now do |
|---|---|
| Library | `acc_overlay_digest` reads a template's manifest digest from the encoder's report and dies when there is none. The scratch filesystem is ext4 with its lazy init off and no discard, on a loop device that reads directly (`losetup --direct-io=on`, checked in `/sys/block/loopN/loop/dio`); a failure undoes what the call made, then dies. `acc_vmm_accounts` makes the `agentrun-vmm` group from `deploy/systemd/agentrun.sysusers.conf` and gives it `/dev/userfaultfd` (0660); every node start calls it |
| The cell's sub-drills | burst, fault, warm and e2b register their template from `acc_overlay_digest` and require 201; a drill that cannot register its template dies |
| Deletes | every DELETE carries an `Idempotency-Key` and expects 200; the fault drill fails when a delete answered otherwise or a sandbox of its template is left after it |
| Exact codes | each `status_is` and `acc_expect` names one code; `scripts/verify.py`'s shell gate refuses an alternation such as `'200\|202'` |
| Steps that all run | hydration and paged-checkpoint run every step; a step dies only where a later one needs what it failed to make |
| Failing checks | capture-trim fails a pause that logged no trim (read from `agentrun_capture_trim_bytes_total` and the `capture_trim` phase) and a zero delta; `egress-worker-resources.sh` fails when a worker's metrics socket cannot be read; native-egress fails when a guest gets any ICMP answer, or can send ICMP at all; overlay-template checks the row its source writes in the direct subtree |
| Guest sizes | sandbox-lab's: 1 vCPU and 512 MiB, 1 GiB for capture-trim and sentry's boot |
| Replica | the idle step (spinner stopped for two periods and 10 s) and the rounds the guest's longest clock gap spans |
| Teardown | each single-node drill checks the exit logs of its node, remote and network processes, so a panic fails the run; every drill prints its unported steps |
| Managed cell | the run's order is sandbox-lab's (node 0 alone takes the first create, the snapshot source and both restores, then the other nodes join; a mode runs over the cell and exits); `ACC_NET_UNIT` defaults to 1; the tools release checks that each node holds a pushed drive, evicts it after its retirement and fetches it again; the resize checks the record, the memory mode and the guest's `MemTotal`; e2b's archived resume runs inline |
| Cold populations | `origin-populations.sh` takes sandbox-lab's flags and defaults (rtt 1,5,25; loss 0,0.1; 30 samples; the `agentrun-pop/` prefix) with its remote-process restart, and builds `populations.tsv` from the fields the bench writes; `origin-population-batch.sh` runs named cells on scratch images of their own; `trace-latency.sh` and `host-memory.sh` are libraries the run sources; `fetch-counters.py` prints sandbox-lab's columns, `-` where main has no series |
| Runner, CI and host | `regression.sh` picks a free KVM slot, builds the tools and e2b drives, and fails every Cloud Hypervisor drill without that VMM's kernel; `acceptance-env.sh`, run, is the node preparer (sourced, it still sets the drills' variables); `ci.sh` fails closed, names each gate it cannot run yet, and lints the windows-gnu and wasm32 targets; `linux-suites.sh` reports sandbox-lab's 20 suites; `doctor.sh` has sandbox-lab's host checks; `tls-certs.sh`'s certificates last 3650 days; the application image builder and probe are sandbox-lab's |
| Stubs | at sandbox-lab's step: cloudhv's best-effort ceiling (set, and held at each boot and restore) and its tools drive's store inode; paged-checkpoint's pager journal and the restore mappings of step 14; replica's round counts; sentry's supervised starts; the 50-guest workers' metrics; the managed cell's exit snapshots, Redis, warm-up, condemnation and metric-family steps; warm stock by node; e2b's generations; the managed template's pulls, deadlines and publication results; the cold populations' prefault, ublk copy and batch flags, node memory, inspections and `--verify-control-outage`; `ci.sh`'s eight gates with no tree to check |

Checks the scripts now make that fail on main until the product changes:

- A node holds no pushed tools image and evicts none (the control process's toolkit push): main's node targets
  keep templates only.
- The API server does not resize a sandbox's memory after a resume that names a size.
- A node answers an archived pause with 200 where the public API's contract says 202.
- An egress worker serves no metrics socket beside its management socket.
- A node counts no replica rounds by outcome (idle, captured) and logs no line of how a restore mapped its
  memory.
- The cold bench sends one rootfs realization (sandbox-lab's `any` needs both), reports no usable time for a
  burst's restores and no pager peak.

Not run: no drill of this repair has run on the lab or on a KVM host; `shellcheck` is not installed where
the repair ran.
