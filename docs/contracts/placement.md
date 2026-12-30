# Placement protocol

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The gRPC service between a scheduler replica and a node: the placement channel and its frames, the unary calls, wait tickets, ready offers, create requests and replies, failure classes, node error codes, rejections and their phases, constraints, and versions |
| Owner area | contracts |
| Depends on | [contracts/fact-plane.md](fact-plane.md), [node/admission-and-capacity.md](../node/admission-and-capacity.md#the-placement-actor), [control-plane/scheduling.md](../control-plane/scheduling.md) |

## Service

`agentrun.placement.v1.NodePlacement`, on the node's fact listener, with the node control token:

| Call | Purpose |
|---|---|
| `PlacementChannel(stream SchedulerFrame) → stream NodeFrame` | One kept channel per scheduler replica: hello, tickets, offers, settled creates and the node's facts |
| `TryCreate(TryCreateRequest) → CreateReply` | A direct create |
| `CreateWithOffer(CreateWithOfferRequest) → CreateReply` | Redeem a ready offer |
| `TakeWarm(TakeWarmRequest) → CreateReply` | Take idle warm stock |
| `QueryOperation(QueryOperationRequest) → QueryOperationReply` | What the node knows of an operation: its commit record, its pending admission, or its durable row |
| `CancelCreate(CancelCreateRequest) → CancelCreateReply` | End the attempt of one operation for one tenant: `ended` or `ready` (too late) |

Every request carries `version` (`ContractVersion`, field 1); another **major** fails `failed_precondition`. Types and field numbers: [schemas/placement.proto](schemas/placement.proto).
`workload` and `take` are the canonical JSON ([identity.md](identity.md#canonical-request-digest)) of the node control API's start and take bodies,
carried byte for byte: a workload is 1 byte to 320 KiB, which an environment, labels, a template's start and a policy each at its own bound fit
into together. `record` is the node's sandbox record as JSON, 1 byte to 128 KiB ([node-control.md](node-control.md#bodies)).

## The channel

1. The scheduler sends `Hello`: protocol version, scheduler instance ID, node ID, incarnation, a stream epoch (non-zero, rising) and the state sections it reads.

2. The node refuses another major, node, incarnation, a zero epoch or no section, a first frame that is not a hello and a second hello, and ends the channel.

3. The node answers `hello_ack` with the same identity, its inventory and a full state report, in this order and before any other frame.

4. Every later frame carries a rising `sequence` and one payload; the scheduler refuses a frame before the hello's answer.

| Scheduler → node | Node → scheduler |
|---|---|
| `hello` | `hello_ack` |
| `enqueue_ticket` (`WaitTicket`) | `ticket_ack`, `ticket_rejected` (`Rejection`), `ticket_terminated`, `ticket_committed` (`CreateReply`) |
| `cancel_ticket` | `ready_offer` |
| `decline_offer` | `create_settled` (`CreateReply`): pushed to the replica that sent the create |
| `resync` | `inventory`, `state`, `compressed_fact` ([contracts/fact-plane.md](fact-plane.md)) |

A node event has one addressee: a create names the scheduler instance that sent it, and only that replica's channel gets its `create_settled`. A reply that
already carried the end of a create is not pushed again. A scheduler that lags the node's event ring has its channel ended and reopens it.

The node writes a channel from **two queues**:

1. The **frames queue** holds every frame but a state report: one place for each create the node can have in flight
(`node.placement_workers` plus `node.placement.worker_queue_capacity`) and `node.placement.event_capacity` places for
events. A frame that finds the queue full ends the channel.

2. The **state place** holds the node's newest state, which the node's one publisher replaces
([control-plane/facts.md](../control-plane/facts.md#state-reports)). The writer encodes a report from it, against the last
report it wrote, only when it is about to write it, so a report covers every state the node passed through meanwhile. An
inventory that moved goes before the report.

3. The writer writes the frames queue first, and a report that waits after at most 64 frames. A frame's `sequence` is its
position in what the channel wrote.

A state report may be lost to a later one; a `create_settled` frame is never dropped, because nothing repeats it. A scheduler
whose channel ended asks `QueryOperation` for each create it has no end of: the node answers a ready create from its row and
another end from its record, which it keeps 15 minutes. Evidence (sandbox-lab): historical measurement M-287: a channel bounded at 64 frames ended in 2 of 4 bursts at 240
workers and left 745 and 45 admitted creates settled to nobody; at the bound above, none ended in 22 bursts.

## Messages

| Message | Fields |
|---|---|
| `WaitTicket` | `ticket_id`, `operation_id`, `node_id`, `instance_uid`, `scheduler_instance_id`, `resource_request`, `meanings`, `constraints`, `warm_key`, `generation`, `not_after_unix_ms`, `domain_id`, `tenant_id`, `arrival_unix_ms` |
| `ReadyOffer` | `offer_id`, `offer_fence`, `operation_id`, `node_id`, `instance_uid`, `resource_digest`, `generation`, `remaining_ttl_ms`, `warm_sandbox_id` (an offer of warm stock) |
| `TryCreateRequest` | `operation_id`, `node_id`, `instance_uid`, `generation`, `not_after_unix_ms`, `domain_id`, `resource_request`, `workload` (the encoded start), `meanings`, `constraints`, `scheduler_instance_id`, `budget_ms` |
| `CreateWithOfferRequest` | The same identity fields, the offer's ID and fence, and the workload |
| `TakeWarmRequest` | `operation_id`, `node_id`, `instance_uid`, `take` (the encoded take), `sandbox_id` (an offered sandbox, or empty), `budget_ms` (what the caller has left; 0: the budget the take names) |
| `CreateReply` | `operation_id` and one outcome: `creating` or `ready` (`CreateAccepted`: the node's operation ID, the sandbox ID and the encoded record), `rejected` (`Rejection`), `indeterminate`, `failed` (`CreateFailed`: class and node error code; `public_detail`, at most 512 bytes, where the sandbox's own guest said why, which the API server hands to the caller; `detail` is for logs only; of a take that lost its stock, `lost_stock`: the sandbox ID, and whether its end is proven), `no_warm` |
| `Rejection` | `code`, `phase`, `detail` (for logs, and for the caller's message when the rejection fails the create), optional `subject` with the holdings revision, `retry_after_ms` above 0 for busy and for no other code, `ticket_id` for a refused ticket. Busy and `node_fault` name only what a start works through: a template, an artifact, an origin, a memory backend, a mount provider, the tenant's network policies |
| `PlacementConstraints` | Pin, CPU templates, a template (a filter only against a node that has published its holdings and lacks it), origins, restore formats, remote memory backends, root realizations, a memory image, agent wire major, required capabilities, `virt`, mount demands per provider, a registered template (rank only: a node that lacks it pulls it) and a memory base (rank only) |
| `ResourceMeaning` | A resource name and its descriptor digest. A ticket or a create carries one for each resource it asks for and for no other; a node that sells no such resource, or reads one otherwise, refuses it `catalog_incompatible` and names the resource in the detail |

A node holds at most one ticket and one live offer for an operation. A ticket of a lower generation than the operation's is
refused `stale_generation`; the same ticket sent again is answered as queued again, and another ticket of the same generation is
refused `duplicate_conflict`; a ticket of a higher generation, once every check and bound took it, replaces the old one: the node ends the old ticket and its live offer, gives the offer's room back,
and sends the old ticket's scheduler `ticket_terminated` (`generation_superseded`). A redeem presents the live offer's ID and
fence; any other is refused `offer_invalid_or_expired`. A `decline_offer` (`OfferDisposition`: `operation_id`, `offer_id`)
ends the live offer only when its offer ID is the live offer's, since an offer ID is unique to one offer. A decline of the
offer a create is redeeming, of an offer that has ended, or of an offer the node never made changes nothing: it ends no ticket
and forgets no generation ([D-57](../decisions/register.md#deviations-from-sandbox-lab)). A decline is one-way; the offer's
TTL ends an offer whose decline was lost, and the ticket with it (`ticket_expired`). A create never redeems an offer of warm
stock (`offer_invalid_or_expired`, and the offer stays): its take does. A cancel of an operation at another incarnation of the
node is answered `ended`, since this one admits none of that one's creates.

## Codes

| `FailureClass` | Meaning |
|---|---|
| `refused` | Refused before admission: replace the attempt elsewhere, spend no retry |
| `host_fault` | The host failed after admission: retry while retries and budget last |
| `guest_fault` | The guest did not become ready: fail (`sandbox_not_ready`) |
| `invalid` | A request no node runs: fail |
| `ambiguous` | The node cannot say whether the sandbox exists: fail ambiguous |

`NodeErrorCode`: `invalid_request`, `unsupported`, `node_infeasible`, `capacity_unavailable`, `artifact_unavailable`, `remote_unavailable`,
`network_unavailable`, `backing_failed`, `store_failed`, `vmm_failed`, `guest_not_ready`, `start_failed`, `budget_exhausted`, `cancelled`, `conflict`,
`ambiguous`. [contracts/errors.md](errors.md#internal-codes) maps each to a public code.

A failed create whose row is gone or ended is never `ambiguous`: it answers its cause at once, so a mount whose
store is down is a `host_fault` that the scheduler tries on another node. A create whose VM would not end is
`ambiguous`, whatever ended it, and so is one whose row the store could not remove. A create that a node restart ended is `host_fault` when no VM of it was recorded and `ambiguous` when one was
([lifecycle/create.md](../lifecycle/create.md#dedup-across-a-restart)). The scheduler retries the first and fails the second.

`RejectionCode` with its legal phases (`direct_create`, `ticket_admission`, `create_with_offer`) is the table of
[node/admission-and-capacity.md](../node/admission-and-capacity.md#typed-refusals); a code illegal in its phase is replaced by `invalid_request`, whose detail names the code it replaced. A refusal that contradicts its code is still a refusal: busy
with no wait is read with one of 100 ms, a wait beside another code and a subject that busy or a fault may not name are left out, and
`agentrun_placement_wire_repaired_total{what}` counts each. `TicketTerminated`
reasons: `cancelled`, `ticket_expired`, `generation_superseded`, `node_draining`.

## Rules

1. **A definitive refusal travels as a reply, never as a transport status**, so a scheduler tells a refusal from an unknown outcome.

2. Nothing on a request is signed: every sender on this channel is trusted; the node control token admits the channel.

3. A live offer is the node's own proof: `CreateWithOffer` must name the exact live offer, this incarnation, the same resource digest and the ticket's generation,
before its `not_after`.

4. `not_after_unix_ms` never moves across retries; the node refuses a create past it as `request_deadline_exceeded`.

## Vectors

`vectors/placement/` holds one example of each frame and call with its expected decode, and invalid ones: a second hello, a zero epoch, a sequence that does not
rise, a ticket with no section, an offer redeemed at another incarnation, and a rejection code in an illegal phase (decoded as `invalid_request`).
