# Issues

Problems and gaps recorded instead of chased: things that are hard to debug on the development Mac
(nested aarch64 virtualization in a Lima VM, x86_64 only under emulation), design gaps the code
stops short of, and validation that needs hardware this machine does not have. Each file is one
issue, shaped like a GitHub issue so it can be filed there later without rewriting.

This directory is not the design. The design is `docs/`, and it stays authoritative: an open design
question is recorded in `docs/decisions/open-questions.md`, and an issue tracks the work around it.

## Layout

| Path | Holds |
|---|---|
| `issues/bug/` | Behavior that differs from the design or from what a test expects |
| `issues/feature/` | A capability the design describes and the code does not build yet, or a gap the design leaves open |
| `issues/performance/` | A measured cost above its budget, a native baseline or a scenario's bound |
| `issues/test-infra/` | A test, gate or scenario that cannot run here, does not run where it should, or cannot be trusted |
| `.github/ISSUE_TEMPLATE/` | The four templates (`bug.md`, `feature.md`, `performance.md`, `test-infra.md`) and `config.yml` |

## Writing an issue

1. Take the next number: one sequence across all types (`ls issues/*/ | sort | tail -1`).
2. Copy the template of its type from `.github/ISSUE_TEMPLATE/`, replace GitHub's front matter with
   the issue front matter below, and fill every section; write "None" rather than deleting one.
3. Name the file `NNNN-short-slug.md`: four digits, then a few lowercase words joined by hyphens.
4. Add a row to the index below.

Rules for the body:

- One problem per issue; link related issues by number ("issue 0017").
- Cite code by repository-relative path and symbol (not line numbers, which drift), commits by
  short hash, design pages by path under `docs/` and section title. Paths are written as code
  spans, so the body reads the same in the repository and on GitHub.
- Separate what was observed from what is inferred; mark a hypothesis as one.
- Quote evidence in trimmed fenced blocks. No secrets, no absolute paths of one machine, no logs
  that exist only in a temporary directory: copy the lines that matter into the issue.
- English, concise, factual.

## Front matter

```yaml
---
id: 17                     # the number of the file name, without leading zeros
title: "A short imperative or descriptive title"
type: bug                  # bug | feature | performance | test-infra; matches the directory
labels: [type/bug, area/vmm, platform/aarch64, priority/p1, needs/x86-kvm]
status: open               # open | in-progress | closed
opened: 2026-12-04
milestone: M8              # M0 to M10, S1 to S10 (the sentry's steps), or none
# Only when closed:
# closed: 2026-12-20
# resolution: fixed in abc1234 | duplicate of 0003 | wontfix: reason | not reproducible on <host>
---
```

`labels` holds exactly one `type/*` and one `priority/*`, at least one `area/*`, and any
`platform/*` and `needs/*` that apply.

## Status lifecycle

```text
open --> in-progress --> closed (resolution)
  \_____________________/^
```

- **open**: recorded; nobody is working on it.
- **in-progress**: someone is working on it; the body names who or which agent.
- **closed**: add `closed` and `resolution` to the front matter. A fix names its commit; a
  duplicate names the issue it duplicates; `wontfix` and `not reproducible` say why and on what
  host. Closed issues stay in place (the number is never reused) and keep their row in the index.

## Labels

| Label | Meaning |
|---|---|
| `type/bug`, `type/feature`, `type/performance`, `type/test-infra` | The issue's type; same as `type:` and the directory |
| `area/sentry` | The sentry, its switcher, `sentry-oci`, `sentry-control` |
| `area/vmm` | The VMM drivers, the Firecracker and Cloud Hypervisor series, the jail |
| `area/node` | The node's control process, its engine, store and node API |
| `area/control-plane` | API servers, workers, placement, the control store |
| `area/guest` | Guest agents and guest images |
| `area/publication` | Encode, publication, chains, captures |
| `area/remote` | The remote process: remote reads, peers, closures |
| `area/harness` | Test harnesses, acceptance scenarios, `scripts/verify.py` |
| `area/kernel` | Guest and host kernels, the switcher kernel patch |
| `platform/aarch64`, `platform/x86_64`, `platform/macos` | Only seen on, or only matters on, that platform |
| `priority/p0` | Blocks a release or loses data; drop everything |
| `priority/p1` | Blocks a milestone or a release scenario |
| `priority/p2` | Should be fixed in the milestone; has a workaround or a limited reach |
| `priority/p3` | Nice to have, cleanup, or environment-only |
| `needs/x86-kvm` | Needs an x86_64 host with KVM |
| `needs/bare-metal` | Needs a non-nested host (bare metal) |
| `needs/real-kernel` | Needs a real kernel interface (not a fake, not emulation) |

## Filing on GitHub

The templates live where GitHub reads them, so the same forms serve new issues filed on GitHub
(`config.yml` turns off blank issues). To move a file here into a GitHub issue:

```sh
# Once: create the labels this directory uses.
grep -h '^labels:' issues/*/*.md | tr -d '[]' | sed 's/^labels: //' | tr ',' '\n' \
  | sed 's/^ *//' | LC_ALL=C sort -u | while read -r label; do gh label create "$label" --force; done

# Each issue: the body is the file without its front matter.
f=issues/bug/0001-cloud-hypervisor-guest-silent-on-nested-aarch64.md
title=$(sed -n 's/^title: "\(.*\)"$/\1/p' "$f")
labels=$(sed -n 's/^labels: \[\(.*\)\]$/\1/p' "$f" | tr -d ' ')
body=$(mktemp)
awk 'NR==1 && /^---$/ {fm=1; next} fm && /^---$/ {fm=0; next} !fm' "$f" > "$body"
gh issue create --title "$title" --label "$labels" --body-file "$body"
rm -f "$body"
```

Milestones are created on GitHub with `gh api repos/{owner}/{repo}/milestones -f title=M8` and
passed with `--milestone`. After filing, add the GitHub issue's URL to the file's front matter
(`github: <url>`) and keep the file as the record, or delete the file and its index row and let
GitHub be the record; do one or the other for all issues, not a mix.

## Index

| ID | Type | Title | Status | Priority | Milestone |
|---|---|---|---|---|---|
| [0001](bug/0001-cloud-hypervisor-guest-silent-on-nested-aarch64.md) | bug | Cloud Hypervisor v55 guest prints nothing and reads no disk on nested aarch64 | open | p1 | M8 |
| [0002](bug/0002-node-api-refuses-served-only-root.md) | bug | node-api start refuses a workload whose root realizations are served only | closed | p2 | M6 |
| [0003](bug/0003-in-place-resume-restart-application-not-stamped.md) | bug | An in-place resume with restart_application answers application_start: restored | closed | p2 | M3 |
| [0004](bug/0004-mock-vmm-tests-flake-under-load.md) | bug | Mock-VMM tests flake under heavy machine load: the mock VMM did not listen | closed | p3 | none |
| [0005](bug/0005-sentry-unit-tests-fail-under-rosetta.md) | bug | Three sentry unit tests fail when the x86_64 tests run under Rosetta | closed | p3 | M10 |
| [0006](feature/0006-rounds-for-restored-guests.md) | feature | Running-handoff rounds for restored guests | closed | p2 | M8 |
| [0007](feature/0007-rounds-need-page-granular-holes.md) | feature | Rounds beyond the first need a filesystem that shows holes page by page | closed | p3 | M8 |
| [0008](feature/0008-remote-process-round-encode-and-round-parts.md) | feature | Rounds: encode in the remote process, and place each round into the target's part | closed | p2 | M8 |
| [0009](feature/0009-sentry-bind-copies-share-guest-mount.md) | feature | Sentry: let a bind copy with its source's flags share the source's guest mount | closed | p3 | S5 |
| [0010](feature/0010-sentry-dump-parking-lot-locks-and-fault-frames.md) | feature | Sentry dump: list parking_lot lock waits, and write the fault handler's frames | closed | p3 | S8 |
| [0011](feature/0011-startup-checkpoint-build-remaining-parts.md) | feature | Startup checkpoint build: pmem images, hydration fill, backend shed, recorder, build role, build-node choice | closed | p2 | M7 |
| [0012](feature/0012-root-disk-export-reference-template-layers.md) | feature | Root-disk export: reference a registered template's layers, and capture a root served from a device | closed | p2 | M6 |
| [0013](feature/0013-guest-agent-own-sentry.md) | feature | Guest agent runs no sentry of its own; diagnostics list only OCI sentries | closed | p2 | M10 |
| [0014](feature/0014-toolkit-build-resend-by-worker.md) | feature | A toolkit build cannot be sent again by the worker (the source key is not kept) | closed | p3 | M7 |
| [0015](performance/0015-sentry-thousands-of-threads.md) | performance | Sentry: Processes.ThousandsOfThreads takes ~116 s against 13.8 s native under TCG | open | p3 | S9 |
| [0016](performance/0016-r3-handoff-moves-sparse-disk-densely.md) | performance | R3 handoffs move a 1 GiB sparse disk densely (~17 s import against a 20 s stop budget) | closed | p1 | M8 |
| [0017](test-infra/0017-real-x86-64-kvm-validation.md) | test-infra | Validate on real x86_64 KVM hardware: sentry gate, x86 VMM patches, Windows/macOS guests, PVM, MSI-X, burst and density | open | p1 | none |
| [0018](test-infra/0018-cpu-bound-scenarios-on-nested-vm.md) | test-infra | R1 burst.simulated-50 and R2 replica-loss are CPU-bound on the nested development VM | open | p2 | none |
| [0019](test-infra/0019-e2b-sdk-scenario-needs-real-template-images.md) | test-infra | R2 e2b.sdk on real Firecracker needs real EROFS/ext4 template images | closed | p2 | M7 |
| [0020](test-infra/0020-never-run-on-a-real-kernel.md) | test-infra | Code never run on a real kernel: guest DAMON reclaim, fstrim, /proc diagnostics, sentry dump and file answers | open | p2 | none |
| [0021](test-infra/0021-verify-gates-musl-and-upstream-tests-on-macos.md) | test-infra | verify.py gates musl and upstream-tests cannot run on a bare Mac | closed | p3 | M0 |
| [0022](test-infra/0022-mac-sleep-jumps-lima-wall-clock.md) | test-infra | The Mac sleeping makes the Lima VM's wall clock jump during long runs | closed | p3 | none |
| [0023](bug/0023-paused-handoff-target-recapture-over-memory-device.md) | bug | A paused handoff's target cannot pause a guest it restored over a memory device | closed | p1 | M8 |
| [0024](bug/0024-vmm-hangs-on-ublk-release-after-remote-process-ends.md) | bug | A VMM restored over ublk devices hangs on exit once its remote process is gone; the devices stay | closed | p2 | M8 |
| [0025](feature/0025-flat-memory-image-catalog.md) | feature | The node builds no flat memory image catalog: no reconcile, lease or eviction of flat images | closed | p2 | M2 |
| [0026](feature/0026-flat-memory-image-build.md) | feature | Flat memory image build: the settling loop's fill of a remote part remains | closed | p2 | M3 |
| [0027](bug/0027-later-handoff-candidate-restores-without-the-closure.md) | bug | A later candidate of a peers-only handoff restores without importing the closure | closed | p1 | M8 |
| [0028](test-infra/0028-rounds-differential-scenario-not-built.md) | test-infra | The rounds differential scenario has no acceptance implementation | closed | p2 | M8 |
| [0029](feature/0029-boot-line-reclaim-page-reporting-kernel-features.md) | feature | The cold boot's command line has no DAMON reclaim, page reporting or kernel features; a restore's hello no reclaim age | closed | p2 | M1 |
| [0030](feature/0030-firecracker-start-proofs-never-run.md) | feature | Most Firecracker start proofs never run: rounds, pagemap, read advice, discard, direct I/O and others stay off on a real node | closed | p1 | M1 |
| [0031](bug/0031-cross-node-restore-of-published-snapshot-faults.md) | bug | A published snapshot restored on another node faults one second after resume: the keeper closed its backings | closed | p1 | M3 |
| [0032](bug/0032-rounds-handoff-target-misses-guest-pages.md) | bug | A running handoff with rounds on real Firecracker loses guest pages: the target's VMM panics at resume | closed | p0 | M8 |
| [0033](bug/0033-paused-handoff-of-served-restore-stalls-at-target.md) | bug | A paused handoff of a guest restored over served devices stalls at the target after the closure's import | closed | p1 | M8 |
| [0034](bug/0034-layered-restore-capture-gives-back-layer-pages.md) | bug | A capture of a guest restored over memory layers gives back the pages its layers map: the next resume panics | closed | p0 | M1 |
| [0035](bug/0035-lower-dax-decided-but-never-used.md) | bug | Overlay images are never pmem although lower_dax is decided, and the pmem proof holds where DAX pmem ends the guest's VMM | closed | p1 | M7 |
| [0036](performance/0036-startup-base-writes-shed-pages-as-zeros.md) | performance | A startup build's base writes the pages its shed gave back as zeros: the shed shrinks its data, not its file | closed | p2 | M7 |
| [0037](bug/0037-registered-checkpoint-restore-elsewhere-opens-builders-files.md) | bug | A registered template's checkpoint restored on a node that lacks the template opens the capturing node's tools image | closed | p1 | M7 |
| [0038](bug/0038-simulated-migration-with-rounds-never-publishes-without-holes.md) | bug | A simulated migration with rounds never publishes its held capture on a filesystem that shows no holes | closed | p1 | M3 |
| [0039](feature/0039-pushed-startup-checkpoints-lay-out-and-hydration.md) | feature | Pushed startup checkpoints are neither laid out nor hydrated: no node but the builder holds a pushed chain whole | closed | p2 | M7 |
| [0040](feature/0040-hydration-pass-derives-only-pushed-memory-jobs.md) | feature | The hydration pass derives only the pushed startup checkpoints' memory jobs | closed | p3 | M7 |
| [0041](bug/0041-stopped-managed-node-engine-never-freed.md) | bug | A stopped managed node's engine and store are never freed: its archive calls hold the interfaces that hold the engine | closed | p1 | M3 |
| [0042](feature/0042-peer-discovery-states-no-inventory-and-answers-no-hints.md) | feature | Peer discovery states no provider inventory and answers no hints: a read finds peers only by seeds | closed | p3 | M6 |
| [0043](feature/0043-hydration-hot-data-readiness-and-queue.md) | feature | Hydration's hot data, a held checkpoint's readiness and the queue's kept places are not built | closed | p3 | M7 |
| [0044](feature/0044-template-holdings-state-no-readiness.md) | feature | Template holdings state no readiness: every flag a node reports is false | closed | p3 | M7 |
| [0045](feature/0045-a-served-disk-records-no-reads.md) | feature | A served disk records no reads: a startup checkpoint's disk chain carries no read record | closed | p3 | M7 |
| [0046](feature/0046-no-settling-loop-lays-out-a-pushed-disk.md) | feature | No settling loop lays out a served disk: a pushed checkpoint's flat disk is never settled | closed | p3 | M7 |
| [0047](feature/0047-the-held-index-forgets-nothing-and-states-no-documents.md) | feature | The held index forgets nothing, and the provider inventory states no chain documents, roots or bindings | closed | p3 | M6 |
| [0048](feature/0048-the-agents-sentry-sees-no-mount-but-the-root.md) | feature | The agent's sentry sees no mount but the tenant's root: the view is never synchronized | closed | p2 | M10 |
| [0049](feature/0049-held-index-forgetting-and-peer-reads-of-roots-and-documents.md) | feature | The held index forgets nothing on deletion, and no read finds a root or a chain document through a peer | closed | p3 | M6 |
| [0050](feature/0050-a-sentry-guests-requests-resolve-no-path-in-the-tenant-tree.md) | feature | A sentry guest's requests resolve no path within the tenant tree: mounts, placeholders and files land in the guest's own root | closed | p1 | M10 |
| [0051](feature/0051-no-deletion-path-reclaims-what-a-node-holds-for-its-peers.md) | feature | No deletion path reclaims what a node holds for its peers: imports, unnamed layers and landed publications stay, and the held index forgets nothing | closed | p2 | M6 |
| [0052](feature/0052-no-restore-maps-a-remote-part.md) | feature | No restore maps a remote part: the planner's part rows, the part's descriptor and the fill of a part are not built | closed | p2 | M3 |
| [0053](bug/0053-x86-rounds-and-pagemap-proofs-harvest-an-idle-guest.md) | bug | Firecracker's rounds and pagemap proofs decide false on x86_64: the probe guest idles in the keyboard probe through both harvests | in-progress | p1 | M8 |
| [0054](bug/0054-cloud-hypervisor-restore-window-tests-panic-on-x86.md) | bug | Cloud Hypervisor patch 0030's restore-window tests panic on x86_64: their allocator has no IOAPIC interrupts | in-progress | p2 | M8 |
| [0055](bug/0055-failed-agentrund-start-prints-no-cause.md) | bug | A failed agentrund start prints only the step that broke; its cause is logged at debug level | in-progress | p2 | none |
| [0056](bug/0056-holes-probe-warns-on-every-fresh-node.md) | bug | The start's holes probe fails on every fresh node: the snapshots directory does not exist before the first capture | in-progress | p3 | M8 |
| [0057](test-infra/0057-real-acceptance-needs-node-accounts-and-one-scenario-at-a-time.md) | test-infra | Real-backend acceptance needs a network account per node and one scenario at a time; nothing sets up or says either | in-progress | p1 | none |
| [0058](test-infra/0058-binary-tests-proof-image-has-no-builder.md) | test-infra | The VMM binary tests' proof image has no builder: their booted-guest tests are skipped wherever nobody made one by hand | in-progress | p2 | none |
| [0059](test-infra/0059-e2b-sdk-scenario-ignores-the-sdk-cache-verify-builds.md) | test-infra | r2.e2b.sdk looks for the pinned SDK only under ~/.cache: it misses the venv verify.py builds under AGENTRUN_E2B_SDK_CACHE or XDG_CACHE_HOME | in-progress | p3 | none |
| [0060](test-infra/0060-workspace-tests-assume-the-development-host.md) | test-infra | Workspace tests fail on a root x86_64 host with a tmpfs /tmp and 240 CPUs: four tests assume the development host | in-progress | p2 | none |
| [0061](test-infra/0061-real-acceptance-fails-scenarios-it-cannot-run-there.md) | test-infra | Real-backend acceptance fails eleven scenarios it cannot run there instead of naming them simulated-only | in-progress | p2 | none |
| [0062](bug/0062-x86-startup-recorder-root-device-reads-nothing.md) | bug | On the x86_64 host the startup recorder's root device serves no read: no startup checkpoint's disk chain carries a recorded order | in-progress | p2 | M7 |
| [0063](bug/0063-cloud-hypervisor-default-boot-line-names-no-root.md) | bug | A Cloud Hypervisor node's default boot line names no root: every guest panics before its init | in-progress | p1 | M8 |
| [0064](bug/0064-cloud-hypervisor-capture-hands-the-jailed-vmm-files-it-cannot-reach.md) | bug | A Cloud Hypervisor capture and restore hand the jailed VMM files its account cannot reach: every capture fails on a node that runs as root | in-progress | p1 | M8 |
| [0065](bug/0065-cloud-hypervisor-restore-reads-the-host-cpu-profile-as-a-profile.md) | bug | A Cloud Hypervisor restore takes the saved "Host" CPU profile for a profile file and refuses every checkpoint of a node without one | in-progress | p1 | M8 |
| [0066](bug/0066-cloud-hypervisor-capture-seals-under-capture-not-the-checkpoint-name.md) | bug | A Cloud Hypervisor capture into the node's staging directory seals its drives as `capture.d<i>.cow`, so the node cuts the live writer again | in-progress | p1 | M8 |
| [0067](feature/0067-cloud-hypervisor-has-no-resize-proofs.md) | feature | Cloud Hypervisor has no start-up proof for vCPU resize or memory grow and shrink: every resizable sandbox is refused | in-progress | p2 | M8 |
| [0068](bug/0068-cloud-hypervisor-running-handoff-gives-no-diff-over-its-rounds.md) | bug | A Cloud Hypervisor running handoff never publishes: the driver names no diff over the rounds, so migration, evacuation and rounds-differential stall | in-progress | p1 | M8 |
| [0069](bug/0069-fresh-node-refuses-network-creates-before-its-first-egress-group.md) | bug | A node that just started refuses networked creates for want of an egress worker group: the cell places on it before its first group is prepared | in-progress | p2 | M8 |
| [0070](bug/0070-cloud-hypervisor-startup-image-writes-zero-pages.md) | bug | A Cloud Hypervisor startup image writes the guest's zero pages as data: its base is not sparse where the design says a page that reads as zero is a hole | in-progress | p2 | M8 |
| [0071](bug/0071-api-answers-a-node-rejection-without-its-detail.md) | bug | The API answers a node's rejection as invalid_request with its code only, and three retryable host faults ended in a 400 | in-progress | p2 | M8 |
| [0072](bug/0072-stocked-cloud-hypervisor-vmm-reaches-every-vm-directory.md) | bug | A stocked Cloud Hypervisor VMM's ruleset grants every VM directory of each delta root: it can read other VMs' group-readable deltas | in-progress | p2 | M8 |
| [0073](feature/0073-startup-snapshot-records-no-first-reads-of-its-images.md) | feature | A startup checkpoint records no first reads of its overlay images: a first start across nodes fetches each of their reads from the origin as the guest faults | in-progress | p2 | M7 |
| [0074](bug/0074-firecracker-capture-refused-when-system-and-data-dirs-are-apart.md) | bug | A Firecracker capture is refused where the system directory and the first data directory are different filesystems: its outputs are hard-linked into the run directory | in-progress | p1 | M8 |
| [0075](bug/0075-served-backing-close-stalls-past-its-wait-at-teardown.md) | bug | A served backing's close outlasts its 10 s wait when its VM ends: the remote process abandons its tasks, and the node's later closes are refused | in-progress | p2 | M8 |
| [0076](feature/0076-node-reads-no-cpu-template-catalog.md) | feature | A node reads no CPU template catalog: no node applies a CPU template, and Cloud Hypervisor writes no CPU profile file | in-progress | p2 | M8 |
| [0077](bug/0077-cloud-hypervisor-adopts-a-vmm-without-asking-it.md) | bug | Cloud Hypervisor adopts a VMM without asking it: a hung VMM is adopted, a paused VM is adopted running | in-progress | p2 | M8 |
| [0078](bug/0078-keeper-ends-a-restore-burst-run-its-open-listed-as-ended.md) | bug | A keeper ends runs of a restore burst: a backing whose open runs is listed as ended, or closed as unheld, and the verdict lands once the row runs | in-progress | p1 | M8 |
| [0079](bug/0079-remote-process-opens-no-sparse-chunk-cache.md) | bug | The remote process opens no sparse chunk cache: a hot fill keeps nothing, and every served device's miss fetches from the origin again | in-progress | p1 | M8 |
| [0080](feature/0080-head-and-hot-targets-are-pulled-and-decoded-whole.md) | feature | A template pushed at head or hot is pulled and decoded whole on every node: the levels hold what full holds, where sandbox-lab holds the head and the first reads | in-progress | p2 | M8 |
| [0081](bug/0081-a-settled-form-asked-at-a-level-that-cannot-hold-it-is-kept.md) | bug | A settled form asked at a level that cannot hold it is kept, not refused: flat_disk at head or hot, flat_memory below full | in-progress | p3 | M8 |
