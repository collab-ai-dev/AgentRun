# Admission and capacity

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The node as the final authority on its capacity: what it sells, the capacity ledger and how every start, step, offer and hold passes it, host memory admission, the restore gate, planning a start, host pressure, the placement actor, typed refusals, invariants, failures and settings |
| Owner area | node |
| Depends on | [node/store.md](store.md), [contracts/placement.md](../contracts/placement.md), [control-plane/facts.md](../control-plane/facts.md), [node/control-process.md](control-process.md#admission-fence) |

## Purpose

The node is the final authority on its own capacity. It derives what it sells from its host, keeps **one
capacity ledger** for every path that starts a guest, and refuses what does not fit with a closed, typed
refusal. On a managed node the only create entry is the placement channel; the node publishes its inventory and
state to every consumer that dials it ([control-plane/facts.md](../control-plane/facts.md)).

## What a node sells

Derived once at start:
text

```
schedulable memory = physical - memory.reserved_mib - sum of component memory requests
sellable memory    = schedulable memory x memory.overcommit             (8.0, at most 16)
sellable vCPUs     = (logical CPUs - cpu.reserved - component CPU requests) x cpu.overcommit   (20.0, at most 32)
sellable disk      = (guest volume x disk.refuse_above - host reserve - node reserve) x disk.overcommit   (2.0, at most 16)

```

`memory.reserved_mib` also holds what the kernel keeps for the node's stocks and no sandbox is charged for: at about 116 KB a
network slot, a full stock of 2,048 and the 2,048 of the pooled VMM processes take some 460 MiB. A node with larger stocks
reserves more. The slot of a running sandbox is in its overhead.

The **guest volume** is the sum of the filesystems of the data directories (`node.data_dirs`), where guests' disks,
uppers and paused checkpoints live. `capacity.disk.volumes` names each mounted disk's role: `internal` (OS and node data,
sold nothing), `sellable` (all below `refuse_above` less the node reserve), `mixed` (the same less its own `reserve_mib`).
A data directory's volume must be `sellable` or `mixed`; with no volume named the first data directory's filesystem is
`mixed` and keeps a tenth for the host. **The guest volume is sold as one.** The node refuses to start with two data
directories on one filesystem, or with a volume that would hold guests and holds no data directory. A node
with real guests also refuses to start where it cannot read the host's memory or a data directory's
filesystem: it would sell what nobody measured. A checkpoint's
directory is in the shard of its VM, and a base it keeps from another disk is a copy
([node/disks/roots.md](disks/roots.md#data-directories)). The node reserve (`disk.node_reserve_mib`; 0 keeps a twentieth, at most
16 GiB) is for what the node can neither fetch again nor evict: its stores and logs, run state, tools images, local
startup checkpoints and publication staging. What it keeps for speed or can pull again is not kept out: the disk guard
takes it back before any write is refused.

| Resource | Unit | Quantum | Accounting | Ceiling |
|---|---|---|---|---|
| `sandbox` | count | 1 | request | `node.max_sandboxes` (4,096) |
| `vcpu` | millicores | 1000 | limit | Sellable vCPUs |
| `memory` | bytes | 1 MiB | limit | Sellable memory |
| `disk` | bytes | 1 MiB | limit | Sellable disk |
| `native_network_slots` | count | 1 | request | `admission.max_network_slots`; 0 without native networking; stocked slots take none |

Both the node and the control plane build these descriptors from one function of the shared scheduling-types crate,
at profile revision 2, and compare catalogs by fingerprint. Address families and backends are capabilities, not
resources.

**One function charges a running sandbox**: its vCPUs and memory, its disk (the template's writable disk, which every
checkpoint keeps; a request may state more, never less), and an overhead (`capacity.overhead`: `memory_base_mib` 48, `memory_per_guest_gib_mib` 16,
`memory_per_vcpu_mib` 4, `memory_remote_mib` 15 for the remote process's share of one guest, `cpu_millicores` 0; design goals, not measured; on a PVM host `pvm_shadow_charge_per_guest_gib_mib` more for each GiB, [vmm/pvm.md](../vmm/pvm.md#memory)),
multiplied by the overcommit factor
because it is resident whatever the guest touches. A paused sandbox is charged its disk alone. Scratch disks are
charged beside the root, each rounded up to whole GiB: the API server asks placement for the root and the scratch disks
of the request together, and the node charges its row the same, by one function of the domain crate. A paused row keeps
the room of its scratch disks, since a resume lays them again. A row says both sizes when it moves (`resources.disk_mib`
is the root's, `resources.scratch_mib` what stands beside it). The kernel holds each VMM to the guest's
memory, the resident overhead and `capacity.memory.vmm_page_cache_mib` through `memory.max` on its cgroup leaf; the
page cache allowance is not charged.

**A worked example** (derived from the defaults): a 2 GiB, 2 vCPU guest has an overhead of 48 + 2 × 16 + 2 × 4 + 15 =
103 MiB, so at factor 8 it is charged 2,048 + 8 × 103 = 2,872 MiB of sellable memory; its leaf holds it to 2,048 + 88 +
128 = 2,264 MiB. **The factors are measured** (M-43): on a 503 GiB, 240-CPU host, 478 restored guests of that shape idled,
ran three rounds of a tool call and idled again with no kill and no VMM at its limit (an idle restored guest holds about
10 MB of the host, a working one about 358 MB); at a CPU factor of 4 the 479th was refused for CPU, so the factor became
20. That host sells 4,780 vCPUs and about 4,000 GiB, and memory binds first, at about 1,426 such guests. Latency under
CPU contention at 20, and a burst of every guest at once, are not measured. **A memory factor above 1 requires the
balloon's free page reporting**: the node refuses to start otherwise, as only reporting gives freed guest memory back.

## The capacity ledger

The node store keeps one in-memory ledger beside its writers, under a lock of its own. **The lock order is the writer,
then the ledger, and code that holds the ledger runs no statement.**

| Field | Meaning |
|---|---|
| `capacity` | The sum of every live row's charge, total and per tenant; rebuilt from the rows at open |
| `offers` | Room promised to live ready offers and inbound holds, by operation; a node holds at most one live offer for an operation ([contracts/placement.md](../contracts/placement.md#messages)); never written to disk |
| `admitting` | The room of admissions decided and not committed yet; counted against every decision until the commit settles it |
| `accepted` | The room of creates a scheduler was told `creating` for and whose row is not committed yet, by operation, with the tenant's part; stated as committed room and never written to disk |
| `exiting` | For each VMM a kill or pause ended that is still exiting, what its row gave up: kept charged until the release after the exit |
| `left` | For each sandbox that ended with disk versions on their way to the origin, the disk that their files take: kept charged until the last of them is safe or given up ([Disk versions](disks/versions.md)). The sweep sets it, at most one interval after the end |

| Row state | Charged |
|---|---|
| Ended | Nothing |
| Paused (local), archiving | Its disk |
| Every other, idle warm stock included | Guest, overhead, disk, network slot |

**Every start that writes a row** passes one function, in the transaction that writes it:

1. A row with the same sandbox ID is a replay: return it.

2. The start's admission gate refuses a cancelled attempt, one past its `not_after`, a cancelled fork child, and an
archived restore that a fence or discard refused or whose lease passed.

3. Under the ledger: refuse while the admission fence is closed; refuse as capacity while a filesystem of node data is
full; check that committed plus everything promised plus this start fits the ceiling, and take the start's demand
as room in flight.

4. Write the row and its roster stamp; commit once.

5. Under the ledger, the room in flight becomes the row's charge; a start that fails before its commit gives it back.

A **placed create** has its room before its start: the node holds it as `accepted` before it answers `creating`, checked
against the ceiling as in step 3 with the host's memory and the filesystems, and the start turns that room into room in
flight without a check. A create that **redeems a ready offer** gets it from the offer, under one hold of the ledger, so
no other decision takes the room in between. A start charged more than the room held for it is checked for the rest; one
charged less gives the rest back. A restore that a migration
brought uses the target's **inbound hold**: at step 3 the store frees the hold's room and checks the start under the
same hold of the ledger, so no other decision spends the room between the two. A **step that charges more** (a resume,
a grow) is admitted again for what it adds; one that charges the same or less is not. What a step gives up while a VMM
of the row is still exiting stays charged until the VMM exited: placement offers nothing the launch would refuse.

A resize: a grow is refused while the node drains or at pressure above normal, reserves added memory from the host's
measured memory, and is charged before the host's bounds rise; a shrink lowers the host's bounds first and the charge
after, keeping what the guest cannot give back ([lifecycle/resize.md](../lifecycle/resize.md)).

### Host memory admission

Every start that brings a guest's memory onto the host is also admitted against the host as measured:

1. A best-effort start is refused while the host is at high pressure.

2. The start reserves `min(capacity.memory.start_reserve_mib, guest memory)` (256 MiB) of the last reading's available
memory above `capacity.memory.min_available_mib` (1,024), with one compare-and-swap; no room is retryable capacity.

3. The reservation is held until the guest is ready, then until the reading after next; a start that fails gives it back
at once; a guest that ends first gives it back when its VMM is reaped.

A placed create reserves before the node answers it. An offer is checked against the last reading less what the live
offers and the reservations take, and reserves nothing; the create that redeems it reserves without being refused. A
sampler thread
reads `/proc/meminfo` once a second, and with it the memory stall, the `avg10` of the `some` line of
`/proc/pressure/memory`: guests' images fill the page cache, so a node reclaims long before its available memory runs
out. A kernel that tells no stall is judged by the used share alone, with one warning at the start; a read that fails
keeps the last value.

### The restore gate

A restore the control plane sends takes a place in the gate for its whole run. A node that holds
`node.max_concurrent_restores` (1,024) restores, running or waiting for a place of the starts lane, answers the next one
as retryable capacity before it writes a record, and the API server places the attempt elsewhere: such a restore takes
no lock. A restore the gate admitted then waits for a place of the starts lane, holding no thread, and keeps both places
until it ends, even where its caller stops waiting. A fork child waits for a place in the gate (its coordinator named this
node), then for a place of the lane; while a child waits the gate refuses a restore, so restores that can go elsewhere
never starve children placed here. A resume, a rollback and a fork source are not counted by the gate: no other node can
run them; they run in the starts lane. A take that waits for its guest (frozen stock, or an application restart) takes a
place in the gate without waiting (`capacity_unavailable` past it), then a place of the starts lane. A take of running
stock that waits for no guest runs in the mutations lane ([node/control-process.md](control-process.md#threads-and-bounds)).
Evidence (sandbox-lab): historical measurement M-290: with one start bound, 1,000 restores answered at a median of
74-79 ms against 90-130 ms, with at most 373-383 threads against 460-599.

## Planning a start

The control process plans a start in two stages before it creates anything:

1. **Resolve** reads what the node holds and pins the start to immutable content: the template version and its layers,
a checkpoint's chains and closure, the realizations and devices present.

2. **Plan** is a pure function of the resolution and the node's facts. It returns **ranked candidates and named
rejections** over the root mode ([node/disks/README.md](disks/README.md#root-modes-of-a-start)), the memory backing
([node/memory/README.md](memory/README.md)), the backend and the network.

Admission offers the [launch ledger](#the-launch-ledger) **the top-ranked candidate only**, with the capacity ledger and the host:
it never falls through to a second candidate. A local root ranks before a remote one. A plan input that has gone since planning
(a decoded image, the remote disk plane) is a retryable node fault, never a fall-through to the served plan (a flat memory
image is leased as it is planned, and one that is gone by then is planned again); a candidate whose
bindings drifted gives no feasible plan; recovery's rebuild also admits one re-planned candidate. A rejection names its reason
(a mode not qualified for a restore, a backend not qualified, no device room). A start with no plan is refused `infeasible`
("no launch plan for this request", with every rejection summarized) and carries a subject only in one case: every device and
paged memory rejection names a backend not allowed or a memory device or remote memory not qualified, and a local memory
rejection exists; the subject is then `memory_backend`, the request's backends without `pager`, sorted and joined by `,`. Every
other plan refusal names no subject, so the scheduler remembers the workload. A served plan reserves the node's shared device shape independently
of the guest's vCPUs, so admission needs no sharing lookup.

**Not built**: the planner does not choose the form of a restore's root and memory, and the ledger counts no ublk device or
queue yet. The form is chosen where the restore's closure is fetched and laid out. A start that would open a backing while the
remote process has withdrawn them (it is down or hung, or the host has no device room) is refused before anything is made,
as a retryable node fault.

### The launch ledger

Beside the capacity ledger, which sells the five resources a tenant buys, the control process keeps a **launch ledger** of
the host objects a start consumes. It is in memory only, owned by one task, and holds the node's facts for this incarnation,
with no setter: a plan admitted under them cannot drift. An admission computes its whole result before it writes anything,
so a refused admission leaves the ledger unchanged.

| Dimension | Limit (one sandbox's share × `capacity.max_sandboxes`) |
|---|---|
| VMM processes | 1 each |
| Native network slots | `max_network_slots` |
| Mount sessions | the mounts a sandbox may hold |
| Realization pins (flat images pinned against eviction) | 2 each |
| Control sockets (VMM API and guest control) | the backend profile's sockets per VM |
| File descriptors held for the execution's life | the backend profile's descriptors per VM |
| ublk devices | 1 each where disks are served, plus 1 each where memory devices are served |
| ublk queues | the disk device's queues each, plus the memory device's queues each |
| ublk outstanding I/O | ublk queues × the profile's queue depth |
| Block worker shards, merged index bytes | 1 each, and the profile's largest merged index, where disks are served |
| Memory backings, `userfaultfd` registrations, page-fault permits | 1, 1 and the profile's fault permits each, where memory is paged |
| Complete object pins | 1 each where disks are served or memory is paged |
| Peer session permits | the profile's permits each, where the peer transport is on |

A plane that is off has limit 0, so a plan that needs it is refused. `admit` takes the one candidate it is given: a candidate
whose bindings do not match the node's facts is refused, one whose resource vector fits the limits less what is committed is
recorded, and otherwise it refuses `capacity_unavailable` with the detail `LEDGER_EXHAUSTED: <shortfall>`.
Release subtracts the plan's vector. **After a restart** the ledger starts empty; inventory re-plans every surviving row
against this incarnation's facts and admits it before any route but health is served. A row that cannot be planned is fenced
`unreserved`, and the sweep re-plans it until it succeeds ([node/restart-and-adoption.md](restart-and-adoption.md)). Plans
are never journaled: a plan re-derived from a row is checked against the facts of the incarnation that will run it.

## Host pressure

Host pressure is a measurement, the worse of two readings, on four levels:

| Reading | Elevated | High | Critical |
|---|---|---|---|
| Host memory | Used at 0.85, or `some avg10` stall at 10 % | Used at 0.95 | Available below `min_available_mib` |
| Disk | Above `evict_above` (0.85) | Above `high_above` (0.90) after eviction | Above `refuse_above` (0.95) after eviction |

| Level | The node's answer |
|---|---|
| Elevated | Builds no warm stock |
| High | Also refuses best-effort starts; ends idle warm stock instead of probing it; at disk high pressure the disk guard frees what paused sandboxes hold |
| Critical | Refuses every admission that adds |

A level rises with the first reading above its threshold and falls only once the reading is 0.02 of the host or
filesystem below the thresholds it leaves (and the stall below half its threshold). Freeing paused bytes is taken only
on the level a reading enters, never on a level held, because it deletes what a tenant holds. The node reports host
memory in steps of one sixty-fourth, moving a step only a whole step from the middle, so a host at a boundary does not
advance the capacity revision on every sample. **A full capacity ledger is no pressure of the host.** It refuses each start by
itself and names the resource that is short, so a start that needs no network slot is admitted where the slots are used
up, a kill makes room for the next create at once, and idle warm stock stays, since a take of it needs no room. The level
in the node's report is critical, though, while the ledger's sandboxes, vCPU, memory or disk are used up, read as
the report is built. **A scheduler ranks a pressed node behind others and never excludes it.**

## The placement actor

One actor owns the wait tickets and the ready offers, under one lock. **It never computes a committed total**: it reserves
an offer's room in the ledger, which decides. The node wakes the actor at each change of what the rows charge, what
accepted creates and offers hold, the drain, the pressure, the warm stock and the attached channels, and every 100 ms for
what ends by time. After every turn it checks that what the node holds and offers fits allocatable; a failed check stops
the actor: the node reports itself as draining at once, takes no more placements and says so in its log.

A **create of a scheduler** is judged before it is answered, in order: protocol version; node ID and incarnation; the
operation, where the node knows it (below); `not_after`; scheduling domain (`sender_mismatch`); the workload's size and the
shape (one sandbox slot, integral non-zero vCPU, memory and disk); the constraints, by the same function the scheduler
filters by (`node_infeasible` with a subject and the holdings revision); the size of the empty node (`static_infeasible`);
the drain; the meanings of the resources (`catalog_incompatible`); the network policies its workload names, as far as the
node holds them; a place among `placement_workers + worker_queue_capacity` creates (`node_busy`, retry after
1 s); and last the room with the host's memory (`capacity_unavailable`), or the offer it redeems. **Only then the node
answers `creating`, with the capacity revision of the first report that holds the create.** Nothing before the last check
holds anything, so a caller that goes away leaves nothing behind; after it, a task of the node's own runs the create, which
no caller ends. A placement worker takes the create, waits for a place of the starts lane and runs it to its end. The
create's budget counts from its receipt, so it also pays for its wait. One turn of the actor issues at most
`min(node.placement_workers, 16)` ready offers and is followed by another while more would fit. Evidence (sandbox-lab):
historical measurement M-287: a placed burst of 1,000 creates had its last guest ready at 127-186 ms with 240 workers
against 631-714 ms with 16.

**What the node knows of an operation** is in memory: the creates it runs, the ends of the last 15 minutes and an index of
the live rows by operation, filled at open. A later delivery must ask the same as the first (resources, their meanings,
constraints and workload), else it is refused `duplicate_conflict`; one of a lower generation is `stale_generation`. A
ready create is answered from its row, so its answer ends with its sandbox; another end is kept 15 minutes. Only a query
searches the store for a row the index does not hold.

A start of a template the node does not hold goes first to the **prepare
stage**, which pulls the template's manifests (one flight per template, 8 pulls per origin, a busy answer about the origin
past that) and lays out a restore's closure beside it, as tasks that hold no worker. The same holds for a start that names a
network policy the node does not hold: its answer is `creating`, and its own task reads the policy of the cell within the
create's budget, before it takes a worker. So a cell that answers slowly costs the starts that need it their time and no other
start anything. A read the cell did not answer refuses the create `node_fault` with the subject `network_policy`, which counts
against the node for that tenant alone; a policy the cell does not keep fails it as `node_infeasible`.

A **wait ticket** reserves nothing and is judged as a create is, by what the node is. The ticket of an operation the node
already holds is answered with it (`ticket_committed`). Tickets queue by scheduling class (the resource digest), ordered by
(arrival, operation). In each turn the actor first offers idle warm stock to the earliest ticket that names its key: stock takes no room,
so its ticket waits behind no other. It then promotes the earliest head of a class that fits,
reserves the room in the ledger (what the create will be charged: guest, overhead, disk, and the network slot when the
ticket's resources ask for one) while the host's memory and disks would take the start, and sends the ticket's scheduler a
**ready offer** with a fence and a TTL of 2 s ± 200 ms on the node's monotonic clock; the jitter follows from the operation.
A ticket with a live offer waits no longer: it counts among the live
offers and not against the places of its scheduler and its tenant. **An offer that lapses ends its ticket** (`ticket_expired`): its scheduler may queue the operation again. A scheduler with no
channel is offered nothing: its live offers go back when its channel ends, and its tickets when none came back within an
offer's TTL. A rising drain fence evicts every ticket and offer; tickets expire at `min(not_after, now + 30 s)`. [contracts/placement.md](../contracts/placement.md) holds the messages.

### Typed refusals

A refusal travels as a reply, never as a transport status, so a scheduler can tell a refusal from an unknown outcome.

| Code | Legal phases | Scheduler memory |
|---|---|---|
| `capacity_unavailable` | Direct create | The shape, until the node's capacity revision advances |
| `node_busy` (with retry after) | All | A busy answer in the node's fault score, or the named origin's, template's or artifact's |
| `node_fault` | Direct create, offer | A fault in the same scores |
| `warm_ceiling` | Direct create, offer | None |
| `node_draining` | All | None |
| `static_infeasible` | Direct create, ticket | The shape, for the inventory |
| `catalog_incompatible` | All | The shape, for the inventory |
| `node_infeasible` | All | The named subject, or the workload |
| `snapshot_not_ready`, `create_cancelled` | Direct create, offer | None |
| `request_deadline_exceeded` | All | None |
| `sender_mismatch`, `stale_generation`, `duplicate_conflict`, `invalid_request`, `node_incarnation_mismatch` | All | None |
| `offer_invalid_or_expired` | Offer | None |
| `disk_version_not_found` | All | None: it ends the create, no other node is tried, and nothing is held against the node |

The phases are `direct_create` (a `TryCreate`), `ticket_admission` (a wait ticket) and `create_with_offer`; a code illegal in its phase is replaced by
`invalid_request`, which fails the create, and the refusal's detail names the code it replaced. A create with an offer that
the node refuses for room answers `node_fault`: the offer promised that room (invariant 3), so the refusal is a fault of
the node, not of the request. A scheduler reads a create's later settlement, and the answer to a query about it, in the
phase the create was sent in.

One function classes every error before admission (verdict, fault, busy, capacity, request at fault, cancelled, expired,
warm ceiling, snapshot not ready); an origin error names the one origin the node reads. A create refused before it was
accepted keeps no record: a later delivery is judged again. One accepted and refused then is kept 15 minutes, so a replay
sees the same answer, except for want of room, a place or warm stock. A scheduler keeps shape and
subject memory at most 60 s.

## Invariants

1. Every start, offer and hold passes one ledger, so a second ledger cannot start empty after a restart while the node is full.

2. The placement actor never computes a committed total.

3. A ready offer holds its room until it is redeemed, declined or expired: a valid offer is never refused for the room it protects.

4. A definitive refusal travels as a reply.

5. Host pressure ranks a node and never fences it.

6. No offer is reserved for a scheduler with no channel.

7. A create answered `creating` holds its room: it is refused for want of room only where its start is charged more than
its request said.

8. A start's host memory reservation lapses only after a reading taken after its guest ran, or after its VMM is reaped.

## Failures

| Failure | Behavior |
|---|---|
| The capacity check fails | The actor stops; the node reports itself as draining, serves running sandboxes and is a candidate for nothing |
| Worker queue full | `node_busy` with a retry, no record |
| A template's pull refused, or every pull of its origin taken | The create is refused with the pull's answer about the origin; every create that waited hears the same |
| Remote process down | A start that needs a backing is a fault; the inventory states the withdrawn backends |
| A worker panics before admission; after admission | `node_fault`; the create fails as `ambiguous` |
| Daemon restart | Offers, tickets and accepted creates with no row disappear; a query finds a create by its durable row, and answers that it has none otherwise |
| A scheduler goes away | Its creates run to their end and are kept for its query; its offers go back at once |
| Host memory below the floor, or reserved by earlier starts | Creates, restores, warm builds and offers refused as retryable capacity |
| Restore gate full | Retryable capacity, no record |
| The starts lane full | The start waits: a placed create on its worker, any other on the async side holding no thread; nothing is refused |
| A placement channel's frames queue full | The node ends the channel; the scheduler reattaches and asks for each create it has no end of; the node answers from its row or its record ([contracts/placement.md](../contracts/placement.md#the-channel)) |
| The ledger has no room | Retryable capacity; the refusal's detail names the resource that is short (sandboxes, vCPU, memory or disk), what was asked and what is left |

## Settings

| Key | Default |
|---|---|
| `node.max_concurrent_restores` | 1,024 |
| `node.max_sandboxes` | 4,096 |
| `node.placement_workers` | 0: as many as the starts lane, one for each CPU, from 32 to 256 |
| `node.lanes.starts` | 0: one for each CPU, from 32 to 256 ([node/control-process.md](control-process.md#threads-and-bounds)) |
| `node.lanes.reads`, `ends`, `mutations`, `captures`, `background` | 16, 32, 64, 64, 8 |
| `node.placement.worker_queue_capacity`, `event_capacity` | 256, 1,024 |
| `node.placement.tickets`, `tickets_per_scheduler`, `tickets_per_tenant` | 256, 128, 64 |
| `node.placement.live_offers`, `scheduling_classes` | 256, 256 |
| `capacity.cpu.overcommit`, `reserved` | 20.0, 1 |
| `capacity.memory.overcommit`, `reserved_mib`, `min_available_mib`, `start_reserve_mib` | 8.0, 2,048, 1,024, 256 |
| `capacity.memory.elevated_used_ratio`, `elevated_stall_percent`, `high_used_ratio` | 0.85, 10, 0.95 |
| `capacity.disk.overcommit`, `evict_above`, `evict_to`, `high_above`, `refuse_above`, `node_reserve_mib` | 2.0, 0.85, 0.75, 0.90, 0.95, 0 |
| `capacity.components.*` | Memory 256, 4,096, 256 MiB; CPU 1,000, 2,000, 1,000 millicores (control, remote, network). A node with a live mount provider keeps `mounts.server_memory_mib` too ([node/mounts.md](mounts.md#settings)) |

`worker_queue_capacity` must be at least `placement_workers`. `event_capacity` is also a term of the frames a channel
holds unread. One actor turn issues at most 16 offers (a constant). The control process's memory request is 256 MiB,
while after a burst at 256 starts it held 351 to 511 MiB (M-288): whether the request grows is open
([decisions/open-questions.md](../decisions/open-questions.md#control-process-memory-at-cpu-sized-lanes)).

The offer TTL (2 s), its jitter (200 ms), the ticket TTL (30 s) and the commit replay TTL (15 minutes) are constants.
The start reservation, the stall threshold and the high watermarks are design goals, not measured.
