# Security

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The threat model, the trust boundaries, and the pages of this area |
| Owner area | security |
| Depends on | [product/README.md](../product/README.md), [architecture/invariants.md](../architecture/invariants.md) |

## Threat model

**Tenant code is hostile.** It runs as root inside its guest, can read and write anything there (its own agent included), and may try to escape the VM, reach the host or
another tenant, exhaust a shared resource, or abuse the node's network position. Tenants are mutually distrusting. Operators, the platform's own processes and the nodes of one
cell are trusted; a node's processes trust each other only through checked channels (peer uid, owner lease). Clients are authenticated per call (tenant credentials) or per
sandbox (tickets).

| Boundary | Holds by | Page |
|---|---|---|
| Guest ↔ host, guest ↔ guest | The VM, the VMM's account, Landlock, seccomp, empty namespace, cgroups | [isolation.md](isolation.md#the-boundary) |
| Guest ↔ network | Kernel gates, the policy table, the deny set, the egress workers | [node/network/enforcement.md](../node/network/enforcement.md) |
| Guest ↔ its own node | Three rules no deny file controls | [isolation.md](isolation.md#what-keeps-a-guest-from-its-own-node) |
| Client ↔ guest | Owner ingress with tickets; credentials stripped | [node/network/ingress.md](../node/network/ingress.md), [contracts/tickets.md](../contracts/tickets.md) |
| Tenant ↔ tenant at the API | Every tenant check compares the caller's tenant with the tenant the ID encodes; another tenant's resource answers `404` | [contracts/identity.md](../contracts/identity.md) |
| Platform process ↔ platform process | One secret per identity; mutual TLS; role tokens | [keys-and-credentials.md](keys-and-credentials.md) |
| Process ↔ process inside a guest | Users and confinement; the sentry where chosen | [isolation.md](isolation.md#inside-the-guest) |

| Page | Holds |
|---|---|
| [isolation.md](isolation.md) | The layers, the guest's inside, the node's own addresses, credentials kept out, process confinement, safe paths, transport |
| [keys-and-credentials.md](keys-and-credentials.md) | Every credential, its rules, rotation, ticket keys, transport identities |
| [audit.md](audit.md) | What is recorded about tenants' actions and flows, and what is not |
