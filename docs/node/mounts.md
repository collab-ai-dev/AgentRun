# Mounts

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | Directories whose data lives outside a guest's root: declarations, snapshot policy, delivery by data semantics, backend support, providers and sessions, the mount ledger, the create flow, which start may carry mounts, capture eligibility, checkpoints with live filesystems, scratch disks, live mounts and their remount generations, teardown, reconciliation at start, invariants, failures and settings |
| Owner area | node |
| Depends on | [node/store.md](store.md), [node/network/egress-workers.md](network/egress-workers.md#forwards), [guest/linux-agent.md](../guest/linux-agent.md), [node/disks/README.md](disks/README.md) |

## Purpose

A mount gives a guest a directory whose data lives outside its root. **The host acquires the data**, so
the guest needs no access of its own to it and no egress for it. One orchestrator records each step in the
node database before it acts, so a restart replays a half-done mount or teardown. Three deliveries reach a
guest:

| Delivery | Backend | What it is |
|---|---|---|
| A live filesystem over vhost-user-fs | Cloud Hypervisor only | A host directory or a socket someone else serves |
| A scratch disk | Firecracker, Cloud Hypervisor (Linux guests) | A disk no snapshot that may move carries |
| A live mount | Firecracker (native network) | A provider's volume that the guest mounts over NFSv3 from a server of the node |

A tenant's immutable toolkit is not a mount declaration: it reaches a guest as a toolkit mount or an export
([node/toolkits-and-exports.md](toolkits-and-exports.md)).

## Declarations

A declaration has a name (1 to 32 characters, also the virtio-fs tag), an absolute guest path, a delivery
and a snapshot policy. The guest path may not be `/`, a pseudo-filesystem or the agent's state directory
(one reserved-prefix list, which the toolkit mount check reads too).

| Delivery | Source kind | Data | Access |
|---|---|---|---|
| `device` | `host_directory` | A live host directory, of a standalone node alone | `read_only`, `exclusive`, `shared_write` |
| `device` | `external_socket` | A vhost-user-fs socket someone else's daemon serves, of a standalone node alone | As declared |
| `device` | `ephemeral` | A scratch disk of a stated size, ext4 or XFS | Exclusive |
| `nfs` | `provider` | A `volume` of a named `provider`, an optional `subpath`, `secret_ref`, `cache`, and for a cached mount `cache_secs` and `cache_lookups` | `read_only`, `exclusive`, `shared_write` |
| `in_band` | — | The guest runs its own client of a named provider, volume and options | Not mediated |

**A path of a host is its operator's to give.** The cell's API server refuses `host_directory` and `external_socket`, and so
does every managed node, whatever sent the start. A standalone node mounts exactly the paths that `mounts.host_paths`
lists, none by default: a path below a listed directory is refused, because a guest that writes the directory could put
a link to anywhere in its place.

**A subpath** is 1 to 512 bytes of UTF-8, relative, with no empty, `.` or `..` component, no control character and no
backslash: it begins the key of every object below it. The API server and the E2B facade refuse another with `400`, and so does
the node.

**The mount domain is not a declaration field**: the node mints it from the authenticated tenant. A device
profile names a cache preset, a DAX setting and a queue shape. Validation refuses: a writeback cache without
exclusive access; a guest cache of a provider's volume with `shared_write` access; `shared_write` without the
conservative cache; a DAX window that is not read-only or not a
positive multiple of 2 MiB; a queue size that is not a power of two; a snapshot policy the source cannot carry;
a relative host path; a `read_only` policy on a writable mount. The guest's mount response is accepted only when
its tags, access modes and paths match the request.

## Snapshot policy

| Source | Allowed policies |
|---|---|
| `ephemeral`, `provider`, in-band | `excluded` |
| `host_directory`, `external_socket` | `excluded`, `read_only` |

A checkpoint detaches every live filesystem and reattaches it after, so no snapshot carries a live
filesystem's data. **No policy rolls external data back with a checkpoint**; a declaration naming another
policy fails to parse.

## Delivery by data semantics

| Source | Family |
|---|---|
| `ephemeral` | Block (always) |
| `host_directory`, `external_socket` | virtio-fs (always) |
| `provider` | NFS (always: no device carries it) |

No declaration falls back to another family. Any acquired endpoint that is not a vhost-user socket with a
virtio-fs binding is refused for a device mount.

## Backend support

| Source | Firecracker | Cloud Hypervisor | Simulated |
|---|---|---|---|
| `ephemeral` | A scratch disk | A scratch disk for a Linux guest; refused for any other | Accepted; no guest mounts it |
| `host_directory` | Refused | Served when `vmm.virtiofsd` is set | Refused |
| `external_socket` | Refused | Served | Refused |
| `provider` | Served over the native network | Refused | Refused |
| In-band | Accepted, warned | Accepted, warned | Accepted, warned |

A live filesystem needs guest memory shared at boot, so it forces a copy restore; a backend without
vhost-user refuses it. After a backend's death, guest I/O can stay pending while Cloud Hypervisor tries to
reconnect; commands outside the mount and the sandbox's destruction stay available; the node promises no I/O
timeout and restarts no external provider.

## Providers and sessions

| Provider | Registered | Session identity | Daemon owner |
|---|---|---|---|
| Host directory | Always | Path, access, domain | — |
| External socket | Always | Path, access, domain | External |
| Ephemeral | Always | — (hands out the base of the shape) | — |
| Exporter | `vmm.virtiofsd` set | Inner session, access, cache | The node |
| NFS server | One per `mounts.providers.<name>` | Driver, volume, subpath, access, credential, domain, and the holder of a writable mount | The node |

A session is a shared host resource; its ID is a SHA-256 of its identity with a kind prefix (`dir-`, `sock-`,
`exp-`, `prov-`). Two mounts share a session only when their identities are equal, domain included. Each
provider implements five verbs, idempotent by identity and operation: acquire, disposition, probe, reacquire,
release. A release has a deadline, ends what its session's own operation started and nothing of a later one (a call
whose caller gave up can be carried out after the volume was mounted again), and says so where the server ended with
changes its store lacks.

| Endpoint | Proof at construction |
|---|---|
| A directory | Absolute; opened with `O_NOFOLLOW` and `O_DIRECTORY`; a real directory |
| A socket | Absolute path of at most 107 bytes; a socket; owned by the node's uid; not group or world writable |
| A scratch base | A plain read-only file of its shape's size, which no teardown deletes |
| An NFS server | A loopback port of the node, which only a node process reaches |

The **exporter** starts a node-owned virtiofsd on a directory session (`--socket-path`, `--shared-dir`, a cache
flag, `--readonly` for a read-only mount), writes an owner manifest with the pid and start time, waits until the
socket accepts, and identifies the daemon by pid and start time, so a reused pid is never stopped.

| Cache preset | virtiofsd |
|---|---|
| `immutable_long_ttl` | `--cache=always` |
| `exclusive_writeback` | `--cache=auto --writeback` |
| `shared_conservative` | `--cache=auto` |

## The mount ledger

| Table | Key | Lifetime |
|---|---|---|
| `mount_sessions` | Session ID | From the first acquire until the last holder leaves and release succeeds |
| `mount_attachments` | (sandbox, mount); indexed by session | One frozen declaration bound to one sandbox |

**A holder count is a `COUNT(*)` over attachments, never a stored number**; each phase change is a
compare-and-set, and a lost one is a conflict.

| Session phase | Next |
|---|---|
| `acquiring` | `ready`, `releasing`, `quarantined` |
| `ready` | `releasing`, `quarantined` |
| `releasing` | `quarantined` |
| `quarantined` | `releasing`, `ready` |

| Attachment phase | Meaning | Next |
|---|---|---|
| `prepared` | Declaration frozen; no VMM side effect | `armed`, `releasing`, `quarantined` |
| `armed` | The device is in the VM specification or an attach call is issued | `active`, `degraded`, `releasing`, `quarantined` |
| `active` | The guest proved the mount works | `degraded`, `releasing`, `quarantined` |
| `degraded` | The backend died under a live device | `armed`, `releasing`, `quarantined` |
| `releasing` | Teardown recorded | `quarantined` |
| `quarantined` | Outcome unknown | `releasing` |

## The create flow

1. Merge the template's mounts with the request's; a name collision fails.

2. Check each scratch disk against the backend and compute the restore cost.

3. Refuse a set with a device mount while the ledger is unreconciled ([Reconciliation](#reconciliation-at-start)).

4. Write one attachment row per mount (`prepared`).

5. Acquire each mount: up to 8 at once per sandbox, 32 provider workers per node, within 30 s for one
sandbox's mounts. A replayed acquire returns the endpoint the row holds and builds nothing.

6. A directory endpoint goes through the exporter.

7. Record the endpoint and binding into the row, still `prepared`.

8. Arm each row: the virtio-fs devices and scratch disks join the VM specification; the network admission
forwards each live mount's port to its server.

9. The readiness barrier mounts each filesystem; after it, and before the environment, the SDK daemon or the
application, the guest mounts each scratch disk, places the placeholder of each template mount slot, then
mounts each live mount.

10. Activate each row.

## Eligibility

### Which start may carry mounts

| Start | Template mounts | Request mounts |
|---|---|---|
| Boot | Yes | Yes |
| Restore of a startup checkpoint or a checkpoint | Yes | Live mounts alone; a device mount is `unsupported_combination` |
| Warm stock build | Yes | Refused: stock is built with none |
| Take of warm stock | As built | Live mounts alone, which the take mounts |
| Cross-node or archived restore | Yes | The record's live mounts alone, as the sandbox's record and its restore specification state them: each declaration, the capture policy and the hold budget (the scratch disks go with the checkpoint); a checkpoint whose device mounts differ fails the compatibility check |

The compatibility fingerprint pins each virtio-fs device's tag, export identity, read-only flag, DAX setting and
queue shape.

### Captures

A create that names a live mount names its `live_fs` capture: `no_capture`, `detach_on_pause` or
`remount_on_resume`. The first rule that matches decides each capture:

| Rule | Verdict |
|---|---|
| `no_capture` | Refused: `live_fs_no_capture` |
| A replica round | Refused: `live_fs_unattended` |
| An operation with no user present (idle or expiry pause, running move), unless `remount_on_resume` | Refused: `live_fs_unattended` |
| A template publication | Refused: `live_fs_template` |
| A fork of a sandbox with an `exclusive` writable live mount | Refused: `live_fs_exclusive` |
| A move or an archive (an archived pause included) of a sandbox whose mount lives on this node alone | Refused: `live_fs_node_local` |
| A pause under `remount_on_resume` | Allowed |
| An archive or a move of a paused sandbox | Allowed once the stores hold every change: its pause did not wait for them. Until then a move answers the retryable `archive_settling`, and an archive waits |
| Any other, a snapshot and a fork under `remount_on_resume` among them | Allowed once no guest process holds a live mount |

A create, a take and a change of the lifecycle refuse `on_expiry: pause`, an `idle_timeout_secs` above 0 or a
replication period where the policy refuses its capture. The API server refuses the first create itself, before it
places one. A refusal is a `409 not_capturable` that names its reason, before any side effect. A sandbox whose
policy forbids an idle pause is left alone by the idle time a node sets by itself.

**What another sandbox may start from holds no live mount**, whatever the policy: a snapshot and a fork's source
have the guest unmount every one strictly, and mount it again after the capture. The server belongs to the sandbox
that was captured, and an `exclusive` volume has one writer. A child finds an empty read-only directory at each of its
parent's paths, and has the live mounts its own create names. A process that holds a mount refuses the snapshot
(`live_fs_busy`), and the sandbox runs on with its mounts.

### A checkpoint with live filesystems

1. Refuse a DAX window, and a backend without hotplug and vhost-user.

2. The guest unmounts each filesystem without `MNT_DETACH`, so a busy mount fails the checkpoint.

3. The driver detaches each device and waits until the guest reports it absent.

4. A capture that drops the scratch disks has the guest unmount each strictly.

5. The VMM takes the snapshot.

6. The driver reattaches each device; the guest mounts it again and, where it runs on, its scratch disks.

A detach that fails rolls back what it detached; a rollback that fails is `indeterminate`, and the sandbox is
quarantined.

## Scratch disks

A scratch disk holds data no snapshot that may move carries: build caches, downloads, temporary datasets. It is
an `ephemeral` mount: a size, ext4 or XFS, a guest path, policy `excluded`, and optionally the `owner` (a user
name or decimal uid) and `mode` (0 to 0o7777) of its fresh root.

- **Admission** rounds a request's size up to whole GiB and refuses a disk larger than the guest volume the node
sells. The sandbox row keeps its scratch disks; the guest volume is charged their size beside the root's, while
the guest runs and while it is paused. Restore compatibility lists them.

- **The base** is a sparse read-only file of the size with an empty filesystem, shared by every guest of that
shape, built once under a lock of the shape with `mkfs` and 4096-byte blocks (an ext4 base leaves inode tables and
journal unwritten; the guest mounts it with `noinit_itable`). Bases live in `scratch-bases/` of the first data directory, published
without a sync (the node claims the directory per host incarnation); the disk guard evicts unused bases.

- **Ahead of the first create**: a template may declare up to four scratch disks, `scratch_disks`, each a size and a
filesystem. The node builds the base of each as it registers the template (`PUT /v1/templates/{name}`, or the node file at
each start), and a node of a cell as it comes to hold a version that the cell distributes to it. So the first create there
waits for no `mkfs`. The declaration binds no create: one still declares each disk that it mounts, and may declare any
other. Nothing is built for a disk larger than the guest volume the node sells, nor while the disk guard evicts. A base
that fails is built, or refused with its reason, by the create that mounts it.

- **The VM** gets each disk as a drive after the root's, in name order: a local copy-on-write delta of its own over the
shared base ([node/disks/roots.md](disks/roots.md#scratch-disks)), so a teardown removes nothing of the base.

- **The fresh root** is `root:root` 0755 from `mkfs`; the readiness mount of a fresh disk sets the declared owner
(resolved in the guest's `/etc/passwd`; an unknown user fails the start) and mode.

| Capture | Disks | Guest |
|---|---|---|
| A memory pause with archive target `none` and no move | Kept: the snapshot takes each file; the checkpoint restores only on this node | Holds them mounted |
| An archived pause, a move | Dropped | Unmounts each before the stop |
| A pause to the disk alone | Dropped: its resume is a boot | Unmounts each before the freeze |
| A fork source | Dropped | Unmounts each before the stop, and mounts each again after |

A checkpoint that keeps a disk seals its writer into the checkpoint's hold like the root's
([node/disks/chains.md](disks/chains.md#seal-of-a-paused-disk)). A checkpoint that drops a disk seals nothing of it: its hold links no delta of
that drive, its directory names the drive's shared base alone (`drive-<i>.img`, a link that costs no bytes), and every restore
lays a fresh writer over that base. Beside the drives, `scratch.json` names each dropped disk as its
start declared it. It is one of the checkpoint's files and is published with them, so a restore on another node (an archived
resume, a move, a fork's child, a create from the snapshot) has the guest mount the disk where it was. A restore of a
checkpoint whose VM has a scratch drive that nothing names is refused before a VM starts. The guest that runs on after a fork source keeps its own writer, unsealed.

The unmount is strict: a filesystem a process holds refuses it, naming up to eight of the processes; the guest
then flushes the device and mounts an empty read-only `tmpfs` over the path, so a write in the gap fails with
`EROFS`. A refused unmount mounts again what it unmounted, and the capture fails with the guest running. The node
refuses to archive, move or publish a checkpoint that keeps its disks. No template is published from the memory of a sandbox
with a scratch disk. No capture trims a scratch disk. The tenant owns the consequences of its path: after a capture
that drops the disk, the guest finds an empty disk with the declared root again; a process holding a file under the
path fails such a capture (so `/tmp` is a bad path); the mount hides what the root holds at the path.

## Live mounts

A **live mount** is a provider's volume the guest mounts over NFSv3 from a server of the node. Its data stays out
of every checkpoint.

| Part | Behavior |
|---|---|
| Template | A template carries no provider mount, so no warm stock and no startup checkpoint holds one. A template version declares **mount slots**: each create binds them, and every boot of the version places a read-only placeholder at each slot's guest path |
| Take | Before it moves stock, the node admits the create's live mounts and checks each provider's room (`no_warm` without room); after the move it takes the count, acquires the servers, opens the admission with their forwards, has the guest mount them, and commits; a failure destroys the stock |
| Provider | An `exclusive` mount's session names its holder, so two sandboxes never share its server. A `read_only` or `shared_write` volume is served once per node to every sandbox that names it |
| Credential | `secret_ref` names `credentials_dir/<tenant>/<ref>`: a plain file of the node's user with no group or world bits, passed in the call that starts the server over a control socket only the node's account reaches. No command line, environment, copy, log or guest holds it; an error answer is scrubbed of every credential value. The endpoint is the operator's, never the tenant's |
| Server | A verification provider serves drills against an S3-compatible store: one daemon under `<system_dir>/mount-server` serves every live mount of the node, one NFS server per session on a loopback port, with a cache of its own ([the mount server](#the-mount-server)). Manifests let a restart adopt both. **It is not a production provider**: it holds the credentials of all tenants, so a managed node takes it only where its operator sets `mounts.allow_shared_mount_server` |
| Limit | At most `max_mounts` live mounts per provider. A sandbox holds its count from admission to its end, paused or running, so its resume here finds room. At its end each place comes back once the mount's server is released, or at once where another sandbox holds the session; until then the session's row says that it keeps the place, so a restart counts it too. A create past a limit is refused `capacity_unavailable` naming the provider, which placement remembers |
| Transport | The guest reaches its `i`-th mount's server, in name order, at its gateway's port `2049 + i`; the egress worker forwards it ([node/network/egress-workers.md](network/egress-workers.md#forwards)). The agent tries a mount once, so the node asks it for a live mount or a toolkit only when the worker has answered that it serves the run's admission: at a create, a take, a resume, and after a capture the guest runs on from. The wait lasts at most 10 s. A worker that refuses, or a node with no place in a worker, ends it at once; a worker that starts again is stated the admission again, and the wait goes on. A program of the guest that connects by itself may still come too early |
| Guest | After readiness and scratch disks, the agent mounts an empty read-only `tmpfs` where none is, then the export over it: `vers=3`, `hard`, `nolock`, `noacl`, `nosharecache`, `nodev`, `nosuid`, synchronous (and read-only for a `read_only` mount). Uncached: `noac`, `lookupcache=none`. Cached: `acregmin=3,acregmax=60,acdirmin=30,acdirmax=60`, every lookup cached, `nocto`, so it may see another writer's change up to 60 s late. A cached mount that names `cache_secs` *s* (1 to 3,600) keeps an attribute up to *s*: `acregmin=min(3,s),acregmax=s,acdirmin=min(30,s),acdirmax=s`; one that names `cache_lookups: positive` caches only the names that exist (`lookupcache=positive`), so it asks the server again for a name that was not there. The node sends a bound only where the declaration names one, so an agent that knows none still mounts a mount that names none. The agent mounts as the request says, and refuses a bound of an uncached mount; which mount is cached is the node's rule |
| Cache | A `read_only` mount is cached unless its declaration says otherwise. An `exclusive` mount is cached only where its declaration asks: its one writer is the tenant's word, which no node checks. A `shared_write` mount that asks is refused at the API server and at the node, as is `cache_secs` or `cache_lookups` on a mount that is not cached. The cache holds attributes and names, never a write: a write reaches the server before the guest is answered on every mount. Evidence (sandbox-lab): historical measurement M-296: on a writable mount, a `find` took 0.074 s cached against 0.401 s uncached, and a re-read of 256 MiB 0.304 against 2.421 s |
| Superblock | `nosharecache` gives each mount a superblock of its own. Without it the guest kernel gives a mount the superblock of an earlier live mount of the same server and options, with what it cached, and a mount detached at a resume stays alive while a process holds a file of it. So no mount answers from what a mount before a pause cached |

### Pause and resume

| Step | Behavior |
|---|---|
| Pause under `detach_on_pause`, before egress closes | The agent unmounts each live mount strictly while the network still reaches the servers; a busy mount answers `live_fs_busy` with the holders and the guest runs on. A guest that gives no answer is `live_fs_not_unmounted` |
| Pause under `remount_on_resume`, before egress closes | The guest keeps its mounts in the capture. The NFS client writes each write through before it answers, but a store through a shared mapping makes no call: its page is in the guest's memory alone, and after the resume another server answers, which knows nothing of the file it belongs to. So where the sandbox may write such a mount, the agent **stops the workload** (no new process, then the workload's cgroup frozen) and syncs each of these mounts. The workload stays stopped through the capture, and after the restore until the guest has its new mounts: a program that opens a file anew at each write goes on without an error |
| A write-back that fails or does not end in its budget | The pause fails as `not_capturable` (`live_fs_not_written_back`), the workload runs on, and nothing is lost. The budget is the sandbox's `live_fs.hold_budget_ms`, else `mounts.workload_hold_budget_ms`. A node refuses a create that asks for more than its `mounts.workload_hold_budget_max_ms` as `node_infeasible`; a sandbox that comes from another node is held within this node's maximum |
| A capture that may leave the node (an archive, a move) | Each writable mount's server sends its store what it holds: once while the guest runs, and again when it stands still, within the same budget. A store that then still lacks a change refuses the capture (`live_fs_not_stored`) and the guest runs on: the next node's servers read the store alone and would show older files |
| A capture the guest runs on from: a snapshot, a refused or a failed pause, a move that is rolled back | The servers stand until a capture ended the run, so the guest finds each where it was. It mounts again what it unmounted. A pause that is refused before the admission closes leaves the admission as it is: no connection of the guest ends |
| Mounts such a guest did not get | The node owes them to the guest and tries again after 1 s, then after twice as long up to 30 s, until the guest has them: it acquires a server that did not come back, has the admission forward to it, and asks the guest again. An admission never forwards to a port whose server was released, which may be another sandbox's by then. `runs_without_mounts` counts these guests. A restart that finds a snapshot sealed owes its guest what the cut had it unmount |
| After the capture of a pause | The node releases the live mounts' servers (each uploads what it holds and stops); the sandbox keeps its count. A paused sandbox runs no server |
| Recovery of a pause that died after its capture | Release the live mounts before sealing the pause |
| Resume, before the network | Release what an interrupted resume left; acquire each mount again from the frozen declarations under the held count; the admission forwards each port to its new server |
| Resume, after readiness and before the `running` commit | Once the egress worker serves the admission, the guest mounts each live mount at the new **remount generation**. A sandbox is called `running` only after that |
| A resume whose guest cannot have its mounts | The node ends its VM, releases what the resume acquired and leaves the sandbox `paused` on its checkpoint, where the next resume may succeed; quarantined only where the VM's end is not proven |
| A resume the node's restart interrupted | Finished beside the serving, once this ledger is reconciled ([node/restart-and-adoption.md](restart-and-adoption.md#interrupted-resumes)) |

### What the agent checks

The agent checks a whole request before it mounts anything, so a refused one leaves the guest as it was:

| Case | Answer |
|---|---|
| A generation of 0, a name or a path twice, a server that is no address, a port out of range, a cache bound on a mount that is not cached or outside 1 to 3,600 s | `invalid` |
| A mount of this run asked at another path, at an earlier generation, or at its generation from another server, port, access or cache setting | A conflict that names both |
| A path that holds a filesystem of another kind than `tmpfs` (a scratch disk, a toolkit), for a name the agent never mounted | A conflict that names the type |
| The same mount again at its generation | Kept |
| A strict unmount that finds one of several mounts busy | The conflict names up to 8 holders, those that only map a file included; those it had unmounted are mounted again before it answers |

### Remount generations

A mount from before a restore is detached with `MNT_FORCE` and `MNT_DETACH` and mounted again, so a file opened
before the pause fails after it and a new open works. The agent marks every live mount of its memory at the seed of
a restore: none of them is kept, and no generation of theirs is held against the run that asks. The generation the
node gives the agent is **the run's tenancy above the node's execution generation**: a restore on another node,
whose execution generations start again, raises the tenancy, so a mount from before it is always of an earlier
generation.

| Move step | Behavior |
|---|---|
| Restore on another node, at admission | Admit the specification's live mounts, refuse past a provider's limit before any side effect, take their count, arm no server |
| Restore, at its launch | Acquire each mount; the network forwards its port; the guest mounts once ready (a paused move starts them at its later resume) |
| A running move, at its stop | The stores hold every change before the commit is asked. The held VM keeps its servers: a failed move runs again on them, its mounts mounted first and its workload let run last |
| The commit that ends the sandbox here | Release its live mounts and give the count back |
| A migration's hold on its target | The hold asks room of each provider; a target without it refuses before the source stops the guest |

The control plane places a restore with mounts only on a node that serves each provider, not withdrawn, with room.
The resumed guest sees the volume as it is at the resume: **its data does not roll back with the checkpoint.**

## The mount server

A session's server shows one bucket, or one prefix of it, as a tree. It lists a directory and reads the parts of a file
into its cache as the guest uses them, and writes back.

| Question | Answer |
|---|---|
| When is a write safe? | A write the guest was answered outlives the daemon at once: its bytes are in a cache file, and the session's journal says that the store is owed them. It outlives the host once the store holds it: a file is sent 2 s after its last write, at most 60 s after its first, and everything at a pause, a move or the sandbox's end |
| What after a crash of the daemon? | The node starts it again, and the guests go on ([its end under a guest](#its-end-under-a-guest)). A session takes its cache up where its journal says, in the same order |
| What after a crash of the host? | No cache of an earlier boot is trusted, nor one whose journal does not read: nothing was synced to the disk, so what it holds may be anything. A cache that owed its store something is moved to `lost/` for 7 days, and the log names it. The guest that wrote it is gone too |
| What does the store hold in between? | Never less than before. A renamed file's old object is deleted once the new one is stored; a file that takes the name of another waits until that one is stored under its new name |
| What does a first read cost? | One request of at most 1 MiB. A guest that reads on has more fetched ahead of it each time, up to 64 MiB in requests of 16 MiB; one that reads here and there has what it asks for. A write that replaces whole parts of 1 MiB, or cuts the file, fetches nothing |
| What does a rename cost? | Nothing while the guest waits: names change, and a file that the cache lacks keeps its bytes under the old key. The write-back then has the store copy a file of more than 16 MiB, in parts of up to 256 MiB, and sends a smaller one itself. In the same way a write into a large file sends the 16 MiB around it, and an append its end. A store that copies no part (`UploadPartCopy`) gets every byte from the node |
| What if an upload's answer is lost? | Each object's metadata names the upload that stored it (`agentrun-upload`). The server looks at the object before it tries again, and knows its own. A file that was renamed or removed before that look takes the object with it, also after a crash of the daemon |
| Who else may write the volume? | Anyone. Each upload and each delete names the version it replaces, by the store's entity tag. Where the store holds another version by then, **the store's version stays** and this server's is stored beside it as `<name>.conflict-<session>`; the program that writes on goes on in its own file. This is also the fence for a server that stops late, after a move. A store without conditional writes answers 501 once, and is written without them |
| What does a start cost? | At most two requests, which prove the endpoint, the bucket and the credential too: a page of 1,000 keys of everything, and where that is not all, a page of the root's own entries. Each directory is listed at its first use ([the listings](#the-listings)) |
| When is another writer's change seen? | The directories that the guest asked for since they were listed are listed again every 30 s, and about a second after its first call where it was idle for longer. One that nobody asked for in a minute is listed again before the guest gets its answer. An `exclusive` volume is not listed again, since nobody else writes it. A read of what is not cached names the version it wants: where the store has another by then, the cache drops every part of the old one, and the file is the new one, so a read never answers parts of two. A file with writes of the guest's own keeps them, over the other version, and is stored as in the row above. Uploads go on beside a listing |
| What does a full cache do? | Files the store has leave it, the longest unused first. Where only files the store lacks are left, or the disk has less than a twentieth free (10 GiB at most), a write waits up to 3 s and is then answered `NFS3ERR_JUKEBOX`, which the guest's kernel sends again: the program waits and does not fail. After 5 minutes of a full disk it fails with `ENOSPC` |
| What if the store refuses a change? | It is tried again after 5 s doubling to 5 minutes, and holds up no other file. A new start of the session, or its release, brings the credential as the tenant's file holds it then |
| Which names are refused? | A key over 1,023 bytes. A new name with a control character, as `NFS3ERR_INVAL`: a store lists its keys in XML, which has no spelling for one, so some stores refuse the key and others answer a listing that cannot be read. In a listing, every key that is no path (`a//b`, `a/../b`), which the log counts. A file is at most 10,000 upload parts of 16 MiB: a write past that answers `NFS3ERR_FBIG` |
| How large may a volume be? | As large as the store takes. The server keeps 400,000 files and directories in memory and forgets, beyond them, those of the directories asked for the longest ago; what the store is owed and what a call uses stays, up to 1,000,000, where a create answers `ENOSPC`. A name that is forgotten while a call that makes, renames or removes something waits for the store is not free: the call answers `NFS3ERR_JUKEBOX`, and the guest's kernel sends it again. **One directory** may have 1,000,000 entries of its own: a larger one fails to list (`EIO`), and its files open by name |
| Where are modes, owners, times and links? | In the metadata of a file's object, under the names that S3 file gateways use ([an object's metadata](#an-objects-metadata)); a directory's are on its marker. The first use of a file reads them, and again after a listing shows that the object was stored anew. A change of them alone sends no byte: the store copies the object onto itself, and the rest of its metadata stays. An object that says nothing is `file_mode` (0666), a directory 0777, and both are root's |
| What does the store not keep? | Hard links and devices, refused as `EPERM`, what Linux says of a file system without them. An object's content type and its other metadata, once a program writes the file or renames it |

### An object's metadata

| Name | Value |
|---|---|
| `file-permissions` | The kind and the mode in octal, as `stat` has them: `0100644`; `0120777` for a symbolic link, whose target is the object's content; `0040755` on a directory's marker |
| `file-owner`, `file-group` | The numbers of the user and the group |
| `file-mtime`, `file-atime` | Nanoseconds since 1970 and `ns`; without `ns` they are read as milliseconds. A marker has them where a program set them |
| `agentrun-upload` | Which upload stored the object |

A listing has none of this, so a first use costs a request: for a file of at most 64 KiB the read of its bytes, which
brings both, and for a larger one or a directory with a marker a `HEAD`. It tells the kind of a directory, of an empty
file and of one of more than 4,095 bytes; any other file may be a link. A provider with `keep_attributes = false` reads
none of it and stores none: a change holds until the server ends, and symbolic links are refused too.

Looks run beside each other and ahead of a program, so that it waits for few of them. None is sent ahead while the store
is left alone:

| The program | What is looked at ahead of it, 64 at once |
|---|---|
| Lists a directory with the kinds (`READDIRPLUS`) | Its first 64 entries |
| Goes from directory to directory (`find`) | The entries of the directories after it, up to 128 of them |
| Looks at the entries in the order of the listing (`ls -l`) | The next 64 |
| Looks at them in another order (`cat *`, by the names) | Up to four others beside each of its own, from the eighth on |
| Reads the files that it looks at | The same entries, and the bytes of those of at most 64 KiB with them |

Over a store that answers after 10 ms, a session is there after 37 ms beside 30,000 other objects, 300 small files are
read in 209 ms, and a first walk through 300 directories with 900 small files takes 0.7 to 0.8 s, most of it for the
looks (M-386).

### The listings

A page has 1,000 keys and names the next one, so the pages of one directory come one after the other.

| Use | What the store is asked |
|---|---|
| The first use of a directory | The keys below it. Where one page has them all, everything below it is known; else its own entries alone (`delimiter=/`) |
| A name in a directory of more than 8 pages | The name: a `HEAD` and a page of what is below it. The sixteenth such name has the directory listed whole, and so does a program that lists it |
| A walk from directory to directory | After the fourth of one parent, everything below that parent, page by page, at most 4 pages ahead for each directory the walk took. Directories of more than 8,000 keys are left to their own first use |
| A rename of a directory | Everything below it. One of more than 1,000,000 entries answers `EXDEV`, and `mv` copies it |
| Again | Of the directories that are due, the listings with the fewest pages: one of a whole tree in place of many of its directories |

A call waits up to 20 s for a first listing, then the guest's kernel asks again. For one that replaces an older listing it
waits 2 s: where the store is slower or away, the older one serves on, and the store is left alone for 10 s. What the
guest changed while a listing was on its way is newer than the listing.

A directory that was not listed yet shows one link (`st_nlink` 1), which tells `find` that the number says nothing. Its
first listing changes its `ctime`, so the guest's kernel drops what it cached of it from an earlier server.

### The daemon

One daemon runs all servers of the node. It ends 10 minutes after its last session, so a node's new release runs its own
server from then on, and a node that starts one while it runs keeps it. Its log (`daemon.log`) begins again past 16 MiB,
with the part before beside it. Where the node cannot run it, **the node withdraws its providers for a minute**: creates
that name one wait or go to another node, and the next one after that tries again. The node reads every 15 s what the
servers owe their stores (`agentrun_mount_owed_*`): a store that is down shows there long before a pause fails for it.

The server answers the guest's kernel and trusts it: `ACCESS` alone reads modes. A call that changes a name is answered
once: a client that sends it again after a broken connection gets the first answer. At most 16 uploads run at once for
all servers of the node.

A connection has up to 256 calls at work, and 16 of them with their data in memory (1 MiB each): a `WRITE`, and the
reply of a `READ` until it is sent. A `READ` that waits for the store holds none, so a slow file does not stop the
calls for names and attributes behind it. A fetch, of which a file has four beside those its calls wait for, has 1 MiB
in memory; an upload has 16 MiB.

**A start whose caller gave up** goes on in the daemon, which answers `changing` for the session until it ends. The
node records the session `releasing`: the release waits for the start and stops what it made, so no server is left
that nobody owns. The next acquire of the session settles that release first.

### Its end under a guest

The node holds a connection to the daemon that asks nothing: its end is the daemon's. The node then starts the daemon,
and in it the server of every session that is `ready`, each with its credential as the tenant's file holds it now.
Meanwhile the guest's kernel sends its calls again, as a `hard` mount does: a program waits and sees no error.

| What the guest holds | After the restart |
|---|---|
| The way to its server | The same port, which the session's manifest names. Where another process took it meanwhile, the server listens elsewhere, and the node has the networks of the session's running guests forward there |
| Open files and directories | The same handles. A file's number comes from its name when the store listed it, or was drawn when a client made the file. A handle also names the directory in which the file got its number, and `nodes.log` beside the journal keeps where each directory is that a guest has a handle of, and each file that was made or moved. So the server lists the directories on the way to the file and no others. A listing is in the order of these numbers, so one that was read halfway goes on. In a directory of more than 1,000,000 entries the old handles of its files are stale |
| Writes that were answered | All of them, as after any crash of the daemon |
| Files it removed while they were open | Gone: a call on one answers `ESTALE` |
| A `REMOVE` or `RENAME` sent, not yet answered | Sent again. If the daemon had done it, the answer is `ENOENT`: the answers that were given are not kept |
| Modes, owners and times it set | The same: the journal has what the store lacks |

A file `nodes.log` that does not read whole, or a cache of another boot, makes every older handle stale: a handle never
names another file than the one it was given for.

The first start is immediate. A daemon that ends again within a minute, or a server that does not start, is tried after
1 s doubling to 15 s. Beside this the node looks at every session each 15 s, and a sandbox that mounts a volume asks its
server first. `agentrun_mount_servers_restarted_total` counts the starts, `agentrun_mount_servers_down` what does not serve.
The daemon has a cgroup of its own beside the VMMs', held to `mounts.server_memory_mib`, which the node does not sell: a
volume too large for it ends the daemon and not the control process.

## Teardown

1. Move each attachment to `releasing`; delete each per-sandbox file the row lists; delete the row.

2. When a session has no holder and no dependent session, move it to `releasing`, call the provider's `release`,
and delete it; repeat for an exporter's inner session.

The teardown goes through every mount whatever fails, and answers the first failure of the ledger at its end. The
sandbox ends in any case. A row that another call has deleted meanwhile is done.

### A release that failed

A release that fails stays `releasing` and is finished in the background: a thread that runs 1 s after a failure, then
after 2 s doubling to 60 s while something is left, and not at all where nothing is. A pass takes

- each attachment that is `releasing` or whose sandbox has ended: its files, then its row;
- then each session that no attachment holds and no session stands on, 60 s for each of them, the outer session of a
composed one before the inner one and one session's lock at a time.

Under the session's lock a session without a holder is one that nobody is about to use: the acquire of a mount holds
the lock until a row names the session, that of a composed mount the inner lock until the outer session's row does.
The acquire of a session that is `releasing` settles that release first, in the same way.

A server that ended with changes its store lacks (its daemon was killed) needs the session's credential to send them,
which only a start has: the release starts the session again, whose server takes the changes up from the node's disk,
and stops it once more. The same where the store refused the credential the server began with, since that one may have
ended while the volume was mounted.

| What the release meets | The session |
|---|---|
| The server stopped and owes nothing | Deleted; its place comes back |
| The daemon, the store or the disk fails; a credential file that cannot be read now | Stays `releasing`; the next pass |
| Changes owed, and the credential is gone or refused | `quarantined`, its row naming the reason. The changes are on this node's disk and nowhere else |

**A quarantined session of an ended sandbox needs an operator**, and keeps its place: put the credential file back,
then restart the control process. No pass is made for it alone; the next mount of the same volume on this node looks at
it again, and has the volume once the store took what it lacked.

## Reconciliation at start

After VMM inventory (a session's outcome depends on whether a VM still holds its device), the node takes each
session in turn with a 30 s budget each. A session an acquire left `acquiring` or `quarantined` asks its provider
for the acquire's disposition instead. A session that no sandbox holds is neither asked nor started: it is recorded
`releasing` and left to the background passes, since a release may wait for an upload and the node's start must not.

| Probe | No live attachment | A live device | A live mount |
|---|---|---|---|
| Healthy | Healthy | Healthy | Healthy |
| Stale or missing | Reacquire | Degraded; never repaired | Reacquire: its server starts under the guest |

A session whose provider is missing, or whose probe or rebuild fails, is reported `unrecoverable`, and the walk goes
on; only an unreadable ledger fails the pass. **Until a pass has read the whole ledger, a create or restore that
declares a device mount is refused as `mounts_unreconciled`** (503, retryable, so placement may try another node); a
create with no device mount is served; the check is one atomic load. A failed pass is retried after 1 s doubling to
60 s.

## Invariants

1. The host acquires a device mount, and the guest sees a plain directory.

2. The mount domain comes from the authenticated tenant, never from a request.

3. A row is written before each host side effect.

4. Holder counts are relational; phase changes are compare-and-set.

5. No session under a live device is reacquired: vhost-user-fs has no transparent reconnect. A live mount has one, NFS's.

6. No declaration falls back to another family or snapshot meaning.

7. No device mount is admitted before the ledger is reconciled since the process started.

## Failures

An error says whose the failure is, by its code and never by its text: the request's, which fails on every node;
nobody's, where another node may serve the mount; or the host's. A create that fails at a mount leaves no row, no
charge and no server, and answers so ([contracts/placement.md](../contracts/placement.md#codes)).

| Failure | Behavior |
|---|---|
| A scratch disk whose policy is not `excluded`; a live filesystem on a backend without vhost-user | Refused at admission |
| `vmm.virtiofsd` unset and a host directory declared | Acquire fails: no exporter |
| An acquire fails | Ask the provider for the disposition: `not_applied` frees the identity; `applied` makes the row `ready`; a provider that cannot say leaves it `quarantined` and refuses the mount; the next mount of the volume asks again |
| A backend dies under a live device | The attachment becomes `degraded`; never remounted |
| A busy mount at a checkpoint; a busy scratch disk at a capture that drops it | The capture fails as a conflict naming the holders; the guest runs on |
| A scratch base cannot be built | The start fails before the VM starts, with `mkfs`'s reason |
| A chain that a checkpoint's hold kept, of the root or a scratch disk, is missing at a resume | The resume is refused before a VM starts, and the sandbox stays paused |
| A provider mount without `live_fs`, or `live_fs` without a provider mount | `invalid` |
| A provider the node does not register | `node_infeasible` with the provider as its subject: placement asks another node, and sends this one no create with the provider for a while |
| What a node lacks for this request alone: a scratch disk larger than it sells, a kind that its backend does not serve, no exporter | `node_infeasible` with no subject: placement asks another node, and other creates with the same provider still come here |
| A create past `max_mounts` | `capacity_unavailable`, naming the provider |
| A credential the request names and the node does not hold; a store that refuses the credential or has no such bucket; a declaration no node serves | `invalid_request`: the create fails at once, and no other node is asked |
| A credential file that is not plain, not the node's, or readable by others; a provider, its server or its store that does not answer; a lost compare-and-set of the ledger | `backing_failed`, a host fault: the create is tried on another node. No server starts from such a file |
| The egress worker does not serve the run's admission | A create or a take fails as `network_unavailable`, a host fault, with its guest asked for no mount. A resumed guest, or one that runs on after a capture, runs without its live mounts, which the log names |
| A pause's write-back does not end in time, or a store does not take what a capture that leaves the node owes it | The pause, the archive or the move fails as `not_capturable`; the guest runs on ([pause and resume](#pause-and-resume)) |
| A release fails at a sandbox's end or pause | The sandbox ends or pauses; the release is finished in the background ([a release that failed](#a-release-that-failed)) |
| The mount server dies under running guests | Started again at once; their `hard` mounts wait and go on ([its end under a guest](#its-end-under-a-guest)) |

## Settings

| Key | Effect |
|---|---|
| `vmm.virtiofsd` | The virtiofsd binary; absent, no exporter, and a host directory fails closed |
| `mounts.credentials_dir` | One subdirectory per tenant; absent, a mount naming a `secret_ref` is refused |
| `mounts.host_paths` | The host's directories and sockets that a sandbox of a standalone node may mount, each named exactly and none below another. Empty by default; a managed node with an entry does not start |
| `mounts.workload_hold_budget_ms` | How long a pause may take to stop the workload and write back the live mounts it keeps, where the sandbox names no budget (10,000) |
| `mounts.workload_hold_budget_max_ms` | The most a sandbox may name (60,000; at most 600,000): a drain of the node waits for each such pause |
| `mounts.allow_shared_mount_server` | Has a managed node take a provider of kind `s3` (false): one process of the node holds the credentials of all its tenants. Without it, a managed node with a provider does not start |
| `mounts.server_memory_mib` | The most memory the mount server takes, the page cache of its files with it (1,024; from 256 to 65,536). A node with a provider sells that much less |
| `mounts.providers.<name>` | One live mount provider: `kind = "s3"`, `max_mounts`, the server binary, `endpoint`, `region`, `product`, `cache_max_bytes`, the bound on one server's cache (10 GiB where unset), `file_mode`, the mode of a file whose object says none (`0o666` where unset; `0o777` for volumes of programs), and `keep_attributes`, whether [an object's metadata](#an-objects-metadata) keep modes, owners, times and links (true) |

## Open work

| Item | Where |
|---|---|
| A Firecracker guest has no live shared directory | Excluded, needs approval ([product/capabilities.md](../product/capabilities.md#excluded)) |
| No mount reads an external storage product through the product's own daemon | Excluded, needs approval |
| No production live mount provider: the verification server holds every credential of the node in one process | [decisions/open-questions.md](../decisions/open-questions.md#live-mount-provider) |
| A take picks a node with stock without reading its mount room (`no_warm`, then placement) | The same |
| No guest mount for data block or pmem devices other than scratch disks | Excluded, needs approval |
