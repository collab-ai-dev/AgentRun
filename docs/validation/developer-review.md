# Developer review

| Field | Value |
|---|---|
| Status | Record. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | One review of whether a team can build AgentRun from this directory alone: the readings, what they found, how each finding was checked, what was fixed, and what remains before the design is enough to build from |
| Owner area | validation |
| Depends on | [validation/reader-audit.md](reader-audit.md), [validation/checks.md](checks.md) |

## The readings

On 2026-11-16 five readers, each given only this directory, planned the build of one slice as its team would: the foundations and contracts (M0),
one node's data path, networking and the guest, the control plane and multi-node lifecycle, and the specialized components (the sentry, other guests,
PVM, the desktop gateway, the VMM changes). Each reported where a developer would have to guess, judged as a blocker, an unsafe delegation or a
contradiction, with page and line. Every finding used below was re-read in the pages, and every fix that needed a fact was checked against the source
at the checkpoints of [provenance.md](../provenance.md#source-checkpoints) by read-only research whose claims were spot-checked in the source before
they were written. The review's verdict was **buildable only after decisions**: no slice could finish without guessing.

## What changed

| Class | Findings | Disposition |
|---|---|---|
| Executable contracts | Protobuf messages had names but no types or numbers; node control bodies were absent; the placement payloads' encoding was unnamed; version forms disagreed | **Fixed**: [contracts/schemas/](../contracts/schemas/) holds `common.proto`, `facts.proto` (with the section digests' definition), `placement.proto`, `peer.proto` and `agent.proto`; [contracts/node-control.md](../contracts/node-control.md#bodies) gives the start, take and record bodies and every verb's; versions are `ContractVersion` with a major refusal; unknown fields are ignored; the fact codec is zlib |
| Vectors and the M0 exit | The exit checked the code against itself; code could not read `docs/`; tickets could not be checked | **Fixed**: owed vectors are produced by page-written encoders in the checker; `check_vectors.py --m0` is the exit; a manifest-checked copy under `fixtures/vectors/` is the code's ([vectors/README.md](../vectors/README.md)); the checker carries RFC 8032's Ed25519 and produces ticket and forwarded-metadata vectors (33 files) |
| Identity | Digest operation names, escapes and the follow-on derivation were open; some derivations had no vectors | **Fixed**: the operation-name table, the canonical escapes, the warm-refill domain, vectors for an own pause, a replica round and refills |
| Protocol holes | A handoff's `refused` let the source run without asking the store; nothing ended a retired host's unprotected sandboxes; a node had no route for registry reads; replicas did not fit the artifact and anchor rules | **Fixed**: the source abandons through the store first; retirement tombstones them ([D-20](../decisions/register.md#deviations-from-sandbox-lab)); `copies:present` and the coordinator's publication flow; a replica is a recovery checkpoint by derivation and the anchor machine resumes from `Active` with a replica |
| Network security | No canonical form before the deny set; matching semantics, the hub's chains, marks, ICMP and router messages unstated; the default network undefined | **Fixed** from the source; multicast and broadcast added to the deny set ([D-19](../decisions/register.md#deviations-from-sandbox-lab)) |
| Node | The owner manifest, overheads, ublk marks, fold policy, lock semantics, recovery cases, the checkpoint directory, the dirty-set file's host addresses and several page conflicts | **Fixed** from the source |
| Isolation | Landlock optional, the VMMs' only file boundary | **Fixed**: required ([D-18](../decisions/register.md#deviations-from-sandbox-lab), approved by the owner) |
| Sentry | Seccomp rule wrong; sentry-oci's guest mode unstated; the gate's pins and lists missing; the main line's later sentry work absent | **Fixed**: the filter's identity calls; where containerd runs; gVisor and PVM pins, both known-failure lists as data files, the lock-order part; the observability round, switcher revision 20 and the security round folded in (owner decision); four kernel hardenings the source deferred designed in ([D-21](../decisions/register.md#deviations-from-sandbox-lab)) |
| Plan | M2 paused and forked before M3 built disks and memory | **Fixed**: M2 is disks and memory, M3 the lifecycle on them |
| Owner questions added | Store durability after a lossy restore; speculation mitigations in a sentry guest; the operator's sandbox lifetime; the container service of a sentry guest; checkpoint links across delta roots; the OverlayBD release | [decisions/open-questions.md](../decisions/open-questions.md) |

## The third round

The third round (2026-11-17, at the last checkpoint of [provenance.md](../provenance.md#source-checkpoints), which holds the source's main line) answered the owner's request that the design carry its
**key technical design, its technical decisions and the analysis of its difficulties**, so that the hardest parts can be built without sandbox-lab:

| Added | Where |
|---|---|
| The sentry's internal design: crates and the platform boundary, threads and the run loop, waits and kicks, state objects, locks, refusals, the start, the filter; memory, exec, processes, signals, ptrace, time and futexes; descriptors, views, walks, I/O, terminals, `/proc`, IPC and sockets | [sentry/architecture.md](../sentry/architecture.md), [memory-and-processes.md](../sentry/memory-and-processes.md), [signals-and-time.md](../sentry/signals-and-time.md), [files-and-paths.md](../sentry/files-and-paths.md), [io-and-pseudo-files.md](../sentry/io-and-pseudo-files.md), [network-and-ipc.md](../sentry/network-and-ipc.md) |
| The switcher's kernel implementation at revision 24 | [sentry/switcher-kernel.md](../sentry/switcher-kernel.md), [switcher.md](../sentry/switcher.md) |
| A record for each architecture-defining choice (problem, baseline, alternatives, cost, failure, evidence, qualification, reversal) and the difficulty analysis of each area | [decisions/](../decisions/README.md): sentry, storage, ublk, memory, remote, migration, VMM, network, node, control plane |
| The source's later rounds: switcher revisions 21 to 24, sentry options, template versions that pin a kernel | The pages above, [guest/boot-contract.md](../guest/boot-contract.md), [control-plane/templates.md](../control-plane/templates.md) |

The research behind it read the source again and **found errors in this design**, each checked in the source and fixed:

| Error | Risk | Fixed in |
|---|---|---|
| A writer's map rebuilt by `SEEK_DATA` alone | Data loss: an allocated-ahead block never written rebuilt as owned zeros | [node/disks/format.md](../node/disks/format.md#ownership-map) |
| A zero wrote its whole map page | Data loss: two queues' zeros in one page erased each other | [node/disks/operations.md](../node/disks/operations.md#zero-and-discard) |
| A partial write skipped the read of a block its writer owns; a failed zero kept its owner; short I/O resubmitted; a flush in `order` waited | Data loss or stalls | [node/disks/operations.md](../node/disks/operations.md) |
| A publication refused at the depth ceiling | Availability: a long-lived sandbox could no longer checkpoint | [node/disks/chains.md](../node/disks/chains.md#depth-limit) |
| Unique copy keys with no source for a reader's key | A store call on the restore path | [artifacts/formats.md](../artifacts/formats.md#publication-root) (D-2 amended) |
| The sentry's control channel at version 3 with a descriptor on `AddMount` | A wire the sentry does not speak | [sentry/confinement.md](../sentry/confinement.md#control-channel) |
| A pager-served capture built from served records; given-back pages recorded in rounds; disk room as a stop reason | Wrong or oversized captures; silent zeroing | [node/memory/capture.md](../node/memory/capture.md) |
| The node channel's one 5 s bound; the remote process's memory budget; the dirty-set format | Wrong timeouts and sizing; a format that does not decode | [contracts/node-channels.md](../contracts/node-channels.md), [architecture/budgets.md](../architecture/budgets.md), [vmm/firecracker.md](../vmm/firecracker.md#dirty-page-rounds) |
| A paused replicated sandbox lost with its host; the stop of a running migration ending at the commit | Wrong recovery and downtime statements | [lifecycle/protection-and-host-loss.md](../lifecycle/protection-and-host-loss.md), [lifecycle/migration.md](../lifecycle/migration.md) |

Three defects of the source were found by reading and designed out as deviations: a sentry tenant's unbounded `/run`, `/tmp` and
`/dev/shm` (D-22, withdrawn when the source fixed it the same day), the OCI runtime's missing branch barrier (D-23), and the terminal's in-band end
of file and unserved `VMIN` and `VTIME` (D-24).

## The sentry round

On 2026-11-17, after the sentry area was written ([sentry/README.md](../sentry/README.md)), four more readers, each given only this
directory, planned one slice as its team would: the switcher patch (S1, S2 and the kernel side of S9), the sentry's core and fast path
(S3, S8, S9), its Linux semantics (S4 to S7), and its integration and qualification (S8, S10 and the gate). A mechanical comparison of the
source's constants, command-line flags, metric families, control messages and the switcher's structures with these pages found every
one present. Every finding below was checked in the pages and settled from the source by read-only research whose claims were
spot-checked before they were written.

| Readers' estimate before the round (share of the work a team would guess) | Slice |
|---|---|
| About 0 | S1, the interface crate |
| Under 10 % | S4 to S7 |
| 10 to 15 % | S8 |
| 20 to 25 % | S2 and the kernel side of S9 |
| 30 to 35 % | S3 |
| 40 to 50 % | The qualification |

| Class | Findings | Disposition |
|---|---|---|
| Contradictions that would bring a fixed defect back | Call-table rows that still described the source where the design differs (`stat`, `clock_nanosleep`); the vDSO fallback stated backwards; the filter's clone flags without `CLONE_DETACHED`; the placeholder's open mode unstated; a frame failure's answer and the FPU order; stale revision text | **Fixed** |
| Kernel glue | The generic entry functions of each switcher path; the FPU swap and frame operations; the kernel entry of each request and carried call; argument-copy edge cases; the file table's structure; wire semantics (the call pass, the request value, `io` flags, success answers) | **Fixed**: [sentry/switcher-kernel.md](../sentry/switcher-kernel.md#entry-and-exit-glue), [sentry/switcher.md](../sentry/switcher.md) |
| Core | The platform interfaces' shape and descriptor ownership; the park word and every ordering; when other threads publish file answers; locks and edition; the control channel's strings, the histogram's wire form, metric help texts and log events | **Fixed**: [sentry/platform.md](../sentry/platform.md#two-interfaces), [sentry/architecture.md](../sentry/architecture.md), [sentry/confinement.md](../sentry/confinement.md) |
| Semantics | The anchor rule; `/proc`, `/sys`, `/dev` and terminal renderings; lists given only by size; `kill`'s order; `mmap` and `mremap` edges; deviations from Linux without a reason | **Fixed**, each difference with its reason or marked as kept from the source |
| Qualification | No workload list; no pins; no round count; the fuzzer's generator; the gate's inputs and lines; the build-digest rule; four gVisor cases excused only by a reference; the OCI drills; the benchmark cases; no measurable cost exit | **Fixed**: [sentry/census/workloads.tsv](../sentry/census/workloads.tsv), [sentry/census-probes.md](../sentry/census-probes.md), [sentry/bench-cases.toml](../sentry/bench-cases.toml), [sentry/gates.md](../sentry/gates.md), [sentry/oci.md](../sentry/oci.md#the-drills), [sentry/README.md](../sentry/README.md#the-cost-exit) |
| Missing design | The promised and refused workloads; the sentry across a template build, a snapshot and a restore; a switcher fault; the sentry guest's boot | **Fixed**: [sentry/README.md](../sentry/README.md#workloads), [sentry/integration.md](../sentry/integration.md#templates-snapshots-and-failures), [guest/boot-contract.md](../guest/boot-contract.md) |
| Source defects found | A lost control connection leaves the old sentry running (D-35); a switcher oops does not stop the guest (D-36); a parked thread is reported stuck (D-37); a rename crosses view mounts (D-38) | Designed differently: [decisions/register.md](../decisions/register.md#deviations-from-sandbox-lab) |

Still open after the round: where containerd runs in a sentry guest (an owner question), the census through the node
on both VMMs and a snapshot of a sentry guest (never qualified in the source), and the unpinned distribution packages of the test images
(each build records what it installed).

## The second sentry reading

On 2026-11-17, after the first sentry round's fixes, four new readers with the same briefs, given only this directory, read the same
slices again. Their estimates of the share a team would guess: S1 under 2 %; S2 and the kernel side of S9 10 to 15 %; S3 about 10 %; S8
about 8 %; S9's user-space side 12 to 15 %; S4 to S7 8 to 10 %; the qualification 25 to 30 %. Every finding was checked in the pages and
settled from the source by read-only research. Fixed: contradictions (the watchdog against D-37, a carried `recvfrom` with `MSG_WAITALL`,
`MREMAP` in place, `FILE_SET` of an `O_PATH` descriptor, `/dev/stdin`, `SIGCHLD` times, `TCSBRKP`, the `maps` column, an absolute
CPU-clock sleep, the rename rule in the summaries); the rebuild order (an unconfined launcher from S4, the trapping build for S6 and
S7, `obs-oci-probe` moved to S10, bring-up kernels never ship); the switcher's path-request logic, includes, self-test boots and skips,
test kernels, the syzkaller description and the first-build coverage rule; the filter's layout, the pool's hand-off, the GS rule and the
log, metric and lock-order details; `mountinfo`, pseudo-node stat and seeking, descriptor passing and other renderings; the benchmark's
group bounds, guest line, gVisor bundle and tools; the OCI drill guest. Each difference from Linux now says whether it is required or
only kept from the source. New source defects designed differently: D-39 to D-42. Not done, by the owner's decision: the census's probe
programs are not copied into this directory, so each team writes its own from [census/workloads.tsv](../sentry/census/workloads.tsv) and
[census-probes.md](../sentry/census-probes.md); the census is differential, so its verdicts hold, but its coverage is each team's.

## The sentry's second round

On 2026-11-28 the sentry area was brought from the source as it stood on 2026-11-17 to the source of 2026-11-28 (switcher revision 30, the
source's decisions D79 to D103: the tenant's user namespace and the tenant with no root, a guest mount for each view mount and no link
following, the memory watch, the pages of numbers, the enter through the page only, the argument copies, the release of an exec's old
address space, the timer slack of a timed wait, the argument review of every call; [provenance.md](../provenance.md#source-checkpoints)).
Fourteen writers each owned some pages; a second writer of each slice checked the first's text against the code, and a consistency pass
made one term of each meaning and one home of each mechanism. Then four new readers, given only this directory, read four stages:

| Stage | Readers' estimate (share of the work a team would guess) | Findings (blocking) |
|---|---|---|
| The switcher (S1, S2, the kernel side of S9) | About 7 %; S1 none | 22 (1) |
| The core and the fast path's user side (S3, S9) | About 6 % | 22 (1) |
| The call semantics (S4 to S7) | About 6 % | 25 (1) |
| Confinement, the OCI runtime and qualification (S8, S10, the gate, the census, the comparison) | About 7 % | 33 (2) |

Every finding was settled from the source by a writer with read-only access and fixed in the pages, or recorded as the design's choice.
The five that blocked: the request call through the page moved into S2 (from S4 on every request of a tenant thread goes through it); S7's
exit runs the suite unconfined with a list of the cases an unconfined sentry cannot pass; S9 and S10 split the census's two OCI workloads;
the cost exit's third rule got its table of each `calls` case ([sentry/calls-past-native.tsv](../sentry/calls-past-native.tsv)); the
metric names carry one prefix in every page and probe. New deviations of this round: D-43 to D-46; new source defects found by reading:
S24 to S47 of [inventories/defects.md](../inventories/defects.md). The readers' estimates are before these fixes; no reader read again after
them.

## The node and VMM round

The round of 2026-11-30 brought every area but the sentry to the source's latest branch. Its review was one docs-only reading
([reader-audit.md](reader-audit.md#the-second-reading-2026-11-30)), which answered fifteen implementer questions, wrote the worked
traces ([worked-traces.md](worked-traces.md)) and recorded every answer it had to supply. Three read-only passes checked each of those
against the source, and a fourth decomposed the workspace into crates ([architecture/crates.md](../architecture/crates.md)). What
changed: nine deviations from the gaps (D-56 to D-64), every kill point and acceptance vector with its required state, identity rows
and vectors for every derived ID a trace needs, one overload table, one host matrix and a tuning procedure. The owner settled every
choice the round left as sandbox-lab's behavior ([decisions/open-questions.md](../decisions/open-questions.md)).

## What remains

| Item | Needed by |
|---|---|
| The implementation's decoders of every vector (the M0 exit's other half) | M0 |
| The qualified Windows firmware's source build | M9 ([decisions/open-questions.md](../decisions/open-questions.md#windows-firmware-source)) |
| The macOS and Windows base images are third-party published disks: their installers are not part of the design | M9 |
| Kill-point tests of the copy-on-write engine and the guest self-check, which sandbox-lab never ran | M2 ([implementation/fault-injection.md](../implementation/fault-injection.md)) |
| Quiet-host measurements of every number this design quotes from a shared host | The benchmarks of each milestone |

The specialized components remain research projects even with their pages complete: the readers' estimates (not measured) put the sentry at
80 to 150 engineer-months and the slice of specialized components at 155 to 280. The third round lowers the guesswork, not the size of the work:
[decisions/sentry.md](../decisions/sentry.md) lists what a re-implementation would most likely get wrong.
