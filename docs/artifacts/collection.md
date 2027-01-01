# Collection

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | How durable origin objects are deleted: the collector and its tenure, roots and claims from every referrer, the condemnation protocol, node acknowledgments, deletion authority, the fenced delete by physical copy, the delayed old collector, modes and the rollout of destructive collection, and node-side collection |
| Owner area | artifacts |
| Depends on | [artifacts/README.md](README.md), [artifacts/publication.md](publication.md), [control-plane/store.md](../control-plane/store.md#artifacts), [contracts/node-control.md](../contracts/node-control.md) |

## The collector

`agentrun-collector` is the only process that holds credentials that may delete from a durable
origin. It never reads an object body. It is stateless: its state is its tenure, its condemnations and
the copy rows in the control store.

| Setting | Default | Meaning |
|---|---|---|
| `collector.mode` | `dry_run` | `dry_run`, `observe` or `enforce` ([Modes](#modes-and-rollout)); the configuration file refuses `enforce` for now |
| `collector.interval_secs` | 600 | The round period. After a claim of the tenure that the store did not answer, the next round begins 5 s later |
| `collector.lease_ttl_secs` | 60 | The origin tenure's lease; renewed every third of it |
| `collector.min_object_age_secs` | 86400 | A backstop: a copy whose upload (the origin's last-modified time) is younger than this is never a candidate. The release of a record does not restart it: a copy older than this whose last record was released is a candidate in the next round |
| `collector.max_candidates` | 10000 | Objects a round condemns at most, each with at most 256 of its copies, the oldest first. The next round goes on after the last of them |
| `collector.call_timeout_secs` | 20 | Every store and node call. Above the 10 s after which the store sends no statement of a call, so a round that took long is answered and not guessed at |
| `collector.delete_concurrency` | 16 | Deletes in flight |
| `collector.node_concurrency` | 16 | Nodes asked at once |
| `node_addresses.require_tls`, `.allowed_cidrs`, `.require_name` | By the store's transport, none, `false` | Where a node may be, asked at each dial ([security/isolation.md](../security/isolation.md#transport-between-processes)). A node outside does not acknowledge, so nothing is deleted while it is admitted |

## Physical copies

**Every upload of an object writes a physical copy under a key no other upload uses**:
`objects/<name>.<copy>`, where `<name>` is the object's content or assigned name and `<copy>` is a
UUIDv7 the uploader mints. The control store records each copy in `artifact_copies` (origin, copy
key, object, state). A record that reaches an object names the copy it reaches. The copies a ready
artifact's record names are exactly the `copies` of its root, so a reader that holds the root needs no store call to find them.

| Copy state | Meaning | Who moves it |
|---|---|---|
| `present` | Uploaded and named by a record | The ready transition, which inserts a `present` row for each copy its request names as new |
| `condemned` | No record reaches it; an `enforce` condemnation took it (a key the origin lists and the store has no row for, an upload never made ready, gets its row from the condemnation that takes it) | The collector's condemnation, in a store transaction |
| `lost` | The origin was found without it ([Copies the origin lost](#copies-the-origin-lost)). Nothing leaves the state | A node's report, or the collector's comparison |
| `deleted` | A decision doomed it. Its delete is sent, or is about to be | The decision, in the store transaction that commits it and before the first delete |

A publication of an object the origin already holds reuses a `present` copy: the ready transition,
in the store transaction that writes the record, checks that the copy is still `present` and adds the
reference. **A reference is never added to a `condemned` or `deleted` copy**: the transaction is undone and answers
`stale_copies` with the objects concerned, and the publishing node uploads a new copy of each under a new key and asks again
(tests `a_commit_that_names_a_taken_copy_is_told_which_and_writes_nothing`, `a_bind_waits_for_the_condemnation_that_takes_its_copy`).

**Rows first, the question last.** A transition that names copies, those it calls new included, writes and locks their
rows in key order; so does a condemnation, and only then does it ask, in a new statement, what a record reaches. For each
copy one of the two is first. Either the condemnation sees the committed record and puts the copy back, or the transition
finds the copy condemned and is refused. No third order loses an object, whatever the isolation level.

## Copies the origin lost

A `present` row is what lets an upload be skipped, and the bytes can go without the store: a lifecycle rule of the bucket, a clean-up by hand,
a bucket or a store that was put back to an earlier day. Two finders move such a row to `lost`, which no lookup answers and no transition binds, so the
next publication that has the object uploads it. A wrong report costs one upload.

- **A node** says so when the origin answered "not there" for a copy it asked by its exact key (`copies:missing`,
[contracts/node-control.md](../contracts/node-control.md#node-to-cell-calls)): for an object of a restore, a root or a chain document, each copy once, those of
one second in one call, and again only where the cell did not take it. The store takes the word for this and for no delete.

- **The collector compares, once a day** and at its first round, in every mode: it walks the whole origin beside the store's `present` rows, both in the order of their
keys and a page of each at a time. A row whose copy the walk did not meet is lost. Rows of the last hour are left out: their
uploads may have ended after the walk passed them. An origin that lists nothing at all while rows name copies is refused as the wrong place, and marks nothing. A comparison that fails
is done again by the next round.

It names the first 100 lost copies in its log, and the artifacts that may name one: those that name an object of which a copy was found lost after they were ready
(`GET /internal/v1/origins/{origin_id}/lost-artifacts`, `agentrun_collector_artifacts_with_lost_objects`). Nothing repairs those: a template version is
published again, a checkpoint is published again by a node that still holds it.

## Roots and claims

A copy is reached when any of these names it:

| Referrer | Where the claim lives |
|---|---|
| A record in `staging`, `sealed`, `ready` or `held`, by the objects bound to it | The control store |
| A record released less than an hour ago: an API server may still answer a start from it | The control store |
| A template version's layers and startup checkpoints | The control store |
| Every image of every tools release, a retired release's too | The control store |
| A replica on an anchor; an archive | The control store |
| A pending or selected memory encode's parent chain | The node that holds it (its answer) |
| A device a node's remote process serves, a hold's device record, a kept copy, a checkpoint's lineage chain | The node that holds it (its answer) |
| A restore or a fill in flight | The node that runs it (its answer) |

The collector computes its roots from **every** referrer, devices included: a node's answer to a
condemnation names every candidate it may still read for any of its own referrers.

## The condemnation protocol

One round, while the collector holds the origin's tenure:

1. **Tenure.** Claim or renew the origin's tenure (`collector:<origin>`); the store answers the holder,
a monotonic fence and `lease_until`. A holder is one process: its name is the worker's ID and the
process's start, so a restarted collector, a `--once` run included, is another holder and waits for the
lease of the one before. No collector gives its tenure back. As the admin worker does
([control-plane/workers.md](../control-plane/workers.md#cell-tenure)), a collector refuses a lease whose
remaining time at the claim's send differs from the asked TTL by more than 2 s, beside the time the
answer took: that round collects nothing. The held lease ends no later than the TTL after the send.

2. **Condemn.** Finish the origin's unfinished condemnation, or record a new one: walk the origin's
copies in the order of their keys, keep those older than `min_object_age_secs` (measured from each copy's upload to the time the walk began), drop what a store record reaches, and take at most
`max_candidates` objects, each with the copies taken. The walk holds one page of the listing in memory and leaves 100 ms between two list
calls, so its cost to the origin is a rate and not a burst. It begins **after the last object of the round before** and starts again
at the first key when it came to the end: objects that nodes go on claiming keep no other out (test `objects_that_stay_claimed_keep_no_other_out`). The place is in the collector's memory; one that starts anew
begins at the first key. The store records them in one transaction under the tenure fence. In `enforce` it moves the copies to `condemned`,
drops every object a record reaches by then, and moves the origin's released records (at most 2,000, released more than an hour ago) to `purging`.
In the other modes it writes the condemnation alone: a rehearsal refuses no publication.

3. **Deliver.** Send the condemnation to every admitted node incarnation, at most `node_concurrency` (16) at once; an answer
from another incarnation than the one asked counts as none, and an answer is kept for the rounds that follow, so nodes that are never all reachable at once still end a condemnation. Each node **records it before
it answers**, with the candidates it may still read ([On the node](#on-the-node)). From the record on, a node reads no condemned
copy from the origin: a restore that would read one asks the control plane for the artifact's
current copy.

4. **Decide.** Ask the store to decide, with answers from **exactly** the admitted incarnations: the
doomed objects are the candidates that no node may still read. Their copies go `deleted` in the decision, and what a node may still read goes back
to `present`.

5. **Delete** (in `enforce`): read the admitted incarnations once more and ask each that the decision did not hear; what it
claims is left out. A node that registers later has the condemnation with its registration. Then delete exactly the copies the
condemnation names ([Fenced delete](#fenced-delete)) and mark the condemnation purged, which moves its records to `purged`. A delete that failed holds up nothing: the copy
stays `deleted`, and the next round that lists it condemns it again. A round that lost its tenure or its lease on the way purges
nothing, and the next one sends the same deletes again.

6. **Tell.** At the end of every round, tell every admitted node the latest purged condemnation, so it
forgets its record of that one and of every earlier one of the origin: the store records a condemnation
only once the ones before it are purged, so a node that missed a telling is caught up by the next.

A node that does not answer delays its origin's collection and nothing else. **No elapsed time
authorizes a delete**; the minimum age is a backstop. A switch to a lower mode gives up an unfinished
condemnation of a higher mode without deleting: its `condemned` copies go back to `present`, or lose the row the
condemnation wrote, and its records back to `deleting`. A copy that a decision doomed stays `deleted`, since nothing says how many of its deletes were sent.
The state of the artifact records follows: a released record goes `deleting`, an `enforce` condemnation of its origin moves it `purging`, and the purge moves it `purged`,
whether its objects went or other records share them. A record that named no origin goes to `purged` when it is released.

### On the node

A node claims every candidate, by its key and whatever its copies, that any of its holders names. One list of holders serves the
claims and every reclaim of the node's own stores ([Node-side collection](#node-side-collection)):

| Holder | What it names |
|---|---|
| `run` | The closure a VM's devices are served from: every copy its root grants, and what each chain document of its memory, its disks and its images names. The VM's directory keeps it, so a guest keeps its claim when its checkpoint is released and when the daemon restarts |
| `checkpoint` | The same closure of every checkpoint the node keeps |
| `cut` | The chain a root-disk cut's hold stands on, and its result until the origin has it |
| `head` | A rootfs head's objects and the layers below them |
| `image` | The layers of the chain a decoded image is the realization of, which a capture over it references by name |
| `toolkit` | The toolkit images of the node's sandboxes and checkpoints, and those a start, an export or a move used in the last hour ([node/toolkits-and-exports.md](../node/toolkits-and-exports.md#captures-restores-and-moves)) |
| `memory_base` | What the chain of each memory base names that a checkpoint was published over in the last hour: the next publication over the base names those objects again |
| `memory_encode` | What the chain names that an owed encode of a memory lies over, and the chain it selected; then, for a checkpoint whose memory is such a chain, that chain |
| `publication` | The copies a publication's root binds, the images of its toolkits, its root, and, while it owes work, the chains its encode reads and every object that encode wrote |
| `custody`, `import` | What an import from a peer installed |
| `read` | Everything a read of an origin asks for, while it runs: a fetch, a fill, a decode; a start's whole closure, from before its first read until its checkpoint is on record |
| `file` | An object, a root or a decoded image among the files of the node's own stores: what a node published stays claimed until the sweep takes its files, half of `lifecycle.terminal_retention_secs` after the publication's end |

`agentrun_condemnation_claims_total{holder}` counts the claims by the first holder that names each. A case in the node's tests gives
the node one of each and nothing else (test `every_holder_s_objects_are_claimed`).

The node gathers the claims **without holding its gate or a sandbox's lock**, so a large node does not stall its restores while it
walks. The condemnation is *pending* for the whole walk: the reads under way when it began and every read admitted since are
remembered in it, also those that end meanwhile, and all of them are claimed when the answer is fixed. The walk reads the holders in
an order in which nothing is missed when a name passes from one to the next (a run before the checkpoint its capture leaves).

**A holder whose record does not read ends the answer with an error that names it.** It is never taken for "no claim": the node
holds no condemnation then, the collector waits, and `agentrun_condemnation_holders_unreadable` is 1 until the record is mended.

From the answer on, the copies of a candidate the node did not claim are **untrusted**. Every read the node makes of an origin passes
one check, whoever asks it, and is judged by the copies it names, those only a device would read included: a start that names a
condemned copy is refused, retryably, and asks for the artifact's current copies; a start that names another copy of the same object
runs. Candidates of an `enforce` condemnation are refused; those of an `observe` one only counted. With no condemnation a read costs one
lock and one insert, and the restore of a checkpoint the node holds reads no document for it.

A condemnation that was **decided before the node had it**, which a registration's answer carries, is held with no claims: the copies
are being deleted, and a claim would only make the node trust one
(tests `a_decision_taken_without_the_node_is_claimed_by_nothing_it_holds`, `a_registration_s_condemnation_is_held_by_the_copies_it_takes`). A condemnation the node holds that does not read trusts no copy at
all until it is purged.

The node reports condemnations held, condemned reads refused and condemned copies touched; enforcement waits for the last to stay at
zero.

## Fenced delete

A delete is fenced **where it lands**:

| Rule | Mechanism |
|---|---|
| A delete names one physical copy | The origin's key holds the copy ID: a delete of `objects/<name>.<c1>` can never remove `objects/<name>.<c2>` |
| A deleted copy never comes back under its key | A republication writes a new copy key; the store never references a condemned copy |
| A stale collector stops | Before each batch of at most `delete_concurrency` deletes, the collector reads its tenure; it sends no batch once its lease has less than a third of its TTL left, or once another holder's fence is higher |
| A delete of an absent key | Answers success: the copy is gone either way |

Where the origin supports a conditional delete (an entity tag or version), the collector may also send the
copy's tag; a mismatch answers "not deleted" and the copy stays `deleted` for the next round.

### The delayed old collector

| Step | What happens | Why no data is lost |
|---|---|---|
| 1 | Collector C1 condemns copies, including `K.c1`, decides and starts deleting | `K.c1` is `deleted` in the store: no record reaches it, and no new reference can be added to it |
| 2 | C1 stalls past its 60 s lease | — |
| 3 | C2 takes the tenure with a higher fence, sends every delete of the condemnation again, purges it and tells the nodes | `K.c1` is gone from the origin |
| 4 | A node publishes `K` again; the store refuses to reference `K.c1`, so the node uploads `K.c2`; its record becomes ready | `K.c2` is a new key |
| 5 | C1's late delete of `K.c1` lands | It deletes nothing (the key is already gone), and it cannot reach `K.c2` |

The ready record names `K.c2`, which exists. An acceptance scenario drives this sequence
([implementation/acceptance.md](../implementation/acceptance.md#delayed-collector-delete)).

## Modes and rollout

| Mode | Effect |
|---|---|
| `dry_run` (default) | Records a ledger of what a round would condemn, a list that repeats an earlier one kept once; moves no copy and no record; tells no node; deletes nothing. The store refuses its decision (`409`), since a decided list is one that every node holds |
| `observe` | Runs the whole protocol (condemn, deliver, decide) over its own row; moves no copy and no record; deletes nothing; every node counts what touches a condemned copy (`agentrun_condemned_object_touches_total`) |
| `enforce` | Deletes doomed copies |

A new origin is rolled out to destructive collection in three steps
([operations/runbooks.md](../operations/runbooks.md#enable-collection-on-an-origin)):

1. Run `dry_run` until its ledger has been read (the store answers one condemnation with all it took; a round that found the same as an earlier one answers that one's list).

2. Run `observe` until no node counts a touch of a condemned copy (`agentrun_condemned_object_touches_total` stays at zero) and
every admitted node answered every round.

3. Switch to `enforce`. The mode is the operator's to set; the collector keeps no count of observe rounds and refuses nothing
for the lack of one. **The configuration file refuses `enforce` for now**: a node's claims name all that its running sandboxes read, those read through a
device among them, but no cell has yet shown it under load. Rounds in `observe` must have ended first with no read of a condemned object
on any node; a claim that is missing shows there as a count, and in `enforce` as lost data.

Every shipped configuration runs `dry_run`, as sandbox-lab's does: destructive collection is an operator's step for each
origin, never a default.

## Node-side collection

A node collects its own local copies with no protocol: each remover of a chain directory frees what
only it linked ([node/disks/chains.md](../node/disks/chains.md#release)); the disk guard evicts
refetchable bytes ([node/disks/roots.md](../node/disks/roots.md#accounting-by-filesystem)); the
publication store keeps an object while any record, chain or head on the node names it. A condemnation
a node records makes it forget nothing local: it only stops reading the condemned copies from the
origin.

**Reclaiming the publication store.** Every disk object is recorded in `rootfs_objects` with a time *before* it is published,
so an object a crash left unnamed is still a candidate. A lock file at the store's root, `.disk-activity.lock`, orders the
two sides with `flock`: every disk encoder (a cut's export, a publication's disk encode, a compaction) holds it shared across its
encode and its metadata commit; reclamation takes it exclusive and non-blocking, and skips the pass on contention. A
publication's encode and a round's wait up to 10 s for a reclamation to end, since a step that fails is tried again only after
7.5 to 22.5 s, and the guest of a handoff is stopped meanwhile; a cut's export and a compaction are put off to the next pass.
Reclamation looks before it takes the lock, and leaves it alone while nothing is due or the maintenance ledger is busy:
gathering the owners reads every record of the node. A publication that owes work is an owner and no reason to wait: one that
waits for an operator may do so for days, and an origin that is down leaves every node with such jobs just when its disk fills.
It holds the chains that its encode reads, named by its order, and every object that its encode wrote, named by the record that
the encode commits in the store (`<artifact>.encoded.json`) before it lets the lock go. A row whose phase no build knows holds
what its record names too. The files of ended publications go 32 at a time under one
hold and one gathering. Reclamation runs only while no other collection runs. The lifecycle sweep
records the objects of the encode caches (`.delta-layers`, `.disk-folds`) as candidates, takes the candidates recorded more than
an hour ago, deletes each one no owner names, and prunes the cache entries that nobody used for that hour or whose object is gone.
An entry whose object an owner names stays for another hour each time: it takes no room of its own, and the next publication of
the same delta neither encodes nor sends it again. What a writer left half made (staged files, torn objects moved aside, a closure
being laid out) goes once nobody wrote to it for 24 h. A layer that an encode wrote and nothing has named yet is noted under `objects/.new-layers/`
before the store has its name, and the note goes once the encode's index names the layer; a pass that finds a note, after a
crash between the two, records the layer as a candidate. Nothing walks the store for objects without an owner: a startup
build's record of reads and of its images has none, and is used. An unfinished cut does not block
the pass. The owners are the holders of the table [above](#on-the-node) that keep a record, and a record that does not read stops
the pass, with a warning that names it. `agentrun_object_reclaim_waits_seconds{reason}` counts since when a pass has been due
without one that ran: more than 10 minutes is worth an alert. Removal deletes the object, its
`rootfs_objects` row and exactly those entries of the peer inventory; an object is never typed by its file name.

A deleted snapshot's origin node is told once. After the control store moves the record `deleting`, the API server asks the node
that sealed it to release it (`POST /internal/v1/artifacts/{id}:release {tenant_id}`), best effort; the delete answers whatever the
node does. The node drops its artifact row and the records of what a handoff exported for it. A sandbox whose row still names the
checkpoint keeps its files until it ends. The sweep then removes the checkpoint directory and its hold once no row names them. A
node that misses the release keeps the copy until the disk guard evicts it, which it may because a `ready` artifact is
refetchable. A recovery checkpoint that its anchor lets go is owed to its origin and to every node that holds a copy, as a
`release_kept_copy` notice the admin worker delivers until it is answered.
