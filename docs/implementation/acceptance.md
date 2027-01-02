# Acceptance

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The scenarios each release must pass on a Linux/KVM host, each with its steps and pass condition |
| Owner area | engineering |
| Depends on | [implementation/milestones.md](milestones.md), [implementation/test-strategy.md](test-strategy.md) |

A scenario passes only on the host its release names, recorded as [test-strategy.md](test-strategy.md#reporting) says.

## R1: standalone node

| Scenario | Pass condition |
|---|---|
| Lifecycle | Boot, exec, file transfer, PTY, pause and resume (memory and filesystem only), snapshot, fork of 8, rollback, resize, kill: each answers as its route says |
| Restart | A restart of each node process at each commit point of each operation leaves every guest alive or ended by the failure matrix, and every operation answered or recoverable ([lifecycle/failure-matrix.md](../lifecycle/failure-matrix.md)) |
| Isolation | A guest cannot reach its node's addresses, another guest, the agent of another guest, or a host listener over vsock; a policy's denies hold under DNS rebinding and ECH |
| Warm stock | Takes of running stock under a burst; a take while a probe holds every idle stock answers `stock_held` (frozen stock and a take with live mounts are R2's) |
| Burst | 1,000 creates at once of startup checkpoints of one template, and of 20 templates in turn, on one node of the release's host class, guests of 2 vCPUs and 4 GiB built settled ([benchmarks.md](benchmarks.md#populations)): every create usable (its application's service answers its own template's ID), no `wrong_template`, every sandbox a guest of its own, nothing left after the deletes; a create past the start bound waits for a place, and a restore past `node.max_concurrent_restores` is answered as retryable capacity |
| Guest memory goes back | What a guest frees leaves the host, in runs and in pieces of 32 KiB, booted and restored; its cold file pages go, also in a guest whose memory grows, after its pacer stopped the reclaim, and after a reclaim that was stopped in the middle of a pass (`r1.guest.gives-back`, `r1.guest.reclaims-files`, `r1.guest.reclaim-restarts`, `r1.guest.damon-reclaim`) |
| Density at small scale | Ten restored sandboxes of an application template at a fixed list of commands for five minutes, then at rest for three: no command fails, and at rest each holds at most 250 MiB of its VMM's leaf, at most 4 MiB in the free lists of its CPUs and at most half the names it held after its work, and no VMM maps an image or a memory image that the others do not (`r1.density.smoke`) |
| Density under work | A full host of the release's host class beside its baseline ([benchmarks.md](benchmarks.md#density-under-work)): as many sandboxes held as were asked for, none failed, and a report that says steady. Until the first such run the figures are recorded and not judged; then this row names the count, the pace and the host class, and the 10 % limit decides |

## R2: managed cell

| Scenario | Pass condition |
|---|---|
| E2B | The pinned SDK's test suite against the facade |
| Key change | The ticket signing key and the forwarding key are replaced in the runbook's order under requests and open WebSockets: no request is refused and no socket is cut, and a ticket of the removed key is refused |
| Warm stock (cell) | Takes of frozen stock under a burst; a take with live mounts |
| Cell lifecycle | Every R1 lifecycle scenario through the API servers, on three nodes and two replicas |
| Store outage | With the store down: creates and takes go on; store writes fail retryably; after it returns, the cell converges |
| Redis loss | Ownership, termination and authorization unchanged; quota degrades per tenant policy |
| Replica loss | A replica killed mid-burst: every create another replica answered is usable; each of the dead replica's callers gets a transport error or `create_outcome_ambiguous` with its `sandbox_ids`; every sandbox an attempt of the dead replica left is listed by `GET /v1/sandboxes`, a delete of it is safe, and it ends at its TTL at the latest ([lifecycle/create.md](../lifecycle/create.md#charge)); no other sandbox is affected |
| Killed replica | An API server's process ended by `SIGKILL` between two steps of an operation: a create at its node, a committed archive its node has not heard of, a resume whose anchor is written and whose restore was not sent, a kill whose tombstone was not written. A repeat of the call, or the admin worker where nobody repeats it, finishes the operation: one run of each sandbox, every run listed, nothing left after the deletes |
| Cold restores | Restores of published checkpoints on nodes that hold nothing, from the origin and from a peer holder; five bursts of 1,000 placed creates of application templates on a node pushed them at `head`, `hot` and settled `full`, the origin 30 ms away behind a link sized to its delay: every create usable and no guest hung |
| Encode crash | A crash at each step of the selected-result protocol: exactly one chain is ever installed ([artifacts/encode.md](../artifacts/encode.md)) |
| Archived resume replay | An exact replay of a completed archived resume answers its result |

## R3: mobility and protection

| Scenario | Pass condition |
|---|---|
| Paused and running migration | Each step interrupted on either side: the sandbox ends on exactly one node, or rolls back |
| Evacuation | A drained node empties within its deadline; failures are named |
| Evacuation into full nodes | 42 guests leave a drained node for two that have sold 95 % of their memory, while others ask for the same room: each guest is given to one node only, so none is stopped for a node that then has no room (simulated backend) |
| Host loss | A withdrawn host's replicated sandboxes restore elsewhere with what their last delta round held, on disk and in memory, and not only with the first full copy; nothing restores for a node that is only silent |
| Protected guests | Busy guests of one node (4 for each CPU of the host, at most 32), each with a period of 30 s: every one gets its replica within its period and a tenth, and the node's own metrics say so (simulated backend; `AGENTRUN_PROTECTION_SECS` and `_PERIOD_SECS` make it longer, `_GUESTS` sets how many there are, 100 in M-372) |
| Cloud Hypervisor | The R1 scenarios it admits; judged by a run with `--backend cloud_hv` |
| PVM | The R1 scenarios on a host whose KVM is `kvm_pvm`, and the drills that only such a host runs, each a line of the report that `scripts/pvm-acceptance.py` writes there: one that was not run is no pass. On another host the scenario says that it needs one |

A release runs the harness with `--require` and the scenarios it may not ship without: a required scenario that did not
pass, whatever kept it, fails the run. `--require r3.cloud-hypervisor` runs on a hardware host and `--require r3.pvm` on
a PVM host. A simulated PVM host ([vmm/pvm.md](../vmm/pvm.md#a-simulated-host)) counts for function and not for speed.

## R4: other guests and the sentry

| Scenario | Pass condition |
|---|---|
| Windows, macOS, Android | Each profile's admitted operations, and a refusal for each refused one. Android is judged by the drills `android` and `cell-android` with an image and a kernel that the operator gives ([guest/android.md](../guest/android.md)), macOS by `macos` with a prepared disk ([guest/macos.md](../guest/macos.md#drill)); a run without them says that it did not run |
| Desktops | Native and browser RDP, accessibility requests, screen and pointer, revocation on close and fork |
| Sentry | The gate passes in full ([sentry/gates.md](../sentry/gates.md)) |
| OCI | A containerd pod with the sentry's OCI runtime: create, start, exec, kill, delete, a console |

## Scenarios other pages name

### Guest self-check

R1 for pauses and forks, R3 for a handoff's rounds. A writer in the guest puts `writer << 48 | sequence` in each block and page it writes, as a little-endian
u64 repeated through each 4096-byte unit so that a torn write shows; the writer reports each value it had acknowledged (a direct-I/O write returned,
or a store to memory) on its standard output, which the harness keeps, so the log never lives in the guest; on the root disk, a writable disk and in anonymous memory,
during a handoff's rounds and around a pause, and records the last value each write had acknowledged; a reader re-reads a file after dropping its caches
during the rounds. After the move, the pause or the restore, the guest reads every block and page with direct I/O: each holds its last acknowledged
value or a later one, never an older value or another offset's.

### Rounds differential

R1. A guest writes with a multi-queue local COW drive while rounds harvest; the final disk and memory equal a reference built from the guest's own log

### Contract descriptions

R1. Every route of the public API on the node answers what its description says ([implementation/test-strategy.md](test-strategy.md#levels))

### Shared device failure

R2. A memory device that fails while members hold it: its members end; no new restore joins it; the next restore starts another device

### Delayed collector delete

R2. Collector C1 condemns `K.c1` and stalls past its lease; C2 deletes and purges; a node republishes `K` as `K.c2`; C1's late delete lands: the ready record names `K.c2`, which exists ([artifacts/collection.md](../artifacts/collection.md#the-delayed-old-collector))

## Acceptance vectors

Each vector names its release and milestone, its inputs, its expected outcome and the anchor that defines it. IDs are in the real formats of
[contracts/identity.md](../contracts/identity.md); a derived ID was computed with its derivation.

**V01 Conflicting idempotency keys, and late requests after a restart.** R1, M3 (cell parts R2, M7).

- Inputs: S running on A, created with `vcpus_resize{max_vcpus: 4}`. (a) `POST /v1/sandboxes/S:resize`, key `retry-key-1`, `{"vcpus":4}`.
(b) The same key with `{"vcpus":2}`. (c) The same key and `{"vcpus":4}` with a new `request_id`. (d) `SIGKILL` of the control process; during
inventory, any route; after serving, (c) and (b) again. (e) A managed create attempt whose `not_after` passed at receipt. (f) A create that a
restart interrupted in `creating`, delivered again. (g) After a host reboot, a request that names instance `0190f000-aaaa-7bbb-8ccc-0dddeeeefff0`.

- Expected: (a) `200` at 4 vCPUs, operation `92c74adb-219f-8a19-8ccf-2ea75181a4af`; (b) `409 idempotency_conflict`; (c) the first answer with
`Idempotency-Replayed: true`; (d) `503` with `Retry-After: 1` during inventory, then (c) and (b) as before, from the shard journal; (e)
`request_deadline_exceeded`, no row, public `capacity_unavailable`; (f) refused by the cancel record, `QueryOperation` answers `failed`;
(g) `stale_instance`. A key presented after `lifecycle.terminal_retention_secs` (86,400) is a new operation.

- Anchors: `contracts/identity.md#canonical-request-digest`, `contracts/api/README.md#idempotency`, `lifecycle/create.md#dedup-across-a-restart`,
`node/restart-and-adoption.md#phases`, `node/restart-and-adoption.md#host-reboot`.

**V02 An exact replay of a completed archived resume.** R2, M7.

- Inputs: S archived at tenancy 0 by key `p-1` (artifact `art1-t0a1b2c3-b5242ef296b58fdea321790a087ae34b`). Resume with key `r-1` and `{}`
(digest `sha256:a796aa07…6a25`) restores on B at tenancy 1. Every API server replica restarts. Then the same key and body; then the same key
with `{"placement":"local"}`.

- Expected: first `200` with execution `8f75aabe-075e-8895-83e1-27af18fc22c8` (derived from attempt `d867c72d-d44d-85c4-9427-2e7b1b2bdc26`); the replay
`200` with the same execution, no anchor write and no restore, answered from B's journal by request operation
`d26c8dcb-dd21-8243-b087-9e513301b0e6`; the other body `409 idempotency_conflict`. A replay while the anchor is pending joins the settle.

- Anchor: `lifecycle/archive.md#replay-of-an-archived-resume`; the attempt's tenancy is the one it assigns (`contracts/identity.md#operations`).

**V03 Create and take cancellation on both sides of the commitment point.** R1, M3 (caller disconnect: R2, M7).

- Inputs: operation O, attempt on A `ar1-t0a1b2c3-03c61udfy6ntksjuumxcxwi86-n9x8y7w6`. (a) `CancelCreate` before delivery. (b) Cancel at a
breakpoint at create step 16 (`creating`). (c) Cancel after step 20. (d) The caller of a take disconnects at a breakpoint before take step 7.
(e) It disconnects after step 7.

- Expected: (a) the cancel is recorded before it answers; the admitting transaction reads it; nothing written; (b) `ended`, the VM killed, the
charge back after the VMM exit; (c) `ready` with its record, and ending it is a kill; (d) nothing changed before the exchange of take step 4, so the stock stays; from step 4 the sandbox is the caller's, and the API server kills what it took; (e) never cancelled, the sandbox is
the caller's; the stray reaper ends a take whose caller went away. The cancel record lives
`create_operation_lifetime_secs + max_create_budget_secs`.

- Anchors: `lifecycle/create.md#cancel-and-lateness`, `#cancel-a-create`, `#take`, `control-plane/api-servers.md` (stray reaper).

**V04 Source loss between selection and retention.** R1, M3 (device form: R2, M6).

- Inputs: a restore of checkpoint C with a flat memory image F (mapped with no device). The disk guard evicts idle images
(`capacity.disk.evict_above` 0.85 crossed by a filler file) (a) before the plan, (b) between the offer of F and its lease, (c) after the lease.

- Expected: (a) F is not offered, and the checkpoint's own memory serves the restore; (b) the restore plans again among what the node still
holds, at most 3 times, and fails retryable `artifact_unavailable` where each image it chose went; (c) the guard leaves F until the VMM that
maps it is gone. The lease and the eviction never both succeed.

- Anchors: `node/memory/README.md#sources-of-a-restore`, `node/memory/README.md#invariants` (6), `node/memory/layers.md#build`.

**V05 Partial writes, explicit zeros and interrupted seals.** R1, M2.

- Inputs: a 1 MiB disk (256 blocks, `payload_offset` 12288) over a raw base of `0x11` bytes. (a) A write of 512 bytes of `0xAB` at offset 4196,
then a crash before and after the payload write. (b) A discard of 8192 bytes at 0 over a sealed parent that owns blocks 0 and 1 as `data`.
(c) A zero over the writer's own data with a crash between the map write and the punch. (d) A `SIGKILL` of the VMM after the map pages and
before the sealed byte (KP-L1). (e) A full filesystem under the payload write. (f) A zero of 4096 bytes at offset 100.

- Expected: (a) after the payload write a reopen rebuilds block 1 as `data` and reads the merged block; before it, block 1 reads `inherit`;
(b) blocks 0 and 1 read zero, map bytes `0x02` at file offsets 4096 and 4097 only; (c) the rebuild reads the old data (an unacknowledged zero);
(d) the node seals again and the file equals `vectors/disk/partial-write.valid.json`; (e) `VIRTIO_BLK_S_IOERR`, the block keeps its owner;
(f) the blocks become `data` of zero bytes, not owned zero.

- Anchors: `node/disks/format.md#worked-examples`, `node/disks/operations.md#zero-and-discard`, `#errors`, `node/disks/chains.md#recovery`.

**V06 Concurrent producers on a dirty record.** R1, M2.

- Inputs: one slot of 1 GiB (262,144 pages, 4,096 words); four threads mark pages at random, 2^20 marks each, while a harvester swaps each word
to zero every millisecond; then a VM with a 4-queue drive under reads during three rounds.

- Expected: the union of the harvested sets and the final record equals the set of marks; no mark is lost; a failed file write gives the set
back, so no page leaves both records.

- Anchors: `node/memory/capture.md#the-device-dirty-record`, `vmm/firecracker.md#dirty-page-rounds`.

**V07 A reconcile called twice in one process.** R1, M2.

- Inputs: image directories I1 and I2, both complete, of one chain X (generations 1 to 3); I3 of X (1 to 2). A reconcile, then a second
reconcile in the same process.

- Expected: the catalog after the second call equals the catalog after the first; an entry the reconcile made is never taken as a duplicate;
of I1 and I2 the one with the lower image ID stays and is offered, whatever the listing order, and the other is removed with its directory;
I3 is kept as its own chain's entry. A variant: I1 held by a live execution and incomplete, I2 complete: I2 is offered and I1 is removed
at its last lease (`node/memory/layers.md#catalog`).

- Anchor: `node/memory/layers.md#catalog`.

**V08 Relief and placement across several filesystems.** R1, M2 and M3.

- Inputs: `node.data_dirs` names `/srv/d0` on ext4 FS0 and `/srv/d1` on ext4 FS1; the system directory is on FS2. Template P is homed on FS1.
FS1 is filled to 0.96 (`capacity.disk.refuse_above` 0.95).

- Expected: a start tied to nothing goes to the shard that the FNV-1a hash of its backend ID ranks first among shards with room (FS0); a start
tied to P's images or to a hold on FS1 is refused `root_full`, retryable, and nothing it lays out moves; a start tied to both shards is refused
`split_roots`; FS0 and FS1 are judged together by summed size and FS2 alone; a new template is homed on the shard of lowest score with room;
paused relief on a managed node frees only what pauses hold on FS1, coldest first, at most 16 archives brought forward and 4 deletions a pass,
each ending with `end_reason: disk_pressure`, while a standalone node deletes nothing; a pause reserves its memory on the VM's delta
root; a base kept from the other disk is copied on `EXDEV` and counted in `agentrun_node_base_copies_total`.

- Anchors: `node/disks/roots.md#data-directories`, `#where-each-thing-goes`, `#template-home`, `#copies-across-disks`,
`#accounting-by-filesystem`, `#paused-relief`, `#the-pause-reservation`.

**V09 A late harvest answer after a timeout.** R1, M2 (used by R3, M8).

- Inputs: a running VM at round 2; `SIGSTOP` of the VMM for 3 s after `PUT /dirty-pages/harvest` (the control request times out at 2 s); then
`SIGCONT`; round 3 is asked.

- Expected: round 2 stays indeterminate; the node keeps its lent directory and journal slot; it never answers `not_applied`; the late set lands
in round 2's directory; no round 3 is taken: the rounds end as failed; the stop's capture first settles the harvest (the VMM answers
within 120 s), the late set joins the journal and goes back with the others, and the final memory equals the rounds differential's
reference. A give back asked meanwhile settles first too (`node/memory/capture.md#rounds`).

- Anchors: `node/memory/capture.md#rounds`, `vmm/firecracker.md#dirty-page-rounds`.

**V10 A capture that succeeds, followed by a failure of read-record retrieval, a hook or a seal.** R1, M3 (read record: R2, M6).

- Inputs: (a) A pause of a device-served guest whose `FlushMemory` fails (KP-P8). (b) A snapshot whose `after_restore` hook with reason
`source_resumed` exits non-zero. (c) A snapshot whose seal preparation fails (a test double refuses the node database write); the same for a
pause.

- Expected: (a) sealed without a read record; the next restore plays back no hint; (b) the snapshot's `200` stands (final at step 5); the
source's failure is reported; (c) the snapshot's sandbox runs on and its operation ends `failed`; so does the pause's, which pauses once the store takes writes again.
A failure of the record of given-back pages, or of any other step that plans the seal, settles as a failed preparation: the operation ends `failed`, no row stays capturing, and the checkpoint's files are removed.

- Anchors: `node/memory/capture.md#what-a-failed-capture-leaves`, `lifecycle/snapshot-fork.md#capture-failure`.

**V11 Cross-store encode divergence with retry chain B.** R2, M6.

- Inputs: S, a chained guest, paused by key `p-1` with a pending encode of `art1-t0a1b2c3-b5242ef296b58fdea321790a087ae34b`. The encode
writes chain A and selects it; a test double fails the artifact install once; a retry follows. Variants: a crash before select (KP-E1); an
artifact row that holds a planted chain C.

- Expected: the row stays `selected` with A; the retry installs A and writes no object; the end state is artifact A, sandbox A, row removed;
no record names an object of a chain B. Variant 1: B is encoded, selected and installed; A's objects go by the orphan sweep. Variant 2: C is
repaired to A and `agentrun_memory_encode_repairs_total` rises by one.

- Anchors: `artifacts/encode.md#the-selected-result`, `#the-five-step-case`.

**V12 Planned versus captured metadata mismatch.** R2, M6 (held capture: R3, M8).

- Inputs: (a) Before the publication's `encode`, the closure's `memory.diff` gains 4096 bytes. (b) An `encode` order whose plan disagrees with
the artifact row. (c) A `send` that names a laid-out manifest other than the one `encode` answered. (d) A held capture whose rounds' record
names another checkpoint. (e) `snapshot.mode = full` on Firecracker.

- Expected: (a) the `encode` step fails `terminal`, the job ends `failed`, its uploads are released, and its owner answers `publication_failed`, not retryable; (b) and (c) refused; (d) the seal refuses the capture;
(e) refused before the guest stops, with a reason that names the setting.

- Anchors: `artifacts/publication.md#the-job`, `node/memory/capture.md#the-stop-after-rounds`, `#capture-modes`.

**V13 Recorder network effects and failed cleanup.** R2, M7.

- Inputs: a startup build of a template whose application connects, over and over, to an allowed address and to one of the node's own,
which every policy denies; (a) the recorder's kill fails; (b) `SIGKILL` of the control process during the record. (a) is a test of the
lifecycle that the node gives a build's sandbox; the scenario does (b).

- Expected: the recorder's connections go out under the build's egress policy (the denied address stays denied); (a) the recorder ends by
its bound (the build's budget plus 300 s) and one sweep; (b) no sandbox of role `build` is left once the node serves; the recorder's ID is
derived from the build's operation, so a replayed build finds it, and the operation succeeds.

- Anchors: `control-plane/templates.md#startup-checkpoints`, `contracts/identity.md#how-a-sandbox-id-is-born`.

**V14 Cleanup of an old offer after its replacement.** R2, M7.

- Inputs: operation O tickets node A; offer o1 (TTL 2 s ± 200 ms) expires unredeemed; a new ticket brings offer o2 for O; a late
`decline_offer{operation_id: O, offer_id: o1}` arrives; then `CreateWithOffer` names o2 and its fence.

- Expected: o1's room went back once, at its expiry; the late decline frees nothing; o2 is redeemed and never refused for the room it
protects; committed plus offered fits allocatable after every turn: a node holds at most one live offer of an operation, and a decline
ends an offer only where its offer ID is the live offer's. A variant: offer o1 of generation 1 is live when a ticket of generation 2
arrives: o1 ends, its room returns, `generation_superseded` reaches o1's scheduler; a late decline of o1 leaves generation 2's ticket queued;
a redeem of o1 is refused `offer_invalid_or_expired`; a replay of generation 1 is refused `stale_generation` (`contracts/placement.md#messages`).

- Anchors: `node/admission-and-capacity.md#the-placement-actor`, `#invariants` (3), `contracts/placement.md#rules`.

**V15 A missing publication intent after a saved capture.** R2, M6 and M7.

- Inputs: a snapshot with `publish: true`; `SIGKILL` of the control process after the seal commit and before any `publication_intents` row.

- Expected: the admin worker's `PUT /internal/v1/artifacts/{id}/publication {operation_id, fence}` starts the job; one job runs; the artifact
becomes `ready`. The seal commit writes no intent: the first ensure after the seal writes it, and every later ensure finds it.

- Anchors: `artifacts/publication.md#the-job`, `contracts/node-control.md#verbs`.

**V16 A replica commit that arrives after an acknowledged release.** R3, M8.

- Inputs: S protected (`replica_period_secs` 30); `replicas:commit` of round 3 (artifact `art1-t0a1b2c3-8b9469ad2aa3844180393706bf38304f`)
delayed 60 s by `tc`; S is killed; the node's `replicas:release` is answered (no anchor at tenancy 0); the delayed commit lands.

- Expected: the node does not send the release while the commit of round 3 has no decoded answer; once the delayed commit is answered
`committed` (or refused), the release is sent and answered; a later copy of the commit is a replay answered `committed` with no anchor write.
No anchor names a replica of the ended run.

- Anchors: `lifecycle/protection-and-host-loss.md#rounds-on-the-owner-node`, `control-plane/anchors.md#transitions`.

**V17 A pause during a partition, before a remote reap.** R2, M7.

- Inputs: S on A at tenancy 0 with `lifecycle {ttl_secs: 600, on_expiry: pause}`; `tc` cuts A from the cell; A's sweep starts its own pause at
the deadline (operation `de641e0a-51af-8f67-b1da-52232433c1da`) and S becomes `paused`; the cut lasts past `evict_after_secs`, the expiry bucket
plus 30 s, with a fresh unreachable probe.

- Expected: A states expiry bucket 0 for S (its lifecycle names `on_expiry: pause`), so criterion 2 of the reap never passes; no tombstone;
S answers `503 owner_unavailable` while A is cut off; when contact returns S is `paused` and its archive, if any, commits.

- Anchors: `contracts/fact-plane.md#roster`, `control-plane/workers.md#lost-node-reap`, `lifecycle/failure-matrix.md#partitions`.

**V18 An unknown transfer commit, and a late target execution.** R3, M8.

- Inputs: a running migration of S (key `m-1`, operation `c96a0064-d339-8e11-9208-9babdcdb4e9d`); the commit applies and `tc` drops its answer;
later target B fails after the commit and is reverted; a delayed `:restore` for B at tenancy 1 arrives.

- Expected: the source stays stopped and sends the commit every second; the store answers by the attempt; on `committed` the source ends its
held VM and keeps its copy; the next candidate restores at tenancy 2 (attempt `75e772c6-5f98-8364-bb61-535db7c24631` under that reading); B's
fence refuses every restore at tenancy 1 or below; a run of B found on its roster is discarded by `discard-superseded-run` with its exact
instance, tenancy and execution.

- Anchors: `lifecycle/migration.md#lost-replies-and-late-restores`, `lifecycle/archive.md#obsolete-runs`.

**V19 A delayed collector delete after republication.** R2, M7.

- Inputs: object K with copy `objects/K.c1`; collector C1 condemns K.c1 and issues its delete through a `tc` delay of 90 s; C1 is stopped past
its 60 s lease; C2 takes the tenure at a higher fence, finishes the condemnation, deletes, purges and tells the nodes; a node publishes K again.

- Expected: the store refuses a reference to K.c1; the node uploads `objects/K.c2`; the record becomes `ready` naming K.c2; C1's late delete of
`objects/K.c1` answers success and removes nothing; K.c2 exists; `agentrun_condemned_object_touches_total` stays 0 on every node.

- Anchor: `artifacts/collection.md#the-delayed-old-collector`.

**V20 A shared device that fails while members hold it open.** R2, M6.

- Inputs: memory device D of chain X serves members S1 and S2; something else on the host stops D, so that the driver ends its queues; S3, a restore of the same checkpoint, starts.

- Expected: D's state is `ended` before its record's last write and before the stop; the keepers end S1 and S2; S3 does not join D and starts
another device; D's delete waits for every open. A single failed read instead fails that request with `EIO` and D serves on. S1 and S2 end
with `end_reason: backing_lost`, and their VMMs' exits record nothing more (`node/remote-process.md#the-keepers`).

- Anchors: `node/ublk-devices.md#failure-of-a-shared-device`, `node/remote-process.md#the-keepers`.

**V21 Physical release after logical termination.** R1, M3.

- Inputs: S running (2 vCPUs, 2 GiB); a `dm-delay` under its delta root holds the VMM in I/O at the kill; `DELETE /v1/sandboxes/S` with key
`k-1`.

- Expected: `200` with the final record at the `ended` commit; the ledger keeps S's CPU and memory charged until the VMM's pidfd reports its
exit; a release worker releases the launch after the exit; the slot is released after the exit and cools; a resume of a paused sandbox waits at
most `resume_release_wait_ms` (5000) for its network release, then `network_unavailable`, retryable.

- Anchors: `lifecycle/README.md#logical-completion-and-physical-release`, `lifecycle/delete-expiry.md#kill`, `lifecycle/pause-resume.md#what-the-answer-promises`.

**V22 A guest self-check of what it wrote across rounds and pauses.** R1, M3 (rounds: R3, M8).

- Inputs: writer 1 on the root disk, 2 on a writable disk, 3 in 256 MiB of anonymous memory, each writing `writer << 48 | sequence` per 4096
bytes and logging the last acknowledged value per offset; a reader re-reads a file after a cache drop. Steps: pause and resume; a fork of 8 (on a standalone node, driven inside the request); a running migration with `migration.rounds` 8 (R3).

- Expected: after each move, pause or restore, a direct-I/O read of every block and page holds its last acknowledged value or a later one, never
an older one or another offset's. The value is a little-endian u64 repeated through each 4096-byte unit; the writer reports each acknowledged value on its standard output, which the harness keeps.

- Anchor: `implementation/acceptance.md#guest-self-check`.

**V23 A lost archive commit reply.** R2, M7.

- Inputs: S `paused` on A with an archive due; the attempt (its archive attempt ID minted and journaled with its `commit_not_after`) publishes
and sends `archives:commit`; the store commits and `tc` drops the answer; A then sends the commit again, and later an `archives:abandon` of the
same attempt arrives from a stale task.

- Expected: A stays `committing` and sends the commit again with a backoff of 2 s doubling, never reading the transport error as an answer;
the second commit is a replay by its artifact, answered `committed` with no second anchor write; the abandon of the committed attempt answers
`committed`, never `abandoned`; A's row becomes `ended` and the checkpoint a kept copy; one recovery binding exists.

- Anchors: `lifecycle/archive.md#archive-stages-on-the-node`, `lifecycle/archive.md#authorization-of-a-commit`.

**V24 A resume while an archive commit is in flight.** R2, M7.

- Inputs: S `archiving` on A, its commit sent and unanswered; a tenant's resume of S reaches A; (a) the store had committed; (b) it had not.

- Expected: A asks the control store's abandon for the attempt itself and acts only on a decoded answer; (a) abandon answers
`committed`: A commits locally and its resume answers `409 explicit_resume_required`, and the API server takes the archived path through
the anchor; (b) abandon answers `abandoned`: A resumes S locally from `paused` under its lock at the same tenancy. A lost abandon answer is
asked again. At no time do a running S on A and an `Archived` anchor coexist.

- Anchors: `lifecycle/pause-resume.md#local-resume` (step 2), `lifecycle/archive.md#transition-table`.

## Further scenarios

Each is a release scenario, run where its milestone ships the behavior; its expected outcomes are the pass conditions.

1. **Disk pressure bands.** Uses the default watermarks with a 2 s sweep and ballast. Expected bands:

   - below evict: normal;

   - above refuse: critical within one or two sweeps; create, pause and resume refused as HTTP 503 naming the watermark; a running sandbox serves; a paused checkpoint is kept; only refetchable data is evicted;

   - high: best-effort refused, latency-sensitive admitted;

   - elevated: admits;

   - ballast removed: normal, and the paused sandbox resumes intact.

2. **Service classes.**

   - Latency-sensitive: OOM score 500, `cpu.weight` 100 per vCPU, no `cpu.idle`, DAMON age 30 s.

   - Best-effort: 900, `cpu.idle`, 5 s, at boot and at a restore of a latency-sensitive snapshot (via the hello); the class persists across pause and resume.

   - A booted guest's reclaim runs. A restored guest's is stopped, runs within a minute of 32 MiB of new file pages, and still runs
after a pause and a resume.

   - The disk ceiling holds after the burst; latency-sensitive disks are unlimited.

3. **Guest health and diagnostics.**

   - The agent is in cgroup `user`, limited to memory minus min(⅛, 128 MiB) rounded down to a page.

   - An OOM kill is reported on the exec and in usage.

   - Restart and liveness supervision survive a pause.

   - A stopped VMM is reported unresponsive, nothing ends it, and the report clears.

   - The guard thread runs above the workload; the rescue raises the limit; churn ends the largest process.

   - Diagnostics follow the watermark, and the store answers after the sandbox ends.

4. **Capture trims.**

   - A pause after a delete trims about the workload's bytes, in three shapes. What the trim gives back on the host follows
     the chain ([node/disks/format.md](../node/disks/format.md#a-zero-over-older-data), [node/disks/chains.md](../node/disks/chains.md#fold)):
     a workload written and deleted between two captures is in no sealed delta, so a fork source after one seals a delta near a
     quiet capture's; a workload an earlier capture sealed stays in that delta, which never changes, and the checkpoint's hold
     gives its bytes back when it folds the delta, within `local_cow.fold_fanin` captures of the delete. The measure is the
     allocated bytes of the root disk's sealed deltas in the checkpoint's hold (`<hold>.d<i>.cow`, the template's disk being the
     drive after the tools drive).

   - The `capture_trim` phase time is recorded, first and later.

   - The trim's stall on 4 KiB direct reads and exec round trips is measured.

   - Over a served disk: delta growth at most 1/10 of a workload written and deleted between captures.

5. **Hydration survives restarts and origin loss.**

   - A fill survives a restart of the remote process and resumes the object.

   - With the origin stopped, a filled chain serves new pages.

   - A remote-process kill with no origin, and again with no control process, is adopted.

   - Pause and resume through the filled chain.

6. **Mark epoch retirement.**

   - Spent marks refuse a create as retryable and cut nothing.

   - The next start retires the epoch: proof that no socket of the epoch remains, a new admission for every running guest, and the output gate holds exactly the live marks.

   - Retirement still works with the network process down.

   - A held socket fails the proof, and the retry succeeds after it closes.

7. **Paged checkpoints and chains.**

   - Publish, forget, restore paged, rewrite, pause (a layer over the chain's device, no base file), resume locally, re-pause, publish one generation, restore elsewhere byte-exact.

   - Fork chains read the parent's bytes.

   - An 8 GiB guest with more runs than the chain cap.

8. **Scratch disks.**

   - The base is built at template put; mount path, ext4, size, owner and mode; noatime.

   - A local pause keeps the disk: its hold links a sealed delta of the scratch drive.

   - A movable capture drops it: its hold links no delta of the scratch drive, the fork child gets a fresh disk, and a
     disk-only pause remounts a fresh one. The checkpoint directory names the drive's base (`drive-<i>.img`) either way.

   - A holding process refuses the capture by name.

9. **Startup hinting run.**

   - With steps, the build runs one hinting run, then seals.

   - Restores map the image; pause and resume work.

   - A published restore is served by a pager or a device.

   - No hinting reaches a restored guest, and balloon operations on a served guest are refused.

10. **Live mounts.**

   - S3 prefix over NFSv3, with no credential reaching the guest.

   - Only the mount port of the gateway is reachable.

   - The per-provider limit refuses atomically, and one mount server serves both sandboxes.

   - `detach_on_pause`: a holder refusal by name, then unmount.

   - A resume reacquires the mount; a kill uploads and cleans up.

   - `remount_on_resume`: pre-pause file descriptors fail, new opens work.

11. **Overlay templates and published layers.**

   - EROFS overlay with one or two layers, a direct subtree, noatime.

   - Publication from a sandbox as a new layer and metadata image, with a startup snapshot sealed against the version.

   - `lower_dax` after decode.

12. **OCI and application images.** Public OCI and AIO images become templates and boot with their own entrypoint.

13. **Template registration and hot distribution.**

   - Register: an identical manifest is idempotent; versions 1 and 2; a pinned version stays readable; tenant isolation.

   - Hot distribution from the first registration; a second node fills; a draining node is passed over; withdrawal evicts nothing.

14. **A stopped remote process.**

   - The remote process is stopped for 3 s (under the 5 s hung bound): creates wait.

   - Stopped for 12 s: backings are withdrawn and creates fail at once, never `400`.

   - With two nodes the other node is chosen, and the stopped node is used again within 20 s of `SIGCONT` (3 half-lives plus a beat).

   - Guests that share a memory device and the device under their disks write and read with direct I/O while the process is
     killed, then stopped in order, and started again each time. A read of a block that only the process has waits until it is
     back; no request fails, none reads other bytes, each guest keeps its VMM, its open files and devices and its boot, and
     holds its last round after a pause and a resume.

15. **The virtio-fs lifecycle without DAX.** The no-DAX vhost-user-fs lifecycle.

16. **Closure export and import between peers.** Closure export and import between peers with a local restore.
