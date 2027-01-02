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
| [0001](bug/0001-cloud-hypervisor-guest-silent-on-nested-aarch64.md) | bug | Cloud Hypervisor v55 guest prints nothing and reads no disk on nested aarch64 | closed | p1 | M8 |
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
| [0018](test-infra/0018-cpu-bound-scenarios-on-nested-vm.md) | test-infra | R1 burst.simulated-50 and R2 replica-loss are CPU-bound on the nested development VM | closed | p2 | none |
| [0019](test-infra/0019-e2b-sdk-scenario-needs-real-template-images.md) | test-infra | R2 e2b.sdk on real Firecracker needs real EROFS/ext4 template images | closed | p2 | M7 |
| [0020](test-infra/0020-never-run-on-a-real-kernel.md) | test-infra | Code never run on a real kernel: guest DAMON reclaim, fstrim, /proc diagnostics, sentry dump and file answers | closed | p2 | none |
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
| [0053](bug/0053-x86-rounds-and-pagemap-proofs-harvest-an-idle-guest.md) | bug | Firecracker's rounds and pagemap proofs decide false on x86_64: the probe guest idles in the keyboard probe through both harvests | closed | p1 | M8 |
| [0054](bug/0054-cloud-hypervisor-restore-window-tests-panic-on-x86.md) | bug | Cloud Hypervisor patch 0030's restore-window tests panic on x86_64: their allocator has no IOAPIC interrupts | closed | p2 | M8 |
| [0055](bug/0055-failed-agentrund-start-prints-no-cause.md) | bug | A failed agentrund start prints only the step that broke; its cause is logged at debug level | closed | p2 | none |
| [0056](bug/0056-holes-probe-warns-on-every-fresh-node.md) | bug | The start's holes probe fails on every fresh node: the snapshots directory does not exist before the first capture | closed | p3 | M8 |
| [0057](test-infra/0057-real-acceptance-needs-node-accounts-and-one-scenario-at-a-time.md) | test-infra | Real-backend acceptance needs a network account per node and one scenario at a time; nothing sets up or says either | closed | p1 | none |
| [0058](test-infra/0058-binary-tests-proof-image-has-no-builder.md) | test-infra | The VMM binary tests' proof image has no builder: their booted-guest tests are skipped wherever nobody made one by hand | closed | p2 | none |
| [0059](test-infra/0059-e2b-sdk-scenario-ignores-the-sdk-cache-verify-builds.md) | test-infra | r2.e2b.sdk looks for the pinned SDK only under ~/.cache: it misses the venv verify.py builds under AGENTRUN_E2B_SDK_CACHE or XDG_CACHE_HOME | closed | p3 | none |
| [0060](test-infra/0060-workspace-tests-assume-the-development-host.md) | test-infra | Workspace tests fail on a root x86_64 host with a tmpfs /tmp and 240 CPUs: six tests assume the development host and one Linux-only test never ran | closed | p2 | none |
| [0061](test-infra/0061-real-acceptance-fails-scenarios-it-cannot-run-there.md) | test-infra | Real-backend acceptance fails eleven scenarios it cannot run there instead of naming them simulated-only | closed | p2 | none |
| [0062](bug/0062-x86-startup-recorder-root-device-reads-nothing.md) | bug | On the x86_64 host the startup recorder's root device serves no read: no startup checkpoint's disk chain carries a recorded order | closed | p2 | M7 |
| [0063](bug/0063-cloud-hypervisor-default-boot-line-names-no-root.md) | bug | A Cloud Hypervisor node's default boot line names no root: every guest panics before its init | closed | p1 | M8 |
| [0064](bug/0064-cloud-hypervisor-capture-hands-the-jailed-vmm-files-it-cannot-reach.md) | bug | A Cloud Hypervisor capture and restore hand the jailed VMM files its account cannot reach: every capture fails on a node that runs as root | closed | p1 | M8 |
| [0065](bug/0065-cloud-hypervisor-restore-reads-the-host-cpu-profile-as-a-profile.md) | bug | A Cloud Hypervisor restore takes the saved "Host" CPU profile for a profile file and refuses every checkpoint of a node without one | closed | p1 | M8 |
| [0066](bug/0066-cloud-hypervisor-capture-seals-under-capture-not-the-checkpoint-name.md) | bug | A Cloud Hypervisor capture into the node's staging directory seals its drives as `capture.d<i>.cow`, so the node cuts the live writer again | closed | p1 | M8 |
| [0067](feature/0067-cloud-hypervisor-has-no-resize-proofs.md) | feature | Cloud Hypervisor has no start-up proof for vCPU resize or memory grow and shrink: every resizable sandbox is refused | closed | p2 | M8 |
| [0068](bug/0068-cloud-hypervisor-running-handoff-gives-no-diff-over-its-rounds.md) | bug | A Cloud Hypervisor running handoff never publishes: the driver names no diff over the rounds, so migration, evacuation and rounds-differential stall | closed | p1 | M8 |
| [0069](bug/0069-fresh-node-refuses-network-creates-before-its-first-egress-group.md) | bug | A node that just started refuses networked creates for want of an egress worker group: the cell places on it before its first group is prepared | closed | p2 | M8 |
| [0070](bug/0070-cloud-hypervisor-startup-image-writes-zero-pages.md) | bug | A Cloud Hypervisor startup image writes the guest's zero pages as data: its base is not sparse where the design says a page that reads as zero is a hole | closed | p2 | M8 |
| [0071](bug/0071-api-answers-a-node-rejection-without-its-detail.md) | bug | The API answers a node's rejection as invalid_request with its code only, and three retryable host faults ended in a 400 | closed | p2 | M8 |
| [0072](bug/0072-stocked-cloud-hypervisor-vmm-reaches-every-vm-directory.md) | bug | A stocked Cloud Hypervisor VMM's ruleset grants every VM directory of each delta root: a compromised VMM can read every other VM's group-readable deltas | closed | p2 | M8 |
| [0073](feature/0073-startup-snapshot-records-no-first-reads-of-its-images.md) | feature | A startup checkpoint records no first reads of its overlay images: a first start across nodes fetches each of their reads from the origin as the guest faults | closed | p2 | M7 |
| [0074](bug/0074-firecracker-capture-refused-when-system-and-data-dirs-are-apart.md) | bug | A Firecracker capture is refused where the system directory and the first data directory are different filesystems: its outputs are hard-linked into the run directory | closed | p1 | M8 |
| [0075](bug/0075-served-backing-close-stalls-past-its-wait-at-teardown.md) | bug | A served backing's close outlasts its 10 s wait when its VM ends: the remote process abandons its tasks, and the node's later closes are refused | closed | p2 | M8 |
| [0076](feature/0076-node-reads-no-cpu-template-catalog.md) | feature | A node reads no CPU template catalog: no node applies a CPU template, and Cloud Hypervisor writes no CPU profile file | closed | p2 | M8 |
| [0077](bug/0077-cloud-hypervisor-adopts-a-vmm-without-asking-it.md) | bug | Cloud Hypervisor adopts a VMM without asking it: a hung VMM is adopted, a paused VM is adopted running | closed | p2 | M8 |
| [0078](bug/0078-keeper-ends-a-restore-burst-run-its-open-listed-as-ended.md) | bug | A keeper ends runs of a restore burst: a backing whose open runs is listed as ended, or closed as unheld, and the verdict lands once the row runs | closed | p1 | M8 |
| [0079](bug/0079-remote-process-opens-no-sparse-chunk-cache.md) | bug | The remote process opens no sparse chunk cache: a hot fill keeps nothing, and every served device's miss fetches from the origin again | closed | p1 | M8 |
| [0080](feature/0080-head-and-hot-targets-are-pulled-and-decoded-whole.md) | feature | A template pushed at head or hot is pulled and decoded whole on every node: the levels hold what full holds, where sandbox-lab holds the head and the first reads | closed | p2 | M8 |
| [0081](bug/0081-a-settled-form-asked-at-a-level-that-cannot-hold-it-is-kept.md) | bug | A settled form asked at a level that cannot hold it is kept, not refused: flat_disk at head or hot, flat_memory below full | closed | p3 | M8 |
| [0082](test-infra/0082-real-backend-acceptance-leaves-51-scenarios-unrun.md) | test-infra | Real-backend acceptance leaves 51 scenarios unrun: 32 have no real body and 19 run only on the simulated backend, where sandbox-lab's drills cover most of them | closed | p1 | none |
| [0083](bug/0083-egress-never-refuses-a-destination-the-node-holds.md) | bug | The egress worker never asks whether the node holds a destination: a guest's allowed flow can reach the node's own addresses outside the deny set | closed | p1 | M8 |
| [0084](bug/0084-dns-servers-of-a-binding-are-never-checked.md) | bug | A network's DNS servers are bound unchecked: a node never refuses a server inside the deny set or at a node address | closed | p2 | M8 |
| [0085](feature/0085-disk-pressure-is-never-observed.md) | feature | Disk pressure is never observed: the guard's readings set no pressure level, nothing refuses `disk_full` at a watermark, no paused relief runs, and no `agentrun_disk_*` metric exists | closed | p2 | M8 |
| [0086](feature/0086-captures-never-trim-the-guest.md) | feature | Captures never trim the guest: a pause, snapshot or fork source sends no `fstrim`, so blocks the guest freed stay in its checkpoints, and no capture-trim metric or phase exists | closed | p2 | M8 |
| [0087](bug/0087-cell-never-serves-a-create-with-live-mounts-from-stock.md) | bug | A cell never serves a create with live mounts from warm stock: the API server skips the take and sends no mounts | closed | p2 | M8 |
| [0088](feature/0088-network-epoch-retirement-is-not-built.md) | feature | Network epoch retirement is not built: a node whose marks are spent refuses native creates until the host reboots | closed | p2 | M8 |
| [0089](feature/0089-a-node-uses-only-its-first-data-directory.md) | feature | A node uses only its first data directory: one delta root, no shard placement, no root_full or split_roots, no template home, no paused relief | in-progress | p2 | M8 |
| [0090](bug/0090-firecracker-harvest-waits-the-snapshot-bound-not-the-control-bound.md) | bug | Firecracker's harvest waits the snapshot bound (at least 120 s), not the 2 s control bound: a stalled VMM holds a round instead of failing it | closed | p2 | M8 |
| [0091](bug/0091-encode-and-publication-metrics-are-served-by-no-process.md) | bug | Encode and publication metrics are served by no process: agentrun_memory_encode_* and agentrun_publication_* are never registered | closed | p3 | M8 |
| [0092](feature/0092-sdk-exec-cannot-ask-for-supervision.md) | feature | The Rust SDK's exec cannot ask for a supervision: the wire request always sends supervision: None | closed | p3 | M8 |
| [0093](feature/0093-windows-and-macos-guests-have-no-node-path.md) | feature | Windows and macOS guests have never run here: no recipe prepares their images, and no drill proves them on a KVM host | open | p2 | M8 |
| [0094](feature/0094-desktops-have-no-sdk-cli-or-browser-surface.md) | feature | No client was ever run against a desktop: the page, the screen, the pointer and accessibility are tested against fakes | open | p3 | M8 |
| [0095](test-infra/0095-the-sentry-gate-tooling-is-not-ported.md) | test-infra | The sentry's regression gate has no tooling: no driver, census, gVisor harness, runtime suites, gate reader or host check, so the gate cannot pass | closed | p2 | none |
| [0096](feature/0096-a-capture-never-fetches-the-memory-read-record.md) | feature | A capture never fetches a memory device's read record: a pause or snapshot of a device-served guest seals no first reads of its memory | closed | p3 | M8 |
| [0097](bug/0097-a-node-torn-down-leaves-its-ublk-devices-quiesced-forever.md) | bug | A node removed after its remote process stopped leaves its ublk devices quiesced forever, and every whole-host sync hangs on them | closed | p2 | M8 |
| [0098](feature/0098-no-process-times-the-phases-of-a-create-or-restore.md) | feature | No process times the phases of a create or a restore: no phase or operation histograms and no perf lines, so a slow restore cannot be split | closed | p1 | M8 |
| [0099](feature/0099-no-confinement-above-the-default-is-built.md) | feature | No confinement above the default is built: hardened, sandbox (bubblewrap), deadlines and workspaces are refused, and the SDK cannot ask for one | closed | p1 | M8 |
| [0100](bug/0100-closing-a-pty-session-leaves-its-background-jobs.md) | bug | Closing a PTY session leaves its background jobs running: the kill reaches only the leader's process group | closed | p2 | M8 |
| [0101](bug/0101-an-oom-kill-can-be-published-without-its-mark.md) | bug | An OOM kill can be published without its mark: the exit is sent before the reap and no kernel-log catch-up runs on exit 137 | closed | p3 | M8 |
| [0102](bug/0102-an-exec-gets-no-sandbox-defaults-and-names-go-unchecked.md) | bug | An exec gets no sandbox defaults and its variable names go unchecked: the environment is the agent's own, the request's and HOME | closed | p3 | M8 |
| [0103](bug/0103-the-readiness-gate-checks-no-root-evidence-or-vm-generation.md) | bug | The readiness gate checks no root evidence and no VM generation device: a guest booted on the wrong root, or without vmgenid, is marked ready | closed | p1 | M8 |
| [0104](feature/0104-vmm-landlock-rulesets-handle-no-network-access.md) | feature | VMM Landlock rulesets handle no network access: TCP bind and connect are left to the empty network namespace alone | closed | p3 | M8 |
| [0105](bug/0105-a-standalone-node-binds-no-network-when-a-create-names-none.md) | bug | A standalone node binds no network when a create names none: the guest gets no egress, not the node's default network | closed | p2 | M8 |
| [0106](bug/0106-a-take-never-checks-its-network-against-the-node.md) | bug | A take never checks its network against the node: required capabilities, adapter profile and guest families are bound unchecked | closed | p3 | M8 |
| [0107](bug/0107-a-failed-admission-is-logged-not-refused.md) | bug | A failed admission is logged, not refused: a failed open answers running with no egress, and a failed cut is recorded retired | closed | p2 | M8 |
| [0108](bug/0108-a-placement-channel-take-drops-the-request-s-options.md) | bug | A placement-channel take drops the request's options: TakeWarm binds no network, environment, mounts, toolkits or memory guard | closed | p3 | M8 |
| [0109](bug/0109-the-warm-probe-shares-the-refill-s-thread.md) | bug | The warm probe shares the refill's thread: a refill burst delays hung-guest detection past 30 s, and a tick has no wall-clock budget | closed | p3 | M8 |
| [0110](bug/0110-no-vm-gets-a-network-interface.md) | bug | No VM gets a network interface: every spec the node builds has no NIC, so a sandbox's native network binding reaches no guest | closed | p0 | M8 |
| [0111](bug/0111-a-cloud-hypervisor-exit-watcher-overflows-its-stack.md) | bug | A Cloud Hypervisor VMM's exit watcher runs every exit callback on a 64 KiB stack: in a burst it overflowed and aborted the control process | closed | p1 | M8 |
| [0112](bug/0112-a-standalone-record-answers-a-placeholder-network.md) | bug | A standalone node's sandbox record answers a placeholder effective network, not the binding's | closed | p3 | M8 |
| [0113](bug/0113-a-node-s-warm-take-answers-no-warm-for-held-stock.md) | bug | A node's warm take answers no_warm for stock a probe holds, so a cell never retries a held take at once | closed | p2 | M8 |
| [0114](bug/0114-a-node-record-never-names-its-warm-key.md) | bug | A node's sandbox record never names its warm key | closed | p3 | M8 |
| [0115](bug/0115-no-node-starts-its-backend-s-pool-refill.md) | bug | No node starts its backend's pool refill: CPU shares are never written, and the read advice and pool stock depend on the same thread | closed | p1 | M8 |
| [0116](bug/0116-the-node-s-class-limits-are-never-applied.md) | bug | A standalone node's class limits are never applied: [classes.*.limits] is parsed and unused | closed | p2 | M8 |
| [0117](bug/0117-a-restore-keeps-the-checkpoint-s-priority-and-limits.md) | bug | A restore keeps the checkpoint's priority and limits instead of the sandbox's | closed | p2 | M8 |
| [0118](bug/0118-scratch-disks-are-mounted-relatime.md) | bug | Scratch disks are mounted relatime, not as the guest's access-time argument says | closed | p3 | M8 |
| [0119](bug/0119-a-public-create-cannot-carry-only-a-scratch-disk.md) | bug | A standalone public create cannot carry a scratch disk as its only mount: refused with live_fs and without it | closed | p2 | M8 |
| [0120](bug/0120-firecracker-restores-never-mount-a-fresh-scratch-disk.md) | bug | Firecracker restores and boot resumes never mount a fresh scratch disk: the driver describes no restored VM | closed | p2 | M8 |
| [0121](bug/0121-firecracker-s-shed-refuses-a-guest-restored-from-a-local-image.md) | bug | Firecracker's shed does not refuse a guest restored from a local image (latent) | closed | p3 | M8 |
| [0122](bug/0122-a-fork-child-s-largest-process-is-ended-as-out-of-memory-with-memory-left.md) | bug | Unconfirmed: a fork child's largest process is ended as out of memory while a quarter of the guest is available | closed | p3 | M8 |
| [0123](performance/0123-a-firecracker-restore-s-agent-handshake-runs-slow-for-a-whole-run.md) | performance | A Firecracker restore's agent handshake runs about 3 to 4.5 ms slow for a whole run of one startup checkpoint | closed | p2 | M8 |
| [0124](performance/0124-cloud-hypervisor-bursts-are-bound-by-kills-and-store-holds.md) | performance | Cloud Hypervisor bursts are bound by kills of 26 to 57 ms and store writer holds of 1.6 to 2.5 ms | open | p2 | M8 |
| [0125](bug/0125-the-driver-s-metrics-are-never-collected.md) | bug | The VMM driver's metrics are never collected: process_pool_* and vmm_restore_reads_total never reach /metrics | closed | p3 | M8 |
| [0126](bug/0126-the-pool-refill-never-yields-to-hot-work.md) | bug | The pool's refill never yields to hot work: begin_hot_work is never called | closed | p3 | M8 |
| [0127](bug/0127-a-configured-template-never-runs-its-hooks.md) | bug | A node-file template never runs its hooks: its record says it has none, so no before_checkpoint or after_restore runs | closed | p2 | M8 |
| [0128](bug/0128-a-stopped-remote-process-never-has-its-backings-withdrawn.md) | bug | A stopped remote process never has its backings withdrawn: restores wait out a 12 s stop instead of failing at once | closed | p2 | M8 |
| [0129](bug/0129-no-filesystem-mount-reaches-a-cloud-hypervisor-guest.md) | bug | No filesystem mount reaches a Cloud Hypervisor guest: the exporter's socket path is too long and the jailed VMM cannot connect to it | closed | p2 | M8 |
| [0130](bug/0130-a-firecracker-rate-bucket-grants-two-buckets-after-idle.md) | bug | A Firecracker disk rate bucket grants about two buckets after an idle spell: a restored best-effort sandbox writes 120 MiB in 4.1 s under a 20 MiB/s ceiling | closed | p3 | M8 |
| [0131](bug/0131-firecracker-serves-no-restore-reads-family.md) | bug | Firecracker serves no vmm_restore_reads_total, and the driver interface's collect_metrics has no caller | closed | p3 | M8 |
| [0132](bug/0132-guest-udp-is-never-served.md) | bug | A guest's UDP is never served, DNS included: the egress worker binds its UDP sockets and never reads them | closed | p1 | M8 |
| [0133](bug/0133-a-guest-s-first-flows-after-create-can-fail.md) | bug | A guest's first flows right after its create can fail: nothing on the create path waits for its egress worker | closed | p2 | M8 |
| [0134](test-infra/0134-the-acceptance-network-range-is-too-small-for-its-own-churn.md) | test-infra | The acceptance node's /24 network range holds 128 transit generations, too few for its own churn: pool plus slots are capped and a burst waits 1 to 10 s for a slot | closed | p2 | none |
| [0135](performance/0135-a-cloud-hypervisor-stock-refill-builds-one-vmm-at-a-time-under-restores.md) | performance | A Cloud Hypervisor VMM stock refills one VMM at a time while restores run, so a burst drains it and later creates spawn their own VMMs | closed | p2 | M8 |
| [0136](bug/0136-the-firecracker-exit-watcher-waits-on-a-runtime-worker.md) | bug | The Firecracker exit watcher calls a blocking waitid on a runtime worker, which can hold the worker for a whole VMM exit | closed | p3 | M8 |
| [0137](test-infra/0137-kill-point-scenarios-fail-on-a-stripped-release-node.md) | test-infra | Kill-point scenarios fail on a release node: the release profile strips the symbols their debugger breaks on | closed | p3 | none |
| [0138](bug/0138-a-guest-s-udp-sessions-lack-port-reservation-and-icmp-feedback.md) | bug | A guest's UDP sessions keep no reserved source port and carry no ICMP error back to the guest | closed | p3 | M8 |
| [0140](performance/0140-a-cloud-hypervisor-burst-polls-a-vmm-s-exit-late.md) | performance | Under a Cloud Hypervisor burst the node's runtime polls a VMM's exit late: 0.8 ms at p50, 7 to 8 ms at p90 and up to 84 ms from the pidfd's readiness to the reap | open | p2 | M8 |
| [0150](test-infra/0150-v05-s-engine-crash-points-are-not-placed-on-a-real-backend.md) | test-infra | v05's partial writes (a) to (c) and (f) are not run on a real backend, nor (d) on Cloud Hypervisor: no raw guest drive, no breakpoints between the engine's writes, a stripped VMM binary | closed | p3 | none |
| [0151](bug/0151-a-vmm-that-dies-in-a-pause-s-seal-quarantines-the-sandbox.md) | bug | A VMM that dies in a pause's disk seal quarantines the sandbox: the node never seals the writer again | closed | p1 | M8 |
| [0152](bug/0152-the-guest-guard-lowers-a-rescue-only-at-its-next-memory-event.md) | bug | The guest's memory guard lowers a rescued limit only at its next memory event: a workload that lets go keeps the raised limit | closed | p3 | M8 |
| [0153](feature/0153-a-local-resume-plays-back-no-kept-memory-read-record.md) | feature | A local resume of a device-served guest's checkpoint plays back the served chain's old prefetch, not the read record its capture kept; a shared device's member keeps no record of its own | closed | p3 | M8 |
| [0154](feature/0154-paused-relief-never-runs-on-a-managed-node.md) | feature | Paused relief never runs on a managed node: high or critical disk pressure brings no archive forward and deletes no uncovered checkpoint | closed | p2 | M8 |
| [0155](feature/0155-own-pauses-and-served-disks-are-not-covered-by-capture-trims.md) | feature | A node's own pauses (expiry, idle) do not trim the guest first, and no check bounds a served disk's delta growth | closed | p3 | M8 |
| [0160](bug/0160-a-paused-sandbox-under-remount-on-resume-keeps-its-live-mount-server.md) | bug | A sandbox paused under remount_on_resume keeps its live mount's server running | closed | p2 | M8 |
| [0161](bug/0161-a-cell-create-with-live-mounts-never-takes-warm-stock.md) | bug | A cell's create with live mounts never takes warm stock: the API server boots it instead | closed | p2 | M8 |
| [0162](bug/0162-a-restarted-remote-process-never-takes-its-devices-back.md) | bug | A restarted remote process never takes its devices back: START_USER_RECOVERY answers EBUSY because the new process opened the device first | closed | p1 | M8 |
| [0163](test-infra/0163-no-means-fails-a-shared-devices-queue-on-a-real-host.md) | test-infra | named.shared-device-failure has no means on a real host to fail a shared memory device's queue under its members | closed | p3 | none |
| [0164](test-infra/0164-cold-restores-need-a-delayed-object-origin-and-a-burst-rig.md) | test-infra | No scenario restores 1,000 application templates at once from an object origin 30 ms away | open | p3 | none |
| [0170](bug/0170-a-control-process-killed-leaves-its-running-guests-without-egress.md) | bug | A control process that is killed leaves its running guests without egress: only a graceful stop records their slots | closed | p1 | M8 |
| [0180](performance/0180-a-firecracker-restore-with-a-network-waits-2-7-ms-for-its-vmm-process.md) | performance | A Firecracker restore with a network spends 2.7 ms taking its VMM process, and the driver reports no process pool claim: its snapshot level runs 25 % behind sandbox-lab's | open | p2 | M8 |
| [0181](test-infra/0181-v18-unknown-transfer-commit-fails-under-whole-workspace-load.md) | test-infra | v18.unknown-transfer-commit fails once under a whole-workspace test run: the migration never held the source's VM | closed | p3 | none |
| [0182](bug/0182-further-11-and-12-fail-on-real-backends.md) | bug | further.11's publication never ends and further.12's applications stay running, never ready, on both real backends | closed | p2 | M8 |
| [0183](bug/0183-a-take-whose-caller-leaves-is-never-killed-on-real-backends.md) | bug | A take whose caller leaves after the take's commit is never killed on a real backend: the taken sandbox stays running past 70 s | closed | p2 | M8 |
| [0184](performance/0184-the-path-walk-copied-a-path-several-times-a-call.md) | performance | The path walk copied a path several times a call | in-progress | p2 | S9 |
| [0185](bug/0185-a-terminal-s-stat-by-descriptor-named-a-device-its-path-does-not.md) | bug | A terminal's stat by descriptor named a device its path does not | closed | p2 | S10 |
| [0186](test-infra/0186-the-sentry-s-lock-order-build-never-opened-its-log.md) | test-infra | The sentry's lock-order build never opened its log | closed | p2 | S10 |
| [0187](bug/0187-the-view-s-nodev-was-never-enforced-and-a-change-through-proc-fd-ignored-its-mount.md) | bug | The view's `nodev` was never enforced, and a change through `/proc/self/fd/N` ignored the mount its open went through | closed | p2 | S10 |
| [0188](bug/0188-an-xattr-get-of-a-dev-pts-node-answered-enodata.md) | bug | An xattr get of a node of `/dev/pts` answered `ENODATA` where native answers `ENOTSUP` | closed | p2 | S10 |
| [0189](bug/0189-the-remaining-census-and-runtime-differences.md) | bug | The remaining census and runtime differences (umbrella record) | in-progress | p2 | S10 |
| [0190](test-infra/0190-the-agent-s-five-sentry-drills.md) | test-infra | The agent's five sentry drills: written | closed | p2 | S10 |
| [0191](bug/0191-a-process-s-proc-directory-named-root-as-owner.md) | bug | A process's `/proc` directory named root as owner and refused a reader that shared no user namespace | closed | p2 | S10 |
| [0192](bug/0192-a-working-directory-deeper-than-a-path-refused-its-next-name.md) | bug | A working directory deeper than one path could hold refused its next name | closed | p2 | S10 |
| [0193](bug/0193-a-file-named-through-proc-self-fd-was-the-tree-s-to-answer-for.md) | bug | A file named through `/proc/self/fd` was the tree's to answer for, not its own place's | closed | p2 | S10 |
| [0194](bug/0194-a-tracer-heard-of-the-same-end-twice.md) | bug | A tracer heard of the same end twice and then waited for ever (strace never returned) | closed | p2 | S10 |
| [0195](bug/0195-bubblewrap-s-pivot-into-a-tmpfs-lost-the-old-root-s-proc.md) | bug | `bubblewrap`'s pivot into a tmpfs on `/tmp` lost the old root's `/proc` and refused its read-only remounts | closed | p2 | S10 |
| [0196](bug/0196-an-open-that-would-create-an-existing-file-passed-a-mode-without-o-creat.md) | bug | An open that would create a file that was there passed a mode the kernel refuses without `O_CREAT` | closed | p2 | S10 |
| [0197](bug/0197-a-call-through-proc-self-fd-acted-on-the-link-where-it-follows-it.md) | bug | A call through `/proc/self/fd/N` acted on the link where it follows it, and on the file where it does not | closed | p2 | S10 |
| [0198](bug/0198-codex-s-bubblewrap-could-not-find-its-dev-and-proc-binds.md) | bug | Codex's `bubblewrap` could not find its own device and `/proc` binds, nor open its mode-0 tmpfs | closed | p2 | S10 |
| [0199](bug/0199-a-process-took-the-pid-of-the-one-that-had-just-ended.md) | bug | A process took the PID of the one that had just ended in its PID namespace | closed | p2 | S10 |
| [0200](bug/0200-sys-fs-cgroup-was-missing-without-a-guest-cgroup2.md) | bug | `/sys/fs/cgroup` was missing where the guest had no cgroup2 mounted | closed | p2 | S10 |
| [0201](bug/0201-a-descriptor-in-a-lazily-unmounted-tree-showed-and-walked-its-old-path.md) | bug | A descriptor held in a lazily unmounted tree showed, and walked, its old path | closed | p2 | S10 |
| [0202](bug/0202-fifteen-census-probes-answered-other-than-native.md) | bug | Fifteen census probes answered other than native | closed | p2 | S10 |
| [0203](bug/0203-gvisor-and-runtime-tests-failed-where-the-reference-passes.md) | bug | gVisor and runtime tests failed where the reference sentry passes | closed | p2 | S10 |
| [0204](performance/0204-a-served-call-cost-128-more-user-instructions-than-the-reference.md) | performance | A served call cost 128 more user instructions than the reference | in-progress | p2 | S9 |
| [0210](test-infra/0210-the-sentry-s-regression-has-no-runner-in-this-tree.md) | test-infra | The sentry's gate had no runner in this tree: driver, gate and suites ported | in-progress | p2 | S10 |
| [0211](bug/0211-a-census-fuzz-seed-drove-the-sentry-to-the-oom-killer.md) | bug | A census fuzz seed drove the sentry to the guest's OOM killer | closed | p2 | S10 |
| [0212](performance/0212-51-of-139-single-calls-cost-more-than-the-reference.md) | performance | 51 of 139 single calls cost more than the reference | in-progress | p2 | S9 |
| [0213](performance/0213-the-futex-wait-looks-for-its-wake-before-it-sleeps.md) | performance | The futex wait looks for its wake before it sleeps | in-progress | p2 | S9 |
| [0214](performance/0214-blocking-waits-stop-writing-the-shared-host-s-count.md) | performance | Blocking waits stop writing the shared host's count; the pipe round trip's allocations go | in-progress | p2 | S9 |
| [0215](performance/0215-ask-the-open-file-what-it-is-without-an-indirect-call.md) | performance | A Unix-socket round trip: ask the open file what it is without an indirect call | in-progress | p2 | S9 |
| [0216](performance/0216-three-per-call-objects-on-cache-lines-of-their-own.md) | performance | The simplest served call: three per-call objects on two cache lines of their own | in-progress | p2 | S9 |
| [0217](bug/0217-a-sentry-the-agent-stopped-is-reported-live.md) | bug | A sentry the agent stopped is reported live until its reader notices | closed | p2 | S10 |
| [0218](performance/0218-a-futex-wait-that-finds-its-word-changed-costs-more.md) | performance | A futex wait that finds its word changed costs about 1 % more | open | p3 | S9 |
| [0219](feature/0219-a-memory-device-keeps-the-hosts-read-ahead.md) | feature | A memory device keeps the host's read-ahead: the remote process never gives it its own | closed | p1 | M6 |
| [0220](feature/0220-each-execution-gets-a-served-disk-device-of-its-own.md) | feature | Each execution got a served disk device of its own: the disk base is now one shared device per chain and shape | closed | p2 | M6 |
| [0221](performance/0221-a-ublk-read-that-waits-holds-up-every-queue-of-its-ring-thread.md) | performance | A ublk read that waits holds up every queue of its ring thread: the ring thread serves one tag at a time | closed | p1 | M6 |
| [0222](performance/0222-every-ublk-device-is-added-on-the-starts-path.md) | performance | Every ublk device was added on its start's path: the device stock was built but nothing used it | closed | p1 | M6 |
| [0223](performance/0223-a-served-read-decodes-its-zfile-block-again-on-every-read.md) | performance | A served read of a compressed layer decoded its ZFile block again on every read: the remote process kept no decoded block cache | closed | p1 | M6 |
| [0224](performance/0224-a-firecracker-burst-misses-its-jailed-stock-and-spawns-one-tap-at-a-time.md) | performance | A Firecracker burst misses its jailed stock two times in three, and its spawns that give a TAP run one or two at a time | closed | p1 | M5 |
| [0225](performance/0225-every-create-makes-its-cgroup-leaf-on-its-path.md) | performance | Every create made its cgroup leaf on its own path: no leaf was kept ready, and Cloud Hypervisor removed its leaves inline | closed | p1 | M5 |
| [0226](test-infra/0226-acceptance-counts-stocked-vmms-as-live.md) | test-infra | Acceptance counts a stocked VMM as a live one: with a VMM stock, 30 scenarios wait for a VMM count that never reaches zero | closed | p1 | none |
| [0227](test-infra/0227-cloud-hypervisor-filesystem-tests-lend-a-regular-file-as-a-socket.md) | test-infra | Three Cloud Hypervisor driver tests lend a jailed VMM a regular file as its file server's socket, and fail as root on Linux | closed | p3 | none |
| [0228](feature/0228-the-remote-process-serves-no-metrics-and-a-ublk-read-s-path-is-not-counted.md) | feature | The remote process served no metrics, and where a ublk read was served and what each step took were not counted | closed | p2 | M6 |
| [0229](test-infra/0229-daemon-unit-tests-race-a-fork-and-a-freed-port.md) | test-infra | Two daemon unit tests fail now and then on Linux: a fake binary another test's fork holds open for writing, and a freed port a test beside it takes | closed | p3 | none |
| [0230](performance/0230-firecracker-s-snapshot-load-under-a-burst-is-slower-than-cloud-hypervisor-s.md) | performance | Firecracker's snapshot load under a burst from a full stock is slower than Cloud Hypervisor's: 1,522 creates a second against sandbox-lab's 1,909 | in-progress | p1 | M5 |
| [0231](performance/0231-firecracker-advises-a-device-served-memory-to-read-a-page-at-a-time-in-any-burst.md) | performance | Firecracker advises a memory that devices serve to read a page at a time in any burst: a cold guest reads its memory back 5 times slower than on Cloud Hypervisor | closed | p1 | M6 |
| [0232](performance/0232-firecracker-s-api-calls-wait-for-a-worker-of-the-node-s-runtime.md) | performance | Firecracker's API calls wait for a worker of the node's runtime: each is a task with its own connection and HTTP handshake while the restore's thread waits | closed | p1 | M1 |
| [0233](bug/0233-a-third-to-half-of-1000-cold-restores-fail-as-host-faults.md) | bug | At sandbox-lab's cold shape, 1,000 restores at once, a third to half fail as host faults on both VMMs, and the node logs no reason | closed | p2 | M7 |
| [0234](bug/0234-a-node-torn-down-for-good-leaves-its-started-ublk-devices-quiesced.md) | bug | A node torn down for good leaves its started ublk devices quiesced on the host: the acceptance teardown never closes the remote process's backings | closed | p2 | M6 |
| [0235](test-infra/0235-agentrun-s-tests-and-benches-are-not-copies-of-sandbox-lab-s-scenarios.md) | test-infra | AgentRun's tests and benches are not copies of sandbox-lab's scenarios, so no number or verdict compares with sandbox-lab's | in-progress | p0 | none |
| [0236](performance/0236-every-memory-device-read-waits-for-a-device-io-thread-even-one-the-host-holds.md) | performance | Every memory-device read waits for a device I/O thread, even one the host holds: 1,000 cold restores of 20 checkpoints take 1.31 to 1.35 s against sandbox-lab's 351 to 370 ms | in-progress | p0 | M6 |
| [0237](bug/0237-a-node-stopped-with-a-create-in-flight-panics-in-tokio-s-timer.md) | bug | A node process stopped while a create is in flight panics in tokio's timer: 'A Tokio 1.x context was found, but it is being shutdown' | closed | p3 | M3 |
| [0238](performance/0238-a-burst-of-1000-creates-answers-3-to-21-times-slower-than-sandbox-lab-s.md) | performance | A burst of 1,000 creates answers 3 to 21 times slower than sandbox-lab's, and over one template 3 to 4 times slower than over twenty | in-progress | p2 | M5 |
| [0239](bug/0239-two-data-directories-on-one-filesystem-are-counted-once-not-refused.md) | bug | Two data directories on one filesystem are counted once, where the design has the node refuse to start | closed | p2 | M2 |
| [0240](test-infra/0240-a-burst-s-instance-check-reads-the-shell-service-s-echo-once-in-thousands.md) | test-infra | r1.burst.1000's instance check failed once in about 6,000 reads: the image's shell service answered its terminal's echo along with the output | closed | p3 | none |
| [0241](feature/0241-configured-peer-origins-are-never-probed.md) | feature | Configured peer origins are never probed, and the design leaves open what a probe asks and what a read does with its outcome | open | p3 | M6 |
| [0242](bug/0242-a-blocking-socket-write-lost-an-error-that-came-while-it-waited.md) | bug | A blocking socket write lost an error that came while it waited for room | in-progress | p0 | S10 |
| [0243](bug/0243-accept-left-the-new-descriptor-installed-when-the-address-faulted.md) | bug | accept left the new descriptor installed when the peer's address could not be written | in-progress | p0 | S10 |
| [0244](performance/0244-a-readv-of-several-ranges-on-a-blocking-pipe-was-not-carried.md) | performance | A readv of several ranges on a blocking pipe or FIFO was served by the sentry instead of carried | in-progress | p0 | S9 |
| [0245](performance/0245-a-carried-fstat-never-counted-toward-the-file-slot.md) | performance | A carried fstat never counted toward the switcher's file slot | in-progress | p0 | S9 |
| [0246](bug/0246-the-futex-histogram-build-wrote-no-wake-report-on-a-failed-start.md) | bug | The futex-histogram build wrote no wake report when the start failed | closed | p2 | S9 |
| [0247](bug/0247-attach-own-took-the-page-pointer-before-moving-its-box.md) | bug | attach_own took the thread page's pointer before moving its box into place | closed | p1 | S10 |
| [0248](test-infra/0248-the-sentry-s-test-kits-are-back-on-their-validated-scenarios.md) | test-infra | The sentry's test kits are back on their validated scenarios | in-progress | p0 | S10 |
| [0249](test-infra/0249-weakened-sentry-unit-tests-assert-what-they-asserted-again.md) | test-infra | Weakened sentry unit tests assert what they asserted again | closed | p1 | S10 |
| [0250](test-infra/0250-behaviour-main-changed-is-pinned-against-linux.md) | test-infra | Behaviour main changed is pinned against Linux | closed | p1 | S10 |
| [0251](bug/0251-a-directory-with-a-mount-below-it-cannot-be-renamed.md) | bug | A directory with a mount below it cannot be renamed | closed | p3 | S10 |
| [0252](bug/0252-cwd-and-root-of-a-process-outside-the-reader-s-root-lead-to-the-wrong-place.md) | bug | Following cwd or root of a process outside the reader's root walks the shown text | closed | p3 | S10 |
| [0253](feature/0253-no-route-replaces-a-running-guest-s-agent.md) | feature | No route replaces a running guest's agent: a new agent reaches a guest only with a tools release that a later boot pins | open | p3 | none |
| [0254](feature/0254-a-cell-cannot-choose-the-egress-adapter-profile-version.md) | feature | A cell cannot choose the version of the egress adapter profile that its creates ask for | open | p3 | none |
| [0255](feature/0255-the-node-file-has-no-landlock-choice-for-the-vmms.md) | feature | The node file has no Landlock choice for the VMMs | closed | p3 | none |
| [0256](feature/0256-a-template-start-has-no-prime.md) | feature | A template's start has no prime: a startup build runs only its settle commands | open | p3 | none |
| [0257](feature/0257-a-template-of-the-node-s-own-file-boots-on-no-served-root.md) | feature | A template of the node's own file boots over decoded images only, never on a served root | closed | p2 | none |
| [0258](feature/0258-the-node-file-refuses-a-class-rate-on-cloud-hypervisor.md) | feature | The node's file refuses a class disk rate on the Cloud Hypervisor backend | closed | p2 | none |
| [0259](feature/0259-a-standalone-node-keeps-no-immutable-copy-of-its-tools-drive.md) | feature | A standalone node boots its configured tools drive in place and keeps no immutable copy of it | closed | p3 | none |
| [0260](test-infra/0260-the-cloud-hypervisor-driver-is-tested-against-a-fake-api-only.md) | test-infra | The Cloud Hypervisor driver's adoption and TAP attachment are tested against a fake API only | closed | p2 | none |
| [0261](feature/0261-a-replaced-egress-worker-is-taken-only-at-a-node-s-start.md) | feature | A replaced egress worker executable is offered to the supervisor only when the node starts | closed | p3 | none |
| [0262](test-infra/0262-the-drills-name-bench-programs-that-are-not-built.md) | test-infra | The drills name bench programs that this repository does not build | closed | p2 | none |
| [0263](test-infra/0263-the-bench-sends-no-inline-policy-toolkit-path-or-confinement.md) | test-infra | The bench cannot send an inline network policy, a toolkit mount with its path, or an export path | closed | p3 | none |
| [0264](test-infra/0264-the-origin-bench-refuses-eleven-options-of-its-populations.md) | test-infra | The origin bench refuses eleven options of its populations: a node's answers name no VMM, image or data directory | open | p3 | none |
| [0265](feature/0265-a-template-cannot-declare-a-scratch-disk.md) | feature | A template cannot declare a scratch disk | closed | p3 | none |
| [0266](feature/0266-a-checkpoint-carries-no-network-policy-document.md) | feature | A checkpoint's closure carries no network policy document, so a restore reads an inline policy from the control plane | closed | p2 | none |
| [0267](feature/0267-a-template-version-does-not-record-its-layers.md) | feature | A template version's record does not name its layers | closed | p3 | none |
| [0268](bug/0268-the-published-environment-is-not-in-the-tenant-s-run.md) | bug | The published environment file is not in the tenant's /run | closed | p3 | none |
| [0269](feature/0269-drill-steps-wait-for-something-the-node-does-not-say.md) | feature | Drill steps wait for something the node does not say | closed | p2 | none |
| [0270](feature/0270-the-collector-does-not-delete-yet.md) | feature | The collector's configuration refuses to delete until a cell has observed under load | open | p1 | none |
| [0271](bug/0271-a-node-starts-on-a-filesystem-it-cannot-pause-on.md) | bug | A node starts on a filesystem without FS_IOC_FIEMAP and loses a sandbox at its pause | closed | p2 | none |
| [0272](bug/0272-a-create-from-a-disk-only-checkpoint-starts-its-application-before-its-mounts.md) | bug | A create from a disk-only checkpoint starts its application before its mounts | closed | p2 | none |
| [0273](bug/0273-a-failed-take-of-an-offer-keeps-the-charge-of-its-stock.md) | bug | A failed take of an offer keeps the charge of its stock until the next count | closed | p3 | none |
| [0274](feature/0274-the-workers-of-a-host-may-lease-more-udp-ports-than-it-has.md) | feature | The workers of a host may lease more UDP ports than the host has | closed | p3 | none |
| [0275](feature/0275-no-trusted-direct-route-is-built.md) | feature | No trusted direct route is built | closed | p3 | none |
| [0276](test-infra/0276-three-named-suites-have-no-test.md) | test-infra | Three of the named Linux suites have no test | closed | p3 | none |
| [0277](feature/0277-a-live-mount-lists-its-whole-prefix-at-its-start.md) | feature | A live mount lists its whole prefix before it serves | closed | p2 | none |
| [0278](feature/0278-a-live-mount-reads-a-file-whole-on-its-first-use.md) | feature | A live mount fetches a whole file at its first read or write | closed | p2 | none |
| [0279](feature/0279-a-live-mount-keeps-no-mode-owner-time-or-link.md) | feature | A live mount keeps no mode, owner, time or link past its server | closed | p3 | none |
| [0280](feature/0280-a-rename-in-a-live-mount-sends-every-byte-again.md) | feature | A rename in a live mount sends every byte of the file to the store again | closed | p2 | none |
| [0281](performance/0281-a-guests-first-file-calls-over-nfs-wait-on-wake-ups-and-cold-pages.md) | performance | A guest's first file calls over NFS wait on wake-ups and cold pages | open | p2 | none |
| [0282](performance/0282-a-cut-of-two-disks-on-cloud-hypervisor-may-hold-a-guest-for-thirty-seconds.md) | performance | A cut of two disks on Cloud Hypervisor may hold a guest still for 30 s where one of its disk requests hangs | closed | p3 | none |
| [0283](bug/0283-a-live-mount-loses-sight-of-a-stored-file-after-a-rename-beside-it.md) | bug | A live mount loses sight of a stored file, or of a directory's mode, after a rename | closed | p1 | none |
| [0284](bug/0284-a-tenant-holds-one-sandbox-over-its-margin-in-two-seeds.md) | bug | A tenant holds one sandbox more than its limit and margin in two seeds of the simulated store workload | closed | p3 | none |
| [0285](feature/0285-no-worker-encodes-a-held-captures-memory.md) | feature | Only a publication encodes the memory of a held handoff capture; no worker does, and nothing counts what is owed | closed | p3 | none |
| [0286](bug/0286-memory-layers-beside-served-disks-are-not-published.md) | bug | A checkpoint's memory is published without the layers over its base, where its disks are served | closed | p1 | none |
| [0287](performance/0287-the-indexes-of-open-disk-chains-have-no-bound-together.md) | performance | The indexes of the disk chains that a remote process holds open have no bound together, and no start is refused for them | closed | p3 | none |
| [0288](test-infra/0288-no-drill-makes-the-origin-or-a-peer-fail-under-load.md) | test-infra | No drill makes the origin or a peer fail while guests read from it, and the S3 client never met a real store | open | p2 | none |
| [0289](feature/0289-the-page-fault-handler-lacks-what-a-plan-needs.md) | feature | The page fault handler lacks the parts that a plan needs before it may name it | closed | p3 | none |
| [0290](feature/0290-a-publication-as-a-template-starts-over-after-a-restart.md) | feature | A publication of a sandbox as a template version starts over when its node restarts | closed | p3 | none |
| [0291](feature/0291-a-version-with-its-sources-memory-stops-the-guest-twice.md) | feature | A template version with its source's memory stops the guest twice, minutes apart | closed | p3 | none |
| [0292](performance/0292-a-served-disk-reads-from-objects-what-its-node-holds-decoded.md) | performance | A served disk fetches and decodes the layers that its node holds as a decoded image | closed | p3 | none |
| [0293](feature/0293-the-read-origins-beside-the-node-s-own-store-are-not-built.md) | feature | The read origins that the design lists beside the node's own store are not built | open | p2 | none |
| [0294](test-infra/0294-nothing-watches-what-the-remote-process-costs.md) | test-infra | No bench, stored count or tool says what a step of the remote process costs or where a guest hangs | closed | p2 | none |
| [0295](test-infra/0295-kill-points-do-not-stand-in-the-binary-that-ships.md) | test-infra | The scenarios that stop a node at a chosen step do not run on the binary that ships | closed | p3 | none |
| [0296](performance/0296-a-used-disk-device-serves-its-own-chain-only.md) | performance | A disk device that nobody uses any more is kept for its own chain only | open | p3 | none |
| [0297](feature/0297-an-idle-pause-can-cut-a-session-of-the-last-second.md) | feature | An idle pause can cut a session that opened within the last second | closed | p3 | none |
| [0298](feature/0298-the-linux-agent-has-no-file-watches.md) | feature | The Linux agent has no file watches, which the guest wire defines | closed | p3 | none |
| [0299](performance/0299-cloud-hypervisor-s-vsock-worker-nests-an-epoll.md) | performance | Cloud Hypervisor's vsock worker nests an epoll, so each dial of a guest takes a lock of the whole host | open | p3 | none |
| [0300](feature/0300-a-guest-s-commands-have-no-process-trees.md) | feature | What a command started outside its process group outlives its kill, and nobody counts what a command used | closed | p2 | none |
| [0301](performance/0301-a-launch-with-a-user-or-a-terminal-forks-the-agent.md) | performance | A launch with a user, a terminal or an OOM score forks the whole agent | closed | p3 | none |
| [0302](test-infra/0302-no-bench-measures-the-paths-to-a-guest.md) | test-infra | No bench measures the paths to a guest: the connect, a command, the bytes, many flows | open | p2 | none |
| [0303](test-infra/0303-no-scenario-joins-both-ingresses-or-has-a-guest-that-breaks-the-wire.md) | test-infra | No scenario joins both ingresses, and none has a guest agent that breaks the wire's rules | closed | p2 | none |
| [0304](test-infra/0304-the-vsock-devices-have-no-test-under-load.md) | test-infra | The vsock devices of both VMMs have no test with the loads that guests put on them | closed | p2 | none |
| [0305](test-infra/0305-drill-steps-are-missing-for-guests-that-fail-to-start-and-for-hooks.md) | test-infra | Drill steps are missing for guests that fail to start, for hooks at an expiry and for a disk that stands still | closed | p2 | none |
| [0306](feature/0306-the-remote-process-s-end-is-known-from-its-connection-alone.md) | feature | The control process learns that the remote process ended from its connection alone, and has no state for one of another version | closed | p3 | none |
| [0307](feature/0307-the-sentry-s-rarely-used-socket-features-cannot-be-turned-off.md) | feature | The sentry's rarely used socket features cannot be turned off for a sandbox | open | p2 | none |
| [0308](feature/0308-the-node-does-not-tell-how-a-sentry-ended.md) | feature | The node does not tell how a guest's sentry ended: a panic counts as any other end | closed | p3 | none |
| [0309](bug/0309-the-acl-of-an-image-s-file-cannot-be-changed-before-the-file-is-written.md) | bug | In a guest, the ACL of a file of the image cannot be changed or removed before the file is written | open | p2 | none |
| [0310](feature/0310-a-hub-keeps-the-addresses-of-an-earlier-configuration.md) | feature | A node's hub keeps the addresses and inner routes of an earlier configuration | closed | p3 | none |
| [0311](feature/0311-an-operator-cannot-see-a-node-s-network-stock-or-who-holds-the-link-lock.md) | feature | An operator cannot ask a running node for its network's state, nor see who else holds the kernel's link lock | open | p3 | none |
| [0312](feature/0312-the-scheduler-does-not-know-how-deep-a-node-s-start-stocks-are.md) | feature | The scheduler does not know how deep a node's stocks of slots and VMM processes are | open | p3 | none |
| [0313](performance/0313-a-restore-does-in-a-row-what-could-overlap.md) | performance | A restore does in a row what could overlap, and reads its checkpoint's manifest several times | closed | p3 | none |
| [0314](performance/0314-each-restore-over-a-memory-part-derives-the-same-run-table.md) | performance | Each restore over a memory part derives the same run table again | closed | p3 | none |
| [0315](performance/0315-a-publication-and-a-disk-s-import-each-use-one-thread-in-turn.md) | performance | A publication encodes and uploads in turn, and a served disk's import runs on one thread | closed | p3 | none |
| [0316](test-infra/0316-no-bench-drives-the-parts-of-a-start-alone.md) | test-infra | No bench drives the parts of a start alone: the slot stock, the process stock, the read engine, the memory path, the disk layouts | open | p2 | none |
| [0317](test-infra/0317-no-test-ends-the-node-in-the-middle-of-its-network-s-work.md) | test-infra | No test ends the node in the middle of its network's work | closed | p2 | none |
| [0318](test-infra/0318-the-linux-suites-do-not-look-inside-a-hub-for-leftovers.md) | test-infra | The Linux suites do not look inside a hub for leftovers, and no test guards the order of a restore's memory slots and events | closed | p3 | none |
| [0319](feature/0319-a-plain-command-cannot-ask-for-a-cgroup-of-its-own.md) | feature | A plain command cannot ask for a cgroup of its own, and no CPU time of a command is told | closed | p3 | none |
| [0320](feature/0320-no-plan-gives-a-guest-to-the-page-fault-handler.md) | feature | No plan gives a guest to the page fault handler | closed | p3 | none |
| [0321](bug/0321-a-published-versions-startup-checkpoint-has-no-network.md) | bug | The startup checkpoint of a version published from a sandbox has no NIC, so no start with a network restores it | closed | p1 | none |
| [0322](bug/0322-the-remote-process-may-not-read-the-objects-of-declared-templates.md) | bug | With its ruleset on, the remote process may not read the objects of the templates that the node file declares | closed | p2 | none |
| [0323](bug/0323-a-guest-s-read-fails-while-the-store-has-its-bytes.md) | bug | A guest's read fails with an I/O error while the store still has its bytes | closed | p1 | none |
| [0324](bug/0324-a-run-whose-device-ended-is-said-to-end-for-its-vmm.md) | bug | A run whose device ended is recorded as the exit of its VMM | closed | p2 | none |
| [0325](bug/0325-a-publication-over-a-held-copy-of-its-served-base-fails.md) | bug | A sandbox over a served root cannot be published as a version where its node holds the root's decoded copy | closed | p2 | none |
| [0326](bug/0326-a-create-that-finds-no-network-answers-owner-unavailable.md) | bug | A node asked directly answers a create that it has no network for with owner_unavailable | closed | p3 | none |
| [0327](bug/0327-a-restore-that-joins-a-part-device-taken-back-is-refused.md) | bug | After a restart of the remote process a restore that joins a part's memory device is refused | closed | p1 | none |
| [0328](feature/0328-an-evacuation-shorter-than-a-minute-tries-each-sandbox-once.md) | feature | An evacuation shorter than a minute tries each sandbox once | closed | p3 | none |
| [0329](feature/0329-three-of-the-sentry-s-test-builds-do-not-exist.md) | feature | Three of the sentry's test builds do not exist: the watchdog probe, the trace of calls, the report of refusals | closed | p3 | none |
| [0330](test-infra/0330-the-oci-runtime-s-drills-have-no-script.md) | test-infra | Seven of the OCI runtime's drills have no script | open | p2 | S10 |
| [0331](test-infra/0331-scenarios-that-wait-for-load-runs-other-hosts-or-host-tools.md) | test-infra | Twenty-one scenarios wait for load runs, other hosts or a host tool | open | p2 | none |
