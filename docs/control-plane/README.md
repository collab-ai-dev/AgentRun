# Control plane

| Field | Value |
|---|---|
| Status | Normative. Proposed target design; no implementation exists. |
| Scope | What the cell control plane is and is not: its deployables, its state layers, the pages of this area, its invariants, its failure behavior and its scale envelope |
| Owner area | control-plane |
| Depends on | [architecture/invariants.md](../architecture/invariants.md), [control-plane/store.md](store.md), [node/README.md](../node/README.md) |

## Purpose

The control plane coordinates many independently authoritative nodes into one **cell**. It adds tenant policy, owner resolution, fair
placement, durable lifecycle operations, artifact authority, a template registry, tenant warm stock and approximate quota to the standalone
node. **It never carries guest, ingress, egress or artifact bytes, and it never becomes the runtime authority of a sandbox**: the node that holds
a sandbox decides what is true about it. A node keeps serving its sandboxes while the control plane is away.

| It is not | Why |
|---|---|
| A byte path | The public ingress and the nodes carry data-plane bytes; nodes and object stores carry artifact bytes |
| A runtime authority | The node database holds a sandbox's runtime state; a liveness view or a missing directory entry never proves that a sandbox ended |
| A global serializer | No counter, lock or transaction is shared by all creates; quota is approximate, and each node's capacity ledger is the physical safety boundary |
| A Kubernetes runtime | The operator turns Kubernetes objects into calls on the public API; Kubernetes holds no runtime state |
| A multi-cell system | Each cell has its own store, tenant IDs and node tags; nothing coordinates cells |

## Deployables

| Deployable | Responsibility | Page |
|---|---|---|
| `agentrun-api-server` | Stateless replicas: the public API, the create route, the E2B facade, node routes, the data plane's reads, the warm controller's routes; embeds the scheduler and the placement engine | [api-servers.md](api-servers.md), [scheduling.md](scheduling.md) |
| `agentrun-store` | The authoritative cluster store: replicas over one PostgreSQL database, or one process on a SQLite file for development and drills | [store.md](store.md) |
| `agentrun-store-maintenance` | Online backup, integrity check and restore drill of the store database | [store.md](store.md) |
| `agentrun-admin` | Fenced durable-operation coordinators, the cell-wide fact and reap tenure, quota reconciliation, template distribution pushes, the warm controller | [workers.md](workers.md) |
| `agentrun-collector` | The only process that deletes from a durable origin | [artifacts/collection.md](../artifacts/collection.md) |
| `agentrun-operator` | The Kubernetes intent adapter | [operator.md](operator.md) |
| `agentrun-ingress` | The public ingress proxy: data plane, not control plane; it reads two routes of the API servers | [ingress.md](ingress.md) |
| `agentrun-desktop-gateway` | Browser access to desktop guests over the data plane | [desktop-gateway.md](desktop-gateway.md) |
| `agentrun-sim` | A deterministic interleaving and workload harness; a test tool, not a deployable | [implementation/test-strategy.md](../implementation/test-strategy.md) |

The derived state (Redis, or an in-process adapter) is a dependency, not a deployable.

## State layers

| State | Authority | Where | Rebuilt from |
|---|---|---|---|
| Sandbox runtime, local TTL, resources | The owner node | The node database | Node recovery |
| Tenants and policies, warm profiles, admitted nodes and tags, operations, anchors and tombstones, artifacts, copies and grants, templates and tools releases, condemnations | The control store | PostgreSQL (SQLite in development) | The database's own replication and point-in-time recovery |
| Owner directory hints, approximate quota, lost-node deadline mirror, template reads, template generation announcements | Derived state | Redis, or API server memory | Node facts, reconciliation and the store |
| Node view, placement operations, template catalog, policy snapshot, kept template reads | One API server | Process memory | Fact streams, the store, the client's retry |

**The store keeps only what cannot be rebuilt; Redis is a weak dependency with explicit per-call degradation.**

## Invariants

1. Control-plane processes never carry guest, ingress, egress or artifact bytes.

2. Correctness never ends at derived state: Redis loss costs availability or freshness, never ownership, termination or authorization.

3. **An ordinary create writes nothing to the control store.**

4. A replica serves its last known policy snapshot and template catalog while the store is away: a store outage costs freshness, not creates.

5. Every replica is interchangeable: no replica forwards a request to another or reads another's memory; the only exchange between replicas is the
template generation announcement through Redis.

## Failures

| Failure | Behavior |
|---|---|
| The store unreachable | Creates and takes go on from the last policy snapshot and the template catalog. Store writes fail: archived pause, fork, template writes, warm-profile writes, snapshot list and delete, node registration. A replica starts from its boot snapshot |
| Redis unreachable | Directory writes queue; owner lookups skip the directory; quota follows each tenant's degrade mode; template reads skip the shared tier; announcements stop and the 5 s poll remains |
| One API server replica lost | Its in-flight requests fail; a create attempt it sent ends at its node when the attempt's budget passes |
| The admin worker down | No durable operation advances, no template push, no quota reconciliation, no warm controller round; takes still refill their own stock |
| A node unreachable | It holds nothing in placement and quota; its sandboxes answer `503` or resolve through their anchors ([control-plane/anchors.md](anchors.md)) |

## Scale envelope

A cell grows by nodes; capacity grows by cells. Every API server replica dials every admitted node twice (facts and placement). Code sets no bound on
nodes per cell; the cell size is a design goal, not measured ([architecture/budgets.md](../architecture/budgets.md#cell)).

| Bound | Value |
|---|---|
| Templates distributed per cell | 1,024 entries |
| Warm profiles per tenant | 8 |
| Startup checkpoints per template version | 8 |
| Directory changes waiting for Redis | 16,384 |
| Template reads kept per replica | 2 × 2,048 |

## Standalone equivalence

A node runs with no control plane: it signs its own tickets in the same format, takes its tenants from its configuration, and serves the same public API
shape. Managed mode changes the ticket issuer and the control identities; it does not change data-plane semantics.
