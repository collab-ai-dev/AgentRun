# Architecture

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The system in one page: its planes, the authorities and where each fact lives, the deployables, and the pages of this area |
| Owner area | architecture |
| Depends on | [product/README.md](../product/README.md), [architecture/invariants.md](invariants.md) |

## Planes

| Plane | Carries | Processes | Never carries |
|---|---|---|---|
| Control | Tenant API calls, lifecycle operations, placement, durable records | API servers, the control store, the admin worker, the collector, node control processes | Guest, ingress, egress or artifact bytes |
| Fact | Node inventories, state reports, rosters, offers | Nodes stream to API servers and the admin worker | Anything through the store or Redis |
| Data | Client traffic to guests; guest egress | The public ingress, owner ingress, egress workers, VMMs | Control credentials |
| Artifact bytes | Disk and memory chains, roots, documents, closures | Remote processes, durable origins, peers | Control-plane processes |

**Authorities**: the node that holds a sandbox is the authority on its runtime state (its database); the control store is the authority on what cannot be rebuilt (tenants, operations, anchors,
artifacts and copies, templates, condemnations); everything else is derived and rebuildable. A node keeps serving its sandboxes while the control plane is away.

```
flowchart LR
    C[Client] -->|API| A[API servers]
    C -->|ticket| I[Public ingress]
    A -->|placement, verbs| N[Node: control process]
    N -->|facts| A
    A --- S[(Control store)]
    A -. hints .- R[(Redis)]
    W[Admin worker] --- S
    W -->|verbs| N
    I -->|forward| O[Node: network process]
    O -->|vsock| G[Guest]
    N --> V[VMM] --> G
    N --- M[Node: remote process]
    M <-->|ranges| P[Peers]
    M <-->|objects| D[(Durable origin)]
    K[Collector] --- S
    K -->|deletes| D

```

## Pages

| Page | Holds |
|---|---|
| [invariants.md](invariants.md) | The safety invariants every change keeps |
| [deployables.md](deployables.md) | Each deployable, its state, its failure domain and what survives its loss |
| [flows.md](flows.md) | The main flows end to end: create, restore, pause and archive, migration, publication, collection |
| [hot-paths.md](hot-paths.md) | Each hot path's steps, what it may not touch, and the optimizations it keeps |
| [budgets.md](budgets.md) | Per-sandbox, per-host and per-cell budgets |
| [workspace.md](workspace.md) | The repository: crates, contracts, code generation, errors, tests and engineering rules |
| [crates.md](crates.md) | Every crate: scope, dependencies, core types, milestone; the layering rules and the checks that enforce them |
