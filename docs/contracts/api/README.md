# The AgentRun API

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The native public API: its surfaces and resources, the rules every route keeps, authentication, headers, idempotency, synchronous answers and operations, events, pagination, units, rate limits, versioning, and how it relates to the standalone node and the E2B facade |
| Owner area | contracts |
| Depends on | [contracts/README.md](../README.md), [contracts/errors.md](../errors.md), [contracts/identity.md](../identity.md), [inventories/api-lessons.md](../../inventories/api-lessons.md) |

## Surfaces

| Surface | Served by | Callers | Page |
|---|---|---|---|
| Public API `/v1` | API server replicas of a cell; the same shape on a standalone node | Tenants, SDKs, the CLI | This directory |
| E2B facade | API server replicas | Unmodified `e2b==2.26.0` SDKs | [contracts/e2b-facade.md](../e2b-facade.md) |
| Data plane | The public ingress and owner ingress | Holders of a ticket | [node/network/ingress.md](../../node/network/ingress.md), [contracts/tickets.md](../tickets.md) |
| Operator API | API servers, nodes | Operators, the warm controller, migrators, scrapers | [admin.md](admin.md) |
| Internal routes | API servers, the control store, nodes | Platform processes only | [contracts/node-control.md](../node-control.md), [control-plane/store.md](../../control-plane/store.md) |

**The standalone node serves the same public API shape as the cell**: one state enum, one error enum, the same routes for
what a standalone node can do, and `unsupported_combination` for what it cannot (fork across nodes, archive, migration). The
one difference in shape is sandbox-lab's: a standalone fork answers `201` with its children and has no operation resource.

| Resource | Routes | Page |
|---|---|---|
| Sandboxes | `POST /v1/sandboxes`, `GET /v1/sandboxes`, `GET`, `PATCH`, `DELETE /v1/sandboxes/{id}`, actions `:pause`, `:resume`, `:snapshot`, `:fork`, `:rollback`, `:resize`, `:touch`, `:template`; `environment`, `application`, `network-policy`, `usage`, `diagnostics`, `exports`, `disk-versions`, `connect`, `ingress`, `ports/{port}/ticket` | [sandboxes.md](sandboxes.md) |
| Disk versions of all sandboxes | `GET /v1/disk-versions`, `GET`, `PATCH`, `DELETE /v1/disk-versions/{version}`, `GET /v1/disk-version-usage` | [sandboxes.md](sandboxes.md#the-disk-versions-of-all-sandboxes) |
| Operations | `GET /v1/operations/{id}`, `GET /v1/operations/{id}/events` | [Operations](#synchronous-answers-and-operations) |
| Snapshots | `GET /v1/snapshots`, `GET`, `DELETE /v1/snapshots/{artifact_id}` | [sandboxes.md](sandboxes.md#snapshots) |
| Templates | `GET /v1/templates`, `PUT`, `GET`, `DELETE /v1/templates/{owner}/{name}`, `GET .../versions`, `POST .../startup`, `PUT`, `GET`, `DELETE .../distribution` | [templates.md](templates.md) |
| Warm profiles | `GET /v1/warm-profiles`, `PUT`, `GET`, `DELETE /v1/warm-profiles/{profile_id}` | [templates.md](templates.md#warm-profiles) |
| Network policies | `PUT`, `GET`, `DELETE /v1/network-policies/{policy_id}/versions/{version}`, `POST .../revoke`, `GET /v1/network-policies` | [network-policies.md](network-policies.md) |
| Toolkits | `POST /v1/toolkits`, `GET /v1/toolkits`, `GET`, `DELETE /v1/toolkits/{toolkit_id}`, `PUT .../distribution` | [toolkits.md](toolkits.md) |

An action is a suffix of the last path segment (`/v1/sandboxes/{id}:pause`).

## Rules

1. **Every request object refuses unknown fields.** A request takes inputs only: never a server-computed value (a request names a
`network` input, never the effective network or a digest the server would compute).

2. **A field enters the contract only with the code that acts on it**, and every enum value has a producer and a consumer; an
unknown value is refused.

3. Defaults are resolved once, at acceptance, and stored in the operation, so a retry does what the first attempt would have.

4. Every list is paginated by an opaque `cursor` and `limit` (1 to 1,000, default 100) and answers `next_cursor` (`null` at the end).

5. Every delete answers `200` with the final record.

6. Times are integer Unix milliseconds named `*_at_ms`; durations carry their unit in the name (`ttl_secs`, `timeout_ms`); an absent
value is `null`, never a sentinel.

7. Digests match `^sha256:[0-9a-f]{64}$`; identities match their grammar in [contracts/identity.md](../identity.md).

8. **No public request carries a node's internal fence**: a run, an execution generation, a roster sequence or a tenancy. `execution_id` appears in
answers for correlation only. The counters of a sandbox's own documents (the environment's `epoch` and `revision`, the application's
`generation`) are public optimistic-concurrency values: answers show them and requests may name them.
Live updates carry `expected_revision` (and `expected_epoch` where the resource has one).

9. Another tenant's resource answers `404`, never `403`.

10. A contract description is a test: each route's description is checked against its handler's behavior by a contract test.

## Authentication

| Credential | Header | Grants |
|---|---|---|
| Tenant bearer | `Authorization: Bearer <token>` | The tenant's routes; compared with the tenant's `auth_epoch` at every route |
| Capability ticket | `Authorization: Bearer atk1...` (data plane only) | One sandbox's data plane ([contracts/tickets.md](../tickets.md)) |
| Operator and service tokens | `Authorization: Bearer <token>` | Their own routes only ([admin.md](admin.md)) |

A credential that does not verify answers `401 unauthenticated`; a revoked tenant or a rotated epoch `403 forbidden`. A
credential that verifies and does not reach the route (another role's token, or a node's identity on a route of a service token
such as the metrics) answers `403 forbidden` too, as the store answers a token of another role.

## Headers

| Header | Direction | Rule |
|---|---|---|
| `Idempotency-Key` | Request | 1 to 256 bytes of visible ASCII ([Idempotency](#idempotency)) |
| `Idempotency-Replayed: true` | Answer | Set on every answer that replays an earlier request |
| `X-AgentRun-Request-Id` | Both | A UUID; a request that sends a valid one keeps it, an invalid or absent one is replaced by a new UUIDv7; every error body carries it as `request_id` |
| `Retry-After` | Answer | Seconds, on every retryable `429` and `503` |
| `RateLimit-Limit`, `RateLimit-Remaining`, `RateLimit-Reset` | Answer | On every route that a rate limit covers |
| `Location` | Answer | On `201` and `202`: the resource or the operation |

Every header and every status a route may answer is declared in the contract.

## Idempotency

One rule for the public API, the standalone node and the guest agent:

| Request | `Idempotency-Key` |
|---|---|
| `POST /v1/sandboxes` (create) | **None**: every create mints a fresh sandbox ID; a failed create names its attempts in `sandbox_ids`, and a delete of each is safe |
| Ticket issue (`connect`, `ingress`, `ports/{port}/ticket`) | None: issuing has no effect to repeat |
| `PUT /v1/templates/{owner}/{name}` | None: content-idempotent; the same content answers the version that holds it ([templates.md](templates.md)) |
| Every other mutation | **Required** |

- The operation a key names is derived from the tenant, the resource and the key
([contracts/identity.md](../identity.md#operations)): a key reused on another resource is another operation by definition.

- A repeat with the same key and the same **semantic digest** of the request (the canonical request digest of
[contracts/identity.md](../identity.md#canonical-request-digest)) replays the first answer with `Idempotency-Replayed: true`; another
digest is `409 idempotency_conflict`. A repeat that comes after the sandbox was paused, moved or ended still finds what the first
request began.

- The answer is kept by whoever owns the operation: the owner node's journal for a node mutation, for
`lifecycle.terminal_retention_secs` (86,400) after it ends; the control store for a cluster operation, for
7 days (a constant; design goal, not measured). A key presented after its retention is a new operation.

- Template and policy versions are also **content-idempotent**: a `PUT` of the same content answers `200` with the version that holds it. A template version published with the memory of its source is not such an answer: it is another version than its disk alone.

## Synchronous answers and operations

| Route | Answer |
|---|---|
| Create | `201` with the record once the guest is ready; the caller waits at most `timeout_secs` (default and ceiling `placement.create_wait_timeout_secs`, 60, and [what the start is known to need](../../lifecycle/create.md#cluster-side-managed-cell)) |
| Local pause, resume (local or archived), rollback, resize, touch, patch, kill, delete, snapshot | `200` with the record; an archived resume whose restore outlasts the caller's wait answers `503 restoring`, retryable, and a retry joins it, as does the resume of any other caller. Meanwhile a read answers the state `restoring` with `archived: true`, and every other verb `503 restoring` |
| Archived pause, fork, template publication, template startup, toolkit build, migration | `202` with an operation resource; `Location` names `/v1/operations/{id}`. On a standalone node a fork answers `201` with `{operation_id, sandboxes}` once every child settled, and the node serves no operations route ([lifecycle/snapshot-fork.md](../../lifecycle/snapshot-fork.md#fork-on-a-standalone-node)) |

`GET /v1/operations/{id}` answers the operation's snapshot: `operation_id`, `kind`, `state` (`accepted`, `running`, `succeeded`,
`failed`, `cancelled`), `revision`, the resource it acts on, its result or its error, and `created_at_ms`, `updated_at_ms`. A fork that asked for children also has `fork`, in
every state: `requested`, `ready`, `failed` and `pending` children, `ready_nodes` and `max_ready_per_node` (how the ready ones are spread over
nodes, two incarnations of a node being one; no node is named), and `failures`, the failed children counted by public code and `retryable`.
A template's publication and its startup build name in `result.template` the version they are of (`owner`, `name`, `version`, `artifact_id`)
and the checkpoint they made (`startup_artifact_id`): two builds of one name at once each name their own version.
`GET /v1/operations/{id}/events` is a server-sent event stream of **the operation's latest snapshot**: `event: operation` with `id` the
revision whenever a newer snapshot was read, and a keep-alive comment after 15 s of silence. The store keeps one row per operation and no
history, so a snapshot replaces the ones before it and a stream may skip a revision. A replica reads the operations that have a stream once a
second, up to 512 in one read of the store, whatever the number of streams. A stream ends:

- after the snapshot of an end state;
- 30 minutes after its open, and when the replica stops;
- when the credential it was opened with is no longer admitted, asked at each event and each keep-alive.

A client that has seen no end state opens the stream again with `Last-Event-ID` (a u64, 0 when absent). A revision above the current one
answers `409 revision_gap`: the client refetches the snapshot. The revision of an end state answers `204`: nothing follows. A replica holds at
most `api_server.event_streams_per_tenant` (64) streams of one tenant and `api_server.event_streams_max` (4,096) in all; past either, an open
answers `429 rate_limited` with `Retry-After`. A cluster operation is kept 7 days after it ends.

## Rate limits

A tenant's `rate_limits` give each route group a GCRA budget (`rate` requests a `period_secs`, with a `burst`): `list` (the
list `GET`s), `read` (every other `GET`), `create` (create and `:fork`), `delete` (every `DELETE`), `ticket` (the three
ticket routes), `pause_per_sandbox` (`:pause`, a budget per sandbox), and `mutate` (every other `POST`, `PUT` and `PATCH`). Each replica checks a request
after authentication and before its handler, in its own memory, holding the rate and burst divided by the number of replicas (the burst never
below one; a pause budget is not divided): **no limiter is shared across replicas**, and the cell-wide rate is the budget when traffic
spreads over the replicas ([control-plane/api-servers.md](../../control-plane/api-servers.md#rate-limits)). A request past its budget answers
`429 rate_limited` ("retry after N s") with `Retry-After`; in the enforced mode every checked answer carries the `RateLimit-*` headers;
`mode = "shadow"` counts and admits and sends no `RateLimit-*` header and never `Retry-After`. A reload installs new budgets at
once, counting what the old budget admitted within its window again at the new rate, so a reload gives no free burst.
A replica keeps the pause budgets of at most 65,536 sandboxes of a tenant: a pause past them, or of an ID that is another tenant's, draws on `mutate`.

**Open requests.** `max_in_flight = {create, other}` bounds the requests a tenant has open at one replica: creates and forks, and every other request
but the event streams. Both are 1,024 for a tenant that names none, are not divided by the replicas, and hold in shadow mode too. A request past its
bound answers `429 rate_limited` with `Retry-After: 1`, after its rate was checked and spent.

**The budget.** `{rate > 0, burst? (the rate by default, > 0), period_secs? (1 by default, 1 to 3,600)}`; a pause budget is
`{limit > 0, period_secs 1 to 3,600}` with a burst of its limit. A group the tenant does not name, or a tenant with no
`rate_limits`, is unlimited. Each replica's share: `interval = period × replicas / rate`, `burst_r = ceil(burst / replicas)` (at
least 1), `tolerance = interval × burst_r`. A check computes `next = max(tat, now) + interval`, refuses where
`now < next - tolerance`, and otherwise sets `tat = next` by compare-and-swap. `RateLimit-Limit` is `burst_r`,
`RateLimit-Remaining` `(tolerance - (next - now)) / interval`, `RateLimit-Reset` the whole seconds up to `next - now` (refused:
`tat - now`), and `Retry-After` at least 1 s, rounded up. The table is swapped whole, each bucket a cache-padded atomic: a check
takes no lock and allocates nothing. A reload keeps the buckets of a tenant whose limits did not change; a changed bucket starts at
`now + min((tat - now) × new interval / old interval, new tolerance)`, or empty where `tat <= now`. A tenant's pause buckets
are a map under one lock, pruned of spent entries once it holds 4,096. The limiter counts requests by group, mode and decision
(`allowed`, `limited`).

## Versioning

The contract carries a version that moves with every change: a minor for an addition, a major for a breaking change. A breaking change
moves the major and ships with every SDK in one release: there is no dual protocol and no migration window. The URL prefix `/v1` changes
only with the major.

## SDKs

The Rust SDK (`agentrun-sdk`) is the generated models of the contract plus a thin hand-written layer, and the CLI is built on it; Python and TypeScript models are generated from the same contract but are not maintained SDKs ([implementation/build.md](../../implementation/build.md#code-generation)). The SDK and the CLI each wrap idempotency keys (a fresh key per
logical call, reused across its retries), retries only retryable codes with `Retry-After`, and treats `create_outcome_ambiguous` by
deleting the listed `sandbox_ids` or waiting.

What the SDK does with the connection to a guest's agent ([guest-wire.md](../guest-wire.md)):

- **It waits for the agent, not for one connection.** A guest that was restored a moment ago may never answer a connection made before. Each gets 2 s for its
hello, then another is made after 100 ms, for 10 s in all. The time in which the owner holds the request while a paused sandbox wakes is no part of these 10 s.
- **A stream that nobody reads stops only itself**: output, input and files each come under credit.
- **A process outlives its connection.** The run that may be resumed attaches again where its output ended, so nothing is missing or comes twice, and gives up
once as many connections in a row as the retry policy has attempts brought nothing new. It does not wake a paused sandbox for this: it ends with an error that names the process and where its
output ended.
