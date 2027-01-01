# Sandbox routes

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | Every public route on a sandbox: the record and its state, create, get, list, patch, kill and delete, pause, resume, snapshot, fork, rollback, resize, touch, template publication, environment, application, network policy, usage and diagnostics, exports, tickets, and snapshots |
| Owner area | contracts |
| Depends on | [contracts/api/README.md](README.md), [lifecycle/README.md](../../lifecycle/README.md), [contracts/errors.md](../errors.md), [contracts/identity.md](../identity.md) |

## The record

| Field | Meaning |
|---|---|
| `sandbox_id` | The sandbox's ID ([contracts/identity.md](../identity.md#sandbox-id)) |
| `tenant_id`, `template`, `tools_image` | The owner, the template version (`owner/name@N` or a bare name), the digest of the tools image its guest runs (a restored one that of the guest it was saved from) |
| `state` | One public state ([State](#state)) |
| `archived` | `true` when the paused sandbox's checkpoint is archived (it then has no owner node) |
| `execution_id` | The current run, for correlation only; `null` while paused |
| `backend`, `cpu_template` | Where it runs |
| `vcpus`, `mem_mib`, `disk_mib`, `vcpus_resize`, `mem_resize` | Its size and resize maxima |
| `class`, `limits` | Its class (`latency_sensitive`, `best_effort`), its disk and egress rates, and the limits of flows its create named |
| `labels` | At most 128 string labels |
| `effective_lifecycle` | The lifecycle in force ([Create](#create)) |
| `effective_network` | The effective egress mode, adapter profile, inspection, policy digest and selection, DNS servers, binding revision |
| `pause_kind`, `resume_mode` | How it paused (`memory`, `filesystem_only`) and how it resumes (`memory_restore`, `cold_boot`); `null` while running |
| `checkpoint_artifact_id` | The checkpoint it resumes from, while paused |
| `survives_node_failure` | Whether a replica or an archive protects it |
| `replicated_at_ms` | Of a sandbox with `replica_period_secs`: when its last replica was committed. Absent before the first one, without protection, and while the sandbox is archived or restoring. What the sandbox did since is lost with its host. A sandbox whose node is silent has no record to answer: its `503 owner_unavailable` carries the time |
| `served_from` | On a create's answer: `warm`, `snapshot` or `template`. No other answer has it, a resume's neither: its `placement: local` is how a caller asks for no archive |
| `connect_ticket`, `ticket_expires_at` | On a create's and a take's answer: the first connect ticket and its end ([Tickets](#tickets)) |
| `mounts`, `toolkits`, `exports` | What the guest mounts: the mounts as its create declared them and a mount slot completed them, the toolkits each with its mode, and the export path. Each is absent where there is none, and the same while the sandbox runs, is paused or is archived |
| `application_start` | The outcome of the application's start on a create, a resume or a take: `started` for a boot of a template that declares an application and for a restore or take that asked for a restart, `restored` for a restore or a take of warm stock, `none` for a boot of a template that declares none; a replayed create answers what its source says (`restored` for a restore, whatever its restart) |
| `data_plane` | `{mode: redirect, endpoint, protocol: sandbox-vsock-http-upgrade-v1}`: the owner node's data-plane address. A create, take, resume, restore and rollback answer name it, and so does a single-sandbox `GET`; a list and an archived record omit it |
| `created_at_ms`, `updated_at_ms`, `expires_at_ms` | Times; `expires_at_ms` is `null` while paused (the TTL bounds running time only) |

`env` is never answered back.

## State

| `state` | Meaning |
|---|---|
| `creating`, `restoring` | Starting: a boot, or a start from an artifact |
| `running` | The node vouches for the guest |
| `snapshotting`, `forking` | An online capture; the guest keeps its data plane |
| `pausing`, `paused`, `archiving` | Going to, being, or committing a pause (`archived: true` once an archive committed) |
| `resuming`, `rolling_back` | A restore of its own checkpoint |
| `killing` | Ending |
| `quarantined` | The node cannot prove that no VM runs under the row; only kill and get are accepted |

Idle warm stock is never listed, read or routed. An ended sandbox answers `410 gone` while its tombstone or the ended row of its node exists
(3 days for a tombstone), then `404`. [lifecycle/README.md](../../lifecycle/README.md#commands-each-state-accepts) holds the commands each
state accepts.

## Create

`POST /v1/sandboxes` answers `201` with the record once the guest is ready. **No idempotency key**: every create mints a fresh sandbox ID.

| Field | Rule |
|---|---|
| `source` | **A tagged union; a source never falls back**: `{kind: boot, template, vcpus?, mem_mib?, vcpus_resize?, mem_resize?}`, `{kind: restore, from: {kind: startup}, template}`, or `{kind: restore, from: {kind: snapshot, snapshot}, template, remote_memory?, root?}`. A boot that names no size takes the cell's default; a template whose firmware fits one shape boots at that shape, and a create of it that names another, or a resize, is `400` |
| `vcpus_resize`, `mem_resize` | A resizable boot: `vcpus_resize{max_vcpus}` (the size up to 32) and `mem_resize{mode: grow \| grow_and_shrink, max_mib}`; `grow` grows while running and shrinks only by a filesystem-only pause and a resume that names a size; `grow_and_shrink` also shrinks by `:resize` to the size it was created with ([lifecycle/resize.md](../../lifecycle/resize.md)) |
| `delivery.warm` | `prefer` (default) or `never`: the only control over warm stock |
| `restart_application` | The application runs with this create's environment: a restore or a take stops it and starts it again ([guest/linux-agent.md](../../guest/linux-agent.md#the-application-and-its-replacement)). A boot starts it once with that environment, so the flag changes nothing there and the answer does not depend on whether stock was idle. A template that declares no application: `400` |
| `lifecycle` | `ttl_secs` 1 to 604,800 (default `api_server.default_ttl_secs`; a standalone node's `lifecycle.expire_ttl`), `on_expiry` `kill` or `pause`, `expiry_pause_kind` `memory` or `filesystem_only`, `auto_resume` (default `true`), `idle_timeout_secs` |
| `network` | A network input: `egress_mode`, `adapter_profile_version` (1; another is `invalid_request`), `inspection` (`packet`, `http_tls_sni`), `policy` (a selection, [network-policies.md](network-policies.md)), `dns.servers` (1 to 3). Absent: the network of the tenant's warm profile whose source is **written as the create's is** (kind, template and size as the owner wrote them; a resize is no part of it), else the deployment's default. No other field changes the answer: not `delivery`, `env`, `mounts` or `limits`, nor a new version of the template. A profile network the replica cannot read refuses the create. The default is on a cell `api_server.default_network` (built in: `native` egress, adapter profile 1 (dual-stack), inspection `http_tls_sni`, an empty policy selection, which allows everything but the deny set within the tenant's ceiling); on a standalone node its `network.native.guest_profile`, `http_tls_sni`, and `network.default_policy` or no policy (an empty selection); a node's startup build boots under the same network |
| `labels` | As in the record: at most 128, and 16,384 bytes of names and values |
| `class` | Absent: the tenant's default class; above the tenant's highest class: `400` (never lowered) |
| `limits` | `disk` and `egress` `{bytes_per_sec?, operations_per_sec?}`, each with at least one of the two, and at most the class's ceiling per vCPU times the vCPUs. A later change of the vCPUs [moves them](../../lifecycle/resize.md#what-a-resize-does). `flows` `{new_per_sec?, open?}`, at least one of the two: the new TCP connections a second, and as many new flows of every other protocol beside them, and the flows open at once. Each is at most the class's ceiling (512 and 4,096 where the operator set none), whatever the vCPUs; one left out is the node's own (500 and 1,024). A resume, a restore and a fork's child keep them, and no resize changes them |
| `env` | At most 128 names of 1 to 256 bytes (`[A-Za-z_][A-Za-z0-9_]*`, not the reserved prefix `AGENTRUN_`), values of at most 32,768 bytes with no NUL, 131,072 bytes together, and 163,840 bytes as JSON; never answered back. A restore lays them over the variables that its checkpoint's guest holds, those of the template's start among them, as a boot lays them over the start's. Warm stock serves them where the result is the same: a restore, a template whose start has no command, or `restart_application: true`. A standalone node's stock serves them only with the last |
| `timeout_secs` | How long the caller waits for ready, 1 or more. The default is the ceiling, and a value above it is cut to it. **The ceiling** is `placement.create_wait_timeout_secs` (60) and [what the start is known to need](../../lifecycle/create.md#cluster-side-managed-cell) |
| `mounts`, `live_fs` | Live mounts ([node/mounts.md](../../node/mounts.md#live-mounts)); a create with a provider's mount (`source.kind: provider`) names `live_fs` (`delivery: nfs`, `capture`, optional `hold_budget_ms` 1 to 600,000, with `remount_on_resume` alone), one with none names none: a scratch disk or a filesystem device alone names none. A cached provider's mount may bound its cache: `cache_secs` (1 to 3,600) and `cache_lookups` (`all`, `positive`); either on a mount that is not cached is `400` |
| `toolkits`, `exports` | Toolkit mounts (at most 8) and an export path ([node/toolkits-and-exports.md](../../node/toolkits-and-exports.md)) |
| `data_disk`, `disk_versions` | A disk of its own that keeps disk versions, and their rules ([Disk versions](#disk-versions)) |
| `diagnostics` | `{enabled, period_secs?, top_n?, watermark_percent?, include_cmdline?}` |
| `memory_guard.early_kill` | Absent: the node's default |
| `idle_reclaim` | `{after_secs, min_growth_mib?, max_cpu_millicores?}`: once the workload rested for `after_secs` (1 to 86,400; 0 is never, as where the field is absent), using at most `max_cpu_millicores` (50; 1 to 1,000,000), the guest gives back what its kernel cached for it since, where that is at least `min_growth_mib` (32; 1 to 1,048,576). The next command that reads the same files is slower. A resume, a rollback and a fork's child keep it; a restore of a snapshot has its own create's. Warm stock serves it. A Windows or macOS guest, or one whose tools image is older than the field, is `unsupported_combination` ([guest/linux-agent.md](../../guest/linux-agent.md#a-resting-guest)) |
| `source_policy` | Refused, `unsupported_combination`: no node keeps a start off a class of source. A snapshot restore's `remote_memory` and `root` name the backends it may use: each must be one the tenant may use (`400` names the one that is not), and on any other source they are `400` |

| Answer | When |
|---|---|
| `201` | Ready; `served_from` says how |
| `400 invalid_request`, `unsupported_combination` | A field rule; a combination the target or the guest profile does not offer |
| `404 not_found` | The template or snapshot is not the caller's to read |
| `409 snapshot_not_ready` | A startup restore with no ready checkpoint |
| `422 sandbox_not_ready` | The guest did not become ready; never retried |
| `429 quota_exceeded`, `rate_limited`; `429 capacity_unavailable` | The tenant's quota or rate; the tenant's own create queue is full |
| `503 capacity_unavailable`, `snapshot_not_restorable`, `artifact_unavailable` | Retryable: no node can take it now |
| `500 create_outcome_ambiguous` | An attempt is still unknown: the body's `sandbox_ids` lists every attempt; a delete of each is safe |

**A retry is a new attempt with a new sandbox ID on an untried node**; the attempt ID derives from the operation and the target node
([lifecycle/create.md](../../lifecycle/create.md#attempts-and-retries)).

## Get

`GET /v1/sandboxes/{id}` answers `200` with the record from the owner node, or for an archived sandbox from its anchor (`state: paused`,
`archived: true`). Only an operation that needs a running guest answers `409 explicit_resume_required` for a paused sandbox.
The record of a single-sandbox read carries the owner's `data_plane`, which a client uses after the owner changed. A ticket renewal
never answers an endpoint, so it reads no owner.

## List

`GET /v1/sandboxes?cursor&limit&state&label=key=value&consistent` filters by repeated labels (at most 16, all of which
a sandbox has to bear; one key with two values is `400`) and states. The answer carries
`sandboxes`, `next_cursor`, `unreached_nodes` (how many nodes did not answer) and `anchors_unread` (whether archived sandboxes could
not be read); archived sandboxes are listed as `paused` with `archived: true`.

1. The list is in the order of the sandbox IDs, over all pages. `next_cursor` stands for the last ID given, so its length does not depend on the
size of the cell. A cursor that is not one of the caller's lists answers `400`.

2. A page asks the nodes that may hold a sandbox of the tenant: those whose roster names one that is not idle warm stock, and those whose
roster the replica has not read ([control-plane/facts.md](../../control-plane/facts.md#the-roster-and-the-directory)). Each is asked for the first
`limit + 1` records after the cursor (at most 1,000). A node that has been silent for so long that its sandboxes read as `lost`
([control-plane/api-servers.md](../../control-plane/api-servers.md)) is not asked, for it would cost every page its deadline: it counts as unreached. One that the
replica never heard is asked.

3. One deadline holds for the page, `api_server.list_deadline_ms` (2,000). At most `api_server.list_concurrency` (64) nodes are asked at a time. The
archived sandboxes are read after the nodes, in the last 500 ms or more, so a sandbox that is archived meanwhile is found.

4. Where two sources name one sandbox, the record of the higher tenancy is given, and at one tenancy the archived one.

5. A node that did not answer is asked again by the next page, for the IDs after the cursor. What it holds before the cursor is missing from this
walk: a caller that needs every sandbox starts the list again, or asks with `consistent=true`.

6. `consistent=true` asks every node, the lost ones too, and fails, retryable, instead of answering a partial page.

## Patch, kill and delete

| Route | Body | Answer |
|---|---|---|
| `PATCH /v1/sandboxes/{id}` | `labels?`, `lifecycle?` | `200` with the record. `labels` replaces them all; of `lifecycle` the members named change and the others stay. An `expiry_pause_kind` with an expiry that kills is refused `unsupported_combination`; a change of the expiry to `kill` drops the kind. A lifecycle patch of a running sandbox restarts nothing |
| `DELETE /v1/sandboxes/{id}` | — | `200` with the final record; kills a running sandbox, deletes a paused one's checkpoint, cancels an unborn attempt at its node; a repeat answers the final record |

A kill of a sandbox that never moved writes no tombstone ([lifecycle/delete-expiry.md](../../lifecycle/delete-expiry.md)).

## Pause and resume

`POST /v1/sandboxes/{id}:pause`

| Field | Rule |
|---|---|
| `kind` | `memory` (default) or `filesystem_only` (resumes by a cold boot, never by traffic) |
| `retention` | `node_local` or `archived`; absent: the tenant's archive policy |
| `archive_after_secs` | 1 or more: a local pause that the node archives this many seconds after the seal, in place of the tenant's delay. It needs the tenant's archive target `object_storage` (else `409`) and no `retention` (else `unsupported_combination`); absent: the tenant's delay |
| `memory_compression` | `none`, `lz4`, `zstd` |
| `hook_timeout_ms` | The `before_checkpoint` hook's bound, 100 to 600000 |
| `drop_page_cache` | Default `false` |

`200` with the record for a local pause (no store write); `202` with an operation for an archived pause (the node commits the archive).
A request that names no `retention` gets either, by the tenant's policy: with the default policy, which archives at once, it is `202`.
A guest that no archive can hold (every one but Linux: [guest/README.md](../../guest/README.md)) then stays on its node and answers
`200`, and `retention: archived` is refused with `400 unsupported_combination`.
A pause of a paused sandbox answers the record (an archived pause of a local one starts its archive).

`POST /v1/sandboxes/{id}:resume {restart_application?, placement?: local|any, remote_memory?, root?, vcpus?, mem_mib?}` answers `200` with
the record. A local resume restores on the owner node; an archived resume makes one conditional anchor write, restores, and answers
synchronously; `remote_memory` and `root` narrow the tenant's as a create's do; a size applies to a sandbox paused to its disk alone. An exact replay of a completed resume answers its result from the
node's journal. A resume of a running sandbox answers the record.

## Snapshot, fork and rollback

| Route | Body | Answer |
|---|---|---|
| `POST /v1/sandboxes/{id}:snapshot` | `publish?` (store the checkpoint durably), `memory_compression?`, `hook_timeout_ms?`, `drop_page_cache?` | On a standalone node, `200` with the snapshot artifact once sealed; `publish: true` is `400 unsupported_combination`. In a cell, `202` with a `fork` operation that has no children, whose result names the artifact; `publish` defaults to `true`, and `publish: false` is `400 unsupported_combination` |
| `POST /v1/sandboxes/{id}:fork` | `count` (1 to the tenant's `fork_max`), `labels?`, `publish?`, `spread?{max_per_node, when_unsatisfiable: reject \| relax}`, `memory_compression?`, `remote_memory?`, `root?`, `hook_timeout_ms?`, `drop_page_cache?` |  |
| `POST /v1/sandboxes/{id}:rollback` | `snapshot_id`, `remote_memory?`, `root?` | `200` with the record: the sandbox's VM replaced by a restore of one of its own checkpoints |

A snapshot is a fork source with no children ([lifecycle/snapshot-fork.md](../../lifecycle/snapshot-fork.md)); the standalone node and the
cell take the same request. A checkpoint is published only at its capture: no route publishes an existing snapshot later. In a cell
every reader of a snapshot (a create from it, a rollback to it) reads a `ready` record, so a cell snapshot is always published
([D-64](../../decisions/register.md#deviations-from-sandbox-lab)).

## Resize and touch

`POST /v1/sandboxes/{id}:resize {vcpus?, mem_mib?}` answers `200` with the record; mixed grow and shrink is `400`; a shrink of memory under
`mode: grow` is `409`; a grow past a maximum declared at create is `400`; a size its boot shape does not hold is `400`; a size it already
runs at is `200` and changes nothing ([lifecycle/resize.md](../../lifecycle/resize.md#what-a-refused-resize-answers)).

`POST /v1/sandboxes/{id}:touch` sets the deadline to now plus the TTL and restarts the idle timer; `running` only.

## Template publication

`POST /v1/sandboxes/{id}:template {name, origin, start?, object_compression?, published?, grants?, memory?: none|source, memory_compression?, tools_release?, drop_page_cache?}` answers `202` with an operation that registers the next version of the caller's template `name`
([artifacts/template-images.md](../../artifacts/template-images.md#layers-from-a-sandbox)). `published` and `grants` name nobody who may
not read the version that the sandbox booted, where that is another tenant's (`403`;
[control-plane/templates.md](../../control-plane/templates.md#a-version-that-holds-another-tenants-bytes)).

## Environment

| Route | Behavior |
|---|---|
| `GET /v1/sandboxes/{id}/environment` | Names, `epoch`, `revision` and delivery acknowledgements; no values |
| `PUT /v1/sandboxes/{id}/environment` | `{expected_epoch, expected_revision, mode: replace |

A stale epoch or revision is `409`; a later revision refuses an older operation; an empty string is a value, not a deletion. Paused, archived and
transitioning sandboxes refuse live updates without waking. A guest profile without an environment file refuses both routes
(`unsupported_combination`).

## Application

`GET /v1/sandboxes/{id}/application` reads the application's `generation` and its last launch or replacement status (no configuration values).
A first launch whose check passed reads `ready`: the guest reports its first launch `running`, whose readiness the node owns, and a running
sandbox's launch passed the node's check before its row ran; a restart's readiness is the guest's own.
`POST /v1/sandboxes/{id}/application/restart {expected_epoch, expected_revision, expected_generation, timeout_ms?}`, with an idempotency key,
requires a running sandbox and complete environment delivery, and answers `200` with `ready` or `failed`. An unknown result blocks other
lifecycle mutations and environment updates until an identical retry fetches it, at most until 10 s after the restart's own limit; a kill stays available.

## Network policy

`GET /v1/sandboxes/{id}/network-policy` reads the desired, prepared, active and last-applied revisions, and the `phase` of the network: a
sandbox that runs on without one says `pending` and why, until the node has opened it
([node/network/enforcement.md](../../node/network/enforcement.md#open-and-close)). `PUT` with `{expected_revision, policy}`
and an idempotency key changes the selection live ([node/network/enforcement.md](../../node/network/enforcement.md#live-policy-updates)); it
answers `200` with the binding once the node reports it applied; a node that has not applied it answers as an owner failure does. The DNS servers never change on a live update.

## Usage and diagnostics

`GET /v1/sandboxes/{id}/usage` answers the guest's CPU, memory, interface counters since the admission was first served, and its latest OOM
kills (at most 32). `GET /v1/sandboxes/{id}/diagnostics?from_ms&to_ms&limit` reads the samples the sandbox's node
stored for a create that asked for diagnostics (its agent samples while past a watermark and when its OOM handling acts; the node
keeps them `diagnostics.retention_hours`, 72): `from_ms` and `to_ms` are int64 at least 0, `limit` 1 to 2,000. It answers
`{sandbox_id, samples (oldest first), truncated (more matched than the limit)}`, for a running sandbox and for an ended one: the
node asked is the one that runs it, else the one the anchor last named, else the one its ID was minted for (a kill of a sandbox
that never moved writes no anchor). A node that holds nothing of it answers `404`; other failures map as an owner's do. The
node's own exchange with the guest, which confirms each drained offer, is the agent's ([guest/linux-agent.md](../../guest/linux-agent.md#diagnostics)). A sentry guest's answer also carries `sentries`, the reports the
node kept ([sentry/confinement.md](../../sentry/confinement.md#metrics)).

`POST /v1/sandboxes/{id}/diagnostics/sentry-dumps {containers?}` (at most 64 container names; absent: every sentry of the guest, the agent's included;
given: only those containers' sentries) reads a dump of each sentry of a running sandbox, by its owner tenant: `200 {sandbox_id, sentries}`, at most 64
entries of `{launcher: agent | oci, container, dump (at most 1 MiB), log (at most 64 KiB), health, error}`. A sandbox that is not running answers `409`;
an ended one `410`. The node bounds the read at 30 s and the API server at 45 s; an agent of a wire before 1.2 is refused the request (`unsupported`).

## Exports

`POST /v1/sandboxes/{id}/exports {toolkit, as}` (idempotency key) and `GET /v1/sandboxes/{id}/exports`
([node/toolkits-and-exports.md](../../node/toolkits-and-exports.md#exports)).

## Disk versions

A sandbox whose create names `data_disk` has one ext4 disk of its own at `data_disk.path`, beside the root, and may
take **disk versions** of it: the disk as it was at an instant, while the guest runs on
([node/disks/versions.md](../../node/disks/versions.md)). In this API "version" alone means a version of a template
or of a network policy; these are always "disk versions".

| Create field | Limits |
|---|---|
| `data_disk.path` | Absolute, 2 to 4,096 characters, and not over, under or equal to a mount, a toolkit or an export |
| `data_disk.size_gib` | 1 to 256 |
| `data_disk.owner`, `data_disk.mode` | For a fresh disk alone: a name or uid of at most 32 characters, and 0 to 07777 |
| `data_disk.from_version` | A disk version of the same tenant: the disk begins as it and keeps versions itself. `size_gib` is the version's (`400` names the right one). Another tenant's version, one past its end time, and one of a sandbox that ended are `404 disk_version_not_found`; `409` where the node's base of such a disk was made again since the version. The create goes to the node that took the version. A durable version starts on another node too, where that one is full, silent or gone, and the create then waits until all of the disk is there: a `503` that comes meanwhile is to be sent again, and the node goes on reading |
| `disk_versions.root` | Disk versions may hold the root too. Such a root keeps the syncs of its overlay, which costs writes, and its versions hold everything the guest wrote to the root: credentials, shell history, logs |
| `disk_versions.root_from_version` | A disk version of the same tenant that holds a root: the root begins as it, over the same template's image. The create names the same template in the same version as the sandbox of the version did: another one is `400`, since what the guest wrote is a broken file system over other images. Named without `root` the sandbox keeps no versions of its own root. The create starts on the version's node, also where `data_disk.from_version` names another version. A version that holds no root is `400` |
| `disk_versions.rules` | `keep_last_count`, `keep_last_secs`, `max_bytes`, each at least 1. `max_bytes` absent is the size of the disk, and it is charged to the sandbox beside the disk |

Only a boot takes them, and warm stock serves no such create. `disk_versions` that names neither `data_disk` nor
the root is `400`. A version holds the data disk, the root, or both: a take says `root` where the sandbox asked for
root versions, and a sandbox that keeps versions of its root alone takes the root at every take.

| Route | Body | Answer |
|---|---|---|
| `POST /v1/sandboxes/{id}/disk-versions` | `{labels?, keep?, durable?, expires_after_secs?, root?}` | `201` and the disk version |
| `GET /v1/sandboxes/{id}/disk-versions` | `cursor`, `limit` (1 to 1,000, default 100) | `{versions, next_cursor, rules, versions_bytes, layers}`, oldest first |
| `PUT /v1/sandboxes/{id}/disk-versions/rules` | The whole set of rules: one that is left out is gone | The first page of the list |
| `PATCH /v1/sandboxes/{id}/disk-versions/{version}` | `{labels?, keep?, durable?, expires_after_secs?}`; labels are added, `expires_after_secs: 0` takes the end time away | The disk version |
| `DELETE /v1/sandboxes/{id}/disk-versions/{version}` | — | `200` and the disk version as it was last |

A disk version: `{id, sequence, taken_at_ms, data_disk_bytes?, root_disk_bytes?, labels, keep, durability,
expires_at_ms?, upload_refused?}`. At most 16 labels, a name and a value of at most 128 characters each.

- **Every mutation takes an idempotency key.** A take under the same key answers the same disk version; under a new
  key it cuts another one. The key of a take is therefore never optional in a client.
- **A disk version is safe against the loss of its node only when `durability` is `durable`.** `uploading` is as
  `local`.
- **A disk version holds the data disk, and the root where the create asked for it.** What belongs together, such
  as an agent's session record and its files, belongs under the one path. A version that holds the root is never
  durable.
- A take answers `409` where the sandbox keeps no disk versions, is not running, changed while its guest wrote back,
  or its guest refuses; `503` (try again with the same key) where the guest needs more than 60 s, another take of
  the sandbox runs, or the space is used up by versions that something holds.
- A version that is not there, of another sandbox, past its end time or spelled another way is `404`.
- Calls that would lose the data disk are refused as `not_capturable`: a snapshot, a fork, a move, a pause to the
  disk alone or with an archive, a template with memory. A pause to memory with `retention: node_local` keeps it.
  A sandbox that keeps versions of its root alone is captured as any other, and its children keep no versions.

- A sandbox that keeps disk versions pauses without an archive. A node of a cell that is short of disk may end
  such a paused sandbox (`end_reason: disk_pressure`), and its disk versions end with it.

**In a cell** the API server checks every range before it asks a node, and the node checks again:

- A create that names `data_disk` goes only to a node that states `disk.versions`
  ([contracts/fact-plane.md](../fact-plane.md)); where no node of the cell does, it is `400` at once.
- A create whose disk names `from_version` starts on the node that holds the version. The node is read from the
  version's ID, and no store is asked. While that node is silent or full the create waits for it within its own
  time; a node that left the cell took its versions with it (`404`); and where this replica's list of nodes may be
  older than the node, the answer is `503` and never `404`.
- The tenant's policy bounds the disk and the space of its versions together (`data_disk_gib_max`, 64 GiB; 0 lets
  the tenant have neither), at the create and at new rules. Where rules name neither `keep_last_count` nor
  `keep_last_secs`, the policy's `disk_version_keep_last_count` (100; 0 fills in none) is the count.
- A tenant whose policy replicates its sandboxes (`replica_period_secs`) has no data disk and no root versions: a
  replica does not carry a disk that keeps versions (`unsupported_combination`).
- Nothing of such a sandbox is archived: its create names no archive target to its node, whatever the tenant's
  policy says, and a pause that asks for an archive is refused by name.
- A take, the list and new rules go to the node that runs the sandbox; an amend and a delete go to the node the
  version is on, whatever became of the sandbox. A take has 240 s there, any other call 15 s.
- **A durable version outlives its sandbox and its node.** It ends by a delete or at its end time. An amend and a
  delete work for as long as it is there: on its node first, and then on its record in the control store
  ([control-plane/store.md](../../control-plane/store.md)). Where the node has dropped its own copy or has left the
  cell, the record alone is changed. While the node does not answer, a delete is `503`, since the node could record
  the version again, and an amend is `503` but for one: a later end time, or none, is promised at once.
- While a version is being recorded as durable, a delete and a new end time of it answer `503`: the same call works
  a moment later.
- A tenant's durable versions are bounded by the policy (`durable_disk_version_gib_max`, 1,024 GiB,
  and `durable_disk_version_max`, 10,000): objects that versions share count once. A version that does not fit stays on its node
  as `local` with `upload_refused: over_quota`, and nothing tries it again until an amend asks with `durable: true`.
- An end time is a whole second: it is never before the time that was asked for, and less than a second after it.

| Status | Of which route | When |
|---|---|---|
| `200`, `201` | All; `201` is a take's | Done. `Idempotency-Replayed: true` where the key was used before for the same request |
| `400 invalid_request` | All | A body outside its schema, a label, an end time, a limit, a cursor or a rule out of range, a mutation without a key; a take with `root` and `durable` |
| `401`, `403` | All | No credential, or one that the tenant's policy does not hold |
| `404 not_found` | All | No such sandbox of this tenant; a version that is not there, of another sandbox, past its end time or spelled another way |
| `409 conflict`, `409 idempotency_conflict` | Mutations | The sandbox keeps no disk versions, does not run, or changed meanwhile; the key was used for another request |
| `409 not_capturable`, `409 unsupported_combination` | A take, an amend | The guest cannot write back; `durable` or `root` where the deployment has neither |
| `410 gone` | All | The sandbox ended |
| `429` | All | The tenant's rate |
| `503 owner_unavailable`, `503` | All | The node does not answer, a take is to be sent again with the same key, or the version is being recorded as durable |

### The disk versions of all sandboxes

A cell keeps an index of the disk versions of a tenant. The standalone node has none, and answers these routes as
`unsupported_combination`.

| Route | Query or body | Answer |
|---|---|---|
| `GET /v1/disk-versions` | `sandbox_id`, `label` (`key=value`, at most 16, a version has all of them), `state`, `taken_from_ms`, `taken_before_ms`, `cursor`, `limit` | `{versions, next_cursor}`, newest first |
| `GET /v1/disk-versions/{version}` | — | One of the list |
| `PATCH`, `DELETE /v1/disk-versions/{version}` | As below the sandbox | As below the sandbox. It is the same call, and a key that was used on one of the two paths names the same request on the other |
| `GET /v1/disk-version-usage` | `cursor`, `limit` | `{disks, durable, next_cursor}`: one row for each sandbox that keeps or kept disk versions, by its ID, and what all the durable versions take of what the policy allows |

One of the list: `{version, sandbox_id, state, ended_at_ms?}`.

| `state` | Meaning |
|---|---|
| `local`, `uploading`, `durable` | The version is there, with this durability |
| `ended` | A delete, its end time or the end of its sandbox took it. It stays in the list for 30 days. A version that a rule dropped does not: the rows of the usage count those |
| `lost` | Its node left the cell, and nothing but that node had it |

- **The index is behind the nodes**, by some seconds as a rule. A version that was taken a moment ago is `404` by its
  ID until its node has told of it, though a create can start from it already. A version that became durable is
  `durable` here at once. So a client waits here for `durable`, and never asks here whether a take worked.
- **A page can be short or empty and have a next one.** Labels and states are looked for in the versions that are
  read, 5,000 at the most for one page. The list is at its end where `next_cursor` is null.
- `held_mib_seconds` and `dropped_versions` of the usage never go down. They are an estimate: a node measures when
  the versions of a sandbox change, and what happened between two measurements is not in them. They are for a
  tenant's own planning, and no measure for a bill.
- `sandbox_id` and a version of another tenant are `404`, before anything is asked.

## Tickets

| Route | Body | Answer |
|---|---|---|
| `POST /v1/sandboxes/{id}/connect` | — | `{sandbox_id, ticket, expires_at_ms}`: a renewed `connect` ticket. It names no endpoint |
| `POST /v1/sandboxes/{id}/ingress` | `{port, ttl_secs?}` | `{ticket, expires_at_ms, url}`: an `ingress` ticket |
| `POST /v1/sandboxes/{id}/ports/{port}/ticket` | `{ttl_secs?}` | `{sandbox_id, port, ticket, expires_at_ms}`: a `port` ticket. It is what may leave the caller's hands: a raw stream to one port and nothing else |

Issuing reads no owner and no store: it checks the caller's tenant against the ID and signs ([contracts/tickets.md](../tickets.md)).
**The first connect ticket comes with the create**: a create's answer, and a take's, carry `connect_ticket` and
`ticket_expires_at` (issue time plus `api_server.ticket_ttl_secs`, 300). A resume's and a rollback's answers carry none. An ingress
ticket without `ttl_secs` lives 300 s, at most 86,400; a port ticket 28,800 s, 60 to 86,400.

A cell issues port tickets once its operator says that every node knows them (`ticket.port_tickets`): before, the route answers `400 unsupported_combination`, and no
other ticket takes their place. A standalone node needs no such word. Port 49983, the SDK daemon's, has no port ticket: an `ingress` ticket opens it.

## Snapshots

`GET /v1/snapshots` lists the ready checkpoints the tenant may read (a recovery checkpoint is never listed); `GET` and `DELETE /v1/snapshots/{artifact_id}` read and delete one. A delete answers `409` while a template version or a startup checkpoint holds the
artifact, while an anchor holds it (an archive, a pending restore or a replica), or while it is not `ready`. A sandbox restored from
the artifact holds no reference: the delete succeeds, and the collector keeps every copy that sandbox's node may still read. A
delete of an artifact already released answers its record. A snapshot delete takes its key and derives its operation as
any mutation does, but keeps no operation record: its replay is its state.
