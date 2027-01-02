# Node store

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The node's SQLite databases: their files, pragmas and durability, the schema table by table, the write path and its writers, the in-memory row cache, retention, and what survives each failure class |
| Owner area | node |
| Depends on | [node/control-process.md](control-process.md), [lifecycle/README.md](../lifecycle/README.md), [contracts/identity.md](../contracts/identity.md) |

## Purpose

The node store holds everything the control process must not lose across its own restart. Only the
control process opens it. The remote process and the network process never open it. Its performance
is part of every start, so the design keeps hot writes small, keeps one writer per database, and
keeps live rows decoded in memory.

Two things that outlive a restart of the control process are files and not rows, because they must end together
with the hard links that they describe: the holds of checkpoints, and the records of disk versions, which lie
beside the links of their chains ([disks/versions.md](disks/versions.md#the-version-store)). An open of such a
directory needs nothing but the directory.

## Databases

| Database | File | Holds | Process restart | Host reboot |
|---|---|---|---|---|
| Sandbox shards | `<system_dir>/live/live-N.sqlite`, N in `0..live_shards` (8). A sandbox's shard is FNV-1a 64 (offset `0xcbf29ce484222325`, prime `0x100000001b3`) over the sandbox ID's text, modulo `live_shards`: the same in every process of the host, because the shards outlive the process that chose them. | Each sandbox's row and operations from its create until history retention collects them; the native network records; restore refusals; create cancellations; the mark epoch (shard 0) | Kept | Removed unread at the next open |
| Node database | `<system_dir>/node.sqlite` | What the node owns: artifacts, templates, its identity, the operator drain; and the records a paused row stands on: archives, pending memory encodes, kept copies, publication intents, rootfs cuts and heads, mount ledgers, condemnations, peer custody | Kept | Kept; every sandbox record, and every row that says a file is held, is forgotten in one transaction at the first open |
| Diagnostics store | `<system_dir>/diagnostics.sqlite` | What guests recorded for diagnosis, one table, one writer thread. No hot path reads or writes it. | Kept, less what a crash lost | Kept |

Every database of the node store is in the system directory (`node.system_dir`); no data directory holds a
database ([node/disks/roots.md](disks/roots.md#data-directories)).

The shards live for one boot of one incarnation. Their **incarnation file** `<system_dir>/live/incarnation`
names the instance, the host's boot ID and the shard count. The store writes it last, after every
shard is declared and the mark ledger is begun, and reads it before any shard. At open, the store
removes unread the shards of another instance or boot, and shards made only in part; it makes them
again and makes the node database forget every sandbox in one transaction, and, where the boot ID is
another or is not known, every file the node held. Shards that cannot be
read, or of another layout version, refuse the open.

## Pragmas and durability

| Pragma | Node database | Shard |
|---|---|---|
| `journal_mode` | `WAL` | `WAL` |
| `synchronous` | `OFF` | `OFF` |
| `foreign_keys` | `ON` | `ON` |
| `wal_autocheckpoint` | `0` | `0` |
| `journal_size_limit` | 64 MiB | 64 MiB / `live_shards` |
| `temp_store` | default | `MEMORY` |

- **No commit and no checkpoint of the node store syncs a file.** Every database runs
`synchronous=OFF`. SQLite applies the level of the connection that runs a checkpoint, not a level of
the file, so the store reads the writer's `synchronous` level when it opens a database and sets the
same level on that database's checkpoint connection before the first pass. A test reads the level
back from the checkpoint connection.

- Why nothing syncs: a sync commits the journal of the filesystem, and while the journal closes its
transaction every write to that filesystem that starts a journal handle waits: a VMM's log line, a
write of a VMM's main thread, and every shard's commit. Evidence (sandbox-lab): historical
measurement M-283: with the node database at `NORMAL` its checkpoints were 60 of 335 syncs of a
burst, and the volume committed its journal 30 to 128 times in 10 s; with nothing synced, once or
twice, and the bursts answered 98.9 to 100 % of creates within 1,000 ms.

- A second connection of each database runs `wal_checkpoint(PASSIVE)` every 5 s, and sooner when a
log is at 4 MiB or more: a writer, every 256 holds, has the checkpoint thread look at the logs, and
never reads the file system itself while it holds a database. A log the pass emptied that is still
above 16 MiB is truncated (`TRUNCATE`) once no start has run for a second. That connection has no
busy handler: a truncate that meets a reader or a writer answers `blocked` at once. A pass syncs
nothing.

- A committed transaction survives a crash of the control process: the kernel holds every write. A
host power loss or a kernel crash can leave the node database unreadable. The store refuses a file
that does not open as a database, and the control process does not start on it
([What survives](#what-survives)). The design accepts this cost: every sandbox of the host ends with
its power in either case, and owner leases keep a lost tail from becoming double ownership
([node/restart-and-adoption.md](restart-and-adoption.md#owner-lease)).

- SQLite is built without its two process-wide mutexes: `-USQLITE_ENABLE_MEMORY_MANAGEMENT` (which puts every
connection's page cache in one group behind one mutex) and `-DSQLITE_DEFAULT_MEMSTATUS=0` (which counts every
allocation under another), so writers of different shards share no lock inside SQLite. With both mutexes, a start's
step held its shard's writer 2.8 to 2.9 times as long at 256 threads (M-52). Nothing calls what the two features
serve (`sqlite3_release_memory`, a heap limit, `sqlite3_memory_used`). Read-only diagnostics connections open with
`SQLITE_OPEN_NO_MUTEX`.

## Write path

1. Each database has **one writer**: one connection behind one mutex. Writes use `BEGIN IMMEDIATE`.
Each hold of a writer names its use, and the store reports the wait and the hold of each use.

2. Every hot-path write **encodes its bodies before it takes a writer**: a create's admission, a
step's row and operation, a restore's journal. A body holds the record with an empty roster
sequence, which a column carries; the shard's writer mints the sequence inside its transaction from the node's one
sequence source, and every read puts it back. A stamp stays invisible until its change is published after the commit,
and **the roster's cursor is the highest sequence below which every minted stamp is published**: a stamp minted and not
yet published holds the cursor back, so a consumer never receives a cursor past a change it has not seen, whatever order
the shards commit in.

3. A shard's bodies are zstd-compressed JSON at the fastest level against a trained dictionary
that ships with the binary ([Body encoding](#body-encoding)). The node database's bodies are
plain JSON.

4. No async worker takes a writer. Store calls run on the blocking threads of the engine's lanes. A step encodes its
bodies before it takes any writer. **A step never erases a memory chain**: an encode records a checkpoint's memory chain
on the row under the shard's writer alone, not under the sandbox's lock, so a step that read the row before the encode
installed the chain could commit it away. Under the writer the step copies `memory_chain` from the row the store holds
decoded into its own row where the checkpoint is the same and its own chain is empty, and encodes its body again only
where that held row changed after the step encoded it.

5. **No step holds two writers.** A step commits its row and its operation in the shard, and that
commit decides the step. What a paused row stands on commits in the node database first, under
that writer alone; the step then takes its shard's writer for the row. Between the two commits
the step is **sealing**: it names its sandbox and the checkpoint path its row will name, so a
reconcile passes over it and the release of unclaimed checkpoints counts its path as named.
A running handoff's stop is sealing from before it owes the encode of its last pages, which it does
ahead of the seal.

6. A failure between the two commits leaves a record that no row stands on. The reconcile drops it
at every open and before every pass of history retention.

7. A step that no start waits on (a seal, an archive's step, a kept copy) takes a permit of the
background steps (`background_steps`, 4) for its commits, FIFO: a permit given back is handed to the
longest waiter, and only that one wakes. A running handoff's seal takes
none: its guest is stopped for every wait. Four is the owner's choice between two measured ends: with
one permit a pause's median was 4.76 ms at 32 threads and 41.2 ms at 256; with no bound 1.52 and 9.14 ms,
but a resume's median rose from 0.41 to 0.61 ms at 32 threads and from 0.43 to 1.45 ms at 256 (M-52).

8. Reads that decide nothing written under the writer run on reader connections (`query_only`):
`node_readers` (8) for the node database and `live_readers` (2) for each shard. Every connection
keeps 128 prepared statements (SQLite's default of 16 dropped most of a restore's statements); a writing
connection caches 2,000 KiB of pages; a reader waits at most 5 s for a busy database.

Writer holds of the common flows, without native networking:

| Flow | Shard writer holds | Node database writer holds |
|---|---|---|
| Create | 2 (row admitted; running) | 0 |
| Local pause | 3 (accepted; stop; seal) | 1 (the checkpoint the row stands on) |
| Local resume | 2 (resuming; running) | 1 more only when the pause left an archive or a pending encode |

A native start adds one hold. Where its jail stands, one transaction journals its network `prepared` and
records its admission `open`; a start that builds its jail records its admission in a second hold once the
jail is armed. The step that records the guest running records the network `active` in the same
transaction ([node/network/topology.md](network/topology.md#build-adopt-and-release)). A test holds the
flows to these counts.

### Lock order

Locks are taken in this order and never in another: a sandbox's lock; then a shard's writer; then the node database's
writer (only a reconcile holds both writers: shard, then node database); then the ledger. The warm stock's index lock sits
below the store's: the store calls into it with its own lock held, and under it a pick may touch only two leaf locks, the
recovery gate and the set of unrecorded kills, never a sandbox's lock or the store's. A reader of named checkpoint paths
reads the sealing steps before the rows, so a step between its two commits is never missed.

### Background work yields to starts

The store's background work never competes with a burst of creates and restores:

- The sweep's write probe is skipped while a create or restore runs, or within 100 ms of the last one, unless the last
probe is more than 30 s old.

- Hydration passes start at least 250 ms apart, counted from the start of the previous pass, while a start runs or within 100 ms of the last one ending; the starts that arrived meanwhile share one pass ([node/remote-process.md](remote-process.md#the-hydration-pass)).

- A keeper or watchdog that checks a backing whose record names the remote process the health connection hears serving
reads no `/proc` for it: that process's connection closes the moment it exits, its beats name its pid and start time,
and the health view holds one pidfd of it, polled with no wait. Only a record that names another process, from before a
restart, is checked against `/proc/<pid>/task/<pid>/stat`.

Evidence (sandbox-lab): historical measurement M-327, the second burst of 1,000 restores on the shared lab host: the restore median fell from 21,716 ms to 7,149 ms, the network admission record's median from 11,997 ms to
1,973 ms, and the write probe's slow statements from 6.2 s to 0.8 s.

### The ledger beside the writer

Under a further lock, the ledger, taken after a writer and never across a statement, the store keeps
what admission decides on: the capacity summary, live placement offers, the room of admissions in
flight and the charge of VMMs that are still exiting ([node/admission-and-capacity.md](admission-and-capacity.md#the-capacity-ledger)).
The store rebuilds the summary from the rows at open and replaces it only after a commit.

### Rows held decoded

The store keeps every committed row that is not `ended` decoded in memory, in 16 shards. Every
write of a sandbox row replaces or removes its entry under the writer right after its commit. Every
search of live rows (expiry, state counts, the checkpoints live rows name, drain progress) reads
this cache, not the table. The table indexes a row only by its key, its creating and its taking
operation, and an ended row by age (a partial index), so a step of a live row writes its row's page
of the log and no index page. A statement writes every index of a column it sets, whether or not the value changed,
so a step sets only the columns that a step may change; a take, a first write and the write that completes an
operation have the statement that moves their index entry. The roster and the row observers (the network feed, the warm index)
see every committed change in commit order, under the writer that wrote it.

## Schema

Each table below states its fields, who writes it, whether a field changes, its retention, and what
survives. "Shard" tables live in every shard; "node" tables in the node database.

### `sandboxes` (shard)

| Column | Type | Mutability | Meaning |
|---|---|---|---|
| `sandbox_id` | TEXT PRIMARY KEY | Fixed | The sandbox ID |
| `placement_operation_id` | TEXT UNIQUE NULL | Fixed | The create's placement operation (managed create) |
| `take_operation_id` | TEXT UNIQUE NULL | Set once by a take | The take's operation |
| `state` | TEXT | Each step | The node state ([lifecycle/README.md](../lifecycle/README.md#node-states)) |
| `updated_at` | INTEGER ms | Each step | Indexed only for `ended` rows |
| `seq` | TEXT NOT NULL | Each committed change | The roster sequence of the row, as a decimal string; empty while unstamped |
| `owed_at` | INTEGER ms NULL | At the end; cleared by the cell's answer | When the cell is told of the ended run, where the run may have an anchor ([lifecycle/delete-expiry.md](../lifecycle/delete-expiry.md#the-nodes-report)); indexed where set |
| `body` | BLOB | Each step | The encoded sandbox record below |

The sandbox record in `body`:

| Field | Meaning |
|---|---|
| `tenant_id`, `labels`, `metadata` | Owner and the tenant's labels |
| `tenancy`, `execution_id`, `execution_generation` | The run and its node-local generation |
| `boot_shape`, `size` | [lifecycle/resize.md](../lifecycle/resize.md#boot-shape-and-size) |
| `start` | The start source: boot or restore, the template version, the checkpoint, the source policy |
| `lifecycle` | `ttl_secs`, `on_expiry`, `expiry_pause_kind`, `auto_resume`, `idle_timeout_secs` |
| `deadline_ms` | The running deadline; the largest int64 while paused |
| `archive_target`, `archive_after_secs`, `replica_period_secs` | From the tenant policy at the start or the pause |
| `network` | The policy digest, the slot, the slot generation, the admission mark |
| `mounts`, `toolkits`, `exports` | Declared mounts and their sessions |
| `snapshot` | The checkpoint the row stands on: artifact ID, directory, memory form, disk chain, memory chain (set by the encode) |
| `warm` | The warm key, `ready_at`, frozen or running |
| `hooks`, `application`, `environment` | The hooks the guest holds, the application start, the environment epoch and revision with delivery acknowledgements |
| `runs_again` | Set on a `running` row whose guest a move held stopped and that is being run again: the guest may stand still yet, over the checkpoint that `snapshot` still names ([lifecycle/migration.md](../lifecycle/migration.md#rollback-on-the-source)) |
| `backend_id` | The VMM's ID while a VM may exist; kept on a quarantined row |
| `display` | Whether that VMM shows a display, read once when the run starts; the route of the sandbox says it from the row alone |
| `end_reason`, `ended_here` | Set by the end. `ended_here` is true when the node ended the run by a kill, or at its deadline with no archive commit sent; it is false for an end by which the sandbox left the node (an archive commit, a handoff, a run that its node discarded because the sandbox runs elsewhere), and for an archived restore whose run failed before it ran here (the sandbox stays archived on the checkpoint it restored from), so owner resolution follows the anchor ([control-plane/anchors.md](../control-plane/anchors.md#owner-resolution)) |
| `commit_may_land`, `end_owed` | Set by the end: whether the control store may come to hold an anchor of the run, and the end the cell has yet to hear of, with the kill's operation ([lifecycle/delete-expiry.md](../lifecycle/delete-expiry.md#kill)) |
| `served_from`, `timing` | The create's answer fields |
| `template_identity` | The template's content identity, frozen at the create, since a name can be registered again |
| `agent_wire` | The agent's wire version: the node's own at a create or a disk boot, the checkpoint's at a memory restore; every later checkpoint records it |
| `create_digest` | The create's semantic digest, for a replay |
| `memory` | Where the guest's memory came from at its latest start; a restart rebuilds the execution's reservation and its hold of a decoded image from it |
| `boot` | The boot record: what a boot over the disk starts again |
| `remote_memory`, `rootfs`, `rootfs_attachment`, `fs_attachments`, `scratch`, `live_fs` | The accepted backends and realizations, and the attached root, filesystems, scratch disk and live filesystems |
| `envd` | The SDK daemon's run, with its credential, which leaves the node only for the guest |
| `placement_phase` | The phase a recovered rejection reports |
| `before_checkpoint`, `after_restore`, `after_restore_owed` | The hook flags |
| `cpu_template`, `tools_image`, `vcpus_max`, `mem_resize` | The machine the run was started as. The tools image a row names stays in the node's pool |
| `class`, `limits` | The class and the disk and egress rates the create asked for, which the record answers; a row that names none is latency-sensitive and unlimited |
| `role` | `build` for a startup build's sandbox and recorder, which a restart's inventory ends ([control-plane/templates.md](../control-plane/templates.md#startup-checkpoints)); absent for a tenant's sandbox |

Retention: an `ended` row stays `lifecycle.terminal_retention_secs` (86,400), then history retention deletes
it, once the cell has heard of an end it is owed. Survives: a process restart; not a host reboot.

### `operations` (shard)

| Column | Type | Mutability | Meaning |
|---|---|---|---|
| `operation_id` | TEXT PRIMARY KEY | Fixed | The operation |
| `request_operation_id` | TEXT NULL, indexed | Fixed | The client's request operation, for an attempt (an archived restore) ([D-4](../decisions/register.md#deviations-from-sandbox-lab)) |
| `completed_at` | INTEGER NULL, indexed (`operations_in_flight`) | Set once | NULL while in flight |
| `seq` | TEXT NULL | Each change | The roster sequence of the record the disposition carries, as a decimal string |
| `body` | BLOB NOT NULL | Phase changes | The sandbox, the kind, the request and its semantic digest, the phase, the disposition (`applied`, `not_applied`, `gone`, `indeterminate`), the result or error, the quiesce record (whether the guest's filesystems were frozen before the snapshot: the seal may run in a later process), and `encoding`: the publication encoding the operation was admitted under, which its seal, its publication and any recovery reuse whatever the node's defaults became |

The kinds are `pause`, `fork_source`, `resume`, `rollback`, `restore`, `materialize`, `touch`, `kill`, `patch`,
`template_publish` (recorded only once it ended: what a publication has done is on record beside its files, `publications/<operation>/`) and `resize` (a grow is recorded with its charge
before anything changes), and `take` (only one that failed and lost its stock). Other commands keep their replay elsewhere: a create
in the row's `placement_operation_id` and `create_digest`, a committed take in `take_operation_id`, a node's own pause as a `pause` under its derived ID, a replica round in
`replicas`, an environment change in the row's epoch and revision.

Retention: a finished operation stays `terminal_retention_secs`. A replay within that window
answers from the record. Survives: a process restart.

### Other shard tables

| Table | Holds | Key | Retention |
|---|---|---|---|
| `restore_refusals` | Restores of a sandbox the node refuses at or below a tenancy | `sandbox_id`, `keep_until` | Until `keep_until`: the latest lease the node admitted |
| `restore_attempts` | The archived restore a sandbox's node took on: its tenancy, the request's digest, and how it failed. It stands from before the checkpoint is resolved until the row is written, and after that only where the restore failed ([lifecycle/archive.md](../lifecycle/archive.md#the-target-node)) | `sandbox_id`, `keep_until` | An hour past the restore's lease |
| `create_cancellations` | Create attempts the node refuses, with the operation and the end (`ended`) of a create a restart ended | `sandbox_id`; indexes on `keep_until` and, where set, `placement_operation_id` | `create_operation_lifetime_secs + max_create_budget_secs` |
| `network_resources` | The native network journal: each slot's state (`prepared`, `active`, `releasing`) and generation | `sandbox_id` | Until the slot is released |
| `native_admissions` | Each run's network admission, generation, mark and phase, and the slot the run holds | `sandbox_id` | Until the admission closes for the last time: a `retired` record stays while its sandbox's row lives, for the next admission to replace, and goes in the write that ends the row ([node/network/enforcement.md](network/enforcement.md#open-and-close)) |
| `native_marks` (shard 0) | The node's mark epoch, the boot it belongs to, its high-water mark and the marks retiring | singleton (`id` = 1) | The incarnation |
| `metadata` | `sequence_floor`, layout and shard count, the write probe | `key` | Forever |

### Node tables

| Table | Holds | Key | Writer use | Retention |
|---|---|---|---|---|
| `artifacts` | Local artifacts: snapshots, checkpoints with their recovery binding, layers | `artifact_id` | step records | Until released or evicted |
| `templates` | Registered templates as the node holds them, with the document they carried; a registered template's name is its artifact ID | `name` | template pulls | Until the disk guard lets go of one that nothing wants |
| `metadata` | `sequence_floor`, the write probe, `operator_drain` while held | `key` | — | Forever |
| `node_identity` | The node tag for each node ID, and whether the control plane accepted it | `node_id` | registration | Forever |
| `archives` | Each paused sandbox's archive: stage, attempt, `next_at`, and its class (0 a handoff, 1 any other), by which the due ones are read | `sandbox_id`; indexes on (`class`, `next_at`) and `artifact_id` | step records | Until the archive ends |
| `memory_encodes` | The encodes of sealed memory still owed, each owned by a pause or a fork source; the **selected result** once an encode finished ([artifacts/encode.md](../artifacts/encode.md#the-selected-result)) | `artifact_id`; unique per pausing `sandbox_id`: the next pause of the sandbox replaces the row of the one before | step records | Until every projection is installed |
| `kept_copies` | Checkpoints of committed archives kept as refetchable copies; `ask_at` on one that other nodes were told to read | `artifact_id` (deleted with its artifact row); index on `kept_at`, and on `ask_at` where set | step records | [lifecycle/archive.md](../lifecycle/archive.md#kept-copy) |
| `failure_reports` | The operations of the cell that are owed the word that no commit comes: the sandbox, the reason, where a handoff left the sandbox, and when it is sent next | `operation_id`; index on `due_at` | step records | Until the cell has taken it ([lifecycle/archive.md](../lifecycle/archive.md#the-word-of-a-failed-commit)) |
| `publication_intents` | Publications the node owes, with a phase changed by compare-and-set | `artifact_id`; index on `phase` | publications | Until the publication ends, then `terminal_retention_secs` |
| `rootfs_cuts`, `rootfs_heads`, `rootfs_objects` | Disk captures (with a phase; indexes by phase and by sandbox), publication heads (execution and revision, changed by compare-and-set), object reclamation candidates with the time each was recorded | `operation_id`, `sandbox_id`, `digest` | disk records | Until published and released |
| `mount_sessions`, `mount_attachments`, `mount_pins` | The mount ledgers | `session_id`; (`sandbox_id`, `mount_name`) with an index on the session; (`sandbox_id`, `mount_name`, `digest`) | mounts | Until released |
| `replicas` | Each protected sandbox's replica: tenancy, round, the held checkpoint and its execution, a CPU mark (execution, CPU µs), `committed_at`, and a stage (`rounds`; `flight` {round, artifact, operation, tries}; `stopped`; `release_owed` {tries}) in the body | `sandbox_id`; indexes on `next_at`, and partial indexes on `held_artifact` and `flight_artifact` (where not NULL), which the collection of artifacts asks before it drops a row | replica rounds | Until released |
| `condemnations` | Collector condemnations the node holds | (`origin_id`, `condemnation_id`) | registration | Until acknowledged and purged |
| `custody`, `custody_checkpoints` | Attempts that own peer-held recovery closures; a release is journaled before its files go | `attempt_id`, `artifact_id` | handoffs | Until released, then `terminal_retention_secs` |

Every node table has a retention, so the database does not grow with the node's rate of operations.

## The diagnostics store

Guest diagnostics live in `<system_dir>/diagnostics.sqlite`, apart from the node stores: WAL, `synchronous=OFF`, a 16 MiB journal
limit, its own layout number (another layout is made again; an unreadable file is removed with its `-wal` and `-shm` and made
again). `guest_samples` holds the sandbox, execution, tenant, the guest's time, a sequence, the event, the time stored, the
instance (vCPUs, memory, disk, class, template) and the body, unique by (sandbox, guest time, execution, sequence) and inserted
ignoring a duplicate; `sentry_reports` holds the sandbox, tenant, time stored and body. Bodies are JSON compressed with zstd at
level 1, decoded to at most 1 MiB.

**The writer** is one thread fed by a queue of 256: a full queue drops the batch, counts it and leaves it unconfirmed, so the
guest offers it again. It writes everything pending in one transaction and trims each sandbox to its latest 60 samples, 8 events
and 64 sentry reports. **Retention:** every 60 s it deletes rows older than `diagnostics.retention_hours` (72), 2,000 a statement
and at most 256 statements, then, while the used pages exceed the lesser of `diagnostics.max_mib` and a quarter of the node's
disk reserve, the oldest 2,000 of each table, up to 256 times. It never vacuums.

**The drain** has its own runtime (4 workers, 1 blocking thread). Every `diagnostics.drain_period_secs` (30) it lists the running
rows that asked for diagnostics and spreads them over the period from a random offset; each ask is a task, at most 512 at once,
5 s each, holding no sandbox lock and skipped while the recovery gate refuses. The request carries a lease of the larger of three
periods and 10 minutes, the sampling period, `top_n`, the watermark, the command lines, the sentry's report, and the offer to
confirm, which advances only once its rows were appended. A sentry report is kept only where something happened. The public read is a range of this store
([contracts/api/sandboxes.md](../contracts/api/sandboxes.md#usage-and-diagnostics)): samples by the guest's time, sentry reports
by the time stored, ordered by time and sequence, cut at 6 MiB of decoded JSON with `truncated`, for ended sandboxes too.

## Body encoding

| Rule | Statement |
|---|---|
| Layout version | `PRAGMA user_version` holds the layout number of each database. A populated database of another number refuses the open, with the instruction to empty the node's directories. A change of a table or index fails a test until the number moves. |
| Body fields | A body holds every field it has. No default stands in for a missing field; a row of another shape fails to decode. Only a field that the encoder leaves out where it is empty reads back empty. |
| Compression | A shard body is zstd at level 1 against the dictionary that ships with the binary. A test holds the dictionary to what its example rows train. A change of the dictionary moves the shard layout number. |
| No compatibility | A node store is never migrated across a layout change. After a layout change the node is drained, and its system directory and every data directory are emptied. |

## History retention

History retention first drops what no row stands on. In each shard it then deletes `ended` rows and
finished operations past their retention, in holds of at most `history_batch` (256) rows of each
table, and passes over ended rows whose mounts are not released. A shard's reader looks first, so a
pass with nothing due holds no writer.

## What survives

| Failure | Shards | Node database |
|---|---|---|
| Control process crash | Every committed transaction | Every committed transaction |
| Host reboot | Removed at the next open | Kept; every sandbox record forgotten in one transaction: `archives`, `failure_reports`, the pause-owned `memory_encodes`, `mount_pins`, `mount_attachments`, `mount_sessions`, `rootfs_cuts` (a disk checkpoint that the origin has stays, and one that was accepted and that it does not have becomes `lost`), `rootfs_heads`, `rootfs_objects`, `replicas`. In the same transaction: `artifacts`, `kept_copies`, every `memory_encodes`, the `custody` rows not released yet. A `publication_intents` row not stored at the origin becomes `failed` (`host_reset`); every row of that table says that its files are not held |
| Host power loss or kernel crash | Removed (another boot) | The file may not open as a database: the control process then refuses to start. The operator removes the node's store; the node starts with an empty store and joins as a node that holds nothing: its local artifacts, templates, kept copies, node tag and operator drain are gone. A file that opens but fails a later read as corrupt closes the `store_degraded` fence and stops the process; the operator removes the store the same way |
| Filesystem read-only or full at start | The control process waits in place, 1 s doubling to 30 s | Same |
| Filesystem refuses writes while serving | The `store_degraded` fence closes admission; reads and adopted sandboxes keep serving; a kill stops its VM and is remembered in `<run_dir>/unrecorded-kills/` | Same |

## What the store does not hold

Live VMM handles, per-sandbox locks, the recovery gate, the warm index, own-pause retry waits, live
placement offers, the room of admissions in flight, the charge of exiting VMMs and the capacity
summary are in memory only. A restart rebuilds each from the rows and the live processes, or starts
it empty. Of the admission fence's reasons only the operator drain is stored.
