# Control process

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The node's control process: its start order, its APIs, the engine and its primitives, the lanes and thread bounds, background work, health, node identity, credentials and the control-plane link |
| Owner area | node |
| Depends on | [node/README.md](README.md), [node/store.md](store.md), [node/restart-and-adoption.md](restart-and-adoption.md), [lifecycle/README.md](../lifecycle/README.md), [contracts/node-control.md](../contracts/node-control.md) |

## Responsibility

The control process is the node's one authority for sandbox state. It serves the owner API and the
tenant API, admits work against the node's capacity, drives every lifecycle transition, writes the
node store, spawns and stops VMM processes, sets up jails and mounts, holds the control-plane link
and serves fact and placement streams. It serves no guest I/O and carries no sandbox traffic. A
restart of the control process rebuilds its view from the node store and the live VMMs, and ends no
sandbox.

It excludes: guest memory and disk I/O (the remote process), sandbox traffic and ticket checks (the
network process), origin requests (the remote process), and the life of the other node processes.

## Threads and bounds

- One Tokio runtime with `runtime_threads` (8) workers. No library of the process builds a runtime
of its own. Two counts follow the CPUs the process may run on, where the node sets none, each from
32 to 256: the places of the starts lane and the placement workers. A start's VMM and guest keep a
CPU busy while they load and wake, so more starts at once than CPUs makes each start slower and the
last answer of a burst no sooner (M-288). Every other thread count is a setting with a fixed default.

- Every engine call runs in a **lane**. A call waits for its lane's permit on the async side, where
it holds no thread, so a burst of one kind never takes the threads another needs.

| Lane | Calls | Bound |
|---|---|---|
| `reads` | Get, query, warm list, network policy reads, disposition, restore status, publication status, metrics | `lanes.reads` (16) |
| `ends` | What ends a run: kill, delete, cancel, warm kill, fence, discard. None of them waits for a guest | `lanes.ends` (32) |
| `mutations` | What waits for the host alone: patch, touch, resize, condemnations, template targets, network policy updates, the start of a startup build or a publication | `lanes.mutations` (64) |
| `captures` | Pause, snapshot, fork source, the pause of a move. Each waits for its guest's hook, for up to 600 s, so a tenant has at most a quarter of the places and its next capture waits for one of its own | `lanes.captures` (64) |
| `starts` | Everything that starts a guest, whichever entry asked: a direct create or batch, a placed create, a restore, a fork child, a take that waits for its guest, an API or traffic resume, a rollback, a tenant's fork; and the artifact transfers (publish an object, seal). Each holds its place for as long as it runs | `lanes.starts`: one for each CPU, from 32 to 256 |
| `background` | The worker of an archived pause after its answer, the lay-out of a pushed startup checkpoint | `lanes.background` (8) |
| `versions` | The take of a disk version. It waits up to 60 s for its guest to write the disk back, so it shares no place with a kill or a pause | `lanes.versions` (64) |

- The starts lane is the one bound on the guests the node starts at once. A restore also takes a
place in the **restore gate**, which bounds the restores the node holds, running or waiting for a
place of the lane. The gate refuses rather than waits (`max_concurrent_restores`). A call takes its place in the gate first, then one of the
lane, then a thread; a placed restore takes it when the node accepts it. A fork child's
materialize waits for a place in the gate, because no other node can take it, and holds neither a lane place nor a thread
meanwhile. A placement worker
takes a place of the lane before it runs the create it took from its queue. A call keeps its gate
place and its lane place until it returns, even where its caller stops waiting. A startup build
starts its guest on a thread of its own, outside the lane: the control plane bounds builds.

- The runtime's blocking threads are the **blocking budget**: every lane at its bound, 16 archive
calls, 2 handoff round prefetches, 8 template pulls, 8 restore closures laid out ahead, and one
thread for each of the 18 resident loops: 332 threads with 32 starts, 540 with 240, 556 with 256. A
restore the gate admits runs on a thread of its lane place and adds none. A call that blocks names its term
of the budget; a code rule refuses any other blocking thread, and refuses a call to a store method
that takes a writer from an async body.

- Before it binds anything, the process computes the most threads it can run: the runtime and its
budget, the placement workers (as many as the starts by default), the pool refill
(`pool.refill_concurrency`, 16, at most 256), the hydration fill waiters (8), the template pulls'
fan-out to their images (8 × 5), the diagnostics drain (4) and its writer (1), the watch thread, its chore threads (2 death threads, 4 daemon threads), the launch release workers
(32), the network stock's workers (8), the settling workers (16), the handoff
publication threads (16), the helpers with images (a quarter of the CPUs; [disks/roots.md](disks/roots.md#the-image-pool-and-decoded-disks)),
the uploads of template publications (2), the node's own pauses (4), the waits that a kill cuts short (one for each place of the captures, starts and
background lanes and 8 more: a capture or a move waits for its guest, or for the target of the move, on one thread more, so that a kill
need not wait), the guests told that they run on (one for each place of the captures lane), the VMM driver's own (36: its VMMs' exits, their leaves, the read-ahead of
memory images, the end of a burst's read advice, and the 32 that close held KVM VMs), and the threads every process starts (8): 754
threads with 32 CPUs, 1,430 with 240 and 1,482 with 256 at the defaults (design goal, not measured). None
grows with `max_sandboxes`.
It refuses to start where `pids.max` of its cgroup or an ancestor, `kernel.pid_max` or
`kernel.threads-max` allows fewer.

- It raises its open-descriptor limit to its hard limit, and refuses to start where the hard limit
is less than `8 × max_sandboxes + 4096 + 2 × (blocking threads + refill threads)` and what its pools hold at their
fullest: three for each pooled VMM (its pidfd, its leaf's limit, its TAP queue), one for each stocked network slot and
each worker that builds one, and one for each ready cgroup leaf. That is 47,396 at the defaults with up to
32 CPUs, 47,812 with 240 and 47,844 with 256 or more, against the unit's 1,048,576 (design goal, not measured). It
then sizes its descriptor table for that many descriptors while it still has one thread, before it makes its runtime: it
opens one descriptor at the highest number and closes it. A table that grows under a burst stops every thread that opens a descriptor for
the growth (M-289); a table that cannot be sized is left to grow, with a warning. Before it opens anything long-lived it takes the service manager's
listeners, notify socket and watchdog, removes `LISTEN_*`, `NOTIFY_SOCKET` and `WATCHDOG_*` from its environment, moves
the listeners above the block a spawn needs, and reserves that block.

- **Every node binary uses one allocator configuration**: jemalloc with 16 arenas (not four per CPU) and a 4 KiB
thread-cache limit, so threads left idle after a burst hold little memory (a density choice, not measured).

## Start order

1. Load the configuration. With `--setup-host`, set the host's kernel limits up and exit
([operations/units-and-manifests.md](../operations/units-and-manifests.md#host-setup)).

2. Validate the configuration. With `--check`, print the result and exit.

3. Raise the open-descriptor limit, and size the descriptor table for the most descriptors the node may hold.

4. Take the listeners that systemd kept, before anything can inherit them.

5. Start the progress marks and the watchdog feed.

6. Derive what the node sells from the host, and verify that each unit's memory protection equals
its request in `capacity.components`; otherwise refuse to start.

7. Create the system directory and each data directory. Open the node store. Wait in place, 1 s doubling to
30 s, while its filesystem refuses writes; any other failure to open, a file that is not a database among
them, refuses the start.

8. Read the routes the native network journal holds.

9. Probe the host capabilities ([vmm/host-qualification.md](../vmm/host-qualification.md)). With
`--doctor`, print the report and exit. Refuse to start without `mkfs.erofs` from erofs-utils 1.9.4
or later, outside the development backend.

10. Read the credentials, resolve the instance, load the owner lease key.

11. Claim the node's marks and write the native policy table ([node/network/enforcement.md](network/enforcement.md)).

12. Establish the cgroup tree. Claim every store of the node for this boot of the host
([node/disks/roots.md](disks/roots.md#data-directories)), and remove, on a thread of its own, what a claim moved
aside; a claim that fails refuses the start. Refuse to start where the artifact root is not on the first data
directory's filesystem. Prepare the VMM drivers and CPU templates.

13. Attach the network feed to the store; open the native admissions.

14. Load the range identity, claim the hydration directory, build the durable origin client.

15. Start the thread that measures each data directory's filesystem every `capacity.disk.usage_refresh_secs`
([node/disks/roots.md](disks/roots.md#the-disk-measurement)). Build the engine and the mount plane over the store.

16. Build the ticket signer (standalone only) and the tenant state.

17. Wait for the first egress worker group (native networking only). Right after the store opens, a
blocking thread takes the groups recorded in this boot of the host back, asks each one's worker, starts those whose
process is gone again, stops a unit of the node that no record names, retains the installed executable and offers it as the candidate version ([node/network/egress-workers.md](network/egress-workers.md#groups-and-versions)).
Where no group taken back is ready with a place, it starts one group of the candidate, which makes the candidate
active. The thread runs beside steps 8 to 16. This step waits for it, then attaches the supervisor to
the native network and dials the group's feed, so no networked create is admitted before a group has a
place. A start whose first group does not start, or that has no executable to retain and no group taken
back, is refused, and the service manager starts the node again. A node whose groups
answer neither waits nor refuses here. The other spare groups are
prepared in the background (step 27).

18. Bind the control listener and send `READY=1`.

19. Serve. Every route but health answers `503` until inventory ends.

20. Take inventory on a blocking thread ([node/restart-and-adoption.md](restart-and-adoption.md#inventory)).

21. Close native admissions that no surviving sandbox owns.

22. Start the link to the network process.

23. Reconcile mount sessions, each within 30 s. Until a pass reads the whole ledger, a create or
restore that declares a device mount is refused, retryable.

24. Start the pool refill; retire the node's marks if they are nearly spent.

25. Begin the settling phase of recovery; prepare templates in the background.

26. Start the control-plane client, the network policy maintenance loop, the prepare stage of placed
creates, the template distribution owner, the toolkit push owner, the placement actor and the
fact listener.

27. Start the background loops, among them the two of the egress worker groups: one prepares spares, the other
stops what went and ends a worker's silence.

28. On stop: wait for the background lane, write the exit snapshot of the metrics, close the fact
listener and the network probes.

### Warm-up run

With `--warm-up-templates <file>` or `--warm-up-toolkits <file>`, the control process runs once to
hold a cell's pushed set before the node joins the cell, and exits. Each file is an answer of the
control store's distributed-templates or pushed-toolkits read. The run refuses a store that holds a
sandbox, binds the control listener and serves nothing (which refuses a warm-up beside a running
control process), starts no pool refill, no control-plane client and no placement, gives the set to
the owners a push gives it to, reads where the set stands every 2 s until it is complete, the
deadline passes or a stop arrives, prints the last report as JSON and exits zero only when the set
is complete. An item is complete when it is held or refused; a held template's item names the tools image and the kernel held with it (`tools`) and the startup checkpoints the control process lays out and fills once it runs (`startups_to_fill`) ([operations/runbooks.md](../operations/runbooks.md#warm-up-a-node)).

## APIs

One listener (`api.listen`) serves three routers. The inventory gate wraps all three.

| Router | Routes | Credential |
|---|---|---|
| Health | `GET /livez`, `GET /readyz` | None |
| Owner API | The node-control routes of [contracts/node-control.md](../contracts/node-control.md); `/metrics` | The node-control token |
| Admin API | `/v1/info`, `/v1/network`, `/v1/drain` (`POST` holds the operator drain, `DELETE` ends it), `/v1/templates/{name}`, `/v1/templates/{name}/startup` | The admin token |
| Tenant API (standalone only) | The tenant routes of [contracts/api/sandboxes.md](../contracts/api/sandboxes.md) | A tenant token |

An unknown sandbox action answers `501`, never `404`, so a caller never reads it as "the node does
not hold the sandbox". The owner API applies its credential check to the whole router. The request
body limit is 8 MiB.

### Templates on the node

A template name on a node is an alias for one identity (backend, root digest): registering other content under a held name is
refused (`409 lifecycle_conflict`), the same content is idempotent, because every sealed fingerprint covers the name and the
identity. A name is 1 to 128 bytes of `[A-Za-z0-9_.-]`. A registration checks that the backend is linked, the guest runtime is
the driver's, the root's role is `overlay_upper` or `whole_disk` (the disk of the node's own `vmm.cloud_hv.runtime`, to its firmware's
digest, its sectors and its shape, on the agent disk `vmm.tools_drive` names), the start's argv is
not empty and holds no empty argument, no live mount is declared, the size is above zero and a device-only VM specification
(1 vCPU, 1 MiB) passes. The manifest is read at registration only, from an absolute path within its size bound, and the
lowers from the files their digests name, in attach order. A registration saves the row, prepares the scratch bases, tells the
remote process the manifest, enters the catalog and republishes the holdings. A saved template that no longer passes its root
check is skipped at start with a warning. A template is forgotten only while no row that has not ended names it (otherwise
refused as capacity).

## The engine

The engine holds what every part of the node reaches for: the store, the VMM drivers, the guest
ready gate, the node's facts and identity, the launch ledger and the remote clients. Its in-memory
state, grouped:

| Group | Holds |
|---|---|
| Live sandboxes | VMM handles (each with a lock of its own, which a call of that VMM holds: the lock over all of them is for the lookup alone, so a VMM that is slow to answer holds up its own sandbox), live launches, per-sandbox locks, running creates and restores, the exit watch, the SDK daemon watches, own pauses waiting for a retry |
| Reconciliation | The recovery gate, start progress, keeper and sweep passes, unreserved launches, unaccounted VMMs, unrecorded kills |
| Publishing | Due publications and archives, the publication schedule and workers |
| Catalog | Templates, tools drives, realizations, flat memory images, filled memory parts, held manifests, startup checkpoints, condemnations |
| Network state | The native network runtime and admissions, the jail provider, owner leases, slots |
| Warm stock | The idle warm index, the warm ceiling, take counters |

Layering: subsystems (template, report, network, mounts, artifact) call only the engine's
primitives; the restore path sits above them; the entry points (create, checkpoint, roster, take)
sit above restore; recovery sits on top and only the start order calls it. Three primitives order
every change to a sandbox: the per-sandbox lock, the operation journal, and the start guards
([lifecycle/README.md](../lifecycle/README.md#rules-every-transition-keeps)).

## Background work

| Loop | Period | Work |
|---|---|---|
| Lifecycle sweep | `lifecycle.sweep_interval_secs` (10) | Disk guard, expiry, idle pause, unreserved launches, write probe and unrecorded kills, unaccounted VMMs, aged kept copies, expired refusals and cancellations, unclaimed checkpoints, orphan snapshots, unnamed layers, history retention, lock pruning |
| Own pauses (4) | What the sweep finds due | The pauses the node makes by itself, the longest due first ([lifecycle/pause-resume.md](../lifecycle/pause-resume.md#a-nodes-own-pause)) |
| WAL checkpointer | 5 s, and a writer's wake | [node/store.md](store.md#pragmas-and-durability) |
| Maintenance | `remote_block.maintenance_interval_secs` (15) | Export disk cuts, compact and publish chains |
| Settling | Event; maintenance interval as fallback | Settle what the node holds whole: disk and memory images, laid-out disks, filled memory parts ([node/memory/layers.md](memory/layers.md#settled-forms)) |
| Publications | On demand; 60 s idle | Start due publication turns in the remote process |
| Archives | On demand; 60 s idle | Send archive commits and abandonments (managed only) |
| Control-plane client | `node.heartbeat_interval_secs` (5) | Register until accepted; publish the state snapshot each cycle |
| Keeper | 1 s | Watch backings; end the VM of a backing that hung or ended |
| Distribution | Event | Pull pushed templates; lay out their startup checkpoints |
| Watch thread | Event | One epoll set: every VMM exit and every SDK daemon's agent connection |
| SDK daemon workers (4) | Event; what is due next | Watch, replace and open again the daemons that ended ([guest/linux-agent.md](../guest/linux-agent.md#the-sdk-daemon)) |
| Toolkit push | Event | Fetch pushed toolkit and tools images; evict old ones |
| Agent probe | `lifecycle.agent_probe_period_secs` (60) | [lifecycle/delete-expiry.md](../lifecycle/delete-expiry.md#an-agent-that-stops-answering) |
| Diagnostics drain | `diagnostics.drain_period_secs` (30) | Take what each recording guest kept; a non-answering guest costs a task until its bound, never a thread |
| Replicas | Event | [lifecycle/protection-and-host-loss.md](../lifecycle/protection-and-host-loss.md) |
| Warm refill | 1 s | Build what the node's own warm profiles miss, apart from the probe: a build takes as long as a create ([node/warm-stock.md](warm-stock.md)) |
| Warm probe | `warm.probe_period_secs` (30) | [node/warm-stock.md](warm-stock.md#probe) |
| Network policy maintenance | 1 s | Maintain the network policies and the native activations |
| Range discovery | 2 s | Ask the control plane which peers hold ranges |

Every loop is woken by events where an event exists; its timer is a fallback. **A loop outlives a turn that panics**: the turn is
logged and counted (`agentrun_background_panics_total{loop}`), and after a pause the loop begins its next one. A periodic per-guest
loop follows the density rules: below its watermark it exits at once and collects nothing; each pass
starts with the cheapest decisive check at a random start offset; its concurrent workers are
bounded. The sweep never ends a sandbox with a create or restore in flight, and never writes a
terminal state for a VM whose kill was ambiguous.

### The maintenance ledger

Compaction, disk export, a decode, a publication's cut and the jobs after them are work the node chose or work a caller waits
on, never work a guest's read waits on, so they take a byte ledger of their own and never a foreground permit. A job reserves
three kinds of bytes, released at different times: its **staging** (its own, gone when it ends), its **output** (held until
the replacement is installed) and its **input pins** (immutable objects, each counted once at its size however many jobs pin
it, released by the last holder). No count of jobs is kept: the requests and the configured workers that start jobs bound how
many run.

Room is read per job from the filesystem of the job's directory, never from a constant (a constant once refused a checkpoint
whose guest had written a few GiB on a node with room to spare): the ceiling is the filesystem's size times
`capacity.disk.evict_above`, and a job fits where used bytes plus `held` stay under it and the available bytes cover `held`,
`held` being what every running job holds, counted whole since it may not be written yet, plus the job's new bytes.

A **foreground** job (a seal, a publication's cut, what a start brings from an origin) waits for room until its deadline, and while one waits no background job
is admitted, so the room a running job gives back goes to the caller; with no job and no capture running it is answered at once, since
nothing could give room back. A **capture** (a pause) holds its bytes in the same ledger before it stops its guest, on every
filesystem it writes to or on none, and against `capacity.disk.refuse_above`: a capture frees a guest's memory and cannot
wait for a job to end ([node/disks/roots.md](disks/roots.md#the-pause-reservation)). A **background** job is admitted only where there is room now and no foreground job waits;
otherwise it is refused as capacity and its owner tries again, woken by a release. The encode of a publication holds what it is
about to write (the written bytes of the memory image and of the disk's deltas) and is admitted wherever the filesystem can hold
it beside what the others hold, also above both marks: only a publication lets the node drop its own copies. **What comes from an
origin** (a template's image, a file of its pool, the layers of a disk that a restore lays out here) has its room before its first
byte: the encoded objects that are not here yet as staging and at most what the layers decode to as output. A start waits for that
room, and a pull that no start waits for is refused at once; both refusals are retryable, so the start finds another node rather
than fill this one's disk. The ledger bounds bytes outstanding only: it
isolates no CPU, disk queue or network bandwidth, which is a qualification measurement, not a property of a counter.

## Health

- `/livez` answers `200` while the engine runs and makes progress. It answers `503` once the engine
stopped, or when one of four things that must move has stood for `node.progress_stall_secs` (300):
a step of the start, a step of the recovery, the oldest ask of a guest, or a pass of the backing
keeper. A wait on purpose (a store that refuses writes, a discovery that fails and is made again)
moves its mark at each try, so it is not a stall: a restart would only begin it again.

- `/readyz` answers `200` only in the serving phase. Both carry the phase, the fence reasons, the
counts of sandboxes not held, not answered and not finished
([restart-and-adoption.md](restart-and-adoption.md#sandboxes-that-wait)), the current step,
`traffic_degraded` and the age of the last sweep. `/livez` also names what stands and for how long;
the log says more. The sweep's age is reported and never judged.

- The systemd watchdog (`WatchdogSec=60`) is fed from the same verdict, each half of its period. When the verdict fails, the
feed stops, and systemd aborts and restarts the process. A process that has no watchdog is asked as well, and its log says when it
makes no progress and when it does again. One that has a watchdog and no socket to feed it at refuses to start.

- A stop sends `STOPPING=1`, ends accepting, and gives exchanges in flight `node.stop_drain_secs`
(10, range 1 to 300) before it ends them. It cancels every start under way, and each that would begin: none of them waits
out its guest. A create ends, and a resume or a rollback is left for the next process. It then writes its metrics to
`<run_dir>/metrics/exit.prom`, keeping the file it replaces as `exit.prom.last`.

## Admission fence

The admission fence closes for any of these reasons. Each reason has its own owner, and none clears
another.

| Reason | Set by | Cleared by |
|---|---|---|
| `drain` | `POST /v1/drain`, stored before the answer. Beside the fence bit the node reports the drain's progress: `open` with no drain, `draining` while a sandbox that is not warm stock lives, a placement offer is live or an admission is in flight, and `empty` once none is. It reads the ledger, then the live rows; only the operator's drain moves it, and an evacuation completes on `empty` | `DELETE /v1/drain` |
| `unreserved` | Recovery that cannot rebuild a reservation | The sweep, once rebuilt |
| `recovering` | Inventory start | The serving phase |
| `unaccounted` | Live VMMs that no row accounts for | The sweep, once they are gone |
| `store_degraded` | The sweep's write probe failing | The next write probe that lands |
| `tag_conflict` | Registration finding the node ID bound to another tag | A later accepted registration |

A closed fence refuses new admissions and keeps adopted sandboxes serving. The fact stream carries a
closed fence as one bit and the operator drain's progress (`open`, `draining`, `empty`). A disk above
`capacity.disk.refuse_above` (0.95) is not a fence reason: it refuses admissions that add bytes.

## Node identity

| Value | Source | Lifetime | Use |
|---|---|---|---|
| Node ID | `node.node_id` | Operator-set | Stable node name |
| Instance | Derived from the host boot, or `node.instance_uid` | One host boot | Fences creates, takes, restores and cancels for another incarnation; scopes facts |
| Process epoch | Minted at each start | One process | Scopes kernel identifiers the node allocates |
| Node tag | Drawn at the first start for the node ID | As long as the node ID | The last part of every sandbox ID the node mints |
| Owner lease key | `<system_dir>/owner.key`, 32 random bytes, mode 0600 | Until removed | HMAC-SHA256 owner claims that each VMM keeps, verified at adoption |
| Roster sequence | [contracts/identity.md](../contracts/identity.md#identity-table) | Never moves backwards | Ordering of roster entries |

Before the control plane accepts a registration, a tag that the control plane finds bound to another
node is drawn again. After acceptance, the node never draws another tag.

## Credentials

| Credential | Key | Authorizes |
|---|---|---|
| Admin token | `auth.admin_token_file` | Node administration; never a sandbox operation |
| Node-control token | `auth.control_token_file` | The owner API, the fact and placement listener |
| Tenant tokens | `[[auth.tenants]]` (standalone only) | One tenant's sandboxes on the tenant API |
| Node token | `node.node_token_file` (managed only) | The node's calls to the API servers |

Every credential file must not be a symlink and must give no access to its group or to others.
Tenant tokens are compared in constant time. A standalone node signs data-plane tickets with
`auth.ticket_seed_file` under `auth.ticket_kid` and refuses to start unless `auth.ticket_keys`
lists the public half of that seed. A managed node signs no ticket and mints no artifact ID.

## Control-plane link

A managed node's one call about its own state is `POST /internal/v1/nodes/register`, which carries
its identity, addresses, tag, capacity catalog and capabilities, and nothing that changes per beat.
Its other calls read: the peers that hold ranges (every 2 s), and the network policy catalog and
contents. Each cycle the node publishes its state snapshot on the fact streams that consumers
dialed ([contracts/fact-plane.md](../contracts/fact-plane.md)). The cycle writes nothing to the
store. A transport failure never drops a registered node back to registering; only a typed
`node_registration_required` answer does, which the API server gives a node whose registration the
store lost ([control-plane/facts.md](../control-plane/facts.md#incarnation-fencing)). The same client is the archive authority: archive commit,
handoff commit, abandon, archive failure reports, handoff rounds, replica
commits and releases.

**The catalog of network policies** is taken page by page, and each answer is checked as a whole first. One that is refused changes nothing, and the node asks again:
it is of another tenant, it names a version twice with two states, or a version it names has another content digest than the node holds. The state of a version only
rises, from active over retired to revoked, whatever epoch or revision the answer has: a store that was loaded from an older copy undoes no revocation that a node
knows. The cursor moves only with the answer to the request that was sent from it, so a late page adds states and nothing else.

## Invariants

1. One connection writes each node-store database, under one lock; the summaries admission decides
on change only after the commit that changes their rows.

2. A mutation journals its intent with the state it describes, in one transaction, before its side
effect.

3. A start writes nothing durable before it is planned and admitted.

4. Only evidence that a sandbox gives about itself quarantines it.

5. Inventory ends before any route but health is served: until then the launch ledger under-counts
and the address pool could hand out a recovering sandbox's address.

6. Sequence values never move backwards for one incarnation.

7. A managed node never signs a ticket and never mints an artifact ID.

## Metrics

The control process serves its own `/metrics` on the control listener. It never forwards or merges
another process's metrics. Each lane reports its bound, the calls that run and the calls that wait for room, and how
long each call waited; a start's own time begins at the receipt of its request, and what it waited for until its first line
ran are its first stages. A start that took as long as `node.slow_start_ms` (1,000), or failed on its way, is told in one line
with every stage. The families are in
[operations/metrics.md](../operations/metrics.md#control-process).
