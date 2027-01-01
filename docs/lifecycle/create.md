# Create, take and cancel

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The state machines of a create by boot, a create by restore, a warm stock build, a take, a cancel of a create, and dedup across a restart, on the API server and on the node |
| Owner area | lifecycle |
| Depends on | [lifecycle/README.md](README.md), [contracts/identity.md](../contracts/identity.md), [control-plane/scheduling.md](../control-plane/scheduling.md), [node/admission-and-capacity.md](../node/admission-and-capacity.md), [node/warm-stock.md](../node/warm-stock.md) |

## Summary

A create is **one phase**: the caller states a `timeout` and gets a ready sandbox or an error. An
ordinary create writes nothing to the control store. Each attempt on a node has its own derived
sandbox ID. An attempt whose outcome is unknown keeps the tenant's quota charge until its node
answers or its budget passes. A create starts only from the source it names: a failed restore is
an error, never a boot.

## Cluster side (managed cell)

1. The API server authenticates the tenant, checks the per-tenant rate limit, and validates the
request ([contracts/api/sandboxes.md](../contracts/api/sandboxes.md#create)). Every rule that needs no lookup comes first,
so a request that is wrong whatever the store holds costs no read.

2. It resolves the start from its template catalog in memory: the template version, the startup
checkpoint of each node class, the warm key ([control-plane/templates.md](../control-plane/templates.md#the-template-catalog)).
So a create of a registered template needs neither the control store nor Redis, and goes on while both are away. A name or a version the
catalog does not hold is read from the control store once and kept under the generation it was read at. A create from a tenant's snapshot resolves the snapshot to an
authorized descriptor here: the API server reads the snapshot's record from the control store and keeps the read 5 s for that
snapshot and tenant (state, durable locations, ready revision, grants). It keeps the manifest, which never changes after the seal,
with no expiry in a bounded cache (two generations of 2,048). A release or a revoked grant reaches a create at most 5 s late; a node
refuses to read a condemned copy, so no kept answer outlives the copies it names. A rollback resolves its snapshot the same way.

3. It acquires approximate quota: an O(1) counter in the derived state, bounded by
`quota_limit + quota_margin` ([control-plane/scheduling.md](../control-plane/scheduling.md#approximate-quota)).
A derived-state failure follows the tenant's degradation policy; it never waits for a complete view.
A tenant whose queue is full or that is at its running limit, by the placement step's last count, is refused before the charge: such a
create calls the derived state for nothing, and its charge would count against the creates beside it.

4. It sets the ceiling of the caller's wait: `placement.create_wait_timeout_secs` and what the start is known to need.
A boot needs its template's readiness timeout. A restore needs a synchronous `after_restore` hook's timeout and 10 s, and with
`restart_application` the application's stop timeout, its readiness timeout and 20 s; 1,860 s at most. The wait for a node keeps
the bound of `placement.create_wait_timeout_secs`: a create still queued then ends `capacity_unavailable`, and one a node has goes on.
No dependency (the tenancy, the template, a snapshot, a policy, a toolkit) may take more than half of the time left; past it the
create answers a retryable refusal that names the dependency, while there is still time to answer.

   It computes the node budget: `timeout` less the time spent less the return margin. The return
margin is `placement.create_return_margin_ms` (1000) when `timeout` is at least
`placement.create_return_margin_from_ms` (3000), and 0 below. With no budget left it answers
`503 capacity_unavailable`.

5. The scheduler places the operation ([control-plane/scheduling.md](../control-plane/scheduling.md#create-flow)):
a take of idle warm stock first, then ranked nodes. Each attempt on a node derives its
`attempt_id` from the operation and the target instance.

6. The scheduler sends the attempt with the remaining budget as a duration (`budget_ms`) and
`not_after`, the last instant on the node's clock at which the node may admit it.

7. The node runs the node side below and answers `ready` or a typed refusal.

8. On `ready` the API server publishes the directory entry and answers `201` with the sandbox
record and a connect ticket ([contracts/tickets.md](../contracts/tickets.md)).

### Attempts and retries

| Event | The scheduler does |
|---|---|
| A refusal before admission (typed, `not_applied`) | Places the operation again; spends no retry |
| A host fault that the node unwound | Retries on another node, spending one of `create_retries` (1) |
| A guest that did not become ready while the attempt had budget left | Never retries; the create fails (`guest_fault`) |
| A VMM that exited before the guest was ready | Ends the attempt at once, whatever budget is left. An exit with 0 is a guest that ended itself (its kernel panicked or powered off): `guest_not_ready`, never retried. Another code or a signal is a host fault (`vmm_failed`): retries on another node |
| An attempt whose budget ran out, at any stage, the readiness wait included | A host fault (`budget_exhausted`, answered `capacity_unavailable`, 503, retryable): a budget is the caller's choice, and a guest given longer may well have answered |
| No answer, and the node is judged lost ([control-plane/scheduling.md](../control-plane/scheduling.md#attempts-and-retries)) | Passes the attempt over once the node is lost (silent for `node_silent_beats` beats and a `QueryOperation` unanswered), sends `CancelCreate`, and retries on another node. `clock_skew_allowance_ms` (1000) bounds only an unknown attempt on a node that is not judged lost |
| A node already tried | Never tried again for this operation |

A node classifies an attempt it unwound by the stage it reached: `queue`, `reserve`, `hydrate` and `boot` are host faults,
`readiness` (the guest, its agent and its application) a guest fault; a cancel takes its stage's class, and a budget run out is
a host fault at every stage. When the readiness wait, a guest setup step or the stock probe fails, the node checks the attempt
first, so a failure after the budget ran out ends as the attempt's end, not as `guest_not_ready`; the check before the commit
is the one point where readiness and a cancel are decided. A redelivery of a running attempt joins it: both deliveries share
one cancellation, and the last to leave forgets the attempt.

The attempt ledger has one record per attempt. A create that fails or times out names every
attempt it dispatched in its error (`sandbox_ids`), and a delete of each is safe. An attempt still
unknown makes the error `create_outcome_ambiguous`, which is not retryable: the caller deletes the
listed IDs or waits for them.

### The fence between a node's answer and the caller

A node's answer becomes a signed ticket, a directory entry, or a kill that carries the control
plane's authority. A node can be compromised, can be an old incarnation, or can answer another
question, so each of the three depends on what the API server asked, not on what it was told.

| The sandbox | Test of its ID |
|---|---|
| Started by the attempt, or built as stock | Equal to the ID that the operation and the node's incarnation derive, with the node's bound tag |
| Handed over from warm stock (a take, or an offer of stock) | Its tenant part is the caller's, its tag part the answering node's; for an offer it is the sandbox the offer named |

Then the record is read: this ID, this tenant, this node and incarnation, `running`, tenancy 0, a
sequence above 0, an execution ID, and no stock key (one that still names its key was not taken).
Last, the credential is looked at once more, so a revocation that came while the create ran holds.

| Verdict | When | What the API server does |
|---|---|---|
| Good | Every test passes | Builds the whole answer, signs the ticket, publishes the entry, and only then accepts the sandbox |
| Unfit | The ID passes, a later test does not | Kills the sandbox at that node. The error names it; a revoked credential is `403 forbidden` |
| Foreign | The ID does not pass | Nothing at all: no ticket, no entry, no kill. It counts as a fault of the node, whose attempt stays unknown |

A placed sandbox that is unfit or foreign ends the create `create_outcome_ambiguous`. A take ends
there: no other node is asked under its operation, and the create goes on under one of its own.

### Charge

The quota charge of the create stays while any attempt is unknown. The API server gives it back
once every attempt is answered, or once the attempt's budget plus `clock_skew_allowance_ms` has
passed. It does so in the background for a create whose caller left or whose end was in doubt, for
at most 4,096 creates at once; past that, the charge waits for the reconcile
([control-plane/workers.md](../control-plane/workers.md)), as it does where a replica dies.

### Strays

A ready attempt that no caller receives (an answer lost, a caller gone) is killed at its node by
the API server's stray reaper: a placed sandbox carries that duty with it until the caller's
complete answer is built. A placement engine that stops answers each waiting create from the
attempts that left for it: ambiguous, with their IDs, or retryable where none left.

The reaper asks the node until the node itself says that the run ended or that it holds none, ten
times over most of a minute, 1,024 strays at once and 4,096 more in line. A refusal is no kill, and
neither is an answer that is not the node's. A repeat after silence is the same operation, since
the kill may have landed; one after a refusal is a new operation, since a node keeps a kill whose
VM would not stop as failed and answers its repeats from that record.

A ready answer lost after the API server answered cannot be detected: the sandbox lives until its
TTL. A replica that dies takes its stray reaper with it: an attempt it dispatched that becomes
ready lives until its TTL, unless its caller deletes the IDs it was given. This is the same stated
limit.

### Cancel and lateness

- A caller that disconnects ends its attempts: the API server sends `CancelCreate` to each node
with an attempt in flight.

- A create is late only by what its request states: `not_after`, checked at receipt and again in
the admitting transaction on the node's clock. No decision reads the time hint of an ID.

- A node records a cancel **before** it answers it. The transaction that admits a run reads the
cancel records, so a create that arrives after its cancel never starts.

## Node side: create by boot

A start runs in a place of the starts lane from step 1 to its end
([node/control-process.md](../node/control-process.md#threads-and-bounds)). A create asked of the node directly waits
for the place on the async side, holding no thread; a placed create waits on its placement worker, after the worker took
it from its queue. A start's timings begin once it holds the place.

| Step | Action | On failure |
|---|---|---|
| 1 | Compare the request's target instance with this incarnation | `stale_instance`, not applied |
| 2 | Check the tenant in the ID, the start source, and `not_after` | Typed refusal, not applied |
| 3 | Enter the attempt registry with the budget counted from receipt | — |
| 4 | Take the sandbox lock (`mutate`) | — |
| 5 | Pull a registered template the node does not hold; the pull gives up at the attempt deadline | A typed refusal, not applied ([The pull's refusals](#the-pulls-refusals)) |
| 6 | Preflight: resources, effective network, template, VMM driver, mount admission, VM specification | Typed refusal, not applied |
| 7 | Dedup: a row for this ID answers from the row ([Dedup](#dedup-across-a-restart)) | — |
| 8 | For warm stock, reserve room under the warm ceiling | `warm_ceiling`, not applied |
| 9 | Plan the launch and admit it in the launch ledger ([node/admission-and-capacity.md](../node/admission-and-capacity.md#the-launch-ledger)); the capacity ledger's room in flight becomes the row's charge in step 10 ([node/admission-and-capacity.md](../node/admission-and-capacity.md#the-capacity-ledger)) | `capacity_unavailable`, not applied |
| 10 | **Write the `creating` row** in the admitting transaction, which also reads the cancel records. The row's deadline is the create deadline. | Cancelled: refused, nothing written |
| 11 | Hold the toolkit images; start the remote root backing where served; set up the network slot: one write journals the network `prepared` and, where the slot stands already and egress is open, records its admission `open`; arm the slot and bind the policy (a slot this create built records its admission in a write of its own); open the gates and queue the admission on its egress worker group's feed, which nothing waits on (withheld for warm stock); set up live mounts ([node/network/topology.md](../node/network/topology.md#build-adopt-and-release)) | Unwind steps 9 to 11; drop the row; not applied |
| 12 | Wait for the root device; assemble the launch; check the VM specification again | As step 11 |
| 13 | **Call the VMM driver's create** | `not_applied`: unwind, host fault. `gone`: unwind, ambiguous. Any other error: quarantine the row, naming the backend ID |
| 14 | File the launch; keep the row (consuming handover of the guards) | — |
| 15 | Hand the network to the VM; nothing is written | Kill the VM; unwind, or quarantine the row if the kill is not proven, which records the network `active` in the same write |
| 16 | Wait for the guest agent, bounded by the attempt | As step 15 |
| 17 | Where the start has live mounts or toolkits, wait until the egress worker serves the admission, for at most 10 s of the attempt's budget; have the guest mount them; deliver the sandbox environment (a boot's over that of the template's start, a restore's over the map that the checkpoint's guest holds); start the SDK daemon if the start asks, beside the application | As step 15 |
| 18 | Hand the guest the start's hooks; start the template's application and wait for its readiness check | As step 15 |
| 19 | Check the attempt once more under the lock: budget left, no cancel | As step 15 |
| 20 | **Commit `running`** and the network `active` in one write, with the business TTL counted from this commit | The handle stays filed; recovery settles the row |

A crash of the egress worker or of the network process during step 11 neither fails nor delays the create: the feed holds
the admission, and the new connection receives the full state and every admission again. Until then the guest's intercepted
egress has no listener and is refused, and the gates stand as the control process set them. A start with live mounts
or toolkits waits for the new connection's answer in step 17; one that is refused, has no worker's place or has no
answer in time fails as `network_unavailable`, a host fault, and never as a guest that did not become ready. Step 11 fails, as an unwind, only
where the feed refuses at once: no prepared group, or the admission's key still retiring (retryable `network_unavailable`).

The commitment point is step 20. A native create commits three times to its node store shard: its row, its
network with its admission, and its row running with its network active. The answer leaves on the placement
channel, which nothing orders against the route feed: owner ingress holds a request that meets the `creating`
route until the `running` route lands, for at most the handshake bound
([node/network/ingress.md](../node/network/ingress.md#routes-on-their-way-to-running)). The answer carries `served_from: template` and the timing of each
phase. A create on a standalone node mints a random ID and skips the cluster side.

A boot of a template that the node does not hold does not wait for the template's disk where the node serves devices: it waits for the tools
files, and its root stands on the device of the disk's chain ([node/disks/roots.md](../node/disks/roots.md#a-boot-over-served-devices)).
The whole pull runs behind it. Where the boot needs the files, it waits for the pull.

### The pull's refusals

A node pulls at most 8 templates at once from one origin. A pull's refusals are typed, each with a subject where one applies:

| Case | Refusal |
|---|---|
| The origin is not the node's durable origin (checked before any permit) | `node_infeasible`, the origin |
| The name is held for another backend or with other content; the guest runtime differs from the driver's | `node_infeasible`, the template |
| The allowed root realizations exclude `served` | `node_infeasible`, the root set |
| The node serves no disks now | `node_fault` |
| Every pull place is taken (never waited for), or another start's pull did not land by this start's deadline | `node_busy`, the origin, retry after 1 s |
| A manifest or lower manifest could not be fetched | `node_fault`, the origin |
| A placed create still waiting at its deadline, or cancelled while waiting | `expired`, `cancelled` |

A busy pull is not a verdict: a place frees when a pull lands, and the scheduler weighs the origin on this node, not the node.

## Node side: create by restore

A create by restore names a checkpoint: a template's startup checkpoint for this node class, or a
tenant's snapshot. It runs the boot's steps in this order:

1. Steps 1 to 4 of a boot: the instance, the receipt checks (tenant, source, `not_after`), the attempt registry, the lock.

2. **Where the start names a registered template the node does not hold, check the descriptor before any fetch**, from
local state only, in this order: its CPU template is one this node qualified (`infeasible`); its agent speaks a wire
major this node speaks; this node's restore format reads the descriptor's (`infeasible`, the artifact as subject). A
startup checkpoint refused here answers `snapshot_not_restorable`.

3. Step 5 of a boot, with the checkpoint's closure fetched alongside: the node pulls the template on one thread and fetches
the closure on a second. The fetch ahead repeats the check of item 2, and its errors are only logged, since the resolve of
item 6 makes the refusal. Both give up at the attempt deadline. A held template starts neither.

4. Steps 6 to 8 of a boot: preflight, dedup, the room under the warm ceiling.

5. Resolve the network policy, build the row and settle the source.

6. **Check and resolve the checkpoint**. For a startup checkpoint: the VMM format of an artifact the node holds is one this
node reads, the check of item 2 passes again, and its compatibility fingerprint equals the one derived from the template the
node now holds; any refusal is `snapshot_not_restorable`. Then the resolve: the check once more, the fingerprint, and a
fetch of what the node does not hold (the fetch ahead usually left nothing). The checkpoint's template must equal the
request's (`invalid`).

7. Apply the checkpoint's toolkits, pin the origin reads until the row names the checkpoint, issue the owner lease, plan the
launch, hold the decoded image, resolve the memory source and admit in the launch ledger (step 9 of a boot).

8. **Write the `restoring` row** in the admitting transaction (step 10 of a boot).

9. Start the memory source and the root backing the checkpoint needs ([node/memory/layers.md](../node/memory/layers.md)).

10. Set up the network slot and open its admission (step 11 of a boot), with the forwards of the live mounts, whose servers run
by then. **A restored guest runs on from its first instruction**, with the connections it had open or was about to make, so its
gates are open before its VM exists: a packet that a closed gate drops is sent again a second later at the earliest. A refusal
ends the restore before a VM is paid for. Then call the VMM driver's restore, reconnect I/O, give the SDK daemon its
credential, and resume the guest. A guest that boots over a checkpoint's disks is admitted once its agent answers, before
anything of its own runs.

11. Wait for the guest; its hello carries the restore's seed (new randomness for the guest's RNG).

12. Once the egress worker serves the admission and the guest has its mounts (step 17 of a boot), run the guest's `after_restore` hook where
the checkpoint names one ([guest/linux-agent.md](../guest/linux-agent.md#hooks)), so the hook finds what the application uses. A warm
build restored from a checkpoint, and every restore of a warm row (a frozen thaw included), does not run it: it records the
hook **owed** (`after_restore_owed`), and the take that hands the sandbox out runs it (step 6 of a take). A cold-booted
build owes nothing.

A restore starts neither the application nor the hooks: both live in the memory. The checkpoint names them beside its files
(`start.json`: the template's declared start and hooks, and no variable of the sandbox's environment), and it is published with them. The new
row keeps them, so that a later pause of its disks alone, on whatever node it runs, is resumed by a boot that starts the same
application under the same hooks. A sandbox booted from its template has them from the template. A `start.json` that does not read refuses
the restore before a VM starts.

The failure rows of the boot's steps 11 to 20 apply. The guest's memory pages are fetched in none of these steps: the memory
source the launch starts serves them.

The answer carries `served_from: snapshot`. While the remote process reports the host's ublk devices
nearly all taken, a restore that would open one of its backings is refused as retryable (`node_fault`), to be
placed on another node; one that stands on what the node holds, or may lay out, runs.

## Warm stock build

Warm stock is an ordinary sandbox built by a create that carries a warm key ([node/warm-stock.md](../node/warm-stock.md)).

1. The build runs the steps of a boot or a restore with egress withheld, or open under the create's
network where the warm specification says `network_open`.

2. The guest is probed once after its application is up.

3. The node commits `warm` with no business deadline and records `ready_at`. The VMM's exit watch
is armed.

## Take

A take is the first step of a create when the scheduler finds idle stock of the warm key. A node
that states no room at a provider whose volumes the create names is not asked. A take runs on the
stock's node:

| Step | Action | On failure |
|---|---|---|
| 1 | Compare the target instance | Refused `owner_unavailable`, retryable |
| 2 | Mark the take's operation running in the warm index. A second delivery in flight gets a retryable refusal. A committed take answers the sandbox it took. | — |
| 3 | Validate tenant, key, shape, policy, effective network, DNS servers and live mounts with each provider's room | `no_warm`, costs nothing |
| 4 | Move one sandbox from idle to taken by compare-and-swap in the warm index; pick again if it ended, at most 3 picks | `no_warm` |
| 5 | Under the sandbox lock: acquire the live mounts' servers; keep the stock's open admission where the take's network digest equals the stock's and it forwards no live mount and serves no toolkit, otherwise close it, bind the request's policy and open a new admission; hold toolkit images; have the guest mount; bind labels, lifecycle and a TTL counted from the take | Room or toolkit failure: give the stock back (unpick). Any other failure: destroy the taken sandbox |
| 6 | Tell the guest its memory guard and its rest, where the take names them. Then, for a take that owes a hook, names an environment or asks for an application restart, in this order: record the configuration intent in the row; deliver the environment (with a restart and no hook it goes with the restart alone); run the owed `after_restore` hook, on **every** take of stock that owes it, running or frozen, with or without a restart (key `<op>:after_restore`, reason `restored`; 60 s for a take of running stock without a restart, else the lesser of 60 s and the budget left), which so sees the caller's variables; restart the application with its readiness check where the take asks. The commit clears the flag and the intent | An aborting hook or a failed restart: destroy the taken sandbox; the caller goes on with a create |
| 7 | Check the take's budget once more: a take ready after it is destroyed and answers `budget_exhausted`. **Commit `running` and the take's operation in one write**. The commit changes the stock's `creating` route to `running`, which wakes a request that followed the take's answer | — |

A take of running stock needs no VM admission and works at any host pressure. A take of frozen
stock restores the stock's checkpoint under the restore gate and in a place of the starts lane, within the caller's budget; its resume
journal records the take's operation before a VM starts. A take in flight is never cut short at its node: before the exchange of
step 4 it has changed nothing, and from the exchange the sandbox is the caller's; a caller that left before the API server
published the take's answer has the API server kill the sandbox it took. A take whose operation was cancelled before step 4's sandbox was locked gives it back and takes nothing. A failed take does not fail the create: the caller goes on with a
create placed on a node, under an operation of its own where the take was sent and not answered.

## Cancel a create

`cancel-create` reaches an attempt by its sandbox ID:

1. Cancel the running attempt and any fork child of that ID. A resume or a rollback of a sandbox that became ready is no
attempt of its create: a cancel that comes late ends neither.

2. **Record the cancel** before waiting for the lock. The record lives until
`create_operation_lifetime_secs` plus `max_create_budget_secs` have passed.

3. Take the lock and read the row. A row still `creating` or `restoring`, or `quarantined`, is
ended: answer `ended`. A frozen stock build not yet ready is destroyed: `ended`.

4. A row that became ready answers `ready` with its record. Ending it is a kill.

A cancel or a query of a take finds the sandbox by the take's operation, whatever ID the stock was built under: a cancel waits for a take in flight and answers
`ready` for the sandbox it took, and a query answers `creating` while the take runs.

A cancel for another incarnation answers `ended`: that incarnation's runs died with its host.

## Dedup across a restart

| Request | Dedup key | After a restart |
|---|---|---|
| Managed create | The attempt's sandbox ID; the placement operation (unique in the shard) | A `running` or `warm` row answers a replay as `ready` with its stored `served_from`. A row in any other state answers `409 lifecycle_conflict`. |
| A create that a restart interrupted | A cancel record that names the placement operation and the end | The row is ended, the VM killed, and a redelivery refused. A query of the operation answers `failed`: class `host_fault`, code `cancelled`, when no VM of the attempt was ever recorded (no VMM was adopted and the row names no backend ID); class `ambiguous`, code `ambiguous`, when one was, because tenant code may have run. A row left `quarantined` answers `ambiguous`. |
| Standalone create | None: a fresh ID per request | A lost answer leaves a sandbox for its TTL. |
| Take | The take operation (unique in the shard) | A replay answers the sandbox it took |
| Lifecycle mutation | Operation and semantic digest | A replay answers the recorded result; another digest answers `idempotency_conflict` |

A replay compares the semantic digest only. A fresh transport `request_id` or a renewed access
expiry does not change the operation.

## Transition table

| From, command | Fence | Commitment point | After success | Process death before the commitment point |
|---|---|---|---|---|
| none, create (boot) | Target instance; `not_after`; cancel records in the admitting transaction | The `running` commit | `running`, `201` | Control: recovery ends a `creating` row and records it cancelled; the VM is killed. API server: the attempt stays unknown; the charge waits for the budget; the stray reaper kills a ready orphan. VMM: the driver call fails; quarantine or unwind as step 13 says. |
| none, create (restore) | As boot, plus the source descriptor checks | The `running` commit | `running`, `201` | As boot; a `restoring` row is ended, not recovered |
| `warm`, take | Target instance; the warm index compare-and-swap | The `running` and take commit | `running`, `201` | Control: recovery reads the take journal; stock with an unfinished configuration intent is destroyed |
| `creating`/`restoring`, cancel-create | None | The cancel record | `ended` | The cancel record survives a control restart; the admitting transaction reads it |
| `creating`/`restoring`, kill | None | The `ended` commit | `ended` | As kill ([delete-expiry.md](delete-expiry.md#kill)) |

Resource release: every guard released before step 14 gives its resource back at once. After
step 14, a kill or unwind releases the charge, the launch and the network only after the VMM exits
([README.md](README.md#logical-completion-and-physical-release)).
