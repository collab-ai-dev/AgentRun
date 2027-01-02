# Node facts in the control plane

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | How control-plane processes learn about nodes: facts by lifetime, who dials whom, stream limits, state reports and liveness, the roster and the directory, peer discovery served by API servers, incarnation fencing, retirement, liveness evidence and quota reconciliation |
| Owner area | control-plane |
| Depends on | [contracts/fact-plane.md](../contracts/fact-plane.md), [control-plane/store.md](store.md), [node/admission-and-capacity.md](../node/admission-and-capacity.md) |

## Facts by lifetime

Identity and admission are durable rows in the control store. Capacity, pressure and holdings travel as **state reports** on a stream; the sandbox roster
travels as deltas protected by a set digest. **A consumer dials the node and the node streams back; no dynamic fact passes through the store or Redis.** A
lost stream drops the node's state, offers and range hints at once, so no consumer places on a stale copy; the API server keeps the node's last roster until
the next reset replaces it.

## Who dials whom

Discovery is the admitted node list in the store: each row names the incarnation, the node tag and the fact address. Every consumer dials with the node control
token, read from its keyring at each dial.

| Consumer | Process | Service | Per node | Uses | Reads sections |
|---|---|---|---|---|---|
| API server | Every replica | `NodeFacts.Subscribe` | 1 per replica | Owner directory, the nodes a list asks, peer discovery, obsolete-run checks, mounts | host, mounts, range provider |
| Scheduler | Every replica | The placement channel | 1 per replica | Candidates, fairness usage and capacity, warm stock for takes, the planner's starts under way and free disk | totals, tenants, host, counts, holdings, images, warm, disk, mounts |
| Reap master | The admin worker's tenure holder only | `NodeFacts.Subscribe` | 1 | Contact evidence, deadline mirror, quota roster, warm controller | host, warm |

A node admits at most `2 × (M + 2 × ceil(M / 4)) + 4` streams of both kinds, where `M` is `node.consumer_replicas` (3): two per replica that can be up at once
in a rolling update at a 25 % surge, counting the replicas it replaces. The reap master redials 2 s after a stream ends. The scheduler redials
after 1 s, and doubles the pause up to 15 s while the node takes no channel, 25 % to either side; another address or incarnation is dialled at once. The API server redials after 2 s, and doubles the pause up to 15 s while the node takes no stream, 25 % to either side. Both
dial at most 64 nodes at a time, and a replica that starts above 256 nodes spreads its first dials over one second. Every fact stream opens at cursor 0 and starts with a full roster reset.

**One loop reads every fact stream** (`agentrun-fact-wire`). It ends the stream and dials again:

- on an inventory whose node tag is not the tag that the registry binds to the node;
- on a roster that comes before the first state report, one that does not follow the last, or one whose digest does not match;
- when a state gap is not repaired by a full report within three beats;
- in the API server, when the node sends nothing for three beats. The reap master keeps such a stream, because its silence is evidence of a lost host.

## State reports

One publisher builds the node's state for every stream: at every beat (`node.heartbeat_interval_secs`, 5), and when what placement goes by moves (the room held or
offered, a tenant's part of it, the drain, the pressure, the queue, the warm stock), from memory and at most every 5 ms. What the node holds, its free disk (stated in steps of 64 MiB), the busy share of its CPUs and the depth of its start stocks are read at the beat, beside
the publisher, so a slow read delays no report. Each stream sends the state it finds when it reads it, encoded against its own last report, so a burst between two reads
is one report. **The capacity revision** rises where a create refused for want of room could succeed now: with each change of the held room, where offered room is
given back, and with each change of the host's standing. Room set aside for an offer keeps it, and is told all the same: a scheduler asks a node that refused it
again when the revision rises, so an offer must not send every refused create back to a full node. The capacity revision and the queue revision, which rises with each offer
made or ended, name a room together. The capacity revision counts from the milliseconds since 2026-01-01 times 2^20, above a floor the node database keeps ahead of it, so a daemon that restarts under one incarnation never states a lower one. **A consumer treats a node whose last report is older than three
beats as not live.** On a gap the reader asks for a full report, keeps placing with the node's last state meanwhile, and ends the stream when the full report does not
come within three beats. The scheduler also checks that committed plus offered fits allocatable and that the tenants hold what the totals commit; a report that
fails detaches the node. The node computes the digests of its tenants, holdings and warm stock once per state; each reader
moves its digest by the entries a report names, keeping each tenant's entry hash, not what it holds. Holdings keep each template's name once per process (16 bytes per
holding).

**One shared map.** A node's tenant map is a sorted map kept as sorted chunks of at most 32 entries, each shared by a counted
pointer: a change copies the one chunk it touches and the chunk list, a chunk of 8 or fewer entries merges into a neighbour it fits
into, and two copies compare by skipping the chunks they still share. The node store's ledger, the placement actor, the state
publisher and every connection hold the same map: the ledger builds the next occupancy by one tenant's entry, the actor checks the
breakdown only for the tenants that moved, and each connection encodes the tenants a change moved from the chunks two states no
longer share. A state section a change did not touch is the very same shared value, so a connection tells an unchanged section
by pointer, and a beat costs one comparison a section. Evidence (sandbox-lab): from a charge to the reports of three connections
40-42 µs to 3.8 µs at 200 tenants; a create's commit 89-95 to 44-49 µs (M-354).

**Template holdings.** A node reports each registered template whose identity resolves (one that does not is left out, with a
warning), whether held whole or at its head ([node/remote-process.md](../node/remote-process.md#pushed-templates)), each flag
computed on its own: `encoded` (the remote plane holds every object of every image of its root), `realized`
(every image has an entry in the realization index), `head` (each image encoded, realized, carrying its bootstrap inline, or
its head job filled here), `hot` (`head`, and every wanted hot entry of its startup checkpoints held within the budget),
`flat_disk` and `flat_memory` (only for templates the push names: over that target's startup checkpoints of this node's class, a
disk laid out and a memory decoded; false where the class has none). A template with no remote root has every flag false. The
holdings revision starts at 0 and rises by one only when a rebuild (at a registration, a forget, after each realization
decode) changes the set; placement reads the holdings through one atomic pointer.

## The roster and the directory

Each replica keeps every node's roster as a set of 16 shards, each shared until written, and installs each delta into its **owner directory**. The set counts each
tenant's entries: all of them, and those that are not idle warm stock. **The roster keeps what the node said; the directory publishes only what the node may say**
([who writes the directory](anchors.md#writers)).

A lost stream leaves the last roster in place. The reset that opens the next stream is compared with it, so a sandbox that ended meanwhile is removed then. An
incarnation that leaves the node table takes its roster and all its directory rows with it. Readiness waits for no stream: until a roster is read, its node may hold
any tenant. A list asks the nodes whose roster holds something of the tenant. One that must be whole, as [the E2B facade's](../contracts/e2b-facade.md#list-rules),
asks a node without a live stream too: a sandbox may have come there since.

## Peer discovery

API servers serve the discovery that lets remote processes find holders ([artifacts/remote-reads.md](../artifacts/remote-reads.md#peer-discovery)):

1. A node's facts carry its provider inventory. Each replica keeps an index of them all, from a digest to the nodes that state it, fed by its own fact streams. A new
statement of a node writes only the digests that changed. The end of a stream withdraws what the node stated, and so does a statement sampled more than 5 s ahead of the
replica's clock. The index has no limit on the number of nodes, takes no lock of placement, and holds at most 1,024 digests of each kind for a node.

2. A node posts its interests to `POST /internal/v1/artifacts/ranges:discover` with its node identity, every 2 s give or take a tenth (at most 64 a request). While the
cell does not answer, the pause doubles up to 30 s. The replica checks that the caller's peer key is the one its incarnation registered.

3. The replica answers hints per interest: at most 8, rotated across equal providers. It leaves out the caller, a draining node, a node with no read permits or buffer, a
statement past its validity, and a node whose artifact binding for the digest differs.

4. The answer also carries the cell's members, 128 a page: the admitted incarnations that registered a peer endpoint. The members have a generation, a digest of the list,
so every replica that holds the same members names them alike. A node sends the generation it holds, and while it is the cell's, the answer lists nobody and only renews
the 120 s for which the members hold.

5. A draining node stops being hinted at once and stays a member until it holds no live sandbox and keeps no checkpoint.

**No read waits for discovery**: when it fails, origins and unexpired hints stay usable, and members expire within 125 s.

## Incarnation fencing

Every fact belongs to one exact `(node_id, instance_uid)`; the incarnation is a UUIDv7, so a later boot sorts after an earlier one.

| Place | Check |
|---|---|
| Registration | Registering an incarnation withdraws every other admitted incarnation of the node ID in the same transaction; a withdrawn incarnation cannot register again |
| A registration the store lost (a restore, a failover without the last commits) | The node's next read of its peers or of a policy catalog, or a refused commit, is answered `409 node_registration_required`, and it registers again. The API server reads the registry once before it says so, as its table may only be behind; a withdrawn incarnation is never told so |
| Opening inventory | A stream whose inventory names another node or incarnation is dropped |
| Each report | A report whose identity differs from the inventory is refused |
| Scheduler | A fact from an incarnation the membership does not name is dropped; an inventory older than the one held is refused |
| API server and reap master | A stream whose incarnation leaves the admitted list is cancelled |

## Retirement

An operator retires an incarnation with `DELETE /internal/v1/registry/nodes/{node_id}/incarnations/{instance_uid}` on the store: `admitted` goes false and the row stays
as a tombstone, so a late registration by that process is a conflict, and the notices owed to it are deleted. **Silence never retires a node.** Until retirement, a
silent admitted node holds nothing and is a candidate for nothing.

A retirement cannot be taken back, and one that names the wrong host ends its moved sandboxes. So it answers what it does to the sandboxes that the store holds there: how many end (`ends`), are restored from a
replica (`restores`), or go back to their archive (`pending`). Where any ends, it is refused `409` with these numbers until the call says `?confirm=true`.

Retirement is the operator's statement that the host's runs are gone, so it settles every anchor at the incarnation
([D-20](../decisions/register.md#deviations-from-sandbox-lab)):

| Anchor at the retired incarnation | Outcome |
|---|---|
| `Active` with a replica | The replica round restores it elsewhere ([workers.md](workers.md#replica-restores)) |
| `Archived` | Unchanged; a resume places it on an admitted node |
| `Active` with a replica that nobody can read any more: its record is released, or every node that kept the only copy is retired | As one with no replica |
| `Active` with no replica and nothing pending | The [retirement round](workers.md#retired-hosts) writes its tombstone, reason `host_lost`; a read then answers `410 gone` and says that the machine was lost |
| `Active` with a restore there that was not confirmed | The [settler](workers.md#pending-resume-settler) takes it back: the sandbox is `Archived` again |
| None (a sandbox its node never anchored) | Nothing to write: once the node leaves the view, resolution answers `404` |

An incarnation that a later one of its node replaced lost its guests too, but no round ends them: the node itself says so of each once it is up again.

Retire an incarnation only when its host is gone or powered off: a retired node that comes back is refused, and its runs are obsolete.

## Liveness evidence

The reap master records each frame from a node as contact evidence in memory and writes it to the store every 30 s. To probe a node it sends an `ack` on the stream it
holds and waits 5 s for the next frame. A stream whose identity was never verified gives no death evidence. To a node with no such stream it opens a connection of its own instead, and asks the API servers
when they heard the node ([control-plane/workers.md](workers.md#lost-node-reap)).

## Quota reconciliation

Only the reap tenure holder reconciles approximate quota. Each round:

1. Take the admitted incarnations from the registry.

2. Keep those whose stream on this holder has received its inventory, a state report and a roster reset, and has spoken within three beats.

3. **Write nothing when that set is empty.**

4. Count unique sandboxes per tenant from the anchor table: every sandbox in the live rosters, plus archived anchors, less deleted anchors.
   The rosters are those of the moment of the write, read again behind the store's answers: a write replaces the counter, so each sandbox
   started since an older roster would lose its charge, and each one ended since would keep it.

5. Write the count of **every** tenant with an approximate quota to Redis under the tenure fence, zeros included. A tenant whose
sandboxes all ended between two rounds appears in no roster, and its counter is what refuses its next create. The tenants come from
the policy snapshot: without one, nothing is written. A round trip carries 256 counters, and one that fails is sent once more.

A node admitted and not live holds nothing, so its tenants' quota is released at the next round. Once it speaks again its sandboxes are back before a round
counts them, and a tenant at its quota is over its bound until enough of them ended. One of them may be an attempt whose create went on to another node: no
charge covers it, and its kill follows the node's first word ([lifecycle/create.md](../lifecycle/create.md#strays)). An anchor whose tenant differs from the tenant its sandbox ID encodes
fails the whole round.

## Invariants

1. A fact is bound to one exact incarnation.

2. A consumer decodes nothing before the opening inventory.

3. A roster view changes only after the staged digest matches, and a reset never moves an initialized view backward.

4. A reader applies a report only to the state its base names.

5. A lost stream drops every fact about the node's condition.

6. Dynamic facts never enter the store or Redis.

7. Quota reconciliation counts only live admitted streams and writes nothing with none.

## Failures

| Failure | Behavior |
|---|---|
| The node refuses for its stream limit, or another fact wire version | The consumer redials after its delay |
| A roster digest mismatch or gap | The API server and the reap master redial for a reset |
| A state gap | Ask a full report; keep the last state; end the stream after three beats without it |
| The consumer's queue is full at the node | The node ends that stream only |
| A malformed frame | The consumer ends the stream without applying it |
| The node's inventory changes | The node ends every stream; consumers reopen |
| A node whose beat is half a beat overdue | It gets wait tickets only, no direct create and no take, until it speaks |
| A node silent for `placement.node_silent_beats` | It leaves candidates, fairness, quota and takes; its identity row stays |
| The reap master changes | The holder's streams close; the next holder opens its own |
