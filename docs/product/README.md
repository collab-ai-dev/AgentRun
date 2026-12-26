# Product contract

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | What AgentRun is, its principles, its two modes, its tenant and workload trust model, the life of a sandbox and the kinds of state it has, and its guarantees and non-guarantees |
| Owner area | product |
| Depends on | [product/semantics.md](semantics.md), [product/capabilities.md](capabilities.md), [architecture/README.md](../architecture/README.md), [security/README.md](../security/README.md) |

## What AgentRun is

AgentRun runs untrusted code, mostly AI agents and the tools they call, in microVM **sandboxes**.
A sandbox is one isolated guest: one microVM, its disks, its memory and its network, under one
sandbox ID. AgentRun is two products in one Rust workspace that share one lifecycle implementation:

1. **The node** (`agentrund`): a single-host sandbox runtime. One set of three processes on each host
starts, pauses, restores and ends microVMs. It serves without a control plane, and its restart
never ends a sandbox.

2. **The cell control plane**: stateless API server replicas place sandboxes on nodes, keep the state
that cannot be rebuilt, and sign the tickets that let clients reach a sandbox. The data path never
passes through the control plane.

Agents mostly install dependencies, which creates new files; they run shells, interpreters and
package managers; they read and write files; they open network connections; and they wait, often
for minutes, between bursts. The design is judged from the cost of its mechanisms on these common
operations, never from one product's traces.

## Principles

Three principles outrank every page, decision, invariant and rule of this design:

1. **Extreme performance.** Every change is judged first by its cost on the hot paths: create,
restore, exec, I/O, network, teardown and placement. A regression is never the price of a
feature, of cleaner code or of stricter global consistency.

2. **Extreme availability.** No single point of failure or control. The design has no centralized or
single-owner coordinator on a hot path, no tenant-sticky or rendezvous routing, no globally
serialized counter, no synchronous consensus between replicas, and no mandatory database or RPC
round trip on a hot path. It prefers bounded, observable eventual consistency.

3. **Extreme resource density.** As many sandboxes on a host as its hardware allows. Every change is
judged by what it costs each sandbox and each host: resident memory, disk, CPU, threads,
processes, file descriptors and kernel objects. An idle sandbox costs as close to nothing as
possible. Immutable data is kept once on a host, not once in each sandbox.

How they apply:

- **No storage on hot paths.** No hot path reads or writes a store, a database, a remote service or
a synchronous persistence barrier to stay correct. Isolation, authorization, fencing and
idempotency come from checks the path already holds: a ticket verified offline, a fence compared
where its side effect lands, an idempotency key the node keeps, state settled in the background.
Durability is paid only where data is explicitly published.

- **The cost of a deviation is shown.** A change that may cost performance, availability or density
shows the cost and the alternatives, and needs the owner's approval before it lands
([decisions/register.md](../decisions/register.md)).

- **Every number is labeled**: a historical sandbox-lab measurement (revision, host, workload) or
"design goal, not measured".

## Modes

| Mode | Who places a create | Who signs tickets | Durable cross-node state |
|---|---|---|---|
| **Standalone node** | The node itself, on its tenant API | The node | None: a sandbox lives and dies on its node; no archive, no migration |
| **Managed cell** | The cell's schedulers, on the API servers | The API servers | The control store: anchors, archives, templates, tenants |

Both modes run the same node engine and the same state machines ([lifecycle/README.md](../lifecycle/README.md)).
A standalone node serves the same public API shape as a cell ([contracts/api/README.md](../contracts/api/README.md#surfaces)),
less the routes that need a control plane. A **cell** is one control store with its API servers,
workers and nodes. Cells share nothing.

## Tenants and trust

| Party | Trust | Isolation from others |
|---|---|---|
| Tenant | Authenticated by a bearer token or an E2B API key; acts only on its own resources | Every resource carries its tenant; another tenant's resource answers as absent |
| Workload (the code in a sandbox) | **Untrusted.** Assumed hostile, including to its own tenant's other sandboxes | A microVM per sandbox; a VMM process per sandbox under an account, cgroup, seccomp filter and filesystem ruleset of its own; per-sandbox network policy enforced by the host kernel |
| Guest agent | Runs inside the guest, so it is as untrusted as the guest | The node treats every answer of the agent as guest input |
| Node processes | Trusted by their cell for their own node only | A node's credential proves its node ID, never its claims about other nodes' sandboxes |
| Control-plane services | Trusted | Each holds a credential of its own |

The threat model and the trust matrix are in [security/README.md](../security/README.md).

## Life of a sandbox

| Stage | Authority | State the sandbox has |
|---|---|---|
| Creating | The node that admitted the attempt | Nothing durable before admission |
| Running | The owner node's row | Local: VM, memory, disk writer, network slot |
| Paused locally | The owner node's row | Local: a sealed checkpoint on the node |
| Archived | The anchor in the control store | Published: a checkpoint in a durable origin |
| Moved (restored elsewhere) | The anchor names the new owner; the owner's row holds the run | Local on the new owner |
| Ended | The node's ended row, or the tombstone | None, after physical release |

**Local state** lives on one node and dies with its host. **Published state** lives in a durable
origin and survives any node. A sandbox's state becomes published only by an archive, a protection
round or a publication; nothing else pays for durability.

### Ways a sandbox starts

| Start | What it does | Typical cost |
|---|---|---|
| Cold boot | Boots a guest kernel from a template's root | Design goal, not measured: seconds |
| Snapshot restore | Restores a template's startup checkpoint or a tenant's snapshot | Design goal, not measured: tens of milliseconds when the template's memory is held on the node |
| Take of running stock | Hands an idle, running warm sandbox to the request | Design goal, not measured: a few milliseconds |
| Take of frozen stock | Restores a paused warm sandbox's checkpoint | As a snapshot restore |

Evidence (sandbox-lab): historical measurement M-2 of [provenance.md](../provenance.md#measurements):
8 concurrent layered restores of 1,024 runs each over one shared base mapped their memory in
30.2 ms, and in 2.5 ms with a copy of the base for each guest, on a shared lab host
([node/memory/layers.md](../node/memory/layers.md#the-base-file-lock) explains the difference).

### What else a sandbox can have

| Item | Meaning | Page |
|---|---|---|
| Template | A tenant's named, versioned image and start: root filesystem, application, hooks, startup checkpoints | [control-plane/templates.md](../control-plane/templates.md) |
| Toolkit | A read-only tree of files built once from a URL into an EROFS image and mounted into sandboxes | [node/toolkits-and-exports.md](../node/toolkits-and-exports.md) |
| Live mount | An external volume mounted into a running guest through a CSI-backed provider | [node/mounts.md](../node/mounts.md) |
| Scratch disk | A template's extra writable disk that is not part of a checkpoint's portable state | [node/disks/roots.md](../node/disks/roots.md) |
| Export | A toolkit added read-only to a running sandbox | [node/toolkits-and-exports.md](../node/toolkits-and-exports.md#exports) |

### Operations on a running fleet

| Operation | Meaning | Page |
|---|---|---|
| Maintenance (drain) | An operator closes a node's admission; its sandboxes keep running | [operations/runbooks.md](../operations/runbooks.md#drain-a-node) |
| Evacuation | Every sandbox on a drained node is migrated | [lifecycle/migration.md](../lifecycle/migration.md#evacuation) |
| Migration | One sandbox moves, running or paused, to another node | [lifecycle/migration.md](../lifecycle/migration.md) |
| Periodic protection | A running sandbox's replica is refreshed once a period | [lifecycle/protection-and-host-loss.md](../lifecycle/protection-and-host-loss.md) |
| Host-loss recovery | Protected sandboxes of a dead host restart elsewhere from their replicas | [lifecycle/protection-and-host-loss.md](../lifecycle/protection-and-host-loss.md#recovery-round) |

## Guarantees

1. A sandbox ID names one sandbox for ever and is never reused.

2. A create answers a ready sandbox or an error; there is no success while the start still runs.

3. A create starts only from the source it names; a failed restore is an error, never a boot.

4. A sandbox never runs twice under one ID: no double run, by construction of the anchor and the
fences ([architecture/invariants.md](../architecture/invariants.md)).

5. A process restart of any node process never ends a sandbox.

6. A paused sandbox never expires; the TTL bounds running time.

7. An archived sandbox can be resumed on any node of its cell that can read its origin.

8. A ticket keeps working across a pause, a resume and a move of its sandbox until it expires.

9. A tenant never reaches another tenant's sandbox, artifact or traffic; a denial answers as absence.

10. `410` is never answered from silence or a timeout.

11. Memory pressure on a host never pauses or touches a running sandbox.

## Non-guarantees

1. No power-loss protection: nothing on a node syncs. A host reset loses every sandbox on it that
no archive or replica published.

2. A host loss loses every running sandbox whose tenant asked for no protection.

3. A ready answer lost after the API server sent it cannot be detected; the sandbox lives its TTL.

4. Open connections end at a migration's stop and at a host loss.

5. Quota is approximate: it counts what live nodes report, and a silent node holds nothing. Node
capacity, not quota, is the physical bound.

6. A list is best effort by default: a node that does not answer is skipped and counted.

7. There is no exclusivity between sandboxes that mount one volume.
