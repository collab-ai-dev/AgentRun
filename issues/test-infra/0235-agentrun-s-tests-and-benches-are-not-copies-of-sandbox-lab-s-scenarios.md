---
id: 235
title: "AgentRun's tests and benches are not copies of sandbox-lab's scenarios, so no number or verdict compares with sandbox-lab's"
type: test-infra
labels: [type/test-infra, area/harness, priority/p0, needs/x86-kvm]
status: in-progress
opened: 2026-12-12
milestone: none
---

## Summary

The owner's rule: every test and bench of AgentRun follows sandbox-lab's scenario, with the same flags, defaults, steps,
assertions, timed intervals and report fields, and AgentRun then does better than sandbox-lab on it. A scenario is followed by its
purpose, not copied as a file: each drill takes sandbox-lab's steps and checks under AgentRun's names, and a step AgentRun cannot
take yet fails by name. When this record was opened none did. The bench crate's one binary ran CRC cases, and the acceptance
harness (`crates/tools/bench/tests/acceptance`) measured and judged in shapes of its own. Its numbers were compared with
sandbox-lab's evidence as though the scenarios matched.

In progress: the main repair on feat/vmtest. The drill scripts follow sandbox-lab's scenarios since fcd3e8b, and the product gaps
they found are closed in 10626cd; the levels and the cold populations take sandbox-lab's flags, defaults and assertions since
7569e55; `r1.burst` runs sandbox-lab's `whole` page-cache arm and splits a guest's idle cost by part since 715d4db, and the origin
populations take warm bursts. What is left: the levels and benches AgentRun cannot run yet (each refused by name), the application
burst's bench, a run of every drill and bench on the lab host beside sandbox-lab's, and the lab checks that issues closed on
their code and tests left to that run (the last criterion).

## What is not validated

### The performance scenarios

| sandbox-lab | AgentRun today | Differences that move the number |
|---|---|---|
| `sandbox-bench --level template\|snapshot\|warm\|exec` (30 samples, 3 warm-up, 2 vCPU / 2 GiB, native network on every create) | `r1.measure.levels` | network off unless asked; 1,000 exec samples; warm as a tenant create the node refills, not a take of stock nothing refills; waits for a full process pool; no authority or baseline |
| `--level snapshot --samples 256 --concurrency 32 --pool-size 4` (1,909 and 1,943 a second, Firecracker) | the levels' burst | refusals retried and failures tolerated where the first error aborts; the rate window opens at a create's answer, not a completion after its kill; stocks newer than the reference's (refill 8, no ready leaves) |
| `--level density` (one batch of 16, 3 warm-up batches, 20 s sleeps) | the levels' density | 16 single creates, no warm-up, stable-reading waits, no batch time |
| `scripts/origin-populations.sh` reference cell: 1,000 restores at once, 1 to 128 checkpoints, a 1 GiB guest that wrote 128 MiB, heads pushed to the consumer first, a MinIO origin 1 ms away, restores straight to the node's `:restore`, connections opened first, one burst a fresh cell, `restore_us` to the last answer | `r2.cold-restores` | nothing held; 512 MiB guests writing 64 MiB; a filesystem origin; restores through the cell; connections opened in the burst; two bursts on one cell; read-back on; headline "ready" includes a first exec |
| placed bursts, the application burst (`scripts/aio-populations.sh`), churn, sandboxed exec, egress load, local disk and some 55 micro-benches | none, or `r1.burst.1000` as a pass/fail cousin | everything: no AgentRun bench measures them |

Until each is followed, no AgentRun number in these rows decides anything against sandbox-lab's (`docs/implementation/benchmarks.md`:
a figure measured another way is reported and decides nothing).

### The acceptance drills

sandbox-lab's verdicts are the 36 drills of `scripts/regression.sh`, each a `*-acceptance.sh` script
on a standalone node or a managed cell. AgentRun's scenarios map to them loosely: most ask
differently, many ask more, several drills have none. On feat/align, of the twelve scenarios Firecracker
failed on the lab, four recorded a part they did not run as a fault and so failed on every run
(`r1.burst.1000`, `v05.partial-writes`, `v08.relief-across-filesystems`,
`further.03-guest-health`); five more (the `v03`, `v05`, `v08`, `v09` vectors) are real-guest tests
of what sandbox-lab checks only in crate tests; the rest ask more or differently than the drill they
stand for (`further.02`, `.06`, `.11`, `.12`, `.14`).

The runner's port on feat/vmtest lists the 36 (`REG_DRILLS` in `scripts/regression.sh`), each with its script in the tree:
`linux-kvm`, the managed cell and its warm, join, collection, migration and e2b modes, the template drills, paged and hydration
memory, native egress and epochs, disk pressure, class, guest health, sentry, scratch disk, capture trim, the Cloud Hypervisor
variants, and `aio`.

## Current environment and why it falls short

### The benches

feat/align's first pass ported these, each following sandbox-lab's bench of the same name:

`agentrun-bench` (levels `warm`, `snapshot` with its burst, `template`, `exec`, `supply`, `density`,
`arrival`), `agentrun-bench-baseline`, `agentrun-bench-crc` (the former case runner),
`agentrun-bench-origin-restore`, `scripts/origin-populations.sh`, `scripts/host-memory.sh` and
`scripts/lab/levels.sh`: flags, defaults, refusals, statistics, report fields and log lines as
sandbox-lab's, with the environment's names and the API's routes changed. On feat/align they were built, linted and
unit-tested (72 + 28 + 31 tests); no node ran them there.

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

Main's rebuild (`3d02b73`) kept the binaries but lost much of their alignment:

| Bench | What main changed or lost |
|---|---|
| Levels | `supply`, `density`, `warm`, `arrival` and the burst's rate redefined; the SDK's default retry kept where sandbox-lab sets none; the `snapshot` level's build and assertions, the no-stock check, the target gate and the baseline band (10 runs at least, pressure stall information) gone; flags renamed and defaults changed; tests from 22 to 9 (arguments), 20 to 5 (report) and 14 to 6 (baseline), the run and stock tests deleted |
| Cold populations | `scripts/origin-populations.sh` passed `--remote-memory <backend>` to a flag that takes no value, so every cell failed to parse; it read `restore_us.p50` and `burst_restore_us.*`, which nothing wrote; Cloud Hypervisor refused and Firecracker hard-coded; placed creates not sent as `TryCreate`; `--verify-recapture` without its digest, warm bursts and the outage mode refused; checkpoints made once for all rounds, so later rounds were not cold; the stage and pager figures gone; reads with `cat`, not direct `dd`; defaults changed (samples 30 to 1, checkpoints from the concurrency to 1, the fill from half the guest to 128 MiB); tests from 38 to 16 |

7569e55 brings both back to sandbox-lab's: the levels follow the design's definitions with client retries off, the `snapshot`
level restores the startup snapshot, each level checks that no stock serves it, and the target gate and the baseline band (at least
10 exclusive reports) return; the cold populations take the realizations `served`, `assembled` or `any` and both VMMs, sandbox-lab's
defaults (1 warm-up, 30 samples, one fresh checkpoint per restore, a fill of half the guest), a read-back with direct `dd` and a
SHA-256 per fill, the outage and recapture checks, placed creates over a placement channel, and a summary the script's tables read.
The tests the rebuild dropped are back (origin 16 to 40; the levels' arguments, report, baseline, run and stock).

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

### The scripts on feat/vmtest

feat/align went on to a second pass that started each script as a whole copy of sandbox-lab's file (the library 1,915 lines
against sandbox-lab's 1,803, `managed-cell-acceptance.sh` 7,129 against 6,869). The owner's direction since is to follow each
scenario by its purpose, not to copy its file. The second pass found five product defects, fixed
on feat/align and carried by main's rebuild: `agentrun_native_marks_remaining` was never set; the tools drive installed the sentry
under a name neither the agent nor the OCI runtime looks for; `agentrund` wrote terminal colour into its log files and ignored the
log settings; a release of a checkpoint a paused sandbox stands on was refused (the row now goes and the files stay with the sandbox
until it ends, and custody, replica and memory-encode holds are checked by name); and a startup build's image was linked as its
chain's flat image only after a publication or a restart (it is now linked as the build's recording ends).

Main's scripts follow sandbox-lab's scenarios by design. Each drill takes sandbox-lab's steps, parameters,
flags, defaults and metric definitions, under AgentRun's names (`agentrund`, `AGENTRUN_*`, `ar1-` ids,
`agentrun-vmm`, `agentrun-pop/`; the four `SANDBOX_*_TOKEN` names the binaries read stay). A step AgentRun
cannot take yet stays in place and fails as `acc_unported` with what is missing, never a silent skip, a note
or a PASS. A status check names the one code the API answers. Main's own additions stay: additive checks,
safer host handling, the run's report files. A drill is held to the scenario, not to sandbox-lab's text, so
the second pass's line counts and a per-file diff against sandbox-lab are not this record's measure; the
lab run of `scripts/regression.sh` beside sandbox-lab's is.

The scripts repair of 2026-12-17 (committed on feat/vmtest in fcd3e8b) brought the scripts to that:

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

### The application burst in the acceptance

`r1.burst.1000` is the Rust scenario closest to sandbox-lab's application burst
(`scripts/aio-populations.sh` with `sandbox-bench-aio-burst`, step 1,000). Until
`aio-populations.sh` itself is copied, the scenario is aligned with it as far as it goes. Its
numbers and their gap are issue 0238.

| Part | Now as sandbox-lab's | Still different |
|---|---|---|
| Arms, templates, guest size | `spread` (twenty templates in turn) and `one`; 2 vCPUs, 4 GiB; checkpoints after the guests settle | none |
| Times | create (API answer), ready (gateway ping through ingress), usable (shell and business id); connections stand before the burst | `--connect-in-burst` is not offered |
| After the burst | 120 s idle, each guest's own mark, 1,000 deletes at once | `--verify-instances` is partly covered by the mark check |
| Disks | two data directories, one on each NVMe (`AGENTRUN_ACCEPTANCE_DATA_DISK`), as `DISKS=2` | none |
| Page cache | each arm runs `cold`, `first-reads` and `whole`: every file of the node evicted, then for `first-reads` each flat image's `read_first` runs read back in, and for `whole` every extent each flat image holds data in (since 715d4db) | sandbox-lab drops the host's whole page cache (`drop_caches`); the scenario evicts only the node's own files (`POSIX_FADV_DONTNEED`), because the lab host is shared |
| Starts lane | `node.lanes.starts = 256` | none |
| Per-arm phases | none | sandbox-lab scrapes the control process before and after each arm (`arm_phases`: lane wait, operation and phase histograms, reads ahead) |
| Build | none | sandbox-lab's drills build `--release`. The Rust acceptance runs the `agentrund` beside its test binary, a debug build, because its kill points break on function symbols, which the release profile strips (issue 0137) |

The last row is likely the largest. A burst measured on an unoptimized node compares with no
number of sandbox-lab's (issue 0238).

The table is the scenario of 2026-12-13. Since 7569e55 the scenario also probes usable through the image's shell service as
sandbox-lab does, opens a connection for each create before the clock starts, sends each create once, and checks that each
guest was served from its startup checkpoint.

## Required environment

- The x86_64 KVM lab host with two NVMe disks, no other node or VMM during a measured run (an exclusive host, or the run's authority
  is `shared`), and release builds of `agentrund` and the benches.
- For the cold populations: two nodes, a MinIO origin behind a delay emulator (1 ms for the reference cell), scratch on host NVMe,
  as `docs/implementation/benchmarks.md` ("1,000-restore populations") sets them.
- sandbox-lab's tree and command lines beside AgentRun's on the same host, so each number has its reference measured on the same
  host class.
- For the drills: the kit environment (`scripts/acceptance-env.sh` run as the node preparer), a free KVM slot for each lane, the
  tools and e2b drives, and a Cloud Hypervisor guest kernel for the Cloud Hypervisor drills.

## Evidence

### The copied cold cell on the lab

Four faults of the copy kept the first cells from a number, each fixed and on the lab before the
next cell: a forwarding key in hex (the node takes 32 bytes of unpadded base64url), a fill with
busybox `head -c 128M` (the guest's `head` takes bytes), a push naming the template by name and
all of a burst's checkpoints under it (a target is an artifact id of at most 8 startups), and a
release before the paused source ended. Since `j-c20-3` every cell measures (1,000 restores of
20 checkpoints in 1.31 to 1.35 s on J and K, against sandbox-lab's 351 to 370 ms; the counters
and the cause are issue 0236's).

### The cold cell's teardown

On feat/align's first pass, `scripts/origin-populations.sh` was 1,241 lines against sandbox-lab's 2,017, and named none of
`scripts/acceptance-lib.sh`'s functions, where sandbox-lab's calls them 155 times. Its teardown was
its own: it stopped the three processes of each node by pid and unmounted lazily, where sandbox-lab's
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

### Product gaps the drills found

The drill scripts of fcd3e8b made these checks, each a product gap that failed until the product closed it:

- A node holds no pushed tools image and evicts none (the control process's toolkit push): main's node targets
  keep templates only.
- The API server does not resize a sandbox's memory after a resume that names a size.
- A node answers an archived pause with 200 where the public API's contract says 202.
- An egress worker serves no metrics socket beside its management socket.
- A node counts no replica rounds by outcome (idle, captured) and logs no line of how a restore mapped its
  memory.
- The cold bench sends one rootfs realization (sandbox-lab's `any` needs both), reports no usable time for a
  burst's restores and no pager peak.

10626cd closes the first five: the node holds and evicts pushed tools images and kernels, a resume that names a size is resized
or refused above the tenant's ceiling, an archived pause answers 202 with its operation, each egress worker serves its metrics on
a private socket, and replica rounds are counted by outcome with a restore logging how it mapped its memory. 7569e55 closes the
sixth: the cold bench takes the realizations `served`, `assembled` or `any`, times a burst's restores to a first guest command,
and reports the remote process's peak (VmHWM, Pss, threads).

### The drills on a KVM host, 2026-12-26

40 of the 44 drills ran on one shared host that is itself a virtual machine (x86-64, 12 CPUs, 62 GB, one virtual disk), with the VMMs and
kernels built from the same tree. The table holds the last run of each: 7 drills at a581d378, the others at 33ffdd0b, and `aio`, `class`,
`oci-template`, `overlay-template` and `sentry` again at b9b366ef. No step failed in any of them.

| Verdict | Drills |
|---|---|
| PASS (24) | `aio`, `capture-trim`, `cell`, `cell-burst`, `cell-cloudhv`, `cell-fault`, `cell-host-loss`, `cell-join`, `cell-lifecycle`, `cell-postgres`, `cell-renewals`, `cell-replicas`, `cell-store`, `cell-warm`, `class`, `disk-pressure`, `hydration-device`, `hydration-remote`, `native-egress`, `native-epoch`, `oci-template`, `overlay-template`, `paged-device`, `paged-flat` |
| PARTIAL (16), with the steps that count as unported (`scripts/unported-steps.tsv`) | `capture-trim-served` 1, `cell-collection` 1, `cell-migration` 7, `cell-migration-cloudhv` 7, `cell-migration-held` 7, `cell-migration-s3` 7, `cloudhv` 9, `cloudhv-driver` 1, `cloudhv-served` 27, `guest-health` 7, `linux-kvm` 5, `linux-kvm-cloudhv` 5, `managed-template` 5, `scratch-disk` 3, `sentry` 9, `sentry-cloudhv` 9 |
| SKIP (4) | `cell-e2b`, `cell-e2b-cloudhv`: another program of the host holds port 443. `paged-device-cloudhv`, `paged-flat-cloudhv`: the host has active swap |

The `ci` item ran at 1bf2167d: 36 gates passed, 7 are not ported yet, and `tests` and `store-postgres` failed. After the repairs both pass:
`store-postgres` at c2798643 (517 tests), `tests` at 33ffdd0b (11,682 passed, 0 failed, 65 ignored).

Not shown by these runs: a comparison with sandbox-lab, whose drills did not run on this host; a figure of performance, since the host is
shared; and the whole list at one commit. The commits after b9b366ef change a field of a standalone node's list and the tests' own scripts:
on this host only `class` ran after them, with the binaries of b9b366ef. The nodes of these runs kept 64 idle VMMs each in two lanes and
the shipped 1,024 to 2,048 in one; since ff1aa514 a drill's node keeps 8.

### The Rust acceptance on main

Main's lab run of the Rust acceptance on 2026-12-17 (with the P0 patch), 132 scenarios on each backend: 81 passed on both; 17
failed on both; 13 failed on Cloud Hypervisor alone (12 passed and 1 was ignored on Firecracker); 3 failed on Firecracker alone (1
passed and 2 were ignored on Cloud Hypervisor); and 18 were ignored on one backend or both and failed on neither.
Among those that failed, `r1.burst.1000` gave no answer within 3,600 s on either backend (issue 0238), and `r2.cold-restores` on
Cloud Hypervisor failed its two bursts (issue 0233). These are the harness's own shapes, not sandbox-lab's drills.

## Proposed next steps

1. Finish the benches: the levels `agentrun-bench` still refuses by name (`sandboxed-exec`, `data-plane-exec-rtt`, the three
   managed-cell levels, `virtio-fs-lifecycle` and the rest of its list), each once the product has what it reads; then the
   application burst (`scripts/aio-populations.sh` with its bench), the placed burst, churn and the rest of the catalog.
2. Keep the drills following sandbox-lab's scenarios by purpose: the same steps and assertions against AgentRun's node and cell,
   each missing step failing as `acc_unported` with its reason; keep AgentRun's scenarios that ask more as its own extensions,
   outside the parity verdict.
3. Run each on the lab with sandbox-lab's command lines on release builds, quote only like-for-like numbers, and improve AgentRun
   until it beats each.

## Acceptance criteria

- [x] `agentrun-bench` takes sandbox-bench's flags and defaults for the levels `warm`, `snapshot` (with its burst), `template`,
      `exec`, `supply`, `density`, `arrival` and `fanout`, and refuses each other level by name (7569e55).
- [ ] `agentrun-bench` runs every level sandbox-bench runs.
- [ ] `agentrun-bench-origin-restore` and `scripts/origin-populations.sh` reproduce the reference cells (1, 4, 8, 20, 128
      checkpoints; head, hot, full).
- [x] The 36 drills follow sandbox-lab's steps and assertions, each step AgentRun lacks failing by name (fcd3e8b).
- [ ] The 36 drills run against AgentRun on the lab host, with `scripts/regression.sh`'s verdict table beside sandbox-lab's.
- [ ] Each reference number is measured on the lab with the same command line and beaten.
- [ ] The repair's lab run settles the lab checks of the issues closed on their code and tests: 0226 (with a stock of 16,
      `AGENTRUN_ACCEPTANCE_POOL=16`, the functional acceptance fails no scenario it passes without one, on both backends),
      0229 (`cargo test -p agentrun-daemon --lib` passes ten runs in a row), 0231 (`r2.cold-restores` reads a cold guest's
      memory back as fast on Firecracker as on Cloud Hypervisor), 0232 (`r1.restart.p3-pause-at-checkpoint-return` passes on
      Firecracker), 0233 (`r2.cold-restores` places all 1,000 restores on both backends, each sent once), 0237
      (`v03.cancellation` passes on both backends, with no panic in any node log) and 0240 (`r1.burst.1000` on Firecracker
      reads every guest's mark and usable answer over a full run).

## References

- Design: `docs/implementation/benchmarks.md` (the method, its authority and the catalog), `docs/provenance.md` (what came from
  sandbox-lab, and the M-rows), `docs/implementation/acceptance.md`.
- Code: `crates/tools/bench/src/levels/`, `crates/tools/bench/src/origin/`, `crates/tools/bench/tests/acceptance/`, `scripts/`
  (`regression.sh`, `acceptance-lib.sh`, `origin-populations.sh`).
- Related: issues 0137, 0226, 0229, 0230, 0231, 0232, 0233, 0236, 0237, 0238, 0240.
- Found during the alignment work on feat/align, where it was issue 0200; restored on 2026-12-17 under its new number.
