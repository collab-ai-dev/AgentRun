# Control store

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The control store (`agentrun-store`): what it holds, its two backends, its schema table by table, transactions and lock order, unknown commits and exact replay, stamps, the horizon and feeds, access roles, and the derived state with its degradation |
| Owner area | control-plane |
| Depends on | [control-plane/README.md](README.md), [control-plane/anchors.md](anchors.md), [artifacts/README.md](../artifacts/README.md), [contracts/identity.md](../contracts/identity.md) |

## Purpose

The control store keeps the cluster state that **cannot be rebuilt** from anything else: tenants
and their policies, admitted node incarnations and their tags, durable operations, anchors and
tombstones, artifacts and who may read them, templates, toolkits, tools releases, warm profiles,
handoff recoveries, evacuations and node notices. **Nothing on an ordinary create writes to it.**
It holds no node capacity, no roster, no vitals, no directory and no placement state: those are
facts a stream carries or a replica keeps in memory.

## Backends

| Backend | Use | Shape |
|---|---|---|
| PostgreSQL | Production | Any number of `agentrun-store` replicas serve one database. Text columns are `TEXT COLLATE "C"` so text orders by bytes. |
| SQLite | Development and drills only | One process holds an exclusive `flock` on `<file>.lock`; `journal_mode=WAL`, `foreign_keys=ON`, `synchronous=FULL`; one connection |

One logic layer runs over both through one transaction interface: statements, typed rows, row
locks, the clock, the stamp and the horizon. Every table, fence, validation and transition is
written once over that interface. A read, an insert and an update take a list of rows as one statement with one bound list, so a
transition over many objects costs a fixed number of round trips, and a list is always sorted by key before it locks: two writers never wait in a circle.

Opening a database:

1. **Hold** (SQLite only): the file lock.

2. **Reach**: PostgreSQL's connection string comes from a file only its owner can read; the
transport is `tls` (checked against a CA file), `loopback-cleartext` (refused for a host that is
not loopback) or `trusted-proxy`.

3. **Fit**: refuse a PostgreSQL database whose `max_connections` less
`superuser_reserved_connections` is below `replicas × (call_threads + 1) + reserve_connections`. The one more is
the connection that asks whether the database answers; the reserve is what other users of the server need.
`--replicas` is required, and counts the replicas of a rollout as well.

4. **Layout**: take a transaction-level advisory lock keyed by the schema and read `store_layout`.

5. **Declare**: in the same transaction, create what is absent and stamp the layout number.

6. **History**: refuse a database whose rows hold a stamp that its own counter has not come to: it was copied into a server that counts from
elsewhere, and every feed would hide those rows ([Feeds after a restore](#feeds-after-a-restore)).

A database that has tables and another layout number is refused with an instruction to rebuild it.
There is no migration chain. A change of a declared table or index fails a test until the layout
number moves; a number is never used twice.

PostgreSQL connections run with a connect timeout of 2 s, `statement_timeout` 10 s, `lock_timeout` 5 s,
`idle_in_transaction_session_timeout` three times the statement timeout (30 s), on PostgreSQL 17 and later a `transaction_timeout` of 15 s,
TCP keepalives (idle 10 s, interval 2 s, 3 retries), the application name `agentrun-store` and a statement
cache of 1,024. Each replica opens at
most one connection for each call thread. A call that finds the database unavailable drops every
idle connection before it runs again.

## Calls and transactions

- A request passes in this order, and what an earlier step refuses costs nothing of a later one: its **token and
role** from the head alone (an unauthenticated body is never read), its **query** (a name the route does not know, a
name given twice, or a `limit` outside 1 to 1,024 is `400`), its **body** within the bound of its route, then a call thread.

| Body of | Bound |
|---|---|
| A record: a lease, a name, a verb's argument | 64 KiB |
| A document: a policy, a node record, an operation, a page of names | 1 MiB |
| A commit: a manifest and the names of its objects | 8 MiB |
| A round of the collector | 32 MiB |

- A longer body is `413`, by its stated length before it is read. The bodies a replica holds, those of
the calls that wait included, take at most 256 MiB together: one past that is `503`, retryable. A body has 10 s to arrive.

- Each call runs on one blocking thread, which decodes its request, runs its transactions and encodes its answer:
`call_threads` (16) run at once and `call_queue` (4096) wait, holding no thread. A call past both answers
`503`, retryable, with `Retry-After`. The metrics and the probes need no call thread.

- **The index of disk versions has turns of its own**, a quarter of the call threads and 2 at the most; 256 more
calls of it wait, and one past those is `503`, retryable. A call of the index takes one of them before it asks for a
call thread. After a restart of a cell all nodes tell everything at once, and no create, archive or resume waits behind that.

- A call has **10 s from its admission**. It sends no statement after that and answers `503`, so a caller that waits
longer than 10 s learns the outcome. A caller that goes away does not stop its call.

- Each call is **one transaction**:

| Access | SQLite | PostgreSQL |
|---|---|---|
| Read | A deferred transaction | `REPEATABLE READ READ ONLY`: one snapshot |
| Write | An immediate transaction | `READ COMMITTED` with explicit row locks |

- A write **locks each row its decision depends on before it reads it** (`FOR NO KEY UPDATE`), and
a fence it checks without changing it is locked shared (`FOR SHARE`).

- The call reads the time once, **after** its locks are held (`clock_timestamp()`). Every check
bounded by time (an anchor command's fence, a node contact, a lease) is judged at that time.

- A row that is absent is inserted, never upserted from a read. A unique violation means another
transaction inserted first: the transaction is `contended`, runs again, and finds the row.

- A `contended` or `unavailable` transaction runs again inside the call, at most 4 times, the first
after 5 ms and each later one four times longer. A transaction body changes nothing outside its
transaction, so a rerun is safe.

### Lock order

A write takes its locks in this order, and never another:

| A write decides on | It locks, in order |
|---|---|
| An anchor command, an archive commit, a handoff step | The anchor; then the operation it ends; then the artifact it binds |
| A tenant's policy, warm profiles or network catalog | The tenant row |
| A node registration | The node's tag binding, then the node row |
| A reap or a collection | The tenure row: exclusive for its holder's writes, shared for a fence |
| An operation update or lease | The operation |
| An artifact transition | The artifact; for a ready transition, its parent first |
| A report or a roster of disk versions | The node (shared); then the rows of the sandboxes by their IDs, then those of the versions by theirs |
| A commit, a new end time, a release or the expiry of a durable disk version | The node (shared), for a commit; then the version's artifact, the version's row, the tenant's count of disk versions, the copies |
| A template registration or record | The template name, then the tools release (shared) |

### Errors and unknown commits

| Error | Meaning | Answer |
|---|---|---|
| `unavailable` | Unreachable, shutting down, out of connections, or a standby | `503`, retryable |
| `contended` | A deadlock, a serialization failure, or a key inserted first, after the reruns | `503`, retryable |
| `timed_out` | A statement or a row wait past its bound; not run again inside the call | `503`, retryable |
| `commit_unknown` | A write whose COMMIT was sent and not refused by a code that proves a rollback (a serialization failure, a deadlock, a broken constraint, a cancelled statement, a lock not granted). A server that stops can commit and then end the session with a code of its own | `503`, retryable, never run again inside the call: the caller's key, fence or expectation decides the retry |
| `invariant` | A row the store cannot read as its schema says: a defect or a damaged database | `500`, not retryable |
| `backend` | Any other database error | `500`, not retryable |

The error of a database names the start of its statement, in the log only. A read-only database file and a full
disk are `unavailable`: they end when the operator acts, not when the caller changes its request.

**Exact replay** settles an unknown commit. Every store write is keyed so that a retry finds what
the first attempt committed:

| Write | Key that makes it replayable |
|---|---|
| An operation's create | `operation_id`, derived from the tenant, resource and idempotency key; a replay with another `request_digest` answers `idempotency_conflict` |
| An anchor command | No command is stored: the store applies the command to the anchor it holds, and a result equal to that anchor is a replay that writes nothing ([anchors.md](anchors.md#transitions)) |
| An archive commit | The artifact ID: a commit is idempotent by its artifact |
| A handoff commit | The migration's operation and the attempt |
| A tombstone | The deleting operation |
| A replica commit | The recovery checkpoint's artifact ID (derived from the sandbox, the tenancy and the round): a commit whose artifact is recorded answers `committed` and writes nothing |
| A registration | The node ID and the instance |
| A commit of a disk version | The artifact ID, derived from the version's: a commit of a recorded version answers `committed` with the document that is recorded |
| A report of disk versions | The digest of the list that it leads to: a sandbox whose list is that one already is passed over, but for the ends that it names. One that stands on another list is asked for whole |
| A new end time or the release of a disk version | `operation_id`, kept for 7 days on the version's row; the same key with another `request_digest` answers `idempotency_conflict` |

A call whose thread panicked answers `503`, retryable: it may have panicked after its commit.

## Schema

All `*_at` columns are integer Unix milliseconds of the store's clock. `stamp` columns are the
stamp of the transaction that last changed the row ([Stamps](#stamps-the-horizon-and-feeds)). `body`
columns hold JSON with every field present. A rule a table names as a check is declared by each backend as a `CHECK`
constraint, so the database refuses a row that breaks it, whatever wrote the row.

### Tenants and policies

| Table | Columns | Writer | Notes |
|---|---|---|---|
| `tenants` | `tenant_id` PK (8 base36), `name` UNIQUE, `created_at`, `policy_stamp` | API server at boot (registration by name) | `201` new, `200` existing |
| `tenant_policies` | `tenant_id` PK FK, `body` (quota mode and limits, degradation, archive target and delay, replica period, ceilings, classes, `fork_max`, backend sets, network defaults, rate budgets) | API server from its configuration | A change moves `policy_stamp`; a policy equal to the stored one writes nothing. [Which policy may replace another](#which-policy-may-replace-another) |
| `warm_profiles` | `tenant_id`, `source_text`, UNIQUE (`tenant_id`, `source_text`), `body` (count, shape, network), `last_failure` | API server (profiles), warm controller (failure) | The budget check of all profiles runs in the writing transaction. A profile, a network policy version or a tools release whose name in the path is malformed is refused with `400`: one such row would keep every reader from the list it is in |

#### Which policy may replace another

Every API server pushes the policies its own file names, at its start and at each reload, and one of them may have an older file.
`auth_epoch` is therefore the version of the tenant's authority, and the store compares it under the tenant's row lock:

| The pushed policy | The store |
|---|---|
| Equals the stored one but for `updated_at` | Answers the stored one, writes nothing, moves no stamp |
| Has a lower `auth_epoch` | Refuses: `409`, `auth_epoch_conflict` |
| Has the same `auth_epoch` and another `revoked` or `network_ceiling` | Refuses: `409`, `auth_epoch_conflict` |
| Has the same `auth_epoch` and other settings | Writes it. Where the stored policy carries a `config_revision`, only under a higher one; otherwise the last write wins |
| Has a higher `auth_epoch` | Writes it |

A policy whose fields contradict each other answers `400`: an archive delay or a replica period with no archive target, a `default_class`
above `max_class`, a quota limit and margin that do not add up to a 64-bit integer, or a new `network_ceiling` that names no active policy version of the tenant.

### Nodes

| Table | Columns | Writer | Notes |
|---|---|---|---|
| `nodes` | PK (`node_id`, `instance_uid`), `last_contact_at`, `updated_at`, `stamp`, `body` (addresses, capacity catalog, capabilities, state `admitted` or `withdrawn`, withdrawal reason), `unsettled` (1 while an anchor may still be active at a retired incarnation; partial index) | API server (registration), reap owner (contacts), admin (retirement) | Index on `stamp` for the node watch. A contact, and a registration equal to the row, write `last_contact_at` alone and no stamp: the watch tells of no contact. |
| `node_tags` | `tag` PK, `node_id` UNIQUE | First accepted registration | One tag names one node; one node bears one tag |
| `tenures` | `name` PK (`cell` for the reap tenure, `collector:<origin>` per origin), `holder`, `fence` (monotonic), `lease_until`, `observer_resumed_at` | Admin worker, collector | A claim answers whether it was granted, and the holder and the fence of whoever has it. The claim locks the row: the incumbent with an unexpired lease renews, and only `lease_until` moves (the fence and `observer_resumed_at` stay, or nothing would ever be reaped); another holder's unexpired lease gives no lease; a vacant or expired lease starts a new tenure with `fence + 1` (1 when the row is first inserted) and `observer_resumed_at = now`, because silence counts only while somebody listened |

### Operations

| Column | Type | Rule |
|---|---|---|
| `operation_id` | TEXT PK | Derived ([contracts/identity.md](../contracts/identity.md#operations)) |
| `tenant_id` | TEXT | Owner |
| `kind` | TEXT | `pause`, `fork`, `template_prepare`, `template_publish`, `migrate`, `toolkit_build`, `evacuate_step` |
| `idempotency_key`, `request_digest` | TEXT | Replay comparison |
| `revision` | INTEGER > 0 | Moves with each change; the event stream's event ID |
| `open` | INTEGER 0 or 1 | Partial indexes on open operations: by stamp, by kind and stamp, by tenant and kind |
| `deadline_at` | INTEGER | Every operation has one, set at its create; the admin worker fails an open operation past it. Partial index on the open operations with the operation ID |
| `lease_holder`, `lease_fence`, `lease_until` |  | Each pass of a coordinated operation holds a lease; the store refuses a write after it |
| `stamp` | INTEGER | Feed order |
| `body` | TEXT | The plan with defaults resolved at acceptance, children, results, errors. A `fork` names its parent sandbox and stages one `snapshot` artifact; its children may be empty only for a snapshot. A `toolkit_build` keeps its build and may keep its source sealed; the transaction that ends the operation drops the sealed source |

A tenant holds at most `--max-open-operations` open operations of the kinds it asks for itself (every kind but `migrate`); a create past
that answers `429 quota_exceeded`, and a replay answers before the count. A migration is the cell's own work, so a drain is never refused by it.

A node's commit names the operation it ends. The store holds that name to the commit, under the operation's lock: an archive commit ends
only a `pause`, a handoff commit carries out only a `migrate`, each of the commit's own sandbox and tenant; anything else answers `400` and writes
nothing. An archive commit that is refused for good (its time passed, its attempt was abandoned, its anchor went on) ends the `pause` it names as
`failed`, in the refusal's own transaction, so nobody waits for its deadline. A handoff commit that finds its sandbox deleted or archived ends its
`migrate` the same way (`sandbox_ended`, `aborted`), and an evacuation counts it as done. A handoff's target must be the one its migration accepted and never the node that commits, its holders are its source, always named, and at most its target, and its retry window is longer than
its restore lease. An archive commit whose operation is gone still commits: the sandbox's data comes first.

#### What an operation may become

The store checks each write of an operation itself, whoever asks: a coordinator that is wrong, or that lost its lease and does not know it, changes nothing it may not.

| Rule | A write that breaks it |
|---|---|
| A create carries what its kind needs to be carried out: a coordinated kind its plan and source node, a `fork` and a `toolkit_build` the artifact they stage, and each child that waits at least one node that may take it | `400` |
| The parts of a create agree: the request that its plan sends to a node names this operation, its tenant, its sandbox and the artifact it stages, and a publication's node is asked for the version, the checkpoint and the start that the plan records | `400` |
| The phase goes forward, and the status never leaves an end | `409 lifecycle_conflict` |
| Children keep their number, their order and what each was asked to be; a child that has ended stays as it ended. A child has one ID while the node that was asked for it is its first candidate, and another at the next one | `409 lifecycle_conflict` |
| An operation completes only when its work is there: an artifact that it says is ready is `ready` in the registry, and every child has ended, or its outcome is unknown and its cancel is owed to its node. A fork that publishes completes by its children also where the publication failed; a snapshot does not | `409 lifecycle_conflict` |
| A failure says why | `400` |
| An operation that fails leaves no staged artifact: the record is released, but for a toolkit's, which stays in its tenant's list with the error. The call that makes a toolkit ready completes its operation, so the two never disagree | |
| A `template_prepare` or a `template_publish` that is ended as failed (its worker died, its node left, an answer was lost, its deadline passed) while its version starts from its checkpoint ends as completed, with that version as its result: a caller told of a failure would make the version again beside it. One that fails without its version lets go of its checkpoint also where that is `ready`, so a worker that goes on too late registers nothing | A late registration or record: `409 lifecycle_conflict` |

### Anchors and lifecycle records

| Table | Columns | Writer | Notes |
|---|---|---|---|
| `anchors` | `sandbox_id` PK, `tenant_id`, `state` (`active`, `archived`, `deleted`), `tenancy`, `owner_node`, `owner_instance`, `pending` (0/1, partial index), `replicated` (0/1; 1 too for an archive whose restore after a lost host is owed, whose owner columns name that host; partial index by owner instance on the rows that have an owner), `written_at` (partial index for tombstones), `inline_policy` (the digest of a policy given with the create that its restore needs; partial index), `body` | Anchor transitions only | [control-plane/anchors.md](anchors.md) |
| `archive_attempts` | `attempt_id` PK (the archive attempt ID, [contracts/identity.md](../contracts/identity.md#operations)), `sandbox_id`, `artifact_id`, `tenancy`, `commit_not_after`, `node_id`, `outcome` (`committed` or `abandoned`) | Archive commit and abandon, **only when an attempt is settled**: there is no open attempt row | Kept until `commit_not_after` plus the clock allowance (600 s), then dropped in bounded steps (`FOR UPDATE SKIP LOCKED`). A repeat from another node is forbidden; one naming another sandbox, artifact, tenancy or deadline is a conflict. An abandon writes no artifact: where the attempt's artifact row exists with a matching recovery binding it settles the attempt `committed` and answers so; under another binding it is a conflict; otherwise it settles `abandoned`, and a later commit of that attempt fails its operation `operation_superseded`. Each archive commit or abandon also collects at most 256 attempts whose `commit_not_after` passed 600 s ago; it lies at most a day and 600 s ahead |
| `handoffs` | `sandbox_id` PK, `operation_id`, `body` (commit, attempts given, candidates, plan, stop), `assigned_at` | Handoff commit; assign, confirm, exhaust; revert; delete | Changes only with its anchor |
| `evacuations` | `node_id` PK, `instance_uid`, `state`, `deadline_at`, `body` (migrations started, failures ≤ 1024 and a dropped count, held counts, `admission_open_since`) | Evacuation start, cancel, progress | No sandbox path reads it |
| `node_notices` | PK `notice_id`, drawn by the database and never twice; unique (`kind`, `subject`, `node_id`), `instance_uid` (for a cancel), `owed_at` | The transaction that owes it; forgotten when the node answers, by the number and what was delivered | `kind`: `release_kept_copy`, `cancel_fork_child`. Index by node: a retirement drops what is owed to the incarnation, and with the node's last admitted one everything owed to the node |

An anchor holds only a `ready` checkpoint of its own sandbox, tenant and tenancy with the manifest digest it names; anything else is refused `409`, whichever
transition asks. A lost node's evidence deletes one sandbox in one case: the reason is `expired`, the deadline of the anchor and of the command has passed, and the
sandbox is the node's own (the anchor's owner, or without an anchor the node whose tag the sandbox's name bears). A [retired incarnation](facts.md#retirement) ends every sandbox there that nothing is left of, with
the reason `host_lost`.

An archive names the policy it runs under by digest. Where the cell does not hold that content yet, the commit brings it, and a commit that does not is refused `400`: the checkpoint could never be restored.

### Artifacts

| Table | Columns | Writer | Notes |
|---|---|---|---|
| `artifacts` | `artifact_id` PK, `tenant_id`, `kind` (`rootfs`, `snapshot`, `toolkit`, `disk_version`; a checkpoint, a replica and a fork source are `snapshot`), `state` ([artifacts/README.md](../artifacts/README.md#registry-states)), `manifest_digest`, `parent_id` FK, `refcount`, `operation_id` FK, `ready_revision`, `recovery` (0/1: it is a sandbox's checkpoint), `releasing_origin` (the origin a released record waits on; none once it ended), `purged_at`, `body` (recovery binding, agent wire, boot fingerprint, held root and holders) | API server, admin worker, archive commit; a condemnation for `purging` and `purged` | Indexes by tenant, state and kind; by parent; released records by origin and age, purged ones by age, both partial. `refcount` moves in place, never from a read record. |
| `artifact_contents` | `artifact_id` PK FK, `manifest` (the canonical manifest), `objects` (the objects its root names) | Seal, ready | A read that omits the manifest reads `objects` alone |
| `artifact_refs` | PK (`artifact_id`, `holder`), `kind` (`operation`: the staging operation, which counts for no holder; `anchor`: an anchor's archive, pending restore or replica; `parent`: a ready artifact's parent; `template`; `template-startup`) | API server, admin worker | Index by holder. A delete refuses an artifact with any reference but its `operation` one. |
| `artifact_grants` | PK (`artifact_id`, `grantee`) | Template registration only | Fixed when the artifact is made; index by grantee |
| `artifact_blobs` | PK (`digest`, `artifact_id`) | Ready, archive and replica commit, registration, a toolkit's ready | Every object a record reaches, by its name: what a collector's question reads. A write asks one statement whether any object it names belongs only to artifacts its tenant may not read |
| `artifact_copies` | PK (`origin`, `copy_key`), `object`, `artifact_id` (the record that first named it; none for one a condemnation found), `state` (`present`, `condemned`, `lost`, `deleted`), `decided_at` (the decision, or the loss), `created_at` | Every transition that names copies; an `enforce` condemnation and its decision; a node or the collector that found the origin without the copy | One row per physical copy, locked in key order by each writer ([artifacts/collection.md](../artifacts/collection.md#physical-copies)) |
| `condemnations` | PK (`origin`, `condemnation_id`), `state`, `digest` (of what it took; after `=` where the lists are on the row with that digest), `purged_at`, `body` (objects with their copies, acknowledgements by admitted instance, released records) | Collector | At most one unfinished an origin, by a unique partial index. A `dry_run` or `observe` one that found what an earlier one holds keeps its counts and no list |

### Templates, toolkits and tools

| Table | Columns | Writer |
|---|---|---|
| `template_names` | PK (`owner`, `name`), `distribution_level`, `flat_disk`, `flat_memory` (0 or 1; checked: `flat_disk` 1 only at `disk` and `full`, `flat_memory` 1 only at `full`), `last_version`, `latest` and `ready` (the artifacts of the latest version and of the highest one with a startup checkpoint: a read opens one version, however many there are), `stamp` | Every write that changes what a read of the name answers |
| `templates` | PK (`owner`, `name`, `version`), `artifact_id` UNIQUE, `tools_release`, `content_key`, `deleted_at`, `body` (start, application, envd, mount slots) | API server; the admin worker for a publication's version. A deleted version is read by nobody; `last_version` keeps its number from being used again |
| `template_startups` | PK (`owner`, `name`, `version`, `node_class`), `template` (the version's artifact), `artifact_id` (the checkpoint), `made_by` (`boot` or `source_capture`). A row goes with its version, and with its checkpoint. One checkpoint stands for one class of a version; a version that carries its source's memory (`source_capture`, which only its registration brings) takes no other | Admin worker; the API server's deletes |
| `toolkit_hosts` | `host` PK | Operator |
| `tools_releases` | `release` PK, `state` (`staged`, `active`, `retired`), `body` (images by system and architecture, digests, agent wire, envd version), `active_since` | Operator |
| `network_policy_contents`, `network_policy_versions`, `network_policy_changes`, `tenant_network_catalogs` | Immutable normalized content (one row per tenant and digest, `used_at` moves with each use); tenant-owned named versions with a publication or retirement revision; an append-only change log; a per-tenant epoch and revision | API server; at most 10,000 versions, 10,000 contents and 100,000 changes per tenant |

### Disk versions

| Table | Columns | Notes |
|---|---|---|
| `disk_versions` | `version_id` PK (it begins with the sandbox's ID, so the versions of a sandbox are one range), `tenant_id`, `taken_at_ms`, `durability`, `expires_at`, `due_at` (the end time again, of a durable version that has not ended), `ended_at`, `calls` (the keys that changed the record, for 7 days), `body` | The row of a durable version is part of its record: a commit writes it, and it holds the version's one end time, in whole seconds |
| `disk_version_tenants` | `tenant_id` PK, `versions`, `stored_bytes` | What the tenant's durable versions take together. Its lock makes the commits and releases of one tenant count one after the other |
| `disk_version_objects` | PK (`tenant_id`, `origin`, `object_name`), `bytes`, `versions` | How many durable versions reach an object: it is counted once, and goes with the last of them |
| `disk_version_disks` | `sandbox_id` PK, `tenant_id`, `node_id`, `digest`, `size_bytes`, `held_bytes`, `held_mib_secs`, `dropped`, `measured_at`, `open`, `ended_at` | The disks of one sandbox that keeps versions, as its node reported them: its list's digest, and what the versions take, held MiB times seconds since the first report included |

**A durable version's record** is its row in `disk_versions` and an artifact of the kind `disk_version`, whose ID is derived from
the version's. The artifact has no manifest: its `rootfs_chain` names the chain document, its location is the document's copy, and it
reaches the document and every layer, at most 65 objects, which the collector then keeps like those of any other record.

A commit takes these steps in one transaction, about 20 statements whatever the tenant has:

| # | Step | If not |
|---|---|---|
| 1 | The version ID gives the sandbox, the tenant and the artifact. Each object has a digest or a name that this tenant assigned, and the document is among them | `400` |
| 2 | The calling run of the node is admitted | `superseded` |
| 3 | The sandbox was born on that node | `foreign` |
| 4 | The artifact is not there yet | Ready: `committed`, with the recorded document. Any other state: `deleted` |
| 5 | The version's row has not ended; the version's end time is ahead; `commit_not_after` is ahead, by a day at the most | `deleted`; `expired`; `late`, with the store's time |
| 6 | One more version, and the bytes of the objects that no version of the tenant reaches yet, fit the tenant's policy. No policy: nothing fits | `over_quota` |
| 7 | With `sent: false` the answer is `fits`, and nothing is written | |
| 8 | The version's row, the tenant's count, the artifact and its objects are written, and every copy is bound | A copy that a condemnation took: `stale_copies` |

- **A row that ended stays 30 days**, and a commit that finds it records nothing. A release writes that row also where no record was
made, if the node said that it had the version; a version that neither the node nor the store knows leaves none. A node
that is cut off for longer than 30 days and then commits a version that was deleted meanwhile makes it again, and
a second delete ends it.
- **The end time is read again under the lock.** A call that gives a version more time is refused from the end time on, also while the record is still there.
The admin worker asks each minute for what is 10 minutes past its time, and each version is ended in a transaction of its own; one that
cannot be ended is named in the log and passed by.
- `agentrun-store-maintenance integrity` compares every tenant's count with the rows it counts.

**The index** is the other use of `disk_versions`: a row for each version that a node told of, for the lists that a tenant
reads ([contracts/api/sandboxes.md](../contracts/api/sandboxes.md#the-disk-versions-of-all-sandboxes)). No create, no
authorization and no bound reads it, so all of it may be late or missing.

| Rule | Why |
|---|---|
| A report is applied only over the list that it was made against, all or nothing of one sandbox | One that is lost, late, doubled or old does no harm, and nobody counts reports across a restart |
| A report changes of a durable version its labels and its mark alone | Whether it is durable and when it ends is its record's |
| A node tells only of sandboxes that were born on it (`403`), and only the admitted run of it tells (`409`) | — |
| A version that a rule dropped leaves no row, only a count | A store with a take each second would leave thousands an hour that nobody asks for |
| `lost` is computed as a row is read: no run of the version's node is admitted, and the version is not durable | A retirement would otherwise write every row of a node |
| A list reads 5,000 rows for one page, and then the page ends where it is | Labels and states are in no index |
| The usage of a sandbox grows by what it held since the report before, and its time never goes back | Two clocks may differ |

### Bookkeeping

| Table | Columns | Use |
|---|---|---|
| `stamps` | `name` PK, `value` | SQLite only: the stamp counter |
| `store_layout` | `layout`, `epoch`, `stamp_offset` | The layout number, the [feed epoch](#feeds-after-a-restore), and what PostgreSQL adds to a transaction ID to make a stamp |

## Retention

The admin worker's prune asks for passes ([control-plane/workers.md](workers.md#pruning)). The store drops the oldest rows of each kind first,
by its own clock, and leaves a row that another transaction holds to the next pass.

| Rows | Dropped |
|---|---|
| A sandbox's tombstone | `tombstone_retention_secs` after its write, at least a day |
| An operation | 7 days after it ended (a constant). One that has not ended is never dropped; a key presented after the drop is a new operation ([D-63](../decisions/register.md#deviations-from-sandbox-lab)) |
| A node incarnation that another one replaced | 7 days after its withdrawal, once no anchor and no evacuation names it; a retired one stays |
| A purged artifact record with its manifest and grants | 7 days after its purge, once no record names it as its parent. What it reached is dropped at the purge |
| A purged condemnation | 7 days after its purge, at most 100 of an origin a pass. The latest one of an origin stays: the next is numbered after it |
| The row of a disk version that ended, and of the disks of a sandbox that ended with every version that ended with them | 30 days after the end. A sandbox of a node that left the cell ends 30 days after that, at the time the node left |
| The row of a `deleted` copy | 90 days after its decision, and not while its origin has an unfinished condemnation. The row is the only proof against a registration that names the copy late |

| The content of a network policy that came with an archive | 7 days after its last use, once no anchor and no named version holds it. A tenant at its bound drops those unused for an hour |

The row of a `present` copy is never dropped: without it nobody knows the object at the origin.

## Stamps, the horizon and feeds

A write stamps the rows a feed reads with the stamp of its transaction: on PostgreSQL its
transaction ID (`pg_current_xact_id()`) plus the database's `stamp_offset`, on SQLite the next value of the counter. A reader's
**horizon** is the highest stamp at or below which every transaction has ended: on PostgreSQL one
below the `xmin` of its snapshot, on SQLite the counter.

| Feed | Read as |
|---|---|
| Node watch | Node rows with a stamp after the cursor and at or below the horizon, in stamp order. A page never ends inside a stamp; a page cut at its limit answers its last stamp as the next cursor; a shorter page answers the horizon. |
| Node snapshot | Every node row, and the horizon as the cursor a watch starts from |
| Tenant-policy revision | The highest policy stamp at or below the horizon, or the highest stamp of a template name a profile names, whichever is higher |
| Template generation | The highest stamp of a template name at or below the horizon |
| Template catalog changes | The names whose stamp is after the reader's generation and at or below the horizon |
| Pending operations | The open operations of the kinds the reader names, with a stamp after the cursor, oldest last write first, with the horizon. A page never ends inside a stamp and names the next cursor, null at the end of the sweep: operations nobody can finish hide no later one |
| Expired operations | The open operations whose deadline is before a time, in deadline order, by the index on the deadline: no amount of live work hides one |
| An artifact's `ready_revision` | The stamp of its ready transition: an equality check |

**No row commits behind a cursor a reader passed**: every transaction with a stamp at or below the
horizon has ended. A feed lags the newest commit by the longest write transaction still running **on the whole PostgreSQL server**, whatever database
it is in: a cell has a server of its own. Each replica takes a stamp every 5 s and sees when the horizon reaches it; the age of the oldest it has not
reached is `agentrun_control_store_feed_lag_seconds`, and past 10 s the log names the transactions open longest.

### Feeds after a restore

A stamp means something only within one history of the database. A restore puts the counter back, a promoted replica may lack the last commits, and a
reader whose cursor lies ahead of the new horizon would see no change and believe that nothing changes. Every feed therefore carries its **epoch**:

| Rule | Detail |
|---|---|
| The epoch | A random part drawn with the layout, and on PostgreSQL the server's timeline, which a promotion and a point-in-time recovery change by themselves |
| Each answer of a feed | Names the epoch beside the revision. The ETag of a policy snapshot, the template generation and the toolkit list is `"<epoch>.<revision>"` |
| A cursor | Names both. The store answers one of another epoch, or one ahead of its horizon, with `reset: true` and no row |
| A reader told `reset` | Reads the whole state again and goes on from there. It keeps what it had until the new state is complete |
| `agentrun-store-maintenance restore` and `new-epoch` | Draw a new random part and lift `stamp_offset` above every stored stamp, so the next stamps are above every row |


The policy snapshot (`GET /internal/v1/tenants/policies/snapshot`) answers every tenant policy, warm
profile and warm view under one revision. A poller sends the revision it holds as `If-None-Match`;
the store answers `304` with no body when it matches, and the snapshot with `ETag` otherwise. Both
answers carry `AgentRun-Template-Generation` and the `ETag`, and `If-None-Match` may name several revisions. Each store replica remembers what
its polls learned under the pair of the policy stamp and the template generation: an idle poll reads those two whatever the cell
holds, a template that no profile names costs one read of the names written since, and all pollers of one change are sent one encoded snapshot.

## Access roles

The store API is served over one [transport](../security/isolation.md#transport-between-processes) (`--transport`, `loopback-cleartext`
by default, which any other address refuses). Over `tls` a caller shows a certificate of the cell's CA before it can send a token. A
probe has none, so `--health-listen` serves `/healthz` and `/readyz` by themselves on a port of its own. A cell moves from cleartext without a gap:
the store is set to `permissive`, its callers to https URLs, and the store to `tls` once
`agentrun_control_store_connections_total{transport="cleartext"}` stands still. On `SIGHUP` the store reads its certificate, key and CA
again; open connections stay, and new ones take what it read.

**No caller holds the listener.** It has `--max-connections` places (4,096), and a connection past them waits in the kernel's
queue. A connection that has sent no whole head of a request 10 s after it was accepted is closed, as is one of HTTP/1 that sends none
for 120 s; one of HTTP/2 carries 1,024 requests at once, is pinged every 30 s, and ends where its caller resets requests faster than they
are dropped. The port for probes has 64 places of its own.

`/healthz` answers while the process serves. A store that is told to stop is not ready from that moment, serves on for `--lame-duck-secs` (5; none without `--health-listen`) so that a balancer
sees it before a connection is refused, and then leaves its open calls 30 s. `/readyz` answers `200` while the database answered within the last 5 s
(the store asks it every 2 s, outside the call bounds) and `503` otherwise, so a replica that lost its database leaves the
Service and is not restarted for it. Neither needs a token.

Each caller presents a token of its own; the store admits it to its role's routes and to no other. A role is granted the
routes its process calls, and nothing beside them. No two roles may share a token. **A role's file holds one token a line**,
at most two while a token changes, and the store reads the files again on `SIGHUP`, all or none: add the new line, reload,
give the caller the new token, wait until `agentrun_control_store_role_requests_total{token="first"}` of the role stands still,
remove the old line, reload. A role without a file has no caller. The store has no tenant credential: the API
server passes the reader's tenant, and the store applies the read rule. **A missing tenant is never
any tenant**: a read of the API server role that names no reader, a delete that names no tenant, and a
query parameter that the route does not know or that stands twice answer `400 invalid_request`.
Every store route, its request and answer types are in [contracts/schemas/internal-api.schema.json](../contracts/schemas/internal-api.schema.json)
(credential `internalBearer`: a service token whose role is checked here).

| Role | Routes |
|---|---|
| API server | Tenants and policies, node registration and watch, operations, archives and handoffs, anchors, artifact reads, templates, commits, records and the index of disk versions, network policies, the toolkit catalog, a toolkit's delete and push flag, tools release reads |
| Admin worker | Pending operations and leases, the node watch and the nodes' contacts, the tenant policy snapshot, the reap tenure, artifact staging and transitions, a published version's registration, toolkit settlement, the pushed toolkits, the toolkit allowlist, tools releases, archived counts and anchor states, evacuation progress, node notices, node retirement, the expiry of disk versions |
| Collector | An origin's tenure, copies, condemnations; the node watch |
| Scraper | `/internal/v1/metrics` |

## Derived state

The derived state keeps what can be rebuilt. It lives in Redis when `[redis]` is configured, and in
one replica's memory otherwise; approximate quota needs Redis. A loss of it costs availability or
freshness and **never decides ownership, termination or authorization**.

| Key (`{prefix}` = `redis.key_prefix`) | Holds | Writer |
|---|---|---|
| `{prefix}:sandbox:{id}` | A directory entry ([control-plane/anchors.md](anchors.md#redis-form)) | The directory writer |
| `{prefix}:quota:{tenant}` | `used` and the reconcile fence | API servers (acquire, adjust); reap owner (reconcile) |
| `{prefix}:ttl:{node}:{instance}` | Sandbox deadlines of one node and a fence: one hash per node incarnation, no global index; each field a sandbox's tenancy, execution, state and bucketed expiry. Every write is a single-key compare-and-set on its `__fence` field (a lease cannot stop an old holder waking from a pause and lowering a deadline). A batch writes the difference between the current view and what it wrote before, so a sandbox that lives within one 30 s window is never written; it states how many rows it was made against ([below](#the-deadline-mirror)). The fenced `last_contact_at` write goes to the control store before the deadline write. **Reads go to the Redis primary, never a replica**: a lagging replica answers a lower deadline, which reaps early. A hash that cannot be read, or reads empty, means do not reap | Reap owner |
| `{prefix}:api-replicas` | A sorted set: when each API server last said that it lives ([api-servers.md](api-servers.md#rate-limits)) | API servers |
| `{prefix}:template-generation` | The highest template generation announced, as `<epoch>.<generation>` with the generation in 20 digits, kept 1 hour. It rises within an epoch, and another epoch replaces it. The channel of the same name carries each rise | API servers |

Connection rules: a deadline outside 1 ms to 1 s, a prefix that is not 1 to 128 safe ASCII bytes,
and a Redis clock more than 2 s from the process clock refuse the connection. Processes connect in
the background, 100 ms doubling to 30 s, a fifth to either side; until then every call fails as
unavailable, so no process needs Redis to start. Every call has the deadline `redis.deadline_ms`: 50 ms for an API server, 500 ms for the
admin worker, whose calls read whole deadline hashes and reconcile quota. **Every deployable uses the one
`redis.key_prefix`**, and a process refuses to start without it: the quota key an API server acquires is the key the
admin worker reconciles (the source's code defaults gave the two processes different prefixes). Directory and quota
changes run as Lua scripts on one key each.

**A silent Redis costs little.** After 5 calls in a row without an answer every call fails at once,
except one in each 500 ms that asks whether Redis is back. The process also makes a new connection
beside the old one, with the pauses above, and changes to it when it answers. So a connection whose
peer vanished without a word, as after a failover behind one address, does not have to time out in
the kernel first. An error that Redis itself answers counts as an answer. `agentrun_derived_connected`
and `agentrun_derived_calls_total` say which state a process is in.

### The deadline mirror

The reap owner remembers the rows it wrote and writes differences only. Redis may lose them, so:

- a write names the number of rows it was made against. A hash with another number changes nothing,
  and the whole hash is written instead;
- a write without an answer may have arrived, so the next one is whole;
- every tenth pass (5 minutes) asks how many rows each hash holds, and one that does not hold what
  was written is written whole at that pass.

The same pass deletes the hashes of incarnations that the registry no longer admits. A hash that no
one writes or checks for 30 days expires. `agentrun_deadline_replaces_total` counts the whole writes
by their reason.

### Degradation per call

| Call | On failure |
|---|---|
| Directory read | Resolution skips it and asks the tag node |
| Directory write | Kept at its age, retried 10 ms doubling to 1 s; the oldest dropped past `directory_pending_max`; counted. One that Redis refuses is given up and counted |
| Quota acquire | The tenant's `redis_degrade`: `fail_closed` refuses `503`; `local_rate_limit` admits from a token bucket in the replica |
| Quota adjust | Logged; the next reconcile corrects it |
| Quota reconcile | Refused by Redis when the tenure is within 5 s of its end or the fence is older |
| Generation announce or hear | Replicas follow writes by the 5 s policy poll; the subscription is made again after 1 s doubling to 30 s |
| Deadline mirror read | Fail closed: no read means no tombstone |

## Failure behavior

| Failure | Behavior |
|---|---|
| One replica down | Others serve; a call in flight on it ends unanswered and its caller retries |
| Every replica down | Store routes fail `503`; API servers serve their last policy snapshot and template catalog; a replica that starts meanwhile starts from its boot snapshot |
| Database failover | `unavailable`, retried inside the call, then `503` |
| Database lost | The database's own recovery, or `restore` of a [copy](#copies-of-the-database) into an empty one. Readers are told to read again |
| A stored row that does not read, or that no transition writes | It costs its own sandbox: a read of it answers `500 invariant`, a list leaves it out and goes on behind it, `unreadable_rows_total` counts it and the log and `integrity` name it |
| A transaction left open | Every feed waits for it to end; the store ends its own sessions' idle transactions, and `feed_lag_seconds` shows another application's |
| Redis down or lost | The degradation table; directory entries come back from fact streams; quota returns at the next reconcile |

## Copies of the database

`agentrun-store-maintenance` runs beside the replicas, by the same database flags.

| Command | What it does |
|---|---|
| `backup --to FILE`, `backup --into DIR [--keep N]` | A logical copy read in one snapshot while the store serves: a header, each row as a JSON line, a trailer with row counts and a digest; one zstd stream. It is written under another name, put on disk and read again before it takes its own name, which no file may hold yet. `--keep` removes the oldest copies of the directory only after that. `--metrics-file` writes the time, rows and bytes for a collector of text files |
| `drill --from FILE`, `drill --newest-in DIR` | Restores a copy into a scratch SQLite database and checks it. The live database is not touched |
| `restore --from FILE` | Loads a copy into a database that holds no table, in one transaction, and starts a new epoch. A copy of either backend restores into either |
| `integrity` | Layout, storage checks, stamps, that every row reads, and that every count of disk versions is the number of rows it counts |
| `new-epoch` | After the database's own recovery to an earlier time, where the timeline did not change |

A copy loses what was written after it. PostgreSQL's replication and point-in-time recovery lose less and stay the first choice; the copy is what is left when they fail together with the server.

## Invariants

1. The store keeps only state that cannot be rebuilt.

2. A write that changes a template read stamps the template's name in its own transaction. That holds for the delete of a checkpoint an older version starts from as well; its answer and every template write's carry the stamp in the header `agentrun-template-mark`, and a feed whose generation is at least that carries the write.

3. The warm-profile budget is checked in the transaction that writes the profile.

4. No derived read can authorize a tombstone, an owner or a quota grant beyond its margin.

5. A handoff's recovery row changes only in the transaction that changes its anchor.

6. A database of another layout is refused at open.

7. A write locks every row its decision depends on before it reads it.

8. A feed never passes a stamp of a transaction that has not ended.

Evidence (sandbox-lab): historical measurement M-1 of [provenance.md](../provenance.md#measurements),
on a lab VM shared with other runs: the SQLite backend served about 17,000 anchor writes a second from four
callers and about 70,000 anchor reads a second. The PostgreSQL backend (M-22): an anchor compare-and-set p50
298 to 333 us for one caller, 19,421 to 26,627 writes a second for 16 callers, against SQLite's 78 to 96 us and
18,830 to 21,528 on the same disk. A tombstone costs 406 bytes on SQLite and 441 on PostgreSQL; ten times as many
tombstones (1,000,000) raised an anchor write's p99 about ninefold, which is why tombstones go after three days. Its
qualification is the store benchmark of [implementation/benchmarks.md](../implementation/benchmarks.md#control-store).
