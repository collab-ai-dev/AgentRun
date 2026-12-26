# Control plane: decisions and difficulties

| Field | Value |
|---|---|
| Status | Informative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The architecture-defining decisions of the cell's control plane (API servers, the control store, identity and ownership, tickets, the fact plane, placement and the store-side lifecycle rules), each with its problem, baseline, rejected alternatives, cost, failure behavior, evidence, qualification and reversal condition; and the analysis of the problems that were hardest to get right |
| Owner area | decisions |
| Depends on | [decisions/README.md](README.md#how-to-read-a-record), [control-plane/README.md](../control-plane/README.md), [provenance.md](../provenance.md#measurements) |

Each record keeps sandbox-lab's choice unless [register.md](register.md#deviations-from-sandbox-lab) names a deviation. The mechanism lives on the page
that the record names as its home; this page holds the reasons only.

## Shape of the cell

### CP-1. Identical stateless API server replicas

| Field | Record |
|---|---|
| Problem | The loss of one API server replica must cost only its in-flight requests, and capacity must grow by adding replicas or cells. |
| Baseline | One binary serves every public route on every replica. No replica forwards to another or reads another's memory; the only exchange between replicas is the template catalog announcement through Redis. Each cell has its own control store, tenants and node tags; cells share nothing. Home: [control-plane/api-servers.md](../control-plane/api-servers.md#one-server-every-route). |
| Alternatives | A stateful central API: one more single point of failure. A separate router binary: the same dependencies plus one more process to fail. One unbounded cell: the per-node dial cost grows with replicas. |
| Cost | Every replica dials every admitted node twice (facts and placement), so a node accepts `2 × (M + 2⌈M/4⌉) + 4` streams for `M` replicas. The per-node cost is not measured. |
| Failure | A lost replica fails its own callers. The create attempts it sent end on their nodes at their budgets. |
| Evidence | Evidence (sandbox-lab): qualification, CP-DR-01 (amended 2026-10-11) and CP-DR-11; bug 046 (the stream budget counted one stream per replica, fixed 2026-10-13). |
| Qualification | [implementation/acceptance.md](../implementation/acceptance.md#r2-managed-cell): a replica killed during a create burst. |
| Reversal | The per-node dial cost of `R` replicas bounds the cell size (sandbox-lab issue 115, open). |

### CP-2. State layered by how it is rebuilt; Redis is a weak dependency

| Field | Record |
|---|---|
| Problem | The loss of derived state may cost freshness, never ownership, termination or authorization. |
| Baseline | The node store holds runtime state. The control store holds tenants, policies, admitted nodes and tags, operations, anchors, tombstones, artifacts and templates. Redis or process memory holds directory hints, approximate quota, the deadline mirror and template announcements. Each Redis call has one deadline and degrades by the tenant's mode. Home: [control-plane/README.md](../control-plane/README.md#state-layers). |
| Alternatives | One store for everything: the store enters every hot path. Redis as truth: a lost Redis loses ownership. A silent fallback when Redis fails: an unobservable degradation. |
| Cost | One bounded Redis call for each derived read or write. Directory writes queue (at most 16,384) and no request waits for them. |
| Failure | Without Redis, directory writes queue and lookups skip the directory. A deadline row that cannot be read defers the reap: it fails closed. |
| Evidence | Evidence (sandbox-lab): qualification, CP-DR-05, CP-DR-19; invariants S-1 and S-2 (marked checked). |
| Qualification | [implementation/fault-injection.md](../implementation/fault-injection.md): Redis stopped during creates, resumes and reaps. |
| Reversal | None. A correctness path that needed Redis would break principle 2. |

### CP-3. An ordinary create writes nothing durable in the control plane

| Field | Record |
|---|---|
| Problem | Create throughput must not be bounded by the control store or depend on it. |
| Baseline | The create's operation lives in the memory of the replica that holds the caller's connection. Each attempt has its own sandbox ID, and the node keys the attempt by its placement operation ID in the row it writes. A create takes no idempotency key. Home: [lifecycle/create.md](../lifecycle/create.md#attempts-and-retries). |
| Alternatives | A write-ahead log in the API server; a keyed idempotency resource; durable create operations. sandbox-lab built and reversed two storage plans of this kind: each put a store write on every create. |
| Cost | No store call on a create. A caller's retry makes a new sandbox; the abandoned attempt ends at its budget on its node. |
| Failure | If the replica dies, the node ends the attempt at its budget (invariant C-2 of [architecture/invariants.md](../architecture/invariants.md#create)). |
| Evidence | Evidence (sandbox-lab): qualification, CP-DR-08, DR-53, DR-58; invariant S-6. |
| Qualification | [implementation/acceptance.md](../implementation/acceptance.md#r2-managed-cell): creates with the control store stopped. |
| Reversal | A product requirement for exactly-once create. Even then the key belongs on the node, never in a store on the create path. |

### CP-4. The control store: stateless replicas over PostgreSQL, row locks and transaction stamps

| Field | Record |
|---|---|
| Problem | Durable cold-path state with no single process of control, and time checks that hold at commit. |
| Baseline | The store logic runs over one transaction interface. Writes run at `READ COMMITTED` and lock the rows the decision depends on; reads run `REPEATABLE READ READ ONLY`. Feeds read rows stamped with the writing transaction up to the horizon, not a global counter. Open operations are rows found through a partial index, not an event log. The clock is read once, after the row locks are held. SQLite serves a development cell as one process. Home: [control-plane/store.md](../control-plane/store.md#calls-and-transactions). |
| Alternatives | One active store process and a standby chosen by a lease: a single point of control, and failover waits for the lease. Tenants sharded across stores: sticky routing, which principle 2 forbids. An event log with open operations exempt from compaction: the log was the source of bug 214. |
| Cost | Anchor compare-and-set: PostgreSQL p50 298-333 us against SQLite 78-96 us for one caller; 19,421-26,627 against 18,830-21,528 writes a second for 16 callers (M-22). One database connection for each call thread of each replica. |
| Failure | A killed replica loses only its own calls. A commit whose answer was lost answers `commit_unknown`, retryable, because every write is idempotent by its key, fence or expectation. |
| Evidence | Evidence (sandbox-lab): CP-DR-05 (amended 2026-10-20 and 2026-10-23), CP-DR-95, CP-DR-132, CP-DR-133; M-22; qualification: the store drill passed all 44 steps (database stopped and started, a replica killed in a burst of kills and archived resumes, failover to a synchronous standby), and 255 store tests pass on both backends (issue 216). |
| Qualification | [implementation/benchmarks.md](../implementation/benchmarks.md#control-store); the store drill of [implementation/fault-injection.md](../implementation/fault-injection.md). |
| Reversal | The database's connection limit bounds the replicas below need. |

### CP-5. A replica starts and serves without the control store or Redis

| Field | Record |
|---|---|
| Problem | A cell must keep creating while its store or Redis is away, including across a replica restart. |
| Baseline | A replica takes the store's answers when they arrive within 10 s (design goal, not measured); otherwise it starts from its own boot snapshot file (tenants, policies, the network ceilings they name, node registry), which it refreshes every 60 s. Redis connects in the background. A policy snapshot is replaced only by a strictly higher revision and never expires; a boot file older than a day admits reads and kills only. A reload installs all of a new configuration or none of it, and what it changes of the policies is sent to the store in the background until the store has taken it. Home: [control-plane/api-servers.md](../control-plane/api-servers.md#boot). |
| Alternatives | Failing the start on the first dependency error: a store outage would then stop every restarted replica. One replica reading another's file: shared state between replicas. |
| Cost | One file and two conditional reads every 60 s. |
| Failure | A replica that starts from its file serves the last policy it saw. A revoked token is honored until the next snapshot. |
| Evidence | Evidence (sandbox-lab): qualification, CP-DR-94, CP-DR-100, issue 053; bugs 196 (a reload accepted new rate limits and enforced the old ones) and 230 (a revoke without a newer epoch reported success), both fixed. |
| Qualification | [implementation/fault-injection.md](../implementation/fault-injection.md): a replica restarted with the store stopped. |
| Reversal | None (principle 2). |

### CP-6. Every replica holds the template catalog

| Field | Record |
|---|---|
| Problem | A create resolves its template without a store read. |
| Baseline | A replica reads the catalog whole once, then by changes since a generation; Redis announcements wake the sync. A template write reads its own change back into the writing replica before it answers. Home: [control-plane/templates.md](../control-plane/templates.md#the-template-catalog). |
| Alternatives | A store read on every create (a store on the hot path). Polling alone (seconds of staleness after a write). |
| Cost | Two records for each template name in memory. |
| Failure | Without announcements a replica learns changes at its next poll. |
| Evidence | Evidence (sandbox-lab): qualification, CP-DR-71, CP-DR-72, CP-DR-73. The managed-template acceptance found a deleted version still restorable through a replica for 5 s, which CP-DR-73 fixed by the read-back. |
| Qualification | [implementation/acceptance.md](../implementation/acceptance.md#r2-managed-cell): template write, delete and immediate create on another replica. |
| Reversal | Catalog memory at very large template counts. |

### CP-7. Request rate limits live in each replica's memory

| Field | Record |
|---|---|
| Problem | Rate limits must cost no round trip and must hold when Redis is away. |
| Baseline | GCRA with one atomic theoretical arrival time for each tenant and route group. Rate and burst are divided by the replica count; the per-sandbox pause budget is not divided. A shadow mode counts without refusing; a refusal answers `429` with rate-limit headers. Home: [control-plane/api-servers.md](../control-plane/api-servers.md#rate-limits). |
| Alternatives | A shared GCRA in Redis (as E2B runs it): a round trip on every request, and every limit opens when Redis is lost. |
| Cost | One compare-and-swap for each request. |
| Failure | An uneven load balancer skews the effective limit; this is accepted. |
| Evidence | Evidence (sandbox-lab): DR-240 (an owner decision). |
| Qualification | Unit tests of the limiter; the create burst of [implementation/benchmarks.md](../implementation/benchmarks.md). |
| Reversal | A tenant contract that needs an exact cell-wide limit. |

## Identity, ownership and tickets

### CP-8. A sandbox ID carries its birth node's tag, bound to that node's identity

| Field | Record |
|---|---|
| Problem | A create answers before any replica's view or Redis has heard of the sandbox; the next call must still find it. |
| Baseline | `ar1-{tenant}-{id}-{tag}`, 47 characters. The node draws its 8-character tag, and the control store binds the tag to the node ID at first registration. Resolution asks the one node the tag names. The tag routes; it never decides ownership. Home: [contracts/identity.md](../contracts/identity.md#sandbox-id). |
| Alternatives | A location-free ID: the next call after a create answered a false `404`. A node suffix without meaning (as E2B's became). An unbound tag: a compromised node could register another node's tag and draw its traffic and replayable tickets. |
| Cost | One node call on a directory miss. The chance of a tag redraw at 50,000 nodes is 0.044 % (computed). |
| Failure | A node that loses its tag binding cannot register. |
| Evidence | Evidence (sandbox-lab): CP-DR-49, CP-DR-53; invariants ID-1 to ID-4 and ID-9. |
| Qualification | Registration tests: a tag that is not one's own is refused. |
| Reversal | None known. |

### CP-9. Run identity is a tenancy and an execution, under one order; only a moved sandbox has an anchor

| Field | Record |
|---|---|
| Problem | Copies of a sandbox's owner arrive late and out of order from several writers; a stale copy must never win. |
| Baseline | The tenancy is a `u64` on the anchor, 0 at birth, raised by one only by an archived resume's anchor write. Every copy of an owner is ordered by `(tenancy, owner, seq)`; sequences of two nodes are never compared; a removal wins a tie. The anchor is written before any restore and has exactly five transitions. Home: [control-plane/anchors.md](../control-plane/anchors.md#ordering). |
| Alternatives | Four independent fences plus a generation: the generation moved on every local operation while the anchor did not, so anchors went stale. Per-lifecycle Redis locks: Redis would decide ownership. |
| Cost | No store write for a sandbox that never moves. |
| Failure | An archived resume whose anchor write fails does not restore. |
| Evidence | Evidence (sandbox-lab): CP-DR-51, CP-DR-52; bug 010; the resume interleaving simulation. |
| Qualification | The model of [implementation/test-strategy.md](../implementation/test-strategy.md#models) that walks every interleaving of resumes. |
| Reversal | A requirement for a single physical run at every instant (not a requirement today). |

### CP-10. A hint proves itself; only a node or the anchor says a sandbox is absent

| Field | Record |
|---|---|
| Problem | An owner lookup must never answer `404` or `410` because an infrastructure piece is slow. |
| Baseline | Resolution runs tenant check, local view, Redis, the tag's node, then the anchor; the node and anchor steps run once for each sandbox at a time. An unreachable owner answers `503`. Home: [control-plane/anchors.md](../control-plane/anchors.md#owner-resolution). |
| Alternatives | A timeout read as death: reversed by CP-DR-10 after it ended live sandboxes. |
| Cost | A healthy lookup is a memory read. |
| Failure | An unreachable owner answers `503`, never `404` or `410`. |
| Evidence | Evidence (sandbox-lab): CP-DR-10; invariants ID-10, ID-11, T-1, T-2. |
| Qualification | Lookup tests with Redis down and a terminal tag node. |
| Reversal | None. |

### CP-11. The time inside an identifier is a hint, never an authority

| Field | Record |
|---|---|
| Problem | A request's lateness must be judged by a stated deadline, not by a timestamp an ID happens to carry. |
| Baseline | Lateness is the request's `not_after`, checked at receipt and again in the admitting transaction on the node's clock. Home: [lifecycle/create.md](../lifecycle/create.md#cancel-and-lateness). |
| Alternatives | Reading the time of a version 8 UUID: such IDs were never admitted, and every warm-stock create on every node was refused as a retryable capacity error; the same defect was patched twice by hand before the reading was removed. |
| Cost | None. |
| Failure | None. |
| Evidence | Evidence (sandbox-lab): CP-DR-63, CP-DR-69, CP-DR-70. |
| Qualification | A lint that refuses any read of an ID's time outside the code that mints it. |
| Reversal | None. |

### CP-12. One offline-verified Ed25519 ticket binds one sandbox

| Field | Record |
|---|---|
| Problem | The data plane must work while the control plane, the store or a node's peer is away. |
| Baseline | A ticket's claims bind the tenant, the sandbox, a port and an expiry. It stays valid across pause, archive and a restore on another node. Issuing reads no owner, calls no node and writes nothing. Revocation stops issue; an issued ticket runs to its expiry. A verifier remembers accepted tickets by the SHA-256 of the whole token. Home: [contracts/tickets.md](../contracts/tickets.md). |
| Alternatives | Online validation (a round trip on every connection); several token formats; an epoch in the ticket (it broke every ticket on every move); a tenant snapshot on each node (stale). |
| Cost | A full check costs 41 us on one thread (M-23); a remembered token skips the signature. |
| Failure | A revoked key's tickets live until their expiry. |
| Evidence | Evidence (sandbox-lab): CP-DR-09, CP-DR-33, CP-DR-50, DR-190; M-23. |
| Qualification | The vectors of [vectors/tickets](../vectors/README.md); the data-plane test with the control plane stopped. |
| Reversal | A product requirement for immediate revocation. |

## Fact plane

### CP-13. Consumers dial nodes; facts are separated by lifetime

| Field | Record |
|---|---|
| Problem | Replicas need each node's capacity, pressure and holdings without a database on the path, and a node that dies must stop counting at once. |
| Baseline | Identity and admission are durable rows in the control store. Capacity, pressure and holdings travel on streams of each node incarnation; the roster travels as increments checked by an additive 128-bit set digest. A lost stream drops the node's state. Home: [control-plane/facts.md](../control-plane/facts.md#facts-by-lifetime). |
| Alternatives | Tailing database events; membership gossip; persisted heartbeats and rosters; the database as a message bus. |
| Cost | `2R + 1` streams for each node. |
| Failure | A silent node drops out of every replica's view at once. |
| Evidence | Evidence (sandbox-lab): CP-DR-04, CP-DR-20, CP-DR-28; bug 043 (a dense node's first roster passed the frame limit; the placement channel carries no roster since); issue 064 (a roster change reached consumers only at the next beat). |
| Qualification | The vectors of [contracts/fact-plane.md](../contracts/fact-plane.md); the scheduling scale harness. |
| Reversal | None known. |

### CP-14. A state report carries only what its reader reads, as a change since the last report

| Field | Record |
|---|---|
| Problem | Full reports from thousands of nodes cost the engine and the network more than the changes they carry. |
| Baseline | Each report carries a base and a state sequence, upserts and removals with a section digest, and a resync request for a full report. Home: [contracts/fact-plane.md](../contracts/fact-plane.md). |
| Alternatives | A full report on every beat. |
| Cost | At 200 tenants a full report is 22,034 bytes and takes a replica 65-66 us; a change of one tenant is 116 bytes and takes 2.0-2.1 us (M-16). |
| Failure | A lost increment is caught by the section digest and answered by a resync. |
| Evidence | Evidence (sandbox-lab): CP-DR-88. Evidence (AgentRun): M-16, M-24. |
| Qualification | A test that a full report at every bound fits the frame limit. |
| Reversal | None. |

## Placement

### CP-15. Two-level, active-active placement; the node's ledger is final

| Field | Record |
|---|---|
| Problem | No host may be oversold whatever the replicas believe, and no leader may exist. |
| Baseline | Each replica runs its own fairness and engine and shares no lock or row with the others. The node admits or refuses against its own ledger with a closed, typed refusal. Home: [control-plane/scheduling.md](../control-plane/scheduling.md#two-levels). |
| Alternatives | Global exact counters; a leader; tenant-sticky or rendezvous routing; round robin. sandbox-lab forbids each of these on the create path without measured approval. |
| Cost | Shares skew between replicas; a conflict costs one refused round trip. |
| Failure | Over-admission across replicas is bounded by the node ledgers: two replicas with a limit of 50 admitted 51; at ten replicas, 50,000 creates a second and a limit of 20,000, the largest tenant ran 20,188 (M-29). |
| Evidence | Evidence (sandbox-lab): CP-DR-03, DR-45, DR-56, CP-DR-153; M-29 (simulation of the production engines with mock nodes, diagnostic only). |
| Qualification | [implementation/benchmarks.md](../implementation/benchmarks.md#scheduling-scale-harness). |
| Reversal | None. |

### CP-16. Quota and fairness count only live nodes

| Field | Record |
|---|---|
| Problem | One crashed node must not stop creates in the cell. |
| Baseline | The denominator is the sum of live reports; one live node makes a replica ready; a silent node holds nothing. A request larger than every live node is refused when it is loaded. Home: [control-plane/scheduling.md](../control-plane/scheduling.md#fairness). |
| Alternatives | A complete-view barrier: one dead node stopped every create on every replica that could not see it, until an operator retired it. |
| Cost | Over-admission while views differ; node ledgers bound it. |
| Failure | None beyond the skew above. |
| Evidence | Evidence (sandbox-lab): CP-DR-39 (reversing DR-62); bug 451 (a request no node could host blocked its tenant's queue for minutes). |
| Qualification | Tests: a silent admitted node does not stop the domain; a create larger than every node is offered to no queue. |
| Reversal | None. |

### CP-17. Fairness runs in place in the engine and costs what changed

| Field | Record |
|---|---|
| Problem | A fairness pass over every tenant on every round costs more than the creates it orders. |
| Baseline | Guarantee first, then weighted dominant share, without lanes or usage history; the cost of a pass follows what changed since the last pass. A tenant at its running limit is refused with `429` at once. Home: [control-plane/scheduling.md](../control-plane/scheduling.md#fairness). |
| Alternatives | Lane arithmetic (it held creates whose share passed 6.4 % of the domain); a usage history (it only grew); a separate fairness task (its round trips pushed p99 to 713 ms). |
| Cost | At 5,000 creates a second the whole engine takes 0.10-0.11 of a core with 500 nodes and 0.12-0.14 with 5,000 (M-26). |
| Failure | None. |
| Evidence | Evidence (sandbox-lab): DR-173, DR-201, CP-DR-90, CP-DR-153. Evidence (AgentRun): M-26. |
| Qualification | A test that the filed order decides as comparing every tenant did. |
| Reversal | None. |

### CP-18. An admission grant is unsigned; the request deadline is the only timeout

| Field | Record |
|---|---|
| Problem | Admission must not leak room when an attempt is cancelled or its node goes silent. |
| Baseline | A grant is the operation, a generation and `not_after`. The node checks the domain, the generation and the deadline. The room is live headroom less this replica's in-flight charges. A cancelled attempt's charge ends at the node's answer or after its budget plus skew. Home: [control-plane/scheduling.md](../control-plane/scheduling.md#admission-grants). |
| Alternatives | An HMAC permit on every create (it protected nothing because every sender is trusted, and rotating its single key was an outage); a separate admission TTL (it scanned every grant and could not prove a release). |
| Cost | None on the create path. |
| Failure | A charge leaked for the life of a replica before the amendment: one tenant ran at 0 Ready a second after 20 % of nodes went silent. |
| Evidence | Evidence (sandbox-lab): DR-200, CP-DR-149 (amended 2026-11-07, issue 504). |
| Qualification | A test that a cancelled attempt on a silent node returns its room past its budget. |
| Reversal | None. |

### CP-19. A create ranks the best of a keyed sample of four nodes

| Field | Record |
|---|---|
| Problem | Ranking every node for every create grows with the cell and packs creates. |
| Baseline | The walk order is a Feistel permutation keyed by the operation ID and the admission's generation, so a create that waits again looks at other nodes; the first four nodes that can host the create are ranked; under high pressure a create without room looks at 64 nodes before it leaves tickets; template holders are walked first; ties break by a 64-bit mixer; the in-flight account has 64 shards. Home: [control-plane/scheduling.md](../control-plane/scheduling.md#the-sample). |
| Alternatives | Ranking every node (1,285-1,320 us a create at 5,000 nodes); an FNV tie-break (200 creates over 50 equal nodes chose 14); one lock for the account. Under lagging reports a sample of four gave about 40 % fewer refusals than a sample of eight. |
| Cost | The choice for a create costs 1.3-1.4 us at 5,000 nodes; eight threads of a laptop choose for 1.56-1.59 M creates a second (M-25). |
| Failure | A holder that holds only a registration is missed by the holder walk. |
| Evidence | Evidence (sandbox-lab): CP-DR-82, issue 087. Evidence (AgentRun): M-25, M-27. |
| Qualification | Tests: the same operation walks the same nodes; a whole walk is exact. |
| Reversal | Measured refusals under lagging reports favor another sample size. |

### CP-20. Two fill levels; large creates wait on offers

| Field | Record |
|---|---|
| Problem | Spreading leaves no room for a large create anywhere; packing concentrates failures. |
| Baseline | Below 20 % use the emptiest node takes a create; from 20 % to 90 % the fullest; above 90 % the emptiest again. A create above 32 vCPU or 64 GiB sends tickets to 8 nodes and waits on offers; a ticket wait looks again after 2 s, at other nodes; of nodes without room those that lack least of what is asked get its tickets first. Home: [control-plane/scheduling.md](../control-plane/scheduling.md#ranking). |
| Alternatives | A node holding freed room for a large ticket; trying direct while tickets wait (two starts of one create). |
| Cost | The concentration of sandboxes and the blast radius of a node failure are not measured. |
| Failure | At load 0.95 every create that times out is of the largest shape: 0 to 3 of 5,900, against 10 and 37 where a create that waited again looked at the same nodes (M-27). |
| Evidence | Evidence (sandbox-lab): CP-DR-154 (replacing the spread of CP-DR-82 and CP-DR-148). Evidence (AgentRun): M-27, M-65. |
| Qualification | The scheduling scale harness at loads 0.8 and 0.95 with a large-shape mix. |
| Reversal | A measured failure concentration that costs more than the starvation it prevents. |

### CP-21. A create is one phase with an ID per attempt; a node is lost only after silence and a failed question

| Field | Record |
|---|---|
| Problem | A create whose outcome is unknown must produce at most one ready sandbox for its caller, without a store on the path. |
| Baseline | The caller's budget travels as a duration less a return margin. The first ready answer wins; any other ready attempt is killed as a stray. A refusal requeues the create and spends no retry. A node is lost for an attempt when it was silent for `node_silent_beats` and a `QueryOperation` failed. Home: [control-plane/scheduling.md](../control-plane/scheduling.md#attempts-and-retries). |
| Alternatives | A claim step and two TTLs (a round trip and a store commit on every create); never retrying an unknown outcome; an indirect probe; judging by a transport ping alone (the HTTP/2 stack answers it, not the process). |
| Cost | A stray attempt lives until its node answers or its budget ends. |
| Failure | Before this rule, a tenant whose attempts on lost nodes filled its room placed nothing for 55 s of a 60 s deadline. |
| Evidence | Evidence (sandbox-lab): CP-DR-54, CP-DR-152 (simulation). Evidence (AgentRun): M-356. |
| Qualification | Tests: an attempt on a lost node moves to another and its caller sees no failure; a silent node that answers a question is not lost. |
| Reversal | None. |

### CP-22. A transient refusal weighs on a node by a decaying fault score; it never excludes it

| Field | Record |
|---|---|
| Problem | One refusal code meant both "busy now" and "never", so a busy node was excluded. |
| Baseline | Busy and fault refusals are separate codes. The fault score has a 5 s half-life and ranks second; a node whose score reaches 5/8 takes one trial create a second. The constants are design goals, not measured. Home: [control-plane/scheduling.md](../control-plane/scheduling.md#fault-scores-and-refusal-memory). |
| Alternatives | Exclusion for 60 s on a transient refusal: in a one-node cell a create ended `unsupported`, which tells the tenant not to retry. |
| Cost | None. |
| Failure | A faulty node takes one trial a second. |
| Evidence | Evidence (sandbox-lab): CP-DR-87, bug 114. |
| Qualification | Tests: two faults trip a node into one trial a second; a dropped trial wakes the operations that wait for one. |
| Reversal | Measured constants. |

### CP-23. Answers before admission; facts applied beside the engine; liveness stamped by the reader

| Field | Record |
|---|---|
| Problem | Under heavy admission load, local overload looked like node failure: a replica's view of live nodes collapsed. |
| Baseline | An engine turn is a plain function with no wait. Settled creates go to the one replica that sent them. A fact applier beside the engine keeps the view, and the reader stamps liveness, not the applier. A stalled applier closes readiness. Home: [control-plane/scheduling.md](../control-plane/scheduling.md#the-turn). |
| Alternatives | One engine task that both admits and applies facts; a dedicated engine thread alone (it did not fix the collapse). |
| Cost | One more task a replica. A state waits 29 ms at most at 5,000 creates a second on 5,000 nodes and ten replicas (M-28). |
| Failure | Before: at about 200,000 admissions a second the live list fell from 5,000 nodes to 2-5 while `capacity_unavailable` stayed 0. |
| Evidence | Evidence (sandbox-lab): CP-DR-150, CP-DR-151, CP-DR-155, issue 504 (simulation with mock nodes; diagnostic). Evidence (AgentRun): M-28: one replica offered twice what its engine can place keeps every node live. |
| Qualification | A test that a pass admits from the view the applier keeps; readiness closes on a stalled engine. |
| Reversal | None. |

## Store-side lifecycle

### CP-24. The owner node drives a pause; an archive commits in one store transaction

| Field | Record |
|---|---|
| Problem | Two state machines of one pause (an admin worker and the node) disagreed on replay. |
| Baseline | A local pause is synchronous and writes nothing to the store. An archived pause records its operation before `202`. The node commits in one transaction: artifact ready, objects indexed, anchor `Archived`, operation completed. A commit is idempotent by its artifact. Home: [lifecycle/archive.md](../lifecycle/archive.md#authorization-of-a-commit). |
| Alternatives | A second driver in the admin worker: an archive deleted a newer checkpoint, a pause retried silently forever, two archived pauses could never both land. |
| Cost | A local pause: no store call. An archived pause: its operation write and one commit transaction. |
| Failure | A commit whose answer is lost is retried by its artifact; the node leaves an archive only on a decoded answer. |
| Evidence | Evidence (sandbox-lab): CP-DR-55, CP-DR-56, CP-DR-57; invariants P-1 to P-7. |
| Qualification | [implementation/acceptance.md](../implementation/acceptance.md#r3-mobility-and-protection). |
| Reversal | None. |

### CP-25. No infrastructure death: a `410` comes only from a tombstone or the node's own ended row

| Field | Record |
|---|---|
| Problem | A sandbox must not be declared gone because its node is slow or partitioned. |
| Baseline | The reap writes a tombstone only when the node is silent past `evict_after`, expiry plus skew has passed, the node is unreachable now, fewer than 30 % of the nodes gave no answer (once at least 4 gave none), and the round wrote fewer than 64. Unreachable is a probe that a held stream left unanswered or, with no stream, two dials in a row that nothing answered and API servers that did not hear the node either. The tenure fence is checked again in the tombstone transaction. Home: [control-plane/workers.md](../control-plane/workers.md#lost-node-reap). |
| Alternatives | Timeout as death. Evidence from a held stream only: a host without power holds none, so its sandboxes are never ended. |
| Cost | A lost node's sandboxes stay `503` until the reap's gates pass. |
| Failure | A mass failure stops the reap at its round bound instead of tombstoning a healthy cell. |
| Evidence | Evidence (sandbox-lab): CP-DR-10, CP-DR-25, CP-DR-134, CP-DR-135; invariants T-1 to T-5. AgentRun adds the retirement tombstone of [D-20](register.md#deviations-from-sandbox-lab). |
| Qualification | Reap tests of the round gates and of the fence in the tombstone transaction. |
| Reversal | None. |

### CP-26. Pending-restore recovery puts availability first

| Field | Record |
|---|---|
| Problem | An archived resume whose target became unreachable must not block the sandbox forever. |
| Baseline | An unreachable target is passed over by an exact compare-and-set on owner, tenancy and operation; an obsolete run is stopped by reconciliation on positive evidence only. Home: [lifecycle/archive.md](../lifecycle/archive.md#settling-a-pending-restore). |
| Alternatives | Waiting for the target: a partition holds the sandbox. |
| Cost | Two physical runs may exist until reconciliation stops the obsolete one. |
| Failure | See [lifecycle/archive.md](../lifecycle/archive.md#obsolete-runs). |
| Evidence | Evidence (sandbox-lab): CP-DR-61; invariants R-1 to R-8. Residual: sandbox-lab never ran the drills across two replicas and a partitioned target on Linux/KVM (issue 056). |
| Qualification | [implementation/acceptance.md](../implementation/acceptance.md#r3-mobility-and-protection), including the partitioned-target drill that sandbox-lab did not run. |
| Reversal | A product requirement for a single physical run (see CP-9). |

### CP-27. A list asks only the nodes that may hold the tenant, and says what it missed

| Field | Record |
|---|---|
| Problem | A list asked every node of the cell one after another. |
| Baseline | Only the nodes whose roster names the tenant, 64 at a time under one 2 s deadline for the page; the page merges by sandbox ID, its cursor is the last ID given, and it reports `unreached_nodes` and `anchors_unread` instead of being silently partial. Home: [contracts/api/sandboxes.md](../contracts/api/sandboxes.md). |
| Alternatives | Asking every node; a list from a central index (a store on the read path). |
| Cost | One call for each node that may hold the tenant. |
| Failure | A slow node is counted in `unreached_nodes`, and asked again by the next page. |
| Evidence | Evidence (sandbox-lab): DR-198, CP-DR-101, issue 112. |
| Qualification | A list test with one node partitioned. |
| Reversal | None. |

### CP-28. The browser's RDP client is the web component of IronRDP

| Field | Record |
|---|---|
| Problem | A page needs a canvas, keyboard and pointer mapping, a decoder and the RDP security exchange. The repository has the protocol core of a page (`agentrun-desktop-web`), and none of these. |
| Baseline | The page embeds the published packages `@devolutions/iron-remote-desktop` 0.12.1 and `@devolutions/iron-remote-desktop-rdp` 0.9.0, pinned by version and digest. The component opens the WebSocket and writes the RDCleanPath frame; the page gives it the access as its token, and the login. Home: [control-plane/desktop-gateway.md](../control-plane/desktop-gateway.md#browser-client). |
| Alternatives | A client of our own on the `ironrdp-*` crates: it would compare the certificate's pin a second time in the browser before it lends the password, and it needs own drawing and input mapping. A canvas client in JavaScript: a second RDP implementation. |
| Cost | The page trusts the gateway's check of the pin. Its policy allows inline styles, which run no code. |
| Failure | A gateway that lies about the pin is not seen by the page. The gateway ends the guest's TLS and could read a session in any case; CredSSP never gives it the password in clear text. |
| Evidence | A headless browser opened the built page under the gateway's own headers with no policy violation, and the client reached CredSSP with a fake guest. |
| Qualification | A session on a Windows guest of a real node ([implementation/acceptance.md](../implementation/acceptance.md)). |
| Reversal | A second check of the pin in the browser becomes necessary, or the packages are no longer published. `agentrun-desktop-web` then drives an own client. |

## Difficulties

The problems below cost sandbox-lab the most rounds. Each row names what made it hard, what went wrong, the rule that answers it here, and the test that
catches a regression. A re-implementation is most likely to reopen CP-16, CP-18, CP-22, CP-11, CP-23 and CP-4 without these records.

| Problem | Why it is hard | What went wrong in sandbox-lab | The answer | Test | Residual risk |
|---|---|---|---|---|---|
| A replica's view collapses under admission load | Local overload looks exactly like node failure | At about 200,000 admissions a second, admission starved facts inside the engine and freshness was stamped at apply; the live list fell from 5,000 to 2-5 nodes; reports hid the collapse because they omitted the live list (issue 504) | CP-23 | Readiness closes on a stalled engine; the harness reports the live list and the backlog | No bench against real nodes; issue 504 is open |
| A create whose outcome is unknown | Exactly one sandbox, bounded leaks and no store on the path, all at once | One ID was sent to every node, so no retry was possible; a claim and two TTLs added a round trip; a cancelled charge leaked forever; lost nodes held a tenant's room for 55 s | CP-21, CP-18 | Attempts on lost nodes move; unknown attempts keep their charge and stop no later create | During a partition, unknown attempts are bounded by arrival rate, not by the limit |
| Complete-view barriers | A precise fairness figure looks harmless | One dead node stopped every create in the domain (DR-62, reversed); an unhostable request blocked its tenant's queue (bug 451) | CP-16 | A silent node does not stop the domain | Over-admission skew |
| Ordering copies of an owner | Copies arrive late and out of order from four writers | The generation moved without the anchor; Redis refused a valid transition; an archive deleted a newer checkpoint (bug 010) | CP-9 | The interleaving model of resumes | The archived-resume drills never ran on KVM (issue 056) |
| Two drivers of one pause | Replay across processes | The admin worker and the node disagreed on replay | CP-24 | Archive commit tests | An in-doubt commit must settle before a local resume |
| Tag spoofing by a compromised node | The credential proves the node, not the tag | A forged tag could draw traffic and replayable tickets | CP-8 | Registration refuses a foreign tag | A 0.044 % redraw chance |
| Placement at 5,000 nodes | Work and memory grew with nodes times tenants | Every create ranked every node twice; ties chose few nodes; one silent node stopped a round (issue 087) | CP-19 | The kept list equals the list built whole; the same operation walks the same nodes | Hosts holding only a registration are missed |
| Control store correctness under concurrency | A single process's mutex hid missing isolation | Compaction lost open operations; probe freshness was judged by a stale clock; a second process could open the database; a panic after commit answered as a failure (bug 214, issue 059) | CP-4 | Store tests on both backends; the 44-step store drill | The cost of synchronous replication is not measured |
| Transient fault against verdict | One refusal code meant both | A node was excluded for 60 s; a one-node cell answered `400` (bug 114) | CP-22 | Fault score and trial tests | The constants are design goals |
| An ID's time read as authority | It looks free and harmless | Version 8 IDs were never admitted; every warm-stock create failed | CP-11 | The ID time lint | None |
| Starvation of large creates | Spreading leaves no large room anywhere, and a create that waits again at the same nodes finds none | 10 and 37 timeouts, all the largest shape, at load 0.95 (M-27) | CP-20 | The scale harness with a large-shape mix | Failure concentration not measured |

Open in sandbox-lab at the source checkpoint: placement framework steps (issue 504), placement state at thousands of nodes (issue 115), a burst on a cell
against a node's worker queue (issue 062), and the archived-resume drills on Linux/KVM (issue 056). [open-questions.md](open-questions.md) does not
reopen them: AgentRun's milestones measure them ([implementation/milestones.md](../implementation/milestones.md)).
