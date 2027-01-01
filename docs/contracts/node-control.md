# Node control API

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The HTTP API a node serves to the cell (the node control routes) and to an operator (the node admin routes): transport and credentials, the rules every verb keeps, each verb, and how the standalone node's public API relates to it |
| Owner area | contracts |
| Depends on | [contracts/README.md](README.md), [contracts/errors.md](errors.md#internal-codes), [contracts/identity.md](identity.md#operations), [node/control-process.md](../node/control-process.md) |

## Transport and credentials

The node's control listener (`api.listen`, `api.transport`; mutual TLS where not loopback) serves three sets of routes:

| Routes | Credential | Callers |
|---|---|---|
| `/internal/v1/...` (node control) | `nodeControl`: the cell's control token for this node | API servers, the admin worker, the collector |
| `/v1/...` (public shape, standalone only) | Tenant bearers from the node's configuration | Tenants of a standalone node |
| `/v1/drain`, `/v1/info`, `/v1/network`, `/livez`, `/readyz` | Node admin token (`/livez`, `/readyz` none) | Operators, probes |

A managed node's public routes are off: tenants reach a managed node only through the cell and the data plane. Placement and facts are gRPC on the fact
listener ([contracts/placement.md](placement.md), [contracts/fact-plane.md](fact-plane.md)).

## Rules

1. **Every journaled mutation names its operation ID**, derived as [contracts/identity.md](identity.md#operations) says, and the canonical request digest. The node
journals the operation before its side effect; a replay with the same digest answers the recorded outcome; another digest is `idempotency_conflict`.
`warm:kill`, `cancel-create`, `hold-inbound`, the template targets and the condemnations name none: each is idempotent by its own key.

2. **The incarnation is named where a verb may land on a node that restarted under it**: `create`, `take` and `materialize` carry
`expected_instance`; `cancel-create` and `discard` carry `instance_uid`; the environment, application and network-policy updates carry
`expected_instance` and the run. `kill` and `DELETE` carry an optional run fence (`tenancy` and `execution_id`, both or neither). `touch`,
`pause`, `resize`, `patch`, `resume`, `rollback`, `fork-source`, `publish-template`, `checkpoint-rootfs` and the inbound hold carry no fence:
their operation journal and the sandbox lock order them. A mismatch is a typed refusal, never a guess.

3. **Deadlines are carried where a verb waits**: `budget_ms` (create, resize, network policy), `not_after` (create, `fork-source`), `deadline_ms` (toolkit build),
`deadline_at` (prefetch, hold). The node never waits past one. Only an archived pause, `fork-source`, `publish-template`, a startup prepare, a
toolkit build and `checkpoint-rootfs` answer `202` and run on; their operation is queryable by `operations/{id}/disposition`.

4. Answers use the internal error codes of [contracts/errors.md](errors.md#internal-codes); a side effect whose outcome the node cannot prove answers
`ambiguous` with a disposition the caller can query later.

## Verbs

| Verb | Purpose |
|---|---|
| `GET /internal/v1/sandboxes/{id}`, `POST /internal/v1/sandboxes/query` | One record; records by IDs, labels and states for a list |
| `PATCH /internal/v1/sandboxes/{id}` | Labels, replaced, and the members of the `lifecycle` that change: the node lays them over the row under its lock, so two patches at once both hold |
| `POST .../{id}:kill` | Kill, idempotent by operation |
| `POST .../{id}:pause` | Pause (local or archived, with the archive target and delay) |
| `POST .../{id}:resume`, `:rollback`, `:resize`, `:touch` | As the public routes. A resume and a rollback answer as `:restore` does |
| `POST .../{id}:checkpoint-rootfs` | Capture a running guest's root disk for publication without stopping it; answers `202` with the operation, the owned block count and the reserved head revision ([node/disks/chains.md](../node/disks/chains.md#the-persistent-root-disk-checkpoint)) |
| `POST .../{id}:fork-source` | Capture the parent of a fork with its child plan digest; answers `202` before the guest's hook runs ([lifecycle/snapshot-fork.md](../lifecycle/snapshot-fork.md#snapshot-and-fork-source)) |
| `POST /internal/v1/sandboxes:materialize` | Start fork or batch children from an authorized ready artifact, one result per slot (a place in the restore gate, which a child waits for; then a place of the starts lane, which it waits for holding no thread). An archived restore uses `:restore` |
| `POST .../{id}:restore`, `GET .../{id}:restore-status` | Restore a sandbox whose anchor the caller advanced, under its tenancy and lease; read where the restore stands. A node that holds `node.max_concurrent_restores` restores refuses the next as retryable capacity before it writes anything; an admitted restore waits for a place of the starts lane, holding no thread |
| `POST .../{id}:fence-restore` | Refuse a pending restore at its tenancy (an archived resume superseded by another) |
| `POST .../{id}:discard-superseded-run` | End a run whose anchor moved on, when the node still holds it |
| `POST .../{id}:cancel-create` | End an unborn create attempt |
| `POST .../{id}:hold-inbound`, `:release-inbound` | A migration target's hold of room (with live mount and toolkit demands), and its release |
| `POST .../{id}:publish-template`, `:checkpoint-root` | Template publication; the disk cut a template build needs |
| `PUT /internal/v1/artifacts/{artifact_id}/publication`, `GET` the same | Start or join the publication of an artifact the node holds, `{operation_id, fence, stale?, ready?}` (`stale`: objects whose copies the store refused; `ready: true`: the store holds the artifact, and the published job ends); answers its status: `phase`, `manifest`, `manifest_digest`, `memory_chain`, `rootfs_chain`, `object_digests`, `durable_location`, `vcpus`, `mem_mib`, `disk_mib`, `failure` (the admin worker drives it, [control-plane/workers.md](../control-plane/workers.md)) |
| `GET`, `PUT .../{id}/environment`; `GET .../{id}/application`, `POST .../application/restart` | As the public routes, at the owner |
| `POST`, `GET .../{id}/disk-versions`; `PUT .../{id}/disk-versions/rules`; `PATCH`, `DELETE .../{id}/disk-versions/{version_id}` | The disk versions of a sandbox at its owner ([node/disks/versions.md](../node/disks/versions.md#the-calls-of-one-sandbox)). Each mutation carries `mutation` beside the public body (`take`, `rules`, `amend`); the rules carry `bound_bytes`, the most that the tenant's policy lets the disk and the space of its versions take together. A list's last page names no `next_cursor` |
| `GET`, `PUT .../{id}/network-policy`; `GET`, `POST .../{id}/exports`; `GET .../{id}/usage`, `.../diagnostics`; `POST .../{id}/diagnostics/sentry-dumps` | As the public routes, at the owner |
| `POST /internal/v1/artifacts/{artifact_id}:release` | `{tenant_id}`: drop this node's row of an artifact nothing will consume here again; idempotent; answers `{artifact_id, dropped}`. Sent by the API server after a snapshot delete, by the admin worker for a `release_kept_copy` notice and for an unpublished fork's checkpoint |
| `POST /internal/v1/artifacts/{artifact_id}:prefetch`, `:hold` | A migration target fetches an artifact's objects ahead of the restore, and holds them until the restore or the hold's release ([lifecycle/migration.md](../lifecycle/migration.md)) |
| `POST /internal/v1/warm:take`, `warm:kill`, `warm:list` | Warm stock ([node/warm-stock.md](../node/warm-stock.md)) |
| `PUT /internal/v1/template-targets` | The pushed set of templates, toolkits and tools images, with a fence and a revision |
| `POST /internal/v1/toolkits:build`, `GET /internal/v1/toolkits/builds/{operation_id}` | A toolkit build and its result |
| `GET /internal/v1/operations/{operation_id}/disposition` | Whether an operation's side effect happened: one disposition of [contracts/errors.md](errors.md#side-effect-dispositions), or `running` while it is in flight |
| `PUT /internal/v1/condemnations/{origin_id}/{condemnation_id}` | Hold a collector's condemnation, which names each object with the copies taken, and acknowledge it with the candidates the node still claims (may still read); forget it once purged ([artifacts/collection.md](../artifacts/collection.md#the-condemnation-protocol)) |

## Bodies

The executable form of every route of this page, the node-to-cell calls and the store API is
[schemas/internal-api.schema.json](schemas/internal-api.schema.json): each route with its credential, request type and answers, and every type
(JSON Schema 2020-12). The tables below summarize the bodies the lifecycle pages name. JSON as [contracts/README.md](README.md#shared-encodings)
says: request objects refuse unknown fields, integers only, times in Unix milliseconds unless named `*_secs`. Types named here are the public API's where they share a name ([contracts/api/sandboxes.md](api/sandboxes.md)).

**NodeStart** (the placement protocol's `workload`, canonical JSON, at most 320 KiB):

| Field | Type | Meaning |
|---|---|---|
| `tenant_id` | text | The tenant |
| `start` | tagged union on `kind` | `boot_configured` or `boot_registered` (`template_ref`, `vcpus?`, `mem_mib?`, `vcpus_resize?`, `mem_resize?`); `restore_startup_local`, `restore_startup_registered` (`template_ref`); `restore_snapshot_configured`, `restore_snapshot_registered` (`template_ref`, `artifact_id`) |
| `budget_ms` | int, ≥ 1 | The attempt's budget |
| `effective_lifecycle` | lifecycle | `ttl_secs`, `on_expiry`, `auto_resume` as resolved by the API server |
| `network` | network input | The resolved network input (egress mode, adapter profile version, inspection, policy digest and content reference, DNS servers) |
| `labels` | map text → text | At most 128 |
| `class`, `limits` | object | The sandbox class and its limits |
| `remote_memory`, `rootfs` | arrays of enum | The memory backends and root realizations the start accepts |
| `archive_target` | `none` or an origin | Where a pause archives |
| `restart_application` | bool, default false | Replace the application of a restore. A boot starts it once with the workload's environment, so the flag changes nothing there; a template that declares none is refused |
| `diagnostics`, `memory_guard`, `idle_reclaim` | object, optional | As the create named them; `idle_reclaim` with all three figures, and absent where it is never |
| `archive_after_secs`, `replica_period_secs` | int, optional | Pause and protection timers |
| `env` | map text → text, optional | The environment ([guest/linux-agent.md](../guest/linux-agent.md)) |
| `mounts` (at most 16), `live_fs`, `toolkit_mounts` (at most 8), `export_path` | optional | Mount declarations ([node/mounts.md](../node/mounts.md)) |
| `disk_versions` (of `boot_configured` and `boot_registered` alone) | `{root?, root_from_version?, rules?, durable?}`, optional | The rules of the disk versions of the boot's data disk: the ephemeral mount whose source says `keeps_versions`, which may name `from_version`. `durable` is what the control store has of that version, its origin, its size, its document and each object with its copy: a node without the version's files reads them there ([node/disks/versions.md](../node/disks/versions.md)). A workload with such a mount names no archive target, no archive delay and no replica period |

**Configured starts** (`boot_configured`, `restore_startup_local`, `restore_snapshot_configured`) carry `application`, the start in the
template start's shape: the node fills it from its configuration's template; a request that names a different start is refused.

**NodeTake** (the placement protocol's `take`): `request_id`, `expected_instance` (absent in a take the placement protocol carries, whose request
names the node and the incarnation; required on the HTTP route), `operation_id`, `tenant_id`, `key` (the warm key), `resources`,
`effective_lifecycle`, `network`, `labels`; optional `restart_application`, `env`, `budget_ms`, `replica_period_secs`,
`diagnostics`, `memory_guard`, `idle_reclaim`, `mounts` (at most 16), `live_fs`, `toolkit_mounts` (at most 8), `export_path`. Answer: `outcome` (`taken`, `no_warm`,
`rejected`, `failed`), `sandbox` (a NodeRecord, or null), `stock` (of `failed` alone: the `sandbox_id` of the stock that is gone with the
take, and `ended`, whether its end is proven), `error` (or null). A repeat of a failed take answers the same and picks no other stock.

**NodeRecord** (at most 128 KiB): `sandbox_id`, `execution_id` (or null), `tenant_id`, `template_ref`, `tools_image?`, `envd?`, `backend`, `cpu_template`, `state`,
`tenancy`, `owner` (node and incarnation), `seq`, `resources`, `vcpus_max?`, `mem_resize?`, `class`, `limits`, `diagnostics?`, `memory_guard?`, `idle_reclaim?`, `labels`,
`effective_lifecycle`, `effective_network`, `pause_kind` (or null), `resume_mode` (or null), `checkpoint_artifact_id` (or null), `memory_base?`,
`application_start?`, `warm_key?`, `end_reason?`, `ended_here?`, `archive_in_flight?`, `mounts?`, `kept_versions?`, `live_fs?`, `toolkit_mounts?`, `export_path?`,
`exports?`, `created_at`, `updated_at`, `expires_at`.

`effective_network` is the network as the request that bound it stated it (the create, the take, the restore or the last live policy update that
applied: its egress mode, required capabilities, adapter profile, inspection, pinned selection and DNS servers), with the effective digest the
node bound it to and the row's binding revision. The node keeps the statement in the row beside the digest, without the inline document (the
selection names its digest); a live update that does not apply leaves the statement that stood. A run with no native network states the empty
binding.

`kept_versions` says what the sandbox keeps disk versions of (`data_disk`, `root`), and is absent where it keeps none. `mounts` are the live
mounts that a restore binds again: they name no data disk. By `kept_versions` the API server refuses a fork that would leave the data disk
behind and every move, before it accepts them, and a commit of an archive or a replica has no restore specification to make.

`created_at` is when the sandbox was created: no verb moves it, a restore on another node takes it from the restore specification, and
stock taken for a create is as old as its take. `updated_at` is the row's last write.

`memory_base` is the startup checkpoint whose memory lies under the guest's own: a startup checkpoint is its own base, a guest restored from
a checkpoint has that checkpoint's, and one that booted has none. A seal, an archive's commit and every descriptor carry it, so that a restore
goes first to a node that has that memory decoded.

| Call | Request | Answer |
|---|---|---|
| `:restore` | `request_id`, `operation_id`, `operation_digest`, `tenant_id`, `tenancy`, `instance_uid`, `execution_id`, `resume_mode`, `source` (an authorized artifact descriptor), `restore_spec` (`envd` in it says that the sandbox ran the SDK daemon, and with which user and directory: the restored one runs it again, under a credential of its own; `memory_guard` and `idle_reclaim` are the sandbox's, told to its guest again), `virt` (the kind of node the tenant requires), `remote_memory`, `rootfs`, `lease_expires_at`, `expires_at`, `network_authority`, `archive_target`; optional `restart_application`, `archive_after_secs`, `replica_period_secs`, `diagnostics`, `expiry` (`inherited` or a new one), `activation` (`run` or `pause`), `inbound_hold` (the migration whose hold keeps the room: the restore takes it over in the step that admits it) | `sandbox` (a NodeRecord, as the node runs it now), `resume_mode` (how it was brought back), `data_plane` |
| `sandboxes:materialize` | `request_id`, `expected_instance`, `operation_id`, `operation_digest`, `slot`, `sandbox_id`, `tenant_id`, `source`, `virt`, `resources`, `class`, `limits`, `effective_lifecycle`, `network`, `labels`, `remote_memory`, `rootfs`, `archive_target`, `replica_period_secs?`, `memory_guard?` and `idle_reclaim?` (the parent's) | `outcome` (`ready`, `rejected`, `indeterminate`), `slot`, `sandbox` (or null), `error` (or null) |
| `artifacts/{id}:prefetch` | `migration_id`, `sandbox_id`, `memory_chain`, `holders` (1 to 16 peers), `deadline_at`, `rootfs_chain?`, `rootfs_base?`, `rootfs_drive?` | `objects`, `bytes`, `fetched_bytes` |
| `artifacts/{id}:hold` | `migration_id`, `sandbox_id`, `tenancy`, `held` (the artifact descriptor), `deadline_at` | `artifact_id`, `already_held`, `objects`, `bytes` |
| `warm:kill` | `tenant_id`, `sandbox_id` | `outcome` (`killed`, `taken`, `held_for_offer`, `busy`, `not_found`), `sandbox` (or null) |
| `warm:list` | `tenant_id`, `key` | `sandboxes` (at most 1,024: `sandbox_id`, `ready_age_secs`, `held_for_offer`), `truncated` |
| `archives:commit` (node to cell) | `sandbox_id`, `operation_id` (or null), `tenancy`, `archive_attempt_id`, `commit_not_after`, `network_policy_content?`, `artifact`, `resume_mode`, `restore_spec`, `expires_at` | `outcome`: `committed`, `superseded`, `deleted`, `abandoned`, `expired` |
| `archives:handoff` | `commit` (as above), `handoff` (the plan), `peers` (`root`, 1 to 16 `holders`), `source_ms?` | As `archives:commit`, plus `refused`: the target could not hold the checkpoint, and the store was not asked |
| `archives:handoff-round` | `migration_id`, `sandbox_id`, `artifact_id`, `round` (≥ 1), `memory_chain`, `deadline_at`, `rootfs_chain?`, `rootfs_base?` (the lowest layers of `rootfs_chain` that the source does not hold: how many, and the digest and size of the image that they make), `rootfs_drive?` (the disk's index in the device layout) | As `:prefetch` |
| `archives:abandon` | `sandbox_id`, `artifact_id`, `tenancy`, `archive_attempt_id`, `commit_not_after` | `outcome`: `abandoned` or `committed` |
| `replicas:commit` | `sandbox_id`, `tenancy`, `round` (≥ 1), `network_policy_content?`, `artifact`, `resume_mode`, `restore_spec`, `expires_at` | `outcome`: `committed`, `stale`, `pending`, `superseded`, `deleted` |

### Query parameters

The schema's routes carry no parameters, so they are listed here. `tenant_id` is required on `GET .../{id}`, `.../application`,
`.../environment`, `.../network-policy`, `.../usage`, `.../diagnostics` and `.../exports`, and on `POST .../diagnostics/sentry-dumps`.
`DELETE .../{id}` takes `tenancy` and `execution_id`, both or neither (one alone is `400`), and answers `204`. `GET .../diagnostics` takes
`from_ms` (0), `to_ms` (the largest value) and `limit` (1 to 2,000, 2,000 by default, clamped). `DELETE /internal/v1/artifacts/{id}/publication?fence`
needs its fence; a fence below the job's is refused; an ended job answers as it stands; no job is `404`.

### Template targets

`PUT /internal/v1/template-targets` is invalid (`400`) with a fence or revision of 0 or more than 1,024 templates. It is accepted
when its fence is above the accepted one, or equal with a higher revision. The accepted push itself, sent again because its answer
was lost, is answered as it was the first time; any other is `409` and nothing changes. Toolkits, tools
images and kernels are replaced only when the set advances. Each entry may be refused on its own, checked in order: `duplicate`,
`backend_not_linked`, `origin_not_read`, `disks_not_served`; a refused entry never blocks the others. The answer is
`{fence, revision, refused}`. A template leaving the set is not evicted for it, and a node that hears nothing keeps its last set.

### Registration

A registration's answer carries `{view_epoch, condemnations}`: every decided condemnation not yet purged. The node adopts them
before it counts itself registered (its tag is accepted, it adopts them, then it clears a tag conflict), since an incarnation
admitted after a decision never hears it from the collector ([artifacts/collection.md](../artifacts/collection.md#on-the-node)).

## Node-to-cell calls

What a node asks of the cell, on the API servers, with its `nodeIdentity` token (which proves its `node_id`; the store binds its tag at first
registration):

| Call | Purpose |
|---|---|
| `POST /internal/v1/nodes/register` | Register an incarnation with its tag, fact address, data-plane address and peer key; withdraws every other incarnation of the node ID |
| `POST /internal/v1/archives:commit` | Commit an archived pause: the artifact's ready transition, the anchor's `Archived` write and the operation's end in one transaction ([artifacts/publication.md](../artifacts/publication.md#readiness)) |
| `POST /internal/v1/archives:handoff`, `:handoff-round`, `:abandon`, `:fail` | A migration's commit, its round, and an archive the node gives up or failed |
| `POST /internal/v1/replicas:commit`, `replicas:release` | A protection round's replica on the anchor, and its release |
| `POST /internal/v1/runs:ended` | A run that ended on the node and may have an anchor: the cell ends the anchor ([lifecycle/delete-expiry.md](../lifecycle/delete-expiry.md#the-nodes-report)) |
| `POST /internal/v1/disk-versions:commit` | `{version, origin_id, document, objects, commit_not_after, sent}`: record a disk version as durable. Without `sent` nothing is written, and the answer says whether the version would fit the tenant's quota. The outcomes: `committed` (with the digest of the document that was recorded, which may be that of an earlier try), `fits`, `over_quota`, `deleted` and `expired` (the version has ended: the node drops its copy), `late` (with the store's time), `superseded`, `stale_copies`, and `foreign`: a node commits only versions of sandboxes that were born on it. A refusal is never an answer about the version: the node asks again, for a `403` may be of its certificate ([control-plane/store.md](../control-plane/store.md)) |
| `POST /internal/v1/disk-versions:report` | `{disks}`, 80 rows at the most, a sandbox and each version it names one each: what changed of the disk versions of the node's sandboxes, each over the digest of the list that the cell was told before (`base`). Answers `{whole}`, the sandboxes that the node is to send whole. It says nothing that a create or an authorization reads ([node/disks/versions.md](../node/disks/versions.md#what-the-cell-is-told)) |
| `POST /internal/v1/disk-versions:roster` | `{after?, upto?, disks}`, 1,000 at the most: every sandbox of the node in one range of IDs that has disk versions, with the digest of its list. What the cell has in that range and the node does not name has ended. Answers `{whole}` too |
| `POST /internal/v1/kept-copies:check` | `{sandbox_id, artifact_id}`: answers `{needed}`, whether the sandbox's anchor names a checkpoint that the node keeps for other nodes; read-only ([lifecycle/archive.md](../lifecycle/archive.md)) |
| `POST /internal/v1/origins/{origin_id}/copies:present` | `{names}` (at most 4,096): answers each name's `present` copy on the origin, or none; read-only ([artifacts/publication.md](../artifacts/publication.md#object-keys-and-copies)) |
| `POST /internal/v1/origins/{origin_id}/copies:missing` | `{keys}` (at most 256 copy keys): the origin answered "not there" for these, asked by their exact keys with credentials it took. The store answers how many were `present` until then; none of them is answered to a publication again, and nothing is deleted ([artifacts/collection.md](../artifacts/collection.md#copies-the-origin-lost)) |
| `POST /internal/v1/artifacts/ranges:discover` | Peer discovery ([control-plane/facts.md](../control-plane/facts.md#peer-discovery)) |
| `POST /internal/v1/nodes/network-policy-catalog:sync`, `POST /internal/v1/nodes/network-policy-content:read` | The tenant policy catalogs and content a node needs (`NetworkPolicySyncRequest` answered `NodeNetworkPolicySyncResponse`, up to 18 MiB, which names each version asked for that it does not bring as `unknown` or `revoked`; `NetworkPolicyContentRequest` answered the document or `404`; every other node call answers at most 4 MiB). The API servers send `network-policies:prepare {tenant_id, required}` (at most 16, unique) to 8 nodes, those holding the tenant first, then by the SHA-256 of `"{tenant}:{node_id}"`, within 2 s; a node answers `202`, or `network_unavailable` with no policy source or with 1,024 tenants queued and this one not among them; a newer hint replaces an older one, and each maintenance pass takes 4 hints, 5 s each, a failed one queued again unless a newer one came |

Each is idempotent by its operation, artifact or disk version: a lost answer is asked again and answered the same. An `archives:commit`,
`replicas:commit` or `disk-versions:commit` that names a copy a collector took answers `stale_copies` with the objects: nothing was committed, and the node stores a new copy of each
before it asks again ([artifacts/publication.md](../artifacts/publication.md#readiness)).

## Node admin

| Route | Behavior |
|---|---|
| `POST /v1/drain` | Close new admissions (the operator's fence reason); `DELETE /v1/drain` reopens; running sandboxes stay |
| `PUT /v1/templates/{name}` | `{backend, rootfs {path}, mounts (at most 64), scratch_disks (at most 4, each {size_bytes, fs}: the node builds their bases)}`, answered `{template}`: register a node-configured template (a standalone node's first template) |
| `POST /v1/templates/{name}/startup` | `{vcpus (1), mem_mib (512)}`, answered `{template, vcpus, mem_mib, built_at}`: build its startup checkpoint synchronously in a place of the mutations lane; a later build replaces it, a request during a build, or while the node still registers the template its file names, is told to retry, and until one exists a start of the bare name answers `snapshot_not_ready` |
| `GET /v1/info` | `{version, draining, backends (name to capabilities), host {kvm, page_size, soft_dirty}}` |
| `GET /v1/network` | What the native network holds, from the node's memory and with no call to the kernel: `{hub, uplink, stock {target, ready, building, attaching, pooled, held, released, doomed, strays, waiting}, taken {ready, waited, built, refused}, addresses {in_use, sweeping, cooling, free}, sweep {waiting, oldest_secs, apart, last {ended_secs_ago, took_ms, taken, left}}}`. `?slots=true` adds `slots`, the slots that runs hold in the order of their sandboxes (`{sandbox, run, tap, zone, subnet, admissions, vmms}`), `limit` of them (100, at most 500) after the sandbox `after`, and `next` where a page follows. `404` on a node without a native network |
| `GET /livez` | `200` while the node makes progress ([node/control-process.md](../node/control-process.md#health)) |
| `GET /readyz` | `200` in the serving phase; the body carries the fence reasons and `traffic_degraded`, neither of which changes the status |

## Vectors

`vectors/node-control/` holds a replayed mutation (same digest: the recorded outcome), a conflicting replay, a verb at another incarnation, a verb past its
deadline, and each disposition answer.
