# Open questions

| Field | Value |
|---|---|
| Status | Register. Proposed target design; no implementation exists. |
| Scope | Every question this design leaves to a later measurement or to the team, with what AgentRun does meanwhile, and the owner's choices settled on 2026-11-30, with the options not taken |
| Owner area | decisions |
| Depends on | [decisions/register.md](register.md), [product/capabilities.md](../product/capabilities.md#excluded) |

Each open entry keeps sandbox-lab's behavior until a run named in [implementation/benchmarks.md](../implementation/benchmarks.md), or the team at the
milestone it names, decides it. On 2026-11-30 the owner settled every choice this design had left to the owner: **follow sandbox-lab**. D-3 and D-16 are
withdrawn ([register.md](register.md#deviations-from-sandbox-lab)), the exclusions of [product/capabilities.md](../product/capabilities.md#excluded) stand
(sandbox-lab builds none of them), a standalone fork answers as sandbox-lab's does ([lifecycle/snapshot-fork.md](../lifecycle/snapshot-fork.md#fork-on-a-standalone-node)),
and each entry under [Settled](#settled-sandbox-labs-behavior) keeps sandbox-lab's behavior. A settled entry keeps its options as the record of what a later
measurement could reopen.

## Open measurements and team choices

### Starts in flight per node, cell against node

The API server's artifact planner passes over a node with 16 starts in flight (`api_server.max_starting_per_node`), while the node's own starts lane follows its CPUs up to
256. **Meanwhile**: both bounds, as built. Measurement with several replicas and nodes.

### Far joins

A read that joins a flight past the bytes the flight delivered waits for the prefix; how such a join is served (a second request for its own range, or a wait) is not decided.
Measurement.

### Peer transport cost

The time and provider CPU of a peer read over HTTP/2 on TLS 1.3 are not measured against the transport it replaced. Measurement.

### Started device sweep

A device a dead remote process had started (quiesced, its server's pid set) is never swept, and a process that dies between removing an immutable device's record and writing its
kept record leaves an unrecorded started device; both leak until a host reset. **Options**: take the mark's lock at recovery of a started device; write the kept record first. Low
cost; decide at implementation.

### Egress worker qualification

No flow goes through an egress gateway; worker throughput, latency and density are not qualified, and the 256 KiB socket budget per proxied connection limits throughput on long paths.
Measurement.

### Toolkit fetch overlap

A create's toolkit image fetch runs before its VM's restore, not beside it. Measurement.

### PVM qualification

A PVM node's runtime acceptance on a cloud provider's PVM host has not run. Measurement.

### Scheduler concurrency

Scheduler concurrency and independent progress of requests under load are not settled upstream. Measurement with the scheduling scale harness
([implementation/benchmarks.md](../implementation/benchmarks.md#scheduling-scale-harness)).

### OverlayBD release

The portable layer and ZFile formats must read in upstream OverlayBD's tools; the source pins no release, and its one recorded differential used a vendor
build (`v1.0.18-aenv.1`). **Meanwhile**: M0 pins a `containerd/overlaybd` release by its archive's SHA-256 and runs the differential of
[artifacts/formats.md](../artifacts/formats.md#interoperability) against it before any portable vector is frozen. Team, at M0.

### Speculation mitigations in a sentry guest

Decided by the source on 2026-11-16 and designed here: a template's `sentry_options.cpu_mitigations` (default false) keeps the guest's mitigations,
and `indirect_branch_barrier` adds an indirect branch barrier for the sentry ([sentry/README.md](../sentry/README.md#when-a-guest-runs-it)).
What stays open: the barrier's cost at the current switcher revision is not measured (an IBPB cost about 3.1 us a switch at revision 11, M-39). **Meanwhile**:
the default stays `mitigations=off`. Owner: none; a measurement at milestone M10 settles the cost.

### Windows firmware source

The qualified Windows firmware is pinned by size and digest only; the source names no project, version or build for it (its macOS firmware is EDK2's
Cloud Hypervisor release). **Meanwhile**: the firmware is an input the operator supplies, checked by digest at qualification. Team, at M9: record the
build that produced it, or qualify EDK2's Cloud Hypervisor build for Windows.

## Found while building M0

Each entry below is a gap or a conflict the M0 implementation met in this design. **Meanwhile** names what the implementation
does until the owning page decides it.

### Homes of two formats the crate table does not place

The owner claim of [node/restart-and-adoption.md](../node/restart-and-adoption.md#owner-lease) and the dirty set file of
[vmm/firecracker.md](../vmm/firecracker.md) have vectors owed at M0 and no crate in [architecture/crates.md](../architecture/crates.md#the-crate-table).
**Meanwhile**: `agentrun-vmm-ir` carries `OwnerClaim` (the control process writes it and the driver's discovery reads it, and both
link that crate), and `agentrun-cow` carries the dirty set file (both VMMs link it and the node reads it).

### Peer transport messages before remote reads exist

`peer.proto` belongs to remote reads (M6), yet M0's exit decodes its vectors. **Meanwhile**: `agentrun-codegen` decodes every
protobuf vector with a decoder driven by the compiled descriptor set, the peer transport's included; the typed code arrives with
`agentrun-remote-reads`.

### Guest wire control frames before generated operation models

M0 builds the guest wire's framing; the generated agent operation models are M1. **Meanwhile**: the control frames the vectors
use (hello, hello_ack, request, response, error, keepalive; the `probe` and `reclaim_guest` operations) are typed structs that
refuse unknown fields, and every other operation is refused. The idempotency key is bounded at 128 bytes as
[contracts/guest-wire.md](../contracts/guest-wire.md) states; `agent-operations.schema.json` counts characters.

### The network policy's canonical header

[contracts/schemas/internal-api.schema.json](../contracts/schemas/internal-api.schema.json) spells the canonical bytes' header
`sandbox-network-policy`; [contracts/api/network-policies.md](../contracts/api/network-policies.md#canonical-bytes) and the vectors
spell `agentrun-network-policy`. **Meanwhile**: `agentrun-network-policy` and `specs/openapi/internal.yaml` follow the page and the
vectors; the schema is a defect to fix in the same change as its page.

### The LSMT vector's zeroed run

`vectors/artifacts/lsmt-layer.valid.bin` gives its zeroed run media offset 0. The upstream OverlayBD reader (v1.0.18) refuses a
zeroed mapping whose media offset lies before the data start. **Meanwhile**: `agentrun-layer-codec` decodes both placements, its
streaming encoder places a zeroed run where the upstream writer does, and the vector is kept until
[artifacts/formats.md](../artifacts/formats.md#lsmt-layer-file) states the offset of a zeroed run.

### Spellings inside portable documents

The root vector writes a physical copy's `copy` as hyphenated UUIDv7 text, while [contracts/identity.md](../contracts/identity.md#encodings-used-by-identities)
refuses hyphens in UUID text; [artifacts/formats.md](../artifacts/formats.md) writes assigned names `uuid7-{tenant}-{uuid}` inside
documents and the identity table writes `uuid7:{tenant}-{uuid}`. **Meanwhile**: inside portable documents the implementation
reads and writes the spellings the vectors use, and everywhere else the identity page's.

### Public records the API pages do not shape

The pages of [contracts/api/](../contracts/api/README.md) name, without a field table, the snapshot record, the template and
template version records, template distribution, the operation resource, an object copy and the two restore sources.
**Meanwhile**: `specs/openapi/public.yaml` shapes each from the fields the pages mention and the internal schema's matching
types; a page that adds the table decides them.

### Workers that read the node registry

The collector delivers condemnations to every admitted node incarnation and refuses a decision when the admitted set moved
([artifacts/collection.md](../artifacts/collection.md)), but the role table of [control-plane/store.md](../control-plane/store.md#access-roles)
grants the collector only an origin's tenure, copies and condemnations; the admin worker likewise reaps lost nodes and reconciles quota
([control-plane/workers.md](../control-plane/workers.md)) with no read of the node registry or the tenants' policies in its row.
**Meanwhile**: the store admits the collector and the admin worker to the read-only admitted-node snapshot, and the admin worker to
the tenants' policy snapshot.

### A held resume on a backend with no unseal

A held resume ([vmm/README.md](../vmm/README.md#operations)) unseals the drives a capture sealed. Neither backend's API, as
[vmm/firecracker.md](../vmm/firecracker.md) and [vmm/cloud-hypervisor.md](../vmm/cloud-hypervisor.md) extend it, defines an unseal
request. **Meanwhile**: both drivers move each sealed writer onto a new child, so each held resume adds one level of chain depth.

### Rows this copy of the design lost

This copy of the design was rebuilt from a rendered page. Where a table cell held `\\|` inside code, the renderer split the row at it and
dropped the cells past the header's count, so the end of 47 rows is lost: each ends in an unclosed code span. The implementation
read each such row by the sense of its page and the standard it names; the original Markdown restores them.

| Page | Lines |
|---|---|
| [contracts/api/sandboxes.md](../contracts/api/sandboxes.md) | 163 |
| [operations/README.md](../operations/README.md) | 22 |
| [security/isolation.md](../security/isolation.md) | 92 |
| [sentry/confinement.md](../sentry/confinement.md) | 18, 21, 384, 386, 389, 522, 773 |
| [sentry/files-and-paths.md](../sentry/files-and-paths.md) | 270, 271, 273, 295, 487, 490, 492, 706, 742, 858 |
| [sentry/integration.md](../sentry/integration.md) | 58 |
| [sentry/memory-and-processes.md](../sentry/memory-and-processes.md) | 673, 812 |
| [sentry/network-and-ipc.md](../sentry/network-and-ipc.md) | 271, 395, 766 |
| [sentry/oci.md](../sentry/oci.md) | 69 |
| [sentry/platform.md](../sentry/platform.md) | 134, 135, 520, 525, 526 |
| [sentry/switcher-kernel.md](../sentry/switcher-kernel.md) | 45 |
| [vmm/cloud-hypervisor.md](../vmm/cloud-hypervisor.md) | 138, 167, 235, 243, 260 |
| [vmm/firecracker.md](../vmm/firecracker.md) | 49, 96, 120, 122, 165, 185, 298, 359, 360 |

### One node-control token or one for each node

[control-plane/workers.md](../control-plane/workers.md) gives the admin worker one node-control token (`SANDBOX_NODE_CONTROL_TOKEN`),
while the API server presents each node's own control token from its admission. **Meanwhile**: the admin worker reads
`SANDBOX_NODE_CONTROL_TOKEN` as whitespace-separated `node_id=token` entries and presents each node its own token, and so does the
collector; a node with no token is not called.

### Values the design leaves open

| Value | Meanwhile |
|---|---|
| The canonical text of a warm key | Parts joined by `:`, digests as bare hexadecimal, limits as `l` and 16 hexadecimal digits of their digest; at most 240 bytes |
| Guest paths a mount slot may not use | `/dev`, `/proc`, `/sys` and the agent's own `/run/agentrun*` directories, and every path above or below one |
| The digests of a policy composition and of an effective policy | Not built: no byte layout is stated and no vector exists |
| A forwarded metadata set that fails its MAC or time bound | `invalid_ingress_request` (400) |
| A metric family name met twice at registration | Counted in `agentrun_metrics_name_conflicts_total` |

### Identity spellings the schemas state otherwise

[contracts/schemas/internal-api.schema.json](../contracts/schemas/internal-api.schema.json) spells some identities otherwise than
[contracts/identity.md](../contracts/identity.md#identity-table): a node ID as 1 to 64 of `[A-Za-z0-9_]`, a tenant name that may end
with a hyphen, an artifact ID whose UUID must be version 7 or 8, and a UUID as `format: uuid`, which JSON Schema spells with hyphens.
**Meanwhile**: `specs/openapi/` follows the identity page for the first three, and an assigned name in an origin object name is
version 7 as its parser requires. Generated models still carry a `format: uuid` field as `uuid::Uuid`, which reads both spellings and
writes hyphens; the simple form on the wire waits for a code generator that maps `format: uuid` to the identity crate's spelling.

### Derivations without a row in the identity table

Two names are derived and have no row in [contracts/identity.md](../contracts/identity.md#the-shared-hash) and no vector: a mount
session ID ([node/mounts.md](../node/mounts.md#providers-and-sessions)) and the operation of a warm stock create
([control-plane/workers.md](../control-plane/workers.md#warm-controller)). **Meanwhile**: `agentrun-identity` derives both with
the shared hash. A session ID is its kind's prefix and the hex of `H("agentrun-mount-session", kind, fields)`; an optional field is a
presence byte, then the field. A warm stock create is `v8(H("agentrun-warm-stock-create", tenant, fence as u64, process epoch,
counter as u64))`. Unit tests hold golden values until vectors exist. No page states a live mount provider's name; every reader
takes the template mount slot's pattern: 1 to 64 of `[a-z0-9.-]`, the first a letter or digit.

## Settled: sandbox-lab's behavior

### Base lock in a restore burst

Restores of one template map their runs under one lock of the base file, so a burst waits on it (M-5: 312 ms against 26 ms with a copy of the base each; M-6). With pieces,
joins of 4 and runs kept whole in a publication, 1,000 restores at once over one base still spend about 100 ms of each load on the lock for 186 pieces (M-273), and that
burst is the reversal condition of [memory.md](memory.md#mm-2-a-run-cap-that-grows-with-memory-joins-of-4-pages-restores-mapped-in-pieces). **Settled**: one shared
base under its lock, pieces, joins of 4, runs kept whole. **Options not taken**: a seal join of 16 pages (87 of 186 pieces gone for 3.0 MiB more in the layer, a load of 32 ms against
97 ms; the copy runs inside a guest's stop, M-274); a join of 64 (151 gone for 10.2 MiB, 13 ms); a window of loads per base (15 % in a probe, M-272); a copy per restore (costs
disk and memory density); finer locking (costs patch size).

### Node store writer on a start's answer path

A start holds the node store's one writer on its answer path (group commit is in progress upstream). **Settled**: one writer per database, as built.

### Round fetch after a target restart

A target that restarted seconds before a running move can refuse both of a round's chain documents from its source, and the target fetches each round once, so the move fails
as `target_failed` and the sandbox runs on at the source. **Settled**: one fetch for each round, as built; the move is asked again. **Options not taken**: the target asks again within the
round's call when the refusal is temporary; the source publishes a round before it asks.

### Control process memory at CPU-sized lanes

The control process's component request is 256 MiB, while after a burst at 256 starts it held 351 to 511 MiB (M-288). **Settled**: the request stays 256 MiB, and admission
sells the rest.

### VMM threads on two NUMA nodes

With a VMM's event loop and vCPU threads on two NUMA nodes, bulk vsock transfers are up to a quarter slower (M-309). **Settled**: the scheduler places
threads, and no CPU is pinned (the owner's rule). **Options not taken**, since both pin CPUs: one NUMA node's CPU set for each VMM; the event loop's affinity to its vCPUs' node.

### A reap during a split between the API servers and the admin worker

The lost-node reap reads the admin worker's own view of a node. Where API server replicas still reach a node and only the admin worker does not, a
tenant's explicit pause of an `on_expiry: kill` sandbox goes unseen by the reap, which may tombstone it. **Settled**: as built (D-52 covers the
node's own pauses). **Option not taken**: before the first tombstone of a node in a round, the admin worker asks one API server replica whether its fact stream
of that node is live, and a node any replica hears is not unreachable (one internal call per suspect node per round).

### Live epoch retirement

A node that spends its marks while serving refuses native creates until restart. Retiring while serving closes every running guest's admission at once. **Settled**: as built; a node retires its epoch only at a restart.

### Device starts in a burst

Where the driver resizes started devices, the node keeps 128 disk devices and 128 memory devices started from the remote process's start. A burst of more than 128 distinct
images or checkpoints starts each further device on its path, and the first such burst also adds it: no added device of those shapes is stocked there. No such burst is
measured at these counts. On the 6.8 driver a started device fits only its exact shape, so the node keeps 128 added devices of each kind instead. **Settled**: the counts
as built; more devices started ahead would cost about 1.5 MiB of host memory each (M-297).

### Image device read-ahead

A served image device mapped as a pmem device keeps the host's read-ahead (4 MiB under a common tuning), and outside a burst's read advice a guest's fault reads that
window around itself into the device's page cache. The node sets read-ahead only on memory devices. **Settled**: as built; image devices keep the host's read-ahead
(128 KiB on them would cost one ioctl a device).

### First reads of overlay images

No build records an overlay root's images' first reads, so a first start across nodes fetches each of their reads from the origin as the guest faults. **Settled**: the
image's own hint. **Options not taken**: a recording of the images' reads in the build; a hint from a first start on the build node; nothing (the images are often decoded locally).

### A memory device's window cost

The first guests of a burst wait about a millisecond for each window of pages a memory device serves, and read about a hundred of them in turn. **Settled**: as built.
**Options not taken**: map from files what the node holds hot; hand a read to the pool without the runtime's lock; a prefault that yields while guests wait; a larger inline budget for
memory devices.

### Receive-side limits

A guest's bandwidth has a ceiling on its transmit side only, and neither the rate nor the number of its new flows is limited. **Settled**: as built, with no receive-side limit (one would cost a per-packet check).

### Live mount provider

No production live mount provider exists; the verification provider holds every credential in one process with no fence. A take picks a node with stock without reading its mount room.
**Settled**: sandbox-lab's scope: the verification provider for drills and CSI providers for production; a take reads no mount room.

### macOS cold create

A cold macOS create waits for macOS to start its third-party daemons and to name its interface (23 to 30 s observed). **Settled**: as built; a cold create waits for them.

### Pods in the sentry on a plain Kubernetes node

Answered by the owner on 2026-11-17: production runs no Kubernetes and no containerd in a sentry guest, so a sentry guest needs no
container service. A pod runs in the sentry only on a plain Kubernetes node, whose own containerd starts each container of the pod
through `agentrun-sentry-oci`, named by a RuntimeClass ([sentry/oci.md](../sentry/oci.md#where-it-runs)). What stays open is what such
a node needs, which the source has not designed either: its kernel with the switcher, booted with `aspace=on`, `ia32_emulation=off` and
`oops=panic` (the node's own boot line has no `oops=panic`); `agentrun-sentry` and `agentrun-sentry-oci` on the node, which the tools drive
does not serve; a runtime handler of containerd's runc shim whose binary is `agentrun-sentry-oci`, and a RuntimeClass that names it; and
the boundary, since the sentry is then the only one between a pod and the node's kernel, at costs approved only for a guest of the
platform. **Settled**: the runtime is specified and qualified from a drill in a sentry guest; no production path runs it.

### Store durability after a lossy restore

The control store's invariants (a tenancy is never given twice, fences rise, a version number is never reused, copy states move forward) assume that no
acknowledged commit is lost. The source leaves durability to the operator's database (synchronous replication was proposed and rejected by the owner;
the stated objectives are a recovery point of 10 minutes and a recovery time of 30), and no step after a point-in-time restore or a lossy failover reconciles
what nodes acted on: a node may hold a run at a tenancy the store no longer records, have ended a run after a lost `committed`, or have deleted a kept copy
on a lost release. **Settled**: sandbox-lab's behavior: the operator's database keeps its commits; after a restore that may have lost commits, the
runbook drains every node and evacuates before admission reopens ([operations/runbooks.md](../operations/runbooks.md#restore-the-control-store)). Neither synchronous replication nor a reconciliation from the nodes' rosters is designed.

### Operator sandbox lifetime

The Kubernetes resources carry no lifecycle field, so an operator-made sandbox runs to the deployment's default TTL and ends; what the operator does with
an ended sandbox is not settled (the source's reconcile does not name the case). Its dedupe by label rests on a list that may lag a create, so two reconciles close together can create twice.
**Settled**: sandbox-lab's behavior: the resources carry no lifecycle field, and a create there carries no idempotency key.

### Store layout migration

Neither the node store nor the control store migrates a database of another layout: a node rebuilds from empty node directories after an evacuation, and the control
store has no in-place path across layouts. **Settled**: sandbox-lab's behavior: each store refuses another layout at open.

### Re-pin of a template version to a later release

A template version pins its tools image and its kernel for its life ([guest/boot-contract.md](../guest/boot-contract.md#tools-releases-and-pins)), so a
kernel fix reaches a template only through a new version. The source's owner asked for a re-pin of a version to a later release; it is not built.
**Settled**: as built; a fix reaches a template through a new version, and no version moves to a later release.
