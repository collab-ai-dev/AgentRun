# Scheduling

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | How a cell places creates: kinds of node, where placement runs, the placement channel, the create flow, the engine's turn and round, fairness, admission grants, candidate analysis, the sample, ranking, refusal memory, fault scores and trials, acquisition pressure, Direct and Queued paths, attempts and retries, approximate quota, what each replica keeps, invariants, failures and settings |
| Owner area | control-plane |
| Depends on | [node/admission-and-capacity.md](../node/admission-and-capacity.md), [contracts/placement.md](../contracts/placement.md), [control-plane/facts.md](facts.md), [lifecycle/create.md](../lifecycle/create.md) |

## Two levels

Placement has two levels. **Each API server replica decides, by a fairness policy, which queued create may compete next and where to send it;
the node decides whether it fits** ([node/admission-and-capacity.md](../node/admission-and-capacity.md)). Replicas share no placement state, no lock
and no store row: each reads the same facts from every admitted node and keeps its own in-flight work. Two replicas can disagree for a moment about a
tenant's share; that skew is accepted, because every node still refuses what its own ledger cannot hold.

## Kinds of node

Each node lists one kind as a capability, `virt.hardware` or `virt.pvm`, from its host probe. A tenant policy's `virt` is `any`, `hardware` or `pvm`;
other than `any`, every placement of the tenant's sandboxes (create, take of stock, stock build, archived resume, fork, migration, template prepare) requires it. A
checkpoint's restore format names its kind, and only nodes of that kind read it. A create, a restore and a fork's child also carry the requirement to
the node, which refuses one it does not meet before it writes anything.

| Case | Answer |
|---|---|
| A restore of memory of the other kind, or a fork of a parent on the other kind | `unsupported_combination`, naming both kinds |
| A migration of a sandbox on a node of the other kind | The migration fails `unmovable` |
| The view holds no node of the kind | `unsupported_combination` |
| Nodes of the kind exist and none is live and placeable | `capacity_unavailable`, retryable |

A pause to the disk alone resumes by a boot, which reads no VMM state, so it runs on any node of the tenant's kind.

## Where placement runs

Every replica runs one placement engine with its fairness and one scheduler worker for its domain. Once a second the supervisor reads the admitted nodes
from the view, hands that exact `(node_id, incarnation)` set to the engine as membership, detaches a node that left or changed its address, dials a
placement channel to each admitted node not attached whose pause has passed ([facts.md](facts.md#who-dials-whom); with a rising stream epoch and the node's control
token), and sets readiness (one admitted node with a fresh report). The channel and its frames are [contracts/placement.md](../contracts/placement.md). **A node is live for three promised beats after
its channel last delivered a frame of any kind**, whatever the engine has applied.

## Create flow

1. Ask for a take of idle warm stock first ([control-plane/templates.md](templates.md#the-take-first-create-path)); a take spends no admission grant and
needs no round.

2. Prepare the operation: tenant policy, normalized resources (one `sandbox`, the guest's `vcpu` and `memory`, its `disk`, and for native egress one
`native_network_slots`), meanings, constraints, the encoded workload, the warm key and the caller's budget. The disk is the template's virtual size, a
checkpoint's recorded `disk_mib`, or `api_server.default_disk_mib` for a node-configured template.

3. Store it `queued` with `arrival` set to the receipt time, or refuse past the tenant's `max_queued_operations` (`429`), or for a tenant the fairness named
at its running limit (`429 quota_exceeded`).

4. Wake the engine: the turn it wakes runs a round; creates arriving during a round wait for the next, which takes them all; a round runs at least every
`round_interval_ms` (100).

5. The round asks the fairness for admission grants, ranks candidates, and starts one dispatch task per grant.

6. A node answers `ready`, `creating`, a refusal or a failure; a `creating` create is settled by the node's `CreateSettled` push to the replica that sent it.

7. Answer the ready sandbox, or a reason that [contracts/errors.md](../contracts/errors.md#node-refusals-in-placement) maps to a public code. A caller that
leaves cancels the operation.

`agentrun_placement_step_seconds{step}` times `queued` (queue to admission), `sent` (admission to send, including an offer wait) and `accepted` (send to the
node's `creating` or `ready`); none includes the node's start.

## The turn

**Nobody waits for a round.** One task owns the engine, its operations and its fairness, and no lock is around them. A caller goes through the **door**: it is let in or refused
against the loads the engine last told and what came in since, under a lock held for one insert, and waits there for its outcome. Handlers read the node list the last round published.

The channel's reader, one a node, checks each report and folds it into the node's one **slot**, which holds the newest whole state; it stamps the node as heard without any lock, so a round of any
length loses no node that spoke meanwhile. A **fact applier** moves the slots into the node view, which it shares with the engine under a lock taken for one node at a time: an idle replica applies a state at
once; a busy one rests after each batch of 128 for as long as the batch took, at most 10 ms. Per slot it puts the facts into the view and puts warm stock on the take board. The next round ends the in-flight claims the report reached: after the view
holds the report, so a reader counts a create twice for a moment and never misses one. A create its node settled goes to the engine at once and waits for no state.

The engine runs one turn at a time, a plain function that waits for nothing: apply answers and dispatch results (bounded), take what came in at the door, then,
where a tick or an arrival woke it, one admission round. Answers come first so a replica learns what its own earlier work did before it admits. A round waits
while too many results wait for the engine (only the engine drains them, so no node can hold the gate closed). Readiness closes when the engine has not turned
for 50 round intervals. It closes as well when the engine, the supervisor or the applier ended, by a panic or not: the replica's process then stops, because none of them can start again in place.
Bounds per turn: 8,192 answers and dispatch results; a round waits while more than
8,192 results wait for the engine; the fairness pass examines at most 4,096 newly queued operations
(`queue_load_limit`).

**A node that reads slowly costs tickets, and no channel.** Two queues lie before each channel, of 1,024 places each: the tickets, and before them the cancels of tickets and the declines of offers, which give room back. A frame is
made and numbered as it leaves, so one that finds no place leaves no gap. A replica has at most 128 tickets out at one node, as many as a node queues for it at the default. A ticket past either bound is not sent:
the create waits at its other nodes, or returns to the queue. A lost decline costs the node the rest of the offer's time.

**An operation's states.** `queued`, `admitted`, `dispatching`, `waiting_node`, `offered`, `committing`, `indeterminate`,
`ready`, `released`, `cancelled`, `failed`. The legal moves, which every compare-and-set checks:

| From | To |
|---|---|
| `queued` | `admitted` |
| `admitted` | `dispatching`, `queued` |
| `dispatching` | `waiting_node`, `committing`, `queued` |
| `waiting_node` | `offered`, `queued` |
| `offered` | `committing`, `waiting_node`, `queued` |
| `committing` | `dispatching`, `indeterminate`, `ready`, `queued`, `failed` |
| `indeterminate` | `committing` (the node turns out to have admitted an attempt whose answer was lost), `ready`, `queued`, `failed` |
| `ready` | `released` |
| any state not terminal | `cancelled`, `failed` |

`ready` is settled for the caller but **not terminal**: the running sandbox still holds its fairness charge, which only
`released` returns to history. `released`, `cancelled` and `failed` are terminal.

## The round

1. Settle local charges whose node report reached the commit's capacity revision.

2. Forget terminal operations older than 10 minutes that hold no charge.

3. Apply pending node answers.

4. Reconcile at most 64 committing operations: end an unknown attempt past its deadline, pass over an attempt on a lost node, ask the node about one that is due.

5. Send due cancels of attempts the operation let go.

6. Take the node list from the view: a list in chunks of 32 shared with the last one, of which only what changed is copied. With no live admitted node, settle cancellations and stop.

7. Read the headroom the view keeps from live, non-stale reports, and the holdings of the tenants whose holdings moved. The view is not read after this, so reports go on being applied beside the grants.

8. Ask the fairness for admission grants (it loads only operations it does not hold yet; a cancelled one that holds no charge leaves the fair queue).

9. End each operation larger than every node as `unsupported`.

10. Observe pressure for each grant's shape, at most 32 kinds of create a round (one past them goes by what was last seen), and start one dispatch task per grant.

What a step costs follows what changed: each kind of thing that is due (a report a charge waits for, a question, a cancel, an operation to forget) is filed by its instant or by its node, so neither
ended operations nor silent nodes are walked. The dispatch task chooses the node itself, on another thread than the round, and tells the engine before it calls.

A dispatch task calls its node and waits for the answer, up to the call timeout; it sends what it found to the engine, which applies it when it arrives. **A node
that does not answer holds one task and one grant; no other create waits for it.** The dispatch continues from ticket enqueue through offer consumption without
waiting for the engine; every wait is bounded by the original request deadline.

## Fairness

The fair scheduler divides by capacity and usage of **live nodes only** (an admitted incarnation whose report arrived within three beats): a silent node holds
nothing and adds nothing. Headroom is the free room of live nodes not draining. The view keeps the totals as reports arrive, moving them in place by the tenants a
change report names. Evidence (AgentRun): absorbing a report takes 65 to 66 µs with every one of 200 tenants, 272 to 273 µs with 1,024 templates as well, and 2.0 to 2.1 µs
for one tenant moved ([provenance.md](../provenance.md#measurements), M-16).

**The filed order.** The scheduler keeps the tenants with something queued filed in two ordered sets, so a decision's cost
follows what changed rather than the number of tenants:

| Set | Key |
|---|---|
| All tenants | Weighted dominant share, then the earliest arrival among the entries a decision may admit (the head and the backfill scan), then tenant ID |
| Protected tenants | Deficit, largest first, then the same key |

A decision reads a set best first and stops at the first tenant that no later one can beat. A tenant that
`max_admitted_operations` or `max_running_sandboxes` stops is not filed, so a decision never reads past tenants at their
limits. A tenant is filed again when its usage or its queue changes, and every tenant when the capacity changes. Ratios are
compared by cross products in 256-bit integers, never by division. A test compares each decision of random sequences with a
decision that compares every tenant. Evidence (AgentRun): M-26: at 5,000 creates a second the engine takes 0.10 to 0.11 of a
core with 500 nodes and 0.12 to 0.14 with 5,000.

Each round replaces every tenant's `running` term with observed usage; the fairness keeps this replica's own local charges beside it:

| Charge phase | Enters | Leaves |
|---|---|---|
| `admitted` | A grant is issued | A definitive refusal, or a cancel before dispatch |
| `indeterminate` | A dispatched create has an unknown outcome | A definitive node answer, or its node is lost |
| `creating` | A node accepted the create | A report at or past the commit's capacity revision |

**Order** (no lanes):

1. Tenants below a guaranteed share go first, largest deficit first; a guarantee orders, never filters.

2. Among the rest, the lowest **weighted dominant share** goes first (what the tenant runs, creates and has admitted, over its weight; exact comparison by cross
products; ties by arrival, then tenant ID; no history).

3. Each tenant's queue is in arrival order (a create requeued after a refusal returns to its place). When the head does not fit the headroom, the first entry within
`fit_scan_limit` (16) after it that fits is admitted instead: **a head that no room holds stops no request behind it**, and nothing holds room back for it.

4. A candidate stays within the tenant's `max_admitted_operations`, `max_running_sandboxes` and maximum share per resource. The running limit counts what the live reports show plus the
creates this replica has under way (`admitted` and `creating` charges; an unknown outcome does not count), so a burst admitted in one round stays within it; each replica counts its own.
The admitted limit counts the same creates: one leaves it with the first report that shows it, a few milliseconds after its node took it.
A tenant at its running limit has its queued creates ended at once (`quota_exceeded`), at the end of the round in which it reached the limit, so none waits for a sandbox to end.

A request larger than every live node is offered to no queue and ended `unsupported_combination` at once (the bound is the most of each resource one node of the
round's list holds, a draining one included; a bound that shrank withdraws what no longer fits). **No create ends for good before the cell was seen**: until 90 % of the admitted nodes are live, or 30 s
passed since the replica's first round, a create that no node seen so far can hold waits in the queue. In production, each tenant has its configured weight and limits, no guaranteed share and a 100 %
maximum share: weighted DRF with FIFO and backfill. A reload that changes a tenant's terms installs a new policy that the engine takes first; the fair queue is rebuilt
from the policy, the charges in flight and the queued operations.

## Admission grants

Each admission is a **grant**, unsigned (every component that sends a create is trusted): an admission generation (1, raised each time the operation is admitted
again), `not_after` (the original request deadline, unchanged across retries) and the domain, carried on every create. A round admits until its room is spent (the
live headroom less this replica's admitted and creating charges no report shows yet, less each admission of the round); no count caps a round. **There is no admission
timeout and no expiry scan**: caller cancellation releases a grant that reached no node; a create sent and not answered keeps its charge until its node answers.

## Candidate analysis

A node is **statically feasible** when: it is active and in the domain; it satisfies the constraints (pin, CPU template, a named template where the node has published its holdings and lacks it, origin, restore format, remote
memory or a held memory image, root realization, agent wire major, required capabilities, live mount providers with room); it has not refused this workload or a subject
the operation carries; its catalog agrees with the operation's meanings; its allocatable holds the request and it has not refused the shape as infeasible; the operation
has not tried it (a tried node counts as feasible but is no candidate); and it is not taking trials only, or its trial is free. A feasible node is **immediate** when its
free room, less this replica's in-flight claims, holds the request, each provider's limit holds the start's mounts beside those reported and claimed, and it is not **quiet**. The selector keeps the best eight of each set. Where no node
is feasible the create ends `unsupported_combination`, unless a live one that could take it drains, or one only withdrew the memory backend, the root realization or the mount provider it needs while that
process is down: then it waits.

A live node is quiet once its beat is half a beat overdue (7.5 s after its last frame at the default), until it speaks. It may be late or gone, and a create sent to a node that is gone stays in doubt until the node is
judged lost, 15 s after its last frame. So a quiet node gets no direct create and serves no take: it is a candidate for wait tickets, which leave no doubt, and ranks behind the nodes that speak. It still counts in
fairness, quota and headroom. Without this, creates that a lost node had left went to the next lost node: with 20 % of 500 nodes silent at once, 21 of 150,000 creates ended `outcome_ambiguous`, and none with it.

With no feasible node the operation ends `unsupported`, or is requeued when no active node is in view, a node that could take it drains, or one withdrew the needed backend while its remote process is down;
with a feasible node whose trial is out it waits as `awaiting_trial`; when every feasible node was tried it ends unplaced: `outcome_ambiguous` when an attempt may be
unanswered, `host_faults` when an admitted attempt failed, else by the **heaviest refusal** it met: an ordinary one (no room, busy, draining, unfit) makes it `no_capacity`, a fault `host_faults`,
a snapshot that is not ready `snapshot_not_ready`, and one that read the create as another sender's or another request's `internal`. So one full node among nodes that lack the snapshot leaves the
create to be tried again. Two refusals end the create at the first node that says them, whatever nodes are left: `invalid_request`, a request no node runs, and
`disk_version_not_found`, a disk version that is not on the node the create was sent to for it. The second weighs nothing against the node.

### The sample

A create looks at a sample, not every node: a keyed permutation of the node list picked by the operation ID and the admission's generation (no node twice, no allocation, no fixed distance between its steps, since names follow racks; a create that waits again
looks at other nodes than before) applies the filters and stops once it found what the create can use, or at the end of the list; the create ranks what it found:

| The create | Stops at |
|---|---|
| Is sent at once (`low` or `suspect`, or offers off) | The fourth node that can host it now |
| Leaves tickets (`high`) | The fourth node that can host it now; after 64 nodes, four that could ever hold it are enough: a cell without room is not read whole for each create |
| Is large | The eighth node that can host it now; after 256 nodes, eight that could ever hold it are enough |

A create ranks the whole list when the list holds 16 nodes or
fewer, or builds stock. **Holders come first**: a restore walks the nodes that hold its checkpoint's memory decoded, then those that hold the memory it is based on, and a create that names a template
then walks the nodes whose objects of it are local, each list from an index and until the sample size is found; then the create walks the list and ranks all it found. A take samples the same way over the nodes holding idle stock of its key (eight of more than 32). Evidence (AgentRun): M-25: at 5,000 nodes the choice after four nodes takes 1.3 to 1.4 µs, a look at every node
of a cell without room 1,285 to 1,320 µs, and 19 µs where the create leaves tickets.

**Layouts that keep a rank cheap.** Resource names and domain IDs are interned, each in a table of at most 4,096 for the
process's life: a copy copies a pointer, and two names compare by pointer (a name past the bound keeps its own text). A
resource vector is a list sorted by name, decoded from the wire by the catalog ordinal of each descriptor, with no sort. A
node's tenants are one packed row of quantities each, in the node's resource order; its tenants, holdings and stock are maps in shared chunks, of which a change copies one. What nodes state alike
(the catalog, the kind, the lists of templates, formats, origins and capabilities) is held once for all of them. Beside the list stand dense columns of each node's free room, which a census reads
without touching the nodes, and an index of the holders of each template, each decoded memory image and each stock key, which moves with the list. The in-flight account and the fault board
each keep 64 shards on cache lines of their own, so a rank reads a node with one lookup under one shard lock, and a healthy
cell's fault board answers from one atomic count. A round counts one census per kind of create (request shape, constraints,
meanings and domain) and reuses it for every create of that kind. An API server's directory rows name their owner by an index
into an owner table.

### Ranking

| Order | Key | Better |
|---|---|---|
| 1 | `traffic_degraded` | false |
| 2 | Fault band | Lower: the worst of the node's own and each subject the create carries, in eighths; the worst band for a quiet node |
| 3 | Host pressure | `normal`, `elevated`, `high`, `critical` |
| 4 | At warm ceiling (stock builds) | false |
| 5 | Stock of the key held or sent, less what was taken (stock builds) | Less |
| 6 | Template distance (from `registered_template` or `template`) | Realized, complete, registered, not held |
| 7 | Memory distance (from `memory_image` and `memory_base`) | A mapped image, a decoded image, none, of the checkpoint or its memory's base, whichever is nearer |
| 8 | Fill level | Below `fill_low_percent` (20) lower use; up to `fill_high_percent` (90) higher use; above it, and past the CPU limit, lower use again; nodes without room now last, the one that lacks least of what is asked first |
| 9 | Start stocks | More ready: the quarters that the emptier of the node's two stocks lacks, its VMM processes' and its network slots' |
| 10 | Stable tie | FNV-1a of operation and node ID with a 64-bit mixer, then the node key |

**Pressure, traffic and the fault band rank and never exclude**, so a cell whose every node is pressed or failing still places. Utilization is the larger of the use after
placement (with this replica's in-flight claims) of the busiest resource the create names, and measured physical memory use: a node with no network slot left is not full for a create that
needs none. **The busy share of the host's CPUs is an input of its own**: a node past the CPU limit ranks in the tier above `fill_high_percent` whatever it sold, the less busy one first, and what it
holds draws no more creates to it; below the limit the share changes nothing, and no node refuses a start for it, since a start that runs slower is better than one refused. The limit is 22 of 64 of the
logical CPUs where two threads share a core and 43 of 64 where a core runs one (design goals: a constant of the ranking, as every scheduler of a cell must agree on it). Evidence (sandbox-lab): with sandboxes that replay
recorded calls of coding agents on 240 logical CPUs, a call took 5 % longer at the median with 40 to 59 of them busy, 15 % with 80 to 99 and 66 % with 180 to 199, while 59 to 74 % of the memory was free and, up to some 180 busy, a vCPU waited less than 1 %
of its running time for a CPU: two busy threads of a core share it, and neither the run queue nor the kernel's pressure files show that. The node reads the kernel's tick counts each second, averages the share over 10 s and states it
at its beat in sixty-fourths; it is no part of the capacity revision. It is read to 1/64 of the node, so nodes about as full as each other tie and the stable tie spreads a burst among them. The depth of the start stocks is read at the beat too and stated in quarters of what the node keeps ready, rounded up, so a node that keeps its stocks full says nothing of the starts that take from them. It
decides only between nodes that are equal in everything above: a start on a node that joined a moment ago, or that a burst drained, makes its VMM process itself. Every node fills to the low level first; between the levels the fullest node takes a create, so other nodes keep
the room a large create needs. Past bucket 48 of 64, both distances count as the furthest, so the nodes nearest a template do not take every create until full. A stock build
re-reads the loads of its key and claims its pick under one lock, so creates of one key dispatched in one round each see the picks before them. The pick
is part of the replica's in-flight account, with the claim of its direct create; it counts until the claim ends, for at most 5 s. A take counts the other way: the replica subtracts each sandbox it took from the node's stock until the node's next state
report, because the take's replacement is placed at once and the last report still shows the stock whole. A report that
came before the take's answer shows it already, and nothing is subtracted.

### Fault scores and refusal memory

A **fault score** is a level in [0, 1) with the instant it last changed (every value a design goal, not measured):

| Event | Level after, with d the level decayed to now |
|---|---|
| None | d = level × 2^(−t / 5 s); below 1/64 reads as none |
| Fault | d + (1 − d) / 2 |
| Busy, with a retry-after | d + (1 − d) / 4; band at least 2 until the retry-after (100 ms to 5 s) |
| Success | d / 8; a trip and a busy hold end |

A level is held in units of 2^-16 with the instant it last changed, a busy hold and a trip flag. The decay is computed, not
ticked: whole halvings are a shift and the rest is quantized to 1/64 of a half-life from a table of 64 entries; 16 or more
halvings give none, and an instant before the last change decays nothing. A score's **band** is its level in eighths (0 to 7),
at least 2 while a busy hold lasts.

**Evidence.**

| Answer | Weighed as | Against |
|---|---|---|
| No answer, or `indeterminate` | Fault | The node |
| Rejection `node_fault` | Fault | Its subject, else the node |
| Rejection `node_busy` | Busy, with its retry-after | Its subject, else the node |
| Failure `host_fault` or ambiguous | Fault | The node only |
| `refused`, `guest_fault`, `invalid` and every other rejection | Nothing | — |
| `creating` or `ready` | Success | The node and every subject the create carries (template, registered template, origin, memory image, CPU template, restore family, memory backends, roots, agent wire, each mount provider, each capability, the tenant's network policies) |
| A take: taken | Success | The node |
| A take: outcome unknown, destroyed, or `node_fault` | Fault | The node |
| A take: `node_busy` | Busy, retry-after 1,000 ms | The node |
| A create refused `request_deadline_exceeded` while more than `clock_skew_allowance_ms` is left by the replica's clock | Fault | The node |
| A refused ticket, with any code | Nothing | — |

A ticket starts nothing, so its refusal says nothing of how starts go at the node. A node refuses the tickets of a tenant that holds its share of the ticket places there, and weighing that would
close the node to the tenants the bound protects. What a refused ticket says of the create and its shape is kept all the same (**Refusal memory**).

**The board.** One a replica, shared by its scheduler, takes and artifact planner: 64 cache-padded shards by a hash of the node
ID, and an atomic count of entries, so a healthy cell answers every band, gate and trial query with one load. An entry holds the
node's incarnation, its own score, at most **8 subject scores** (each with the holdings revision it was raised at), a trial out
and the last trial's time; an answer about another incarnation replaces the entry. Only subjects that name a read score on
their own (`origin`, `template`, `template_identity`, `artifact`, `network_policy`: the tenant whose policies the node could not read of the cell); an answer naming another subject weighs against the node. A
ninth subject **replaces the one whose decayed level is lowest now**. A template or artifact subject counts only while the node's
holdings revision is at or below the one it was raised at, so newer holdings make it ignored; an origin's never expires so.
Clear subjects are dropped after every write, an entry with nothing left is removed, a node that detaches is forgotten, and a
replica restart starts every node clear.

**Placement.** A create's band on a node is the highest of the node's band and the bands of the subjects it carries that still
apply; it is the second rank key, after a degraded network, and never filters. A fault or busy answer that leaves the node's
own level at 5/8 or more **trips** it (two faults in a row, or four busy answers, from clear); the trip ends at a success, or
once the level decays below 1/64. A tripped node's gate is a **trial** where no trial is out, a second has passed since the
last and its busy hold is over, and **shut** otherwise: a shut node counts as feasible but is no candidate, and an operation
whose feasible nodes are all shut waits (`awaiting_trial`) for a trial to end. A direct attempt walks the immediate nodes best
first and takes the first not tripped, or the trial of a tripped one (skipping a node whose trial another create holds);
tickets do the same up to their fan-out. A trial is held until its create's answer is weighed (a ticket's, until the node
answers the enqueue: what it asks is whether the node answers, not whether it has room), and dropping it wakes the operations awaiting a trial. A subject score never trips or gates.

**Refusal memory.** Each node in the view keeps three maps, cleared whole by every inventory the view applies for the node (a
new channel's included): refusals of a shape digest (`capacity_unavailable`, `static_infeasible`, `catalog_incompatible`),
`node_infeasible` refusals by subject, and `node_infeasible` refusals of a workload digest with no subject. An entry records the
code, the incarnation, the node's capacity revision and holdings revision at the time, and expires 60 s later (a constant, not a
setting). It applies while it has not expired, the incarnation is the same, a template subject's holdings revision has not
advanced, a mount provider's capacity revision has not advanced, and, for `capacity_unavailable`, the node's capacity revision
has not advanced. Expired entries are filtered on every read and dropped by a round at most every 100 ms. Every other code
is not remembered (`node_busy` and `node_fault` only weigh); a `warm_ceiling` marks the node at its ceiling in the stock spread
for 5 s or until its next report.

**How a refusal acts.** A live `static_infeasible` or `catalog_incompatible` of the request's shape, or a live `node_infeasible`
of its workload or of any subject it carries, takes the node out (a memory-backend subject no longer does once the node holds
the restored memory image decoded). A create allows any of its memory backends, and any of its root realizations: a refusal
that names one is remembered for each the refused create allowed, and takes the node out for a create only when all it allows
of that kind are refused. **A live `capacity_unavailable` only makes the node not immediate**: it stays feasible and
a ticket candidate, so it gets no direct attempt, and the full nodes that tickets and offers wait on are never excluded. A node is
immediate when it has no live capacity refusal of the request's resources, its free room less this replica's claims in flight
holds the request, and every mount provider it needs has room.

## Acquisition

**Pressure** is kept per request shape (at most 4,096, forgotten after 600 s idle; an untracked shape is `suspect`, and a new one is not tracked while the table is full). Each grant observes its shape from a census of 256 nodes
(every node where fewer than 16 could host it, or fewer than 8 now): it goes `high` at once when any danger signal holds (no slot with waiters, demand per slot at least 2,
capacity refusals at least 30 %, immediate candidates at most 20 % of feasible, coverage at most 50 %). It falls from `high` to `suspect` after 5 s, and from `suspect` to `low` after 1 s more,
in which every observation met every recovery condition (two observations of the shape, a fit slot, demand per slot at most 0.5, refusals at most 5 %, immediate at least 60 %, coverage at
least 90 %). An observation between danger and recovery starts the present window again and takes `low` back to `suspect` at once: a cell with room for half its nodes builds no stock. The
signals, computed in parts per million so every replica computes the same value: **fit slots**, the sum over immediate nodes
of whole copies of the request that fit in the node's free room (the scarcest resource decides; a resource the request
does not use is skipped); **demand**, the operations of this shape parked on tickets plus 1, so demand per slot is demand ÷
fit slots; **coverage**, the nodes the census listed ÷ the engine's membership (a sampled census is scaled to the whole list);
**capacity refusals**, an exponentially weighted average with weight 0.25, fed 1 at each node's `capacity_unavailable` and 0 at
each successful placement, and nothing else (a full ticket queue or a stale fence says nothing about capacity); **immediate**,
immediate candidates ÷ feasible ones.

| Pressure | Direct when | Otherwise |
|---|---|---|
| `low`, `suspect` | At least one immediate candidate | One wait ticket |
| `high` | Never | Tickets to the best `ticket_fanout` (3) feasible nodes |
| Any, a large create (above `large_above_vcpus` 32 or `large_above_memory_mib` 65,536) | Never | Tickets to the best `large_ticket_fanout` (8), nodes with room first |

A stock build gets one Direct attempt while its shape is **calm** and has an immediate candidate, and none otherwise: it never waits on a ticket and never
returns to the queue, so stock is built only from room no caller waits for. A shape is calm at `low`, and at `suspect` while every observation since it became known met every recovery
condition: a replica that has just started, or that sees a shape for the first time, builds stock at once in a roomy cell instead of sending the warm
controller into its backoff. One observation that falls short ends the calm until the shape is `low`. A build that is not sent in the first round after its submission, or whose attempt its node
refused, answers `capacity_unavailable`. Pressure changes the mechanism only, never order or charge.

**Direct path.** Move the operation to `committing` toward the chosen node before any byte is sent; claim the request against the node in the in-flight account; send `TryCreate`
with the remaining budget (a call of its own that waits for no other create to the node); a transport error or timeout makes the attempt `indeterminate`. The claim ends when the
node's report reaches the reply's capacity revision, on a refusal, on detach, or after 10 s.

**Queued path.** Send a `WaitTicket` to each chosen node, naming the running warm key of a create that idle stock may serve (frozen stock needs room to be restored in,
so it serves no offer); an offer arrives on the node's offer pump; offer collection takes the first valid offer, moves the operation to
`committing` and sends `CreateWithOffer`, or for an offer of warm stock one `TakeWarm` of the sandbox it names, with the operation's own ID and the time left; then it cancels the other tickets and declines the other offers, one-way (a node's TTL covers a
lost one). An operation whose tickets bring no offer within `ticket_reprobe_ms` (2,000) returns to the queue and walks the view again; one with no ticket left at a node it has a channel to
returns at once. A node that refused its ticket as `node_busy` gets no other of this operation until the wait the refusal names is over (100 ms to 5 s, from the ticket on), so the next tickets go to the feasible
nodes behind it; with no node left the operation waits in the queue for the tick. The wait matches every event by the ticket it names, so the end of an earlier generation's ticket does not end the next wait at the same node; a ticket that ends
`generation_superseded` has a newer holder and returns nothing to the queue. An offer that comes back on a new channel for a ticket still held is used; one older than its own TTL since
it was received is skipped. The engine is told of a redeem before its call leaves, so the attempt is known while the answer is out.

An offer of stock for an operation that takes none is declined at once, and its ticket with it. A take that answers `no_warm`, whose stock's guest does not serve, or that has no time left leaves the create as it was:
it returns to the queue with no retry spent, and the node may be asked again. A take with no answer is an unknown attempt like any other, and an ambiguous end names the sandbox it asked for.

A take that fails after it picked its sandbox names it (`lost_stock`). Where the node says that it ended, the replica gives the charge of its build back, once however often it is told and before the create's next attempt, also where the create went on without the take; a sandbox whose end is
not proven keeps its charge. So does one whose failed take was answered and the answer lost: a node keeps no record of a failed take to be asked about, and the next count corrects the charge. A node is believed only about the sandbox it offered, and only of the create's own tenant.

## Attempts and retries

An operation keeps a ledger of attempts (node, `not_after`, admission knowledge: `sent`, `unknown`, `admitted`, `refused`, moving only forward).

| Node failure class | Decision |
|---|---|
| Refused | Replace: queue again, exclude the node, spend no retry |
| Host fault | Retry while `create_retries` (1) and the budget last; else fail `host_faults` |
| Guest fault, invalid, ambiguous | Fail |

A refusal `invalid_request` is final: it fails the create with `400 invalid_request`, in one fixed text. The refusal's detail goes to the API server's log alone, with the operation, the request ID and the nodes tried: it is a node's own text and may name a path of the host, a format of the fleet or a provider's address. A field that a caller can put right is refused by name before the placement. `duplicate_conflict` and `sender_mismatch`
say that the node read the create as another request or another sender's, which is a defect of the replica and not of the caller: the create leaves the node out and queues again, and
ends `internal` when every refusal it met was one of these. A node that refuses a create `request_deadline_exceeded` or `create_cancelled` ends nothing either:
this replica's clock and this create's caller decide when it is over, so the node is left out like any other that refused. A create's later settlement and a query's answer are read in the phase its attempt was sent in. Each create's end is logged
at `debug` where the cell runs: the operation, its node or why none took it, and its attempt count; the counters of
[operations/metrics.md](../operations/metrics.md#control-plane) carry the rates.

An attempt is **open** from its call's lost answer, or from the node's `creating`, until its end is known. An open attempt ends by its node's word, by the loss of its node, or at the
request deadline plus `clock_skew_allowance_ms` (1,000), where the create ends `outcome_ambiguous` with a cancel queued at its node.

**A node is lost** when it was silent for `node_silent_beats` (3) beats since its last frame and the direct way to it failed too: its channel ended and no dial brought it back, or a create or
a `QueryOperation` sent since that frame got no answer. Neither alone is a loss: silence may be a late beat, and a channel that ended is dialled again within a second. A channel that opens is no
frame: a node that takes channels and drops them stays as silent as it was. The rule covers an
attempt its node accepted as well as one with no answer. A beat is the period the node states in its inventory (`node.heartbeat_interval_secs`, 5 s), so a node is silent after 15 s at the
default. Loss is judged once per node and round, not once per attempt: one question
without an answer tells of every attempt there.

| The attempt's node | The create |
|---|---|
| Lost, or has no record of the create | Cancels it there and queues again while retries last; else ends `outcome_ambiguous` |
| Left the membership | The same, at once; the cancel is sent once |
| Came back as another incarnation | Queues again as after a host fault: everything the old incarnation ran is dead, so nothing is cancelled |

The engine asks `QueryOperation` when an answer was lost, when the node attaches, one second after a node's `creating`, and once a second as a backstop: one question at a time for an
attempt, at most 64 a round. It sends `CancelCreate` with a backoff from 200 ms to 2 s until answered, and at the latest 5 s after the node can no longer begin the create (the deadline plus
the skew); then the cancel **lapses** and the tenant's room comes back. A cancel the node may have missed is sent again at once when
its node attaches or speaks again after a silence. A ready answer for an attempt the operation went on
without is a stray sandbox to kill, and its kill ends the attempt. A replica kills at most 1,024 strays at once and keeps 4,096 waiting; past them the oldest is left to its time to live, with a warning.

An operation that ended keeps its tenant, deadline, request and attempts for ten minutes, and not its start: a workload of up to 64 KiB is dropped with the create's end.

**A create that ends while an attempt of it may have left a sandbox ends `outcome_ambiguous`,** whatever ended it (a guest that failed at the next node, the tenant's limit, a request no node runs, the
deadline, the caller), so the caller looks before it creates again and its quota charge stays.
An attempt leaves that doubt when its node refuses, fails or cancels it for certain. The engine ends every operation by its own deadline, also where its caller's word was lost, and a caller
whose time ended is answered by the engine, with the attempts that may have left something.

## Approximate quota

Quota is approximate with an O(1) acquire. The counter of a tenant (`{prefix}:quota:{tenant}`) lives in the derived state.

| Event | The counter |
|---|---|
| A create | Takes one charge before it is queued, within `quota_margin`; a full counter answers `429 quota_exceeded`. A create of a tenant that the placement step would refuse by its last count (its queue is full, or it is at its running limit) takes none |
| A fork | Takes one charge for each child that has a node to start on, all or none; one that does not fit is refused whole, before its operation exists. A retry of a fork the store holds takes none |
| A create that is not placed | Gives its charge back: at once where it left no sandbox for sure, else when its attempts have ended at their nodes |
| A kill, an archived delete, a kill of idle stock | Gives one charge back for the run it ended. A repeat gives none, and neither does a delete of what a failed create named |
| A take that failed and ended its stock, of an offer or sent by the API server itself | Gives the charge of the stock's build back, once however often the node says so. Stock whose end is not proven keeps its charge |
| An expiry, or a give-back that was lost | Corrected by the reconcile |

A kill does not wait for the counter. The replica adds up what each counter is owed and sends it, and a create or a fork takes along what
its tenant is owed: a caller that kills a sandbox to start another finds the room.

**Only the reap tenure holder reconciles** ([control-plane/facts.md](facts.md#quota-reconciliation)). While no holder counts, a counter only rises by what expires. So each
reconcile states how long its count is believed (two intervals, at least 60 s; 60 s from the first charge of a new counter). A full counter past
that time is no answer. A counter that nobody writes for an hour leaves the store.

Without an answer a tenant degrades by its `redis_degrade`: `fail_closed` refuses `503`; `local_rate_limit`
admits from a token bucket in the replica ([control-plane/store.md](store.md#degradation-per-call)).

## What each replica keeps

| State | Lost with the replica |
|---|---|
| Operation table, grants, local charges | Yes; the callers' requests end with it, and a create that reached a node ends there by its own budget |
| In-flight claims (10 s), stock builds sent (5 s), stock a take reserved or emptied (until its node's next report) | Yes |
| Pressure, refusal memory | Yes; a restart starts at `suspect` |
| Fault board | Yes; a restart starts every node clear |
| Node usage and capacity | Rebuilt from the next reports |

Nothing here is written to a store or shared with another replica. Archived resumes, the targets of migrations and handoffs, restores of replicas and fork children are placed by the
API server's **artifact planner**, which reads the scheduler's node list, fault board and in-flight claims: what a start reads of its checkpoint decides what a node must present (a restore of memory: the CPU template, the restore format and the agent wire; a resume of a pause to the disk alone: a realization of the
disk only). It weighs each restore answer in the fault board.

**Filters.** A node is a target only when: its fact stream has delivered its opening frames (capacity never reported is not
known to be free); its vitals are at most `placement_max_staleness_secs` (15) old; it is placeable; its live-mount providers
have room; its reported starts in flight plus this replica's unreported ones are below `max_starting_per_node` (16; for a fork's
children such a node ranks last instead of being left out, because one fork may hold more children than that); free
vCPU, memory, sold disk and a sandbox slot remain after this replica's own plan reservations are debited; its disk section is
present and both its free sandbox tree and its free artifact tree hold at least `max(min_free_disk_mib, 1)` MiB; for a memory
restore it matches the CPU template, the restore format and the agent wire; a registered template is asked only of a node
that published holdings; it offers a remote memory backend the checkpoint allows (unless it holds the decoded image; a node
that states the backend withdrawn, because its remote process serves no device now, lays the memory out itself and is a target only
where no other node is) and a
root realization the disk allows; it has the network capabilities; and its `virt` fits.

**Score**, compared field by field, greater first: `(served traffic, fault band inverted, pressure inverted, template locality, memory locality, request fit, headroom MiB, jitter)`, then the lowest node instance. `request fit` is the smallest of
the CPU fit, the memory fit, the free slots less one and the host fit `(total − used − memory) / memory`; `jitter` is a
stable hash of the operation and the node, modulo 10,000. Pressure is a rank and never a filter: the only fit is still tried.

**Each caller's preference outranks the score:**

| Caller | Preference, then score |
|---|---|
| Archived resume, migration target, restore of a replica | `(served traffic, fault band, pressure, memory locality, node == the origin node)` |
| Fork children | `(served traffic, placed on the node < max_per_node, starts in flight < max_starting_per_node, fault band, pressure, placed > 0, node == the origin node)`; reservations are spent as each child is assigned, so a node that fills drops back; under `relax` a node at the bound ranks last instead of being left out. A child names up to 3 nodes. Without `relax` a node counts every child that names it, as its first or a later one, so the bound holds whichever nodes refuse |

The planner keeps the best `top_n` (3) in a bounded heap rather than sorting every node; the head of a child's list is
where it is tried, the rest its fallbacks. The origin of a fork's children holds the checkpoint, so it needs no remote
memory backend for them; without `publish` it is the only target. A child no node has room for is `rejected` in the plan
with `capacity_unavailable`, and a fork whose every child is so is refused before its capture.

**What a plan holds.** The first target of a start, and each node's share of a fork, are reservations among the replica's
in-flight claims from the plan on, so two plans of one beat do not spend the same room. A target that is tried next is
reserved when it is asked. A reservation ends with the node's answer; where the start may have run (no answer, or a failure
of the node), it ends with the node's first report a second or more after it was sent, and with none after 10 s.

**A checkpoint of the other kind.** Memory runs only on the kind of node it was saved on. A resume of it under a tenant policy
that asks for the other kind is refused `unsupported_combination`, naming both; a migration fails `unmovable`.

## Invariants

1. A node's own ledger decides every admission; placement only chooses.

2. Only live nodes count in fairness, quota and headroom.

3. No placement state is shared across replicas, and no create waits on another create's node.

4. A create sent and not answered keeps its charge until its node answers or is lost; once its call ended with no answer it
leaves the tenant's `max_admitted_operations` (without this a tenant stalls for as long as a node is being judged). An
attempt its node has no record of is passed over at once, with a cancel: a node keeps a record from the moment it takes a create, and the cancel stops one still on the wire.

5. Pressure, traffic and faults rank and never exclude.

## Settings

The `placement` keys are of the API server's configuration and are read at its start: a reload that changes one is refused. Replicas may differ for the
time of a rolling restart, because each node still decides what it takes. With `offers_enabled = false` a create for which no node has room waits in its
replica's queue and asks no node; `fill_low_percent` equal to `fill_high_percent` spreads creates at any use.

| Key | Default |
|---|---|
| `placement.fill_low_percent`, `fill_high_percent` | 20, 90 (M-65: at load 0.95 creates of the largest shape that timed out: 384 and 421 of 5,900 with spread placement and no path for large creates, 8 and 17 with the levels, 0 to 3 with the levels and that path) |
| `placement.ticket_fanout`, `large_ticket_fanout` | 3, 8 |
| `placement.large_above_vcpus`, `large_above_memory_mib` | 32, 65,536 |
| `placement.ticket_reprobe_ms` | 2,000 (M-27; at load 0.95 of 1,000 simulated nodes 12 and 14 of 593,000 creates timed out at 5,000, 0 to 3 at 2,000; at 1.5 times the cell's capacity a ready create costs 4.6 messages instead of 3.6) |
| `placement.offers_enabled` | `true` (M-66: above the cell's capacity 0.6 to 2.5 points more of the creates are ready in time and nodes refuse next to none, for four to six messages a ready create instead of one to two; below it nothing changes but 0.1 to 0.3 messages) |
| `placement.clock_skew_allowance_ms` | 1,000 |
| `placement.create_retries` | 1 |
| `placement.node_silent_beats` | 3 (at least 2) |
| `placement.round_interval_ms` | 100 |
| `placement.node_connect_timeout_ms`, `node_request_timeout_ms` | 5,000, 5,000 |
| `placement.node_keep_alive_interval_ms`, `node_keep_alive_timeout_ms` | 10,000, 5,000 |
| `placement.create_wait_timeout_secs` | 60 |
| Per tenant: `scheduling_weight`, `max_queued_operations`, `max_admitted_operations`, `max_running_sandboxes` | 1, 1,000, 1,024, 10,000 (M-67: through one replica a tenant with 128 admitted operations gets 1,215 creates a second, with 1,024 at least 20,000) |
| `api_server.min_free_disk_mib` | 1: the least free disk in each of a node's two trees for the artifact planner to give it a start |
| `api_server.max_starting_per_node` | 16: the artifact planner passes over a node whose reported starts in flight plus this replica's unreported ones reach it; a fork ranks such a node last. From the knee of starts at once on one 240-core host: 335 a second at 16 (10.69 ms), 574 at 32 (18.18 ms), 181 at 8 (8.83 ms); re-measure on other hardware |

## Open work

Scheduler concurrency and independent request progress under load are not settled ([decisions/open-questions.md](../decisions/open-questions.md#scheduler-concurrency)).
