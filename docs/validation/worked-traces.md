# Worked traces

| Field | Value |
|---|---|
| Status | Informative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | One connected trace of a sandbox from template to deletion with concrete IDs, records, holds, authority, waits and background work; three failure variants; one ownership transfer |
| Owner area | validation |
| Depends on | [contracts/identity.md](../contracts/identity.md), [lifecycle/README.md](../lifecycle/README.md), [node/store.md](../node/store.md), [artifacts/publication.md](../artifacts/publication.md), [artifacts/collection.md](../artifacts/collection.md), [control-plane/anchors.md](../control-plane/anchors.md) |

This page applies the rules of the pages it links to one example. It adds no rule: where a page and this trace differ, the page wins
and this trace is a defect. The first reading marked each step whose answer no page gave; each is now answered by the page a **Resolved** row names, and what the design deliberately leaves out is marked **Limit**. Every ID below is in its
canonical text form; every derived ID was computed with the construction of [the shared hash](../contracts/identity.md#the-shared-hash),
whose implementation reproduces every vector of `vectors/identity/derived.valid.json`. Values marked *example* are drawn or chosen, not derived.

## Cast

| Item | Value | Source |
|---|---|---|
| Tenant | `t0a1b2c3` | Drawn by the store ([identity-table](../contracts/identity.md#identity-table)); *example* |
| Node A | ID `node-a`, tag `n9x8y7w6`; boot time 2026-11-30T08:00:00Z, boot ID `3f2b8c1e-5a4d-4e6f-9a1b-2c3d4e5f6a7b` | Tag drawn (*example*) |
| Instance of A | `01a22b77-c800-7e6f-9a1b-2c3d4e5f6a7b` | Derived: `btime * 1000` in bytes 0..6, boot ID bytes 6..16 with version 7 and variant ([identity-table](../contracts/identity.md#identity-table)) |
| Node B | ID `node-b`, tag `q2w3e4r5`; boot time 2026-11-30T07:30:00Z, boot ID `c0ffee00-1111-4222-b333-444455556666` | Tag drawn (*example*) |
| Instance of B | `01a22b5c-50c0-7222-b333-444455556666` | Derived as for A |
| Template | `t0a1b2c3/py-base`, version `t0a1b2c3/py-base@1`; root artifact `art1-t0a1b2c3-01a22baeb6807a11bb22cc33dd44ee55` | Version by the store; artifact ID a random UUIDv7 the API server mints ([artifact-id](../contracts/identity.md#artifact-id)) |
| Node class | Display form `fc-14.0/icelake` | *example*; the wire form is the object `{restore_format, cpu_template}`, compared by value; the display form is never parsed ([restore-compatibility](../vmm/README.md#restore-compatibility)) |
| Shape | 2 vCPUs, 2,048 MiB memory, 4,096 MiB root disk | *example* |
| Create operation of S | `01a22be5-a500-7a2b-bc4d-5e6f708192a3` (receipt 2026-11-30T10:00:00.000Z) | Random UUIDv7 of the API server ([operations](../contracts/identity.md#operations)) |
| Sandbox S | `ar1-t0a1b2c3-03hbx4ge3azqvtlud8d49vvi0-n9x8y7w6` | `keep(op, H("agentrun-create-attempt", tenant, op, instance A))`, tag of A ([how-a-sandbox-id-is-born](../contracts/identity.md#how-a-sandbox-id-is-born)) |
| Shard of S on A | `live/live-5.sqlite` | FNV-1a 64 of the ID text `0x73e7c14bf496b475` mod 8 = 5 ([databases](../node/store.md#databases)) |
| Execution E1 | `01a22be5-a69c-7c0d-8e0f-101112131415` | Random UUIDv7 of node A |
| Snapshot op (key `snap-1`) | `54dca70b-5637-8f60-a8cb-34d2352acf05`; digest of `{"publish":true}`: `sha256:e20c26490d77a702a947969fa455a416e3e2bb934f3a08fb5897def68d894e37` | `v8(H("agentrun-mutation", tenant, S, key))`; [canonical-request-digest](../contracts/identity.md#canonical-request-digest) |
| Checkpoint C | `art1-t0a1b2c3-e9043ffaf5e08de991f5c0694142cc7c` | `v8(H("agentrun-operation-artifact", snapshot op, "fork-source"))` ([artifact-id](../contracts/identity.md#artifact-id)) |
| Startup checkpoint SC | `art1-t0a1b2c3-7aa12339f86c8967a3cc76a82c55c759` | `v8(H("agentrun-operation-artifact", prepare op, "startup-checkpoint"))` |
| Pause op (key `pause-1`) | `2e358a5c-b30e-85f6-bbc4-325142baf4ef`; digest of `{"kind":"memory","retention":"node_local"}`: `sha256:107b20261167558dddd8814ce8ffdd2cb2f2549b4bebddf5dfe7564e011b29b1` | Mutation derivation |
| Pause checkpoint P | `art1-t0a1b2c3-a09f809c6a3c88e380364e3e602f8a43` | `v8(H("agentrun-archive-artifact", S, 0, pause op))` ([local-pause-on-the-node](../lifecycle/pause-resume.md#local-pause-on-the-node) step 13) |
| Resume op (key `resume-1`) | `35207d2e-2a2f-8ed1-8d49-119ef1e65cd8`; digest of `{}`: `sha256:a796aa07a2c11640fbdaf2af143c6d0fd01aa3954ad9fcfda3871a28f7246a25` | Mutation derivation |
| Execution E2 | `01a22be8-651a-7bcd-af01-23456789abcd` | Random UUIDv7 of node A at the resume |
| Traffic-resume op of the paused run (if a request woke S) | `7696c65c-387f-8eae-a4fc-5447b894b6d6` | `v8(H("agentrun-traffic-resume", S, 0, E1))` |
| Create operation of S2 | `01a22bee-ccc0-7566-b788-99aabbccddee` (receipt 10:10:00.000Z) | Random UUIDv7 |
| Sandbox S2 | `ar1-t0a1b2c3-03hbx6eprpff7dsvgxaiclx3f-q2w3e4r5` (on A it would have been `...-03hbx6eprp3nibp2zalpz4h7u-n9x8y7w6`) | Attempt derivation with instance B, tag of B |
| Shard of S2 on B | `live/live-0.sqlite` | FNV-1a 64 mod 8 = 0 |
| Execution E3 | `01a22bee-d076-7102-8304-05060708090a` | Random UUIDv7 of node B |
| Kill ops (key `del-1`) | S2: `641088c2-1a15-818a-bc3d-9a41ed8a07e0`; S: `bec92b43-2429-835d-93e9-b64df7481787`; digest of `{}` for `sandboxes.kill`: `sha256:73020eeab59cedf37d813b770a6de34d7696b95a5b47e5d5bd5e2f1d72aa4977` | Mutation derivation |
| Delete op of C (key `del-1`) | `031430a4-4b95-8db5-aa6e-ba2e2b03cab5`; `snapshots.delete` digest `sha256:063bdca779b3c6748cf87e5ae39dfb18e8fc6afd9152c0d8194ea456c6b6f58f` | Mutation derivation with `resource` the artifact ID text ([operations](../contracts/identity.md#operations)); the delete keeps no operation record and replays by state |
| Roster sequence of S's `running` commit | 30206538979213312 = `(ms since 2026-01-01 << 20) \| 0`; stored floor 30206570436493312 (30 s ahead) | [identity-table](../contracts/identity.md#identity-table) |
| Owner claim of S, generation 1 | nonce `bb...bb` (32 bytes); signature `2cfacfb8944f84d22a6cd9d90bcd6c92f9ab4fe46a9ae68840c7f2446af5a2cb` under the key of `vectors/node/owner-lease.valid.json` (a real node's key is random) | [owner-lease](../node/restart-and-adoption.md#owner-lease); the generation is 1 when the create writes the row ([identity-table](../contracts/identity.md#identity-table)) |

Byte offsets used below follow [file-layout](../node/disks/format.md#file-layout): for the 4 GiB disk, `map_len` = 1,048,576, `crc_len` = 4,096,
`payload_offset` = 1,056,768; for the 2 GiB memory file, `map_len` = 524,288, `crc_len` = 4,096, `payload_offset` = 532,480. The run cap of
2 GiB is `max(1024, 2 GiB / 4 MiB)` = 1,024 ([run-cap-and-joins](../node/memory/capture.md#run-cap-and-joins)).

## Step 1: build the template and its tools contract (09:00 to 09:10)

| Aspect | Content |
|---|---|
| Action | The operator stages a tools release (*example* `2026.11.1`: one tools image per system and architecture, its digest, the agent wire, a guest kernel per backend) and activates it once nodes boot it ([tools-releases](../control-plane/templates.md#tools-releases), [tools-releases-and-pins](../guest/boot-contract.md#tools-releases-and-pins)). The operator builds the overlay root offline with `agentrun-oci-template` (`lower.erofs`, `upper.ext4`) and uploads it with `agentrun-remote-image encode-overlay` and `publish`, objects bottom up ([builds](../artifacts/template-images.md#builds), [encoding-as-a-remote-image](../artifacts/template-images.md#encoding-as-a-remote-image)). `PUT /v1/templates/t0a1b2c3/py-base` (no key: content-idempotent) registers version 1; then `POST /v1/templates/t0a1b2c3/py-base/startup` (key `prep-1`, operation `44bee2ef-0134-8065-9203-188f891351f5`) prepares the startup checkpoint SC for class `fc-14.0/icelake` on node A ([registration](../control-plane/templates.md#registration), [startup-checkpoints](../control-plane/templates.md#startup-checkpoints)) |
| Records | Store, one transaction: `templates` (`t0a1b2c3`, `py-base`, 1) with the tools pin, `template_names`, `artifacts` (root, kind `rootfs`), `template_catalog_marks`; read back before `201`. Prepare: `operations` (`template_prepare`, open, lease), `artifacts` (SC `staging`, then `sealed`, then `ready`), `artifact_copies` (`present`), `template_startups` (class, `boot`). Node A: the build sandbox's row in its shard (ended after the capture), `artifacts` and `publication_intents` rows in `node.sqlite` |
| Holds | Node A: the build's thread (outside the starts lane), a hydration fill of the images where its VMM maps no served device, the build sandbox's charge until it ends, SC's checkpoint directory and hold until published |
| Authority | The store for versions, artifacts, copies and the pin; node A for its build sandbox |
| Foreground waits | Registration: one store transaction and the read-back. Prepare: `202` at once |
| Background | The admin worker's pass (operation lease) asks node A to build: images, boot and readiness, settle (`ls -al /`, then 3,000 ms), trim, shed and `stop_reclaim`, capture as a fork source with no children, end the build sandbox, one recording restore for the first-read record; then `PUT /internal/v1/artifacts/{SC}/publication {operation_id, fence}` and seal and ready on the store. A first registration gives the name distribution `hot` ([distribution](../control-plane/templates.md#distribution)) |
| Resolved | SC's ID derives from the prepare operation (cast). `2026.11.1` fits the tools release grammar ([identity-table](../contracts/identity.md#identity-table)). The registration body carries the root key and every object's copy, and the registration binds a `present` row for each ([registration](../control-plane/templates.md#registration)) |

## Step 2: start S and admit it (10:00:00.000 to 10:00:00.412)

| Aspect | Content |
|---|---|
| Action | `POST /v1/sandboxes {source: {kind: restore, from: {kind: startup}, template: "t0a1b2c3/py-base"}, timeout_secs: 30}`. The API server authenticates, resolves `@1` and SC from its catalog, finds no idle stock, acquires the quota charge, mints the create operation, computes `budget_ms` = 30,000 - spent - 1,000, and runs a round; pressure `low`, Direct path ([cluster-side-managed-cell](../lifecycle/create.md#cluster-side-managed-cell), [acquisition](../control-plane/scheduling.md#acquisition)). `TryCreate {operation_id, instance_uid: 01a22b77..., not_after, budget_ms, workload: restore_startup_registered}` reaches A ([messages](../contracts/placement.md#messages)). Node A checks the instance, derives S, takes the lock, a starts-lane place and a restore-gate place, settles the source (class readable), checks the descriptor, resolves SC locally, writes `restoring`, restores, waits for the hello and readiness, and commits `running` ([node-side-create-by-restore](../lifecycle/create.md#node-side-create-by-restore)) |
| Records | Node A shard 5: `sandboxes` row S: `restoring` with `placement_operation_id` = create op, then `running` (`execution_id` E1, `tenancy` 0, `deadline_ms` = commit + 3,600,000, `seq` 30206538979213312); `network_resources` (slot, generation) `prepared` then `active`; `native_admissions` `open`. Shard writer holds: 3 ([write-path](../node/store.md#write-path)). `node.sqlite`: nothing. `<system_dir>/vms/<backend id>/owner.json` written before the VM is configured. Store: nothing. Redis: the quota counter `{prefix}:quota:t0a1b2c3`; the directory key `{prefix}:sandbox:ar1-t0a1b2c3-03hbx4ge3azqvtlud8d49vvi0-n9x8y7w6` at version (0, instance A, seq) |
| Holds | The ledger's room in flight, then the row's charge (guest, overhead, disk, slot) ([the-capacity-ledger](../node/admission-and-capacity.md#the-capacity-ledger)); the host memory reservation of 256 MiB until the reading after next once ready ([host-memory-admission](../node/admission-and-capacity.md#host-memory-admission)); the restore-gate and starts-lane places until the call returns; the sandbox lock from step 4 to the commit; the root as `local_delta` over SC's hold chain ([root-modes-of-a-start](../node/disks/README.md#root-modes-of-a-start)); the flat memory image of SC's chain, mapped in pieces `MAP_PRIVATE` ([mapping](../node/memory/layers.md#mapping)); the network slot generation; the quota charge on the API server |
| Authority | Node A's row: S has no anchor, tenancy 0, and its tag names A |
| Foreground waits | The round (at most `round_interval_ms`, 100), the node's restore and the guest's readiness. No store call ([invariants: S-6](../architecture/invariants.md#stores-leases-and-quota)) |
| Background | The roster carries S to every replica; a consumer publishes a tenancy-zero entry only because the ID bears A's bound tag ([the-roster-and-the-directory](../control-plane/facts.md#the-roster-and-the-directory)); the directory writer sends the Redis publish; the reservation lapses at the reading after next |
| Answer | `201` with the record (`served_from: snapshot`, `data_plane`) and a `connect` ticket `atk1.<payload>.<signature>` with claims `{ver: 1, kid, profile: connect, tenant: t0a1b2c3, sandbox_id: S, iat, exp: iat + 300}` ([format](../contracts/tickets.md#format)) |
| Resolved | `data_plane` is A's data-plane address in `redirect` mode; a ticket renewal answers no endpoint, and a single-sandbox `GET` names the current owner's ([the-record](../contracts/api/sandboxes.md#the-record), [issue-routes](../contracts/tickets.md#issue-routes)) |

## Step 3: a partial disk write and a memory change (10:00:45)

| Aspect | Content |
|---|---|
| Action | Disk: the guest writes 512 bytes of `0xAB` at offset 4,196 of its root disk (block 1, byte 100) through the writer `vms/<backend id>/drive-1.cow`, whose block 1 is `inherit`. The engine holds block 1 alone, reads the parent's 4,096 bytes, merges bytes 100..612, and writes the block at file offset 1,056,768 + 4,096 = 1,060,864 with direct I/O. The first write into chunk 0 also allocates 8 blocks ahead (`local_cow.allocate_ahead_kib` 32: header `allocate_ahead` = 3) ([a-partial-write-over-an-inherited-block](../node/disks/format.md#a-partial-write-over-an-inherited-block), [allocate-ahead](../node/disks/operations.md#allocate-ahead)). Memory: the guest writes one page at image offset 268,435,456; the page was mapped `MAP_PRIVATE` from the base, so the kernel gives the VMM a private anonymous copy ([mapping](../node/memory/layers.md#mapping)) |
| Records | None. The engine writes no map byte for a data write; the allocation records ownership ([ownership-map](../node/disks/format.md#ownership-map)) |
| Holds | The engine's range hold on block 1 for the request |
| Authority | The VMM's delta engine for the writer |
| Foreground waits | The guest's I/O only |
| Background | None. A crash now is recovered by the rebuild: allocation first (`SEEK_DATA`, `FIEMAP` drops the 7 unwritten blocks), recorded zeros on unallocated blocks only |

## Step 4: capture C while S continues on a new writer (10:01:00)

| Aspect | Content |
|---|---|
| Action | `POST /v1/sandboxes/S:snapshot {publish: true}` with key `snap-1`. The API server writes a `fork` operation with no children under the snapshot op, derives C from it, stages C with the operation and answers `202`; the fork coordinator's pass resolves the owner (local view: A) and sends `POST .../S:fork-source` ([snapshot-and-fork-source](../lifecycle/snapshot-fork.md#snapshot-and-fork-source)). Node A: hook `before_checkpoint`; journal `fork_source` (artifact C, no child plan); commit `snapshotting`; capture online: trim with no lock, record `written_pages = dirty_log` in `owner.json`, pause the vCPUs, make `memory.cow`, the VMM writes the pages with `O_DIRECT` at `payload_offset` 532,480 (this first capture of a VM restored from a file finds its pages by `PAGEMAP_SCAN` on Linux 6.7 or later), read given-back ranges, cut the disk (link the writer as `<C>.d1.cow`, create `drive-1.1.cow`, one drive update, drain at most 150 ms), start the dirty log, resume the vCPUs ([the-paused-capture](../node/memory/capture.md#the-paused-capture), [first-and-later-captures](../node/memory/capture.md#first-and-later-captures), [cut](../node/disks/chains.md#cut)). Then plan runs (cap 1,024, joins of up to 4 pages), copy merge pages, mark zeros, seal `<C>.m.cow`, link the chain into C's hold with its index and run table, and commit ([the-seal-of-a-memory-layer](../node/memory/capture.md#the-seal-of-a-memory-layer), [snapshot-and-fork-source](../lifecycle/snapshot-fork.md#snapshot-and-fork-source)) |
| Records | Shard 5: `operations` row (`fork_source`, digest above), row S `snapshotting` then `running` (new `seq` each). `node.sqlite` first, under its writer alone: `artifacts` row C (layout: name, size and media type of each blob; no manifest); C is Layered (S was restored over a base), so no `memory_encodes` row. At the seal the disk's map page 0 holds byte 1 = `0x01` at file offset 4,097 and the CRC of map page 0 at offset 1,052,672 |
| Holds | C's hold `holds/<name>/`: links of `<C>.d1.cow` and `<C>.m.cow`, their indexes, `<name>.runs`, `.owner` pointing at `snapshots/<backend id>-54dca70b56378f60a8cb34d2352acf05/` ([holds](../node/disks/chains.md#holds)); the cut's pin `pins/<name>/` with the base retained, for the publication; the lock from the journal to the seal commit |
| Authority | Node A for C's bytes and layout; the store for C's registry state |
| Foreground waits | The hook (at most `hook_timeout_ms`), the stop (vCPUs paused from step 6 to 11), the seal commits. The data plane is held only from the detach to the attach |
| Background | The fold by tiers once the guest runs ([fold](../node/disks/chains.md#fold)); the index write; the `after_restore` hook with reason `source_resumed`; the fork coordinator seals C on the store from A's disposition and ensures its publication (step 6) |
| Answer | `202` with the `fork` operation; its result names C, its `artifact_progress` goes `publishing` then `ready`, and it completes at `ready` |
| Resolved | The API server stages C under the `fork` operation; the fork coordinator drives its seal and publication, and the caller reads `ready` from the operation. The seal is two commits, `node.sqlite` first ([write-path](../node/store.md#write-path) rule 5). C is Layered ([memory-forms-of-a-checkpoint](../node/memory/README.md#memory-forms-of-a-checkpoint)) |

## Step 5: pause S, then resume it locally under E2 (10:02:00 and 10:03:00.250)

| Aspect | Content |
|---|---|
| Action | Pause: `POST :pause {kind: memory, retention: node_local}` with key `pause-1`. The plan is a local pause ([the-pause-plan](../lifecycle/pause-resume.md#the-pause-plan)). Node A runs steps 1 to 14: lock; journal; hook; commit `pausing`; close egress, detach mounts, pre-pause reclaim (`sync`); the VMM writes the VM state and the pages the dirty log and the device dirty record hold since C into a new layer `<P>.m.cow`, then ends; seal `drive-1.1.cow` as `<P>.d1.cow`; take the launch out of the registry; name P; commit ([local-pause-on-the-node](../lifecycle/pause-resume.md#local-pause-on-the-node)). Resume: `POST :resume {}` with key `resume-1`; node A settles no archive, plans the restore, waits for the launch release (at most `resume_release_wait_ms`, 5,000), commits `resuming`, maps the base in pieces and the runs of `<P>.m.cow` (source 1) and `<C>.m.cow` (source 2) from the run table, makes a new writer in the new VM's chain directory over the hold's chain, runs `after_restore`, commits `running` with E2 ([local-resume](../lifecycle/pause-resume.md#local-resume), [a-local-resume](../node/memory/layers.md#a-local-resume)) |
| Records | Pause: shard 5 holds 3 (accepted; stop; seal): `operations` pause row, row S `pausing` then `paused` (`deadline_ms` = largest int64, `snapshot` = P); `node.sqlite` 1 hold first: `artifacts` row P. Resume: shard 5 holds 2: `operations` resume row and row `resuming` (charge growth), then `running` (`execution_id` E2, generation 2, network `active`, new deadline). A new `owner.json` claim at generation 2 |
| Holds | P's hold: links of `<C>.d1.cow`, `<P>.d1.cow`, `<C>.m.cow`, `<P>.m.cow`, the index of the newest delta; the checkpoint directory `snapshots/<backend id>-2e358a5cb30e85f6bbc4325142baf4ef/` (`vmstate.bin`, its memory entry, `drive-1.img` link of the base, `manifest.json` mode 0400). While paused the row charges its disk only; the exiting VMM keeps its CPU and memory charge until its pidfd reports the exit ([logical-completion-and-physical-release](../lifecycle/README.md#logical-completion-and-physical-release)) |
| Authority | Node A's row |
| Foreground waits | Pause: hook, stop, seal. Resume: the launch release wait, the restore, the guest |
| Background | Pause: the network release behind the answer; a release worker frees the launch after the VMM exits. Sessions stay bound to E1 and stall; the resume to E2 drains them ([sessions-bound-to-a-run](../node/network/ingress.md#sessions-bound-to-a-run)) |
| Sharing | Every restore of the base reads one page cache; the resume reads from disk only its own layers' pages and base pages no other guest read. The disk chain stays near the hold's depth by folds and the rebase ([rebase](../node/disks/chains.md#rebase)) |
| Resolved | P is Layered, so the resume settles no encode ([local-resume](../lifecycle/pause-resume.md#local-resume) step 4). P's `artifacts` row goes at the first lifecycle sweep after no live row names P, its directory after `min(lifecycle.terminal_retention_secs, orphan_age_guard_secs)` unclaimed, and its hold with the directory ([checkpoints-nothing-claims](../lifecycle/delete-expiry.md#checkpoints-nothing-claims)). The generation is 1 at the create and 2 after the resume |

## Step 6: publish C (10:01 to about 10:05, background)

| Aspect | Content |
|---|---|
| Action | The job for C takes one of `publication.concurrent_jobs` (4) turns. Before it orders the step, the control process encodes C's layers into one generation over the chain of C's lineage (keeping the ends of the seal's runs) and names it in a `sealed` memory plan. `encode` (remote process): lay the closure out under `published/`, compare it with the seal's layout, check the `sealed` plan against C's row, encode `<C>.d1.cow` as a portable disk layer over the template's registered layers, read the stored blobs once, answer the manifest and its digest. `send`: `copies:present` for every name (at most 4,096 a call), then each object as a new copy, e.g. the generation data `<prefix>objects/uuid7:t0a1b2c3-01a22be779c07d9d9d9d9d9d9d9d9d9d.01a22be7eef071c181c1c1c1c1c1c1c1`, the disk layer `uuid7:t0a1b2c3-01a22be77da87e4e8e4e4e4e4e4e4e4e`, blobs by `sha256:<hex>`, multipart at 16 MiB, and the root `<prefix>roots/sha256:<root>.<copy>` last ([the-job](../artifacts/publication.md#the-job), [uploads](../artifacts/publication.md#uploads)). `ready`: one store transaction checks the manifest against the staged identity and the copy list for completeness, inserts `present` rows, records the digest, and moves C `sealed` to `ready` ([readiness](../artifacts/publication.md#readiness)) |
| Records | `node.sqlite`: `publication_intents` C (step, fence, upload IDs), `artifacts` C with its manifest and memory chain. Remote process: each step's outcome under its state directory before it answers. Store: `artifacts` C `ready`, `artifact_contents`, `artifact_blobs`, `artifact_copies` rows `present`. C's durable location `origin://<origin-id>/<prefix>roots/sha256:<root>.<copy>` |
| Holds | The intent names C's checkpoint directory; C's hold keeps the deltas; the cut's pin until it is dropped after the publication; the laid-out closure until `ready` is acknowledged ([input-holds](../artifacts/publication.md#input-holds)) |
| Authority | The origin holds the bytes; the store holds readiness and the copies a record reaches; node A holds its local copy |
| Foreground waits | None: the caller holds the `202` and reads the operation |
| Background | After `ready`: the job row is kept `lifecycle.terminal_retention_secs`; the fork operation completes; the pin goes; A's remote process states C's manifest and chain documents in its provider inventory for peers ([peer-discovery](../artifacts/remote-reads.md#peer-discovery)) |

## Step 7: restore a child of C on node B (10:10:00.000 to 10:10:00.950)

| Aspect | Content |
|---|---|
| Action | `POST /v1/sandboxes {source: {kind: restore, from: {kind: snapshot, snapshot: "art1-t0a1b2c3-e9043ffaf5e08de991f5c0694142cc7c"}, template: "t0a1b2c3/py-base"}}`. Placement constrains the CPU template, restore format and agent wire major and picks B. Node B derives S2, settles the source, checks the descriptor against its own qualified CPU templates, restore format and wire major, fetches C's root (from peer A, else the origin; the root carries the chain documents, the manifest, the bitmaps and the frame indexes up to 4 MiB), lays out the closure under `materialized/` through `.fetching/`, pins the origin reads, writes `restoring`, starts the memory backing (a memory device over C's newest generations, over the template's device where B holds the template only at `hot`) and the root backing (a served disk device and a local writer over its descriptor), restores, waits for the hello with the restore seed, commits `running` with E3 ([node-side-create-by-restore](../lifecycle/create.md#node-side-create-by-restore), [what-a-restore-trusts](../artifacts/README.md#what-a-restore-trusts), [a-restores-files](../artifacts/remote-reads.md#a-restores-files), [sources-of-a-restore](../node/memory/README.md#sources-of-a-restore)) |
| Records | Node B shard 0: row S2 `restoring` then `running` (tenancy 0, E3), network records. Remote process of B: `memory-backings/<S2>-<E3>/` and `root-backings/<S2>-<E3>/` records, device records ([backings-and-their-records](../node/remote-process.md#backings-and-their-records)). Store and Redis: as step 2 |
| Holds | B's ledger charge and host memory reservation; restore-gate and starts-lane places; the device memberships; the descriptor link in S2's chain directory; sparse chunks and the materialized closure (refetchable) |
| Authority | B's row: tag `q2w3e4r5` names B, so S2 needs no anchor |
| Foreground waits | One root read before admission; the restore; guest faults that miss read from peers or the origin within `remote_read.guest_read_deadline_secs` (30) |
| Background | Settling forms (a filled part, a laid-out disk) for the next start ([settled-forms](../node/memory/layers.md#settled-forms)); C carries no first-read record, so no playback |
| Resolved | The API server reads C's record from the control store and keeps the read 5 s for C and the tenant; the manifest stays cached ([cluster-side-managed-cell](../lifecycle/create.md#cluster-side-managed-cell) step 2). The create pays one store read unless a create of C in the last 5 s paid it |

## Step 8: delete everything, each resource when its ownership ends (10:30 and later)

| Aspect | Content |
|---|---|
| Action | `DELETE /v1/sandboxes/S2` (key `del-1`): owner B; tenancy 0 and no `archive_in_flight`, so no store call; node B kills ([node-side](../lifecycle/delete-expiry.md#node-side), [cluster-side](../lifecycle/delete-expiry.md#cluster-side)). `DELETE /v1/sandboxes/S` likewise on A. `DELETE /v1/snapshots/art1-t0a1b2c3-e9043ffaf5e08de991f5c0694142cc7c` (key `del-1`): the store moves C `ready` to `deleting`. The collector, in its first round after each copy is older than `collector.min_object_age_secs` (86,400): claims `collector:<origin>` (fence f), lists the origin's copies, drops those a record reaches, condemns C's copies (`condemned`; C `purging`), delivers the condemnation to the admitted incarnations of A and B (`PUT /internal/v1/condemnations/{origin}/{id}`), each records it and answers what it may still read, decides, deletes in batches of at most 16 after a tenure check, marks the copies `deleted`, the condemnation purged and C `purged`, and tells the nodes to forget ([the-condemnation-protocol](../artifacts/collection.md#the-condemnation-protocol), [fenced-delete](../artifacts/collection.md#fenced-delete)) |
| Records | Shards: rows `killing` then `ended` (`ended_here`), kept 86,400 s then removed by history retention in batches of 256 ([history-retention](../node/store.md#history-retention)). Redis: directory removals; quota released. Store: `artifacts` C `deleting`, `purging`, `purged`; `artifact_copies` `condemned`, `deleted`; `condemnations` row. Nodes: `condemnations` rows until purged |
| Holds released | At `ended` (logical): the route closes, sessions end. After each VMM exit (physical): the CPU and memory charge, the launch (devices, cgroup leaf, run directory) by a release worker, the network slot, which then cools; on B the backings close and their records go; the VM's chain directory goes after its VMM exited ([release](../node/disks/chains.md#release)). P's and C's holds on A go when their checkpoint directories go. B's materialized closure and sparse chunks are refetchable and go under the disk guard ([accounting-by-filesystem](../node/disks/roots.md#accounting-by-filesystem)) |
| Authority | Each node for its rows; the store for C's registry state and copies; only the collector deletes origin objects |
| Foreground waits | Each kill waits until the VMM has the kill signal; the snapshot delete waits for one store transaction |
| Background | Release workers; the slot sweep; the collector's round; history retention |
| Resolved | After `deleting`, the API server asks A, C's origin node, to release C once, best effort; A drops its row, and the sweep removes the directory and hold once no row claims them; a missed release is bounded by the disk guard ([node-side-collection](../artifacts/collection.md#node-side-collection)). S2 holds no reference on C, so the delete succeeds ([snapshots](../contracts/api/sandboxes.md#snapshots)). |
| Limit | The template stays: its latest version answers `409` to a delete and no route deletes a name ([templates](../contracts/api/templates.md#templates)), and every image of every tools release is a collection root ([the-collector](../artifacts/collection.md#the-collector)). "Everything" here is every sandbox and snapshot |

## Failure variant 1: the control process restarts during the capture of C

1. The process dies between the driver's snapshot entry and its return (kill point S1). The VMM survives (`KillMode=process`); the guest may be
paused by the VMM. The caller already holds the `202` and its operation; the fork coordinator's call to the node fails, and its next pass asks
again once the node serves.

2. Inventory finds row S `snapshotting` with its `fork_source` journal and a live VMM whose claim verifies at generation 1, so it adopts the guest
([adoption-evidence](../node/restart-and-adoption.md#adoption-evidence)). The driver's adoption settles a disk cut left in flight: it asks the VMM which
writer it serves and finishes or takes back the switch, and where nobody can say it keeps every file and refuses the next capture
([recovery](../node/disks/chains.md#recovery)).

3. A guest whose memory its launch serves is refused `recovering` until the launch registry holds its launch again, then captured
again under the same operation and the same artifact ID C ([adoption-evidence](../node/restart-and-adoption.md#adoption-evidence)). The memory writer of
the first attempt still holds its pages; the next capture writes into it again ([what-a-failed-capture-leaves](../node/memory/capture.md#what-a-failed-capture-leaves)).

4. A crash after the `node.sqlite` commit of the seal and before the shard commit leaves records that no row stands on; the reconcile drops them,
and the seal finishes ([write-path](../node/store.md#write-path) rules 5 and 6).

5. The client retries with key `snap-1`: the same operation `54dca70b-5637-8f60-a8cb-34d2352acf05`, answered from the store's operation record; the coordinator's
repeated fork source makes the node wait for the entered operation or answer the sealed artifact ([transition-table](../lifecycle/snapshot-fork.md#transition-table)). A body with another digest answers `idempotency_conflict`.

6. Objects an abandoned encode wrote under its own assigned names are named by nothing and go by the orphan sweep after `orphan_age_guard_secs`.

## Failure variant 2: a lost publication commit reply

1. C's `ready` transaction commits; its answer is lost (kill point B5). The store holds C `ready` with its copies `present`.

2. The caller of `ready` asks again; the store answers by the artifact, writes nothing and inserts no second copy row
([lost-commit-replies](../artifacts/publication.md#lost-commit-replies)).

3. A lost `send` answer: the next `send` request for the step answers the outcome the remote process recorded under its state directory.

4. The archive form of the same fault, for S paused with `retention: archived`: `archives:commit` answers `committed`, the answer is lost; the node
keeps the row `archiving` and sends again with a backoff of 2 s doubling to 300 s, never reading a transport error as an answer; the store answers
`committed` by the artifact; only then the node commits `ended` with a kept copy ([archive-stages-on-the-node](../lifecycle/archive.md#archive-stages-on-the-node)).
A local resume in between answers `settle`; the API server calls `archives:abandon`, which answers `committed`, so the resume takes the archived
path ([local-resume](../lifecycle/pause-resume.md#local-resume) step 2).

## Failure variant 3: an old collector delete after a republication

Object K is a content-named blob, `sha256:<np>`: the compiled `network-policy` document that a pause of a sandbox with an inline
network policy adds ([a-sealed-checkpoint-and-its-digest](../artifacts/README.md#a-sealed-checkpoint-and-its-digest)). Assume (*example*) that
the origin's operator has set its collector to `enforce` (every shipped configuration runs `dry_run`), that S was created with an inline policy, paused with `retention: archived` (archive X1), and resumed by an archived resume whose confirm
released X1 ([archived-resume](../lifecycle/archive.md#archived-resume)). X1's copy of K is `K.c1` =
`objects/sha256:<np>.01a22be7eef071c181c1c1c1c1c1c1c1`.

| Time | Event | Records |
|---|---|---|
| T+24 h | Collector C1 holds `collector:<origin>` at fence 7, condemns `K.c1` with X1's other copies, starts deleting | `K.c1` `condemned`: no record reaches it, and no reference can be added to it |
| T+24 h + 10 s | C1 stalls past its 60 s lease | — |
| T+24 h + 75 s | C2 claims the tenure at fence 8, delivers, decides, deletes `K.c1`, purges, tells the nodes | `K.c1` `deleted` |
| T+25 h | S is archived again with the same policy (archive X2), whose closure holds the identical blob K; `copies:present` answers none present; node A uploads `K.c2` = `objects/sha256:<np>.01a23142ef8072c282c2c2c2c2c2c2c2`; X2's archive commit, a ready transition, inserts a `present` row for `K.c2` | The store refuses any reference to `K.c1` |
| T+25 h + 5 s | C1 wakes; before its next batch it reads its tenure, finds fence 8 above its 7, and sends nothing. A delete it had already sent lands | It deletes nothing (`K.c1` is gone) and cannot reach `K.c2` |

X2's root names `K.c2`, which exists ([the-delayed-old-collector](../artifacts/collection.md#the-delayed-old-collector)).

## Transfer example: a running migration of S from A to B

This example replaces step 8 for S: at 10:05, S runs on A at E2, tenancy 0, with no anchor.

| # | Action | Records and authority |
|---|---|---|
| 1 | The migrator calls `POST /internal/v1/migrations {sandbox: S, target: node-b}` with key `mig-1`: operation `808b713a-589a-83f5-9c53-78f0616a3523`, derived with the tenant in S's ID and `resource` `migrations` ([operations](../contracts/identity.md#operations)). The API server resolves owner A and writes a `migrate` operation; `202` ([1-request-and-plan](../lifecycle/migration.md#1-request-and-plan)) | Store: `operations` row, open |
| 2 | B holds room (`:hold-inbound`) for `deadline_secs + hold_margin_secs` (600 + 180 s): the guest's shape, scratch and a slot as a placement offer under the migration's ID, in memory ([2-the-target-holds-room-before-the-first-stop](../lifecycle/migration.md#2-the-target-holds-room-before-the-first-stop)) | B's ledger `offers`; never on disk |
| 3 | A receives the pause with the handoff plan (target B, lease 120 s, attempts 3, stop timeout 120 s, rounds 8) | A journals the pause |
| 4 | Rounds while S runs: each harvests the dirty set into `rounds/NNNNNNNN.set`, copies pages with `process_vm_readv`, encodes one generation, cuts the disk, then `archives:handoff-round`; B prefetches each round from A as a peer ([4-rounds-while-the-guest-runs](../lifecycle/migration.md#4-rounds-while-the-guest-runs)) | A's chain directories and publication store; B's hydration store |
| 5 | Stop: A closes egress, pauses the VMM, captures the rest, cuts the disk, holds the VM paused, lays the closure out for peers ([5-the-stop-and-hold-before-commit](../lifecycle/migration.md#5-the-stop-and-hold-before-commit)). The recovery checkpoint is `art1-t0a1b2c3-ac272243bbb588b9b0a9bcdbeebf4d7b` = `v8(H("agentrun-archive-artifact", S, 0, p))` with `p` = `b64a1b4f-1417-87fc-bab5-650d3ba98785` = `v8(H("agentrun-handoff-pause", migration op))` | A's row `pausing`, VM held; the row's charge stays on the held VMM |
| 6 | Commit: B holds the closure (`artifacts/{id}:hold`); one store transaction writes the Archive and Resume transitions: anchor `Active` at tenancy 1, owner B, `pending` (attempt `d5f77383-28f0-82e3-87a9-21b81ac1ad39` = `v8(H("agentrun-resume-attempt", migration op, 1))`: a handoff's first restore attempt takes the migration's operation and the source's tenancy plus one), a `handoffs` row, artifact `held` with its root and holders [A, B] ([6-the-commit](../lifecycle/migration.md#6-the-commit), [transitions](../control-plane/anchors.md#transitions)) | Store: `anchors` S (`active`, tenancy 1, `pending` 1), `handoffs`, `artifacts`. The anchor is now the authority |
| 7 | Advance: B is sent `:restore` with `expiry: inherited`, `activation: run`; B journals the restore (`request_operation_id` = migration op, tenancy 1), writes `restoring`, restores from the held closure, commits `running` with execution `267c192e-e5d5-847f-88d5-8a11d2c9cbff` = `v8(H("agentrun-resume-execution", attempt))` ([7-advance-and-confirm](../lifecycle/migration.md#7-advance-and-confirm)) | B's shard 5 (the same FNV shard on every host): row S at tenancy 1 |
| 8 | Confirm: the exact compare-and-set on owner B, tenancy 1 and the attempt clears `pending`; the operation ends `running_on_target`; the store owes `release_kept_copy` to A as a node notice | Store: anchor `Active` without `pending`; `node_notices` (`release_kept_copy`, `art1-t0a1b2c3-ac272243bbb588b9b0a9bcdbeebf4d7b`, `node-a`) |
| 9 | A ends its held VM and commits `ended` with a kept copy until the notice or `kept_copy_max_age_secs` (300). `ended_here` stays unset, since S left by the handoff, so owner resolution follows the anchor to B ([owner-resolution](../control-plane/anchors.md#owner-resolution), [node/store.md](../node/store.md)) | A's row `ended`, `kept_copies` row |
| 10 | Directory: B's roster entry at tenancy 1 is published only after the anchor names B at tenancy 1; it beats A's tenancy-0 copy by the `(tenancy, owner, seq)` order ([ordering](../control-plane/anchors.md#ordering)). Sessions ended at the stop; the client reconnects with the same ticket, which binds the sandbox only | Redis key version (1, instance B, seq) |
| 11 | Delayed messages: a second copy of the commit answers by the attempt; a late `:restore` for tenancy 1 after a revert meets B's refusal record; a late request for A's run is refused `stale_run`; obsolete-run cleanup acts only on positive evidence and the exact run ([lost-replies-and-late-restores](../lifecycle/migration.md#lost-replies-and-late-restores), [obsolete-runs](../lifecycle/archive.md#obsolete-runs)) | — |

A delete of S after the transfer finds tenancy 1, so the kill writes a `Deleted` tombstone (`killed`) on the anchor, kept 3 days
([cluster-side](../lifecycle/delete-expiry.md#cluster-side)).
