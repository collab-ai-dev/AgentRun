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
version 7 as its parser requires. Code generation maps a `format: uuid` field to the identity crate's UUID (the public models to text
under the identity page's pattern), so every UUID on the wire is the simple form.

### The guest kernel in the repository

[architecture/workspace.md](../architecture/workspace.md#upstream-sources) lists the guest kernel among the squashed subtrees of
`upstream/`; [guest/boot-contract.md](../guest/boot-contract.md#kernel) says its source "is not a subtree of the repository".
**Meanwhile**: the boot contract holds, since it defines the kernel's build. `upstream/` holds Firecracker and Cloud Hypervisor as
subtrees; the kernel's patches are files under `upstream/patches/linux/`, each naming the pinned tag and commit, applied to a clone
at that commit outside the repository. A kernel subtree would add about 1.5 GB to every checkout for two patches.

### Derivations without a row in the identity table

Two names are derived and have no row in [contracts/identity.md](../contracts/identity.md#the-shared-hash) and no vector: a mount
session ID ([node/mounts.md](../node/mounts.md#providers-and-sessions)) and the operation of a warm stock create
([control-plane/workers.md](../control-plane/workers.md#warm-controller)). **Meanwhile**: `agentrun-identity` derives both with
the shared hash. A session ID is its kind's prefix and the hex of `H("agentrun-mount-session", kind, fields)`; an optional field is a
presence byte, then the field. A warm stock create is `v8(H("agentrun-warm-stock-create", tenant, fence as u64, process epoch,
counter as u64))`. Unit tests hold golden values until vectors exist. No page states a live mount provider's name; every reader
takes the template mount slot's pattern: 1 to 64 of `[a-z0-9.-]`, the first a letter or digit.

### RDCleanPath bytes the desktop pages leave to IronRDP

[guest/desktop-services.md](../guest/desktop-services.md#gateway-connection) and [control-plane/desktop-gateway.md](../control-plane/desktop-gateway.md#checks)
name the `RDCleanPathPdu` of version 1, the request's fields and refusals and a response with the peer's chain, but no tag, type or
error code, and nothing of a refused negotiation. **Meanwhile**: IronRDP's `ironrdp-rdcleanpath` (0.3.1; one structure since 0.1.0)
defines every byte, and `agentrun-desktop-protocol` reproduces its test suite's and its encoder's bytes: version 3390 (3389 + 1);
explicit tags [0] to [7] and [9] in order, [8] reserved; text as `UTF8String`, X.224 as `OCTET STRING`, the chain as `SEQUENCE OF
OCTET STRING`; an error of `errorCode` [0] and the optional `httpStatusCode` [1], `wsaLastError` [2] (16 bits each) and
`tlsAlertCode` [3] (8 bits); and it refuses whatever IronRDP's decoder refuses, an unknown field among them. Following IronRDP,
a guest confirm that refuses the negotiation goes back beside error code 2, so the browser's RDP client can say why, and the
gateway answers an unreachable owner with the standard reason 103 (and HTTP 502) and a failed guest TLS handshake with 105 (and
its alert). Three readings are stricter than IronRDP's, each on bytes no IronRDP peer writes: another version is refused (IronRDP's
stream detection refuses it too), a response must carry a certificate for the pin, and an answer with both an error and a
response is read as the error.

### The mount ledger's home

[architecture/crates.md](../architecture/crates.md#the-crate-table) has the node store's backend implement the mount ledger port
of `agentrun-mounts`, yet the node store depends on neither the mount plane nor anything that names the port's records. **Meanwhile**:
`agentrun-node`, which links both, implements the port over the node store's `mount_sessions` and `mount_attachments` rows (each
compare-and-set one transaction of the node database's writer, a holder count the count of a session's rows), bound to the store
once the engine over it exists and holding it weakly. The node store gained one read: every attachment, which a reconciliation
pass reads whole. The ledger holds no `live_fs` capture policy: a start writes its mounts and their policy into its row's `mounts`
section, and a restarted node restores both from the row before its inventory (a sandbox the ledger read back keeps its declarations
and takes the row's policy; a paused sandbox, whose live attachments its pause released, gets its live declarations and its count back
from the row, so its resume acquires them again). A sandbox whose row ended or went while its attachments stayed (a crash between the
two) is torn down after the inventory. A resume acquires the live mounts' servers again before its network, admits the run with
their new forwards, and has the guest mount them at the run's remount generation once it runs; a guest that does not mount them is
logged, not yet quarantined.

### Scratch disks and live filesystems the engine does not hand a VM

[node/mounts.md](../node/mounts.md#the-create-flow) arms each scratch disk and virtio-fs device into the VM specification and
has the guest mount each scratch disk after readiness. Two deltas also stand for one disk: the plane made
`<dir>/<sandbox>/<mount>.delta` over the shared base, and the local assembly lays a copy-on-write delta over any scratch data disk the
specification names. **Reading taken**: the drive names the shared base and the local assembly's delta is the sandbox's, so on a real
backend the plane makes no delta of its own and its row lists no file (a teardown removes nothing of the base); the simulated backend,
which has no local assembly, keeps the plane's delta under `scratch-deltas/` of the first data directory. A boot joins each scratch
disk's drive to its specification after the template's data disks, in name order, and once the guest is ready asks `mount_block` of
each, from the device the drive's position gives (`/dev/vd<x>` in the device layout), with the owner and mode of its fresh root, before
the slots' placeholders and the live mounts. **Meanwhile**: a restore, a take and stock refuse a scratch disk as infeasible (a restore
keeps its checkpoint's drives); no capture unmounts one yet (the strict unmount and its parked `tmpfs` are built in the agent,
`unmount_block`, and no node path sends it); a live filesystem (virtio-fs) still joins no specification, so a node whose backend would
mount one refuses it as infeasible before any side effect. *(Since: a capture sends `unmount_block`, and a boot's specification takes the live
filesystems; see "Found while building the live mount provider".)*

### One virtiofsd for a shared exporter session

An exporter session is shared by every sandbox of the node that names the same directory session, access and cache
([node/mounts.md](../node/mounts.md#providers-and-sessions)); a virtiofsd serves one vhost-user frontend and ends when it leaves,
and a probe that connects to its socket would take the frontend's place. **Reading taken**, for availability (one daemon's failure
reaches one VM) and because a daemon cannot serve a second frontend: one virtiofsd per frontend. The exporter's identity names its
holder, the sandbox whose VM is its frontend (`MountSessionId::exporter` hashes the holder's ID after the cache preset), as an
`exclusive` live mount's does; sandboxes share the directory session (the proof of the host directory under its access and domain),
which is released when its last exporter is. The exporter never connects to probe a daemon: it proves the daemon by its pid and start
time in its owner manifest and the socket by its file. The density cost is one daemon (a few MiB) for each mount of each sandbox.
**Meanwhile**: the pages prove a socket "owned by the node's uid; not group or world writable" and say nothing of how Cloud Hypervisor,
running as the VMM account, connects to it, and no start reaches the exporter until the engine hands a VM its filesystems.

### The mount server's control protocol

`mounts.providers.<name>` names a server binary ([node/mounts.md](../node/mounts.md#settings)), and the verification provider is
one daemon under `<system_dir>/mount-server` that takes each credential over a control socket, but no page or schema states that
socket's messages or the manifests a restart adopts. **Reading taken** (built; "Found while building the live mount provider" has the
rest): one JSON object a line each way over `<system_dir>/mount-server/control.sock` (mode 0600 in a 0700 directory, a peer of another
uid refused on Linux): `hello` (pid, start time, version), `start` (the session ID the ledger derived, the store, read-only, the cache
bound and the credential's text: the one message that carries it), `status` (`running` on a port, `stopped` with what its cache owes,
or `absent`) and `stop` (sends the store what it owes, then forgets the session). The daemon's manifest (`daemon.json`: pid and start
time) lets a restarted node adopt it, and each session's (`sessions/<id>.json`: port and store, never the credential) with the cache's
journal lets a restarted daemon adopt what a session's cache owes at the session's next start. A provider's `server` is the node's own
binary: `agentrund mount-server --dir <dir>`.

### Who asks the cell for present copies

[artifacts/publication.md](../artifacts/publication.md#object-keys-and-copies) has "the node" ask `copies:present` before `send`, and
[contracts/node-control.md](../contracts/node-control.md#node-to-cell-calls) lists it among the calls a node makes with its `nodeIdentity`
token; [node/control-process.md](../node/control-process.md#credentials) gives the node token to the control process, whose cell client
([control-plane link](../node/control-process.md#control-plane-link)) does not list the call, while `send` runs in the remote process and its
order ([contracts/node-channels.md](../contracts/node-channels.md)) carries no copies. **Meanwhile**: the remote process asks within `send`,
as [validation/worked-traces.md](../validation/worked-traces.md) has it, with `node.control_plane_url`, `node.node_token_file`, the node's
`[tls]` identity and `node.control_request_timeout_secs`; it reads the token at its start (a file outside the secret rules refuses the start)
and again when the cell answers `401`. A lookup the cell does not answer counts each of its names as having no present copy: a new copy is
always correct, so a lookup never fails a publication (counted in `agentrun_publication_present_lookups_failed_total`).

### The store read behind `copies:present`

The API server answers `copies:present` from the store's copy rows ([artifacts/publication.md](../artifacts/publication.md#object-keys-and-copies)),
but [contracts/schemas/internal-api.schema.json](../contracts/schemas/internal-api.schema.json) has no store route that reads them and the role
table of [control-plane/store.md](../control-plane/store.md#access-roles) gives copies to the collector alone. **Meanwhile**: the store serves
`POST /internal/v1/origins/{origin_id}/present-copies` (`OriginCopiesRequest`, answered `OriginCopiesAnswer`) to the API server's role,
declared in `specs/openapi/internal.yaml`. A name answers its newest `present` copy, whose row is keyed by the copy (`objects/<name>.<copy>`);
a condemned or deleted copy answers none, and so does every copy of a name whose row a condemnation keyed by the object (`blobs/<name>`, as
condemnations record them today) and that is not `present`, since that row does not say which copies its delete takes.

### A ready transition with no copy list

[Readiness](../artifacts/publication.md#readiness) has the ready request carry the copies a publication stores or reuses, insert a `present`
row for each new one and refuse a reused one that is not `present`. The internal API's ready request, archive commit artifact and node
publication status carry object names only (`object_digests`), so no transition binds a copy. **Meanwhile**: no `present` row is written
outside tests, and `copies:present` answers none for every name until a transition binds copies (the store's copy logic has the binding
for it); nothing else changes, since a new copy is always correct. **Resolved in `specs/`**: the ready request, the archive commit's
artifact, the node's publication status, the store's template registration and record, and `RegisteredTemplateRef` carry an optional
`copies` list (`ObjectCopyRef`: the object, its copy, and whether the transition stored it new). The node fills it from the copies its
publication's root binds; a list over the 4,096 one call carries is left out (the transition binds none, which a new copy keeps correct).
The store binds each copy in the transition's own transaction on the origin its first durable location names: a new copy gets a `present`
row (one already present stays), a reused copy must be `present`, and a condemned or deleted one refuses the transition.

### Where a node keeps the roots and documents it serves its peers

[Peer exports](../artifacts/publication.md#peer-exports) keep "the canonical root where the node's range provider looks for roots", and
[contracts/peer-transport.md](../contracts/peer-transport.md) reads documents "from the node's materialized documents, its publication store or
a complete local origin"; no page names those places. **Meanwhile**: the publication store keeps each root its `send` stored under
`published/roots/<digest>`, with `published/<artifact>.root` naming it, and the artifact's release takes both; the provider reads roots
there, and documents from the publication store's objects (a chain document is a content-named object) and then the hydration store. A
root a restore fetched and a handoff import's root and documents are not served, since no page names where they are kept or released.
*(Since, reading taken: a handoff's publication went to the origin before its commit, against "a handoff publishes to no origin", so
every handoff waited for an upload of its whole closure inside the guest's stop. Its `send` is now peers-only: the closure stays laid
out, the root (its copies minted once and kept in the step's plan, so a step sent again answers the same root) is kept under
`published/roots/<digest>` for the range provider, nothing is stored in the origin, and the job ends published with that root and no
location or copies, so the commit binds no copy and names no durable location. **Still open**: the root of such a handoff binds copies
no origin holds; a later archive of the moved sandbox publishes its own closure, but nothing reads those copies.)*
*(Since, readings taken: the cell's restore of such a handoff names its checkpoint by a `held` descriptor (root and holders) where the
store keeps no durable location, and the target restores the closure its hold imported. A node that states no peer endpoint to its
cell (its holders are named by node and no target's hold imports from it) still sends a handoff's publication to the origin, since
"where none states a peer endpoint, the restore reads it from the origin". Imports of one closure take turns in the remote process,
so a hold the cell sends again links what the first import installed. **Still open**: a target whose hold could not import (a
peer unreachable within the stop) has nothing to restore from, and the cell then tries its next candidate, which holds nothing
either unless it is the source; and the closure travels dense, so a sparse 1 GiB disk costs a 1 GiB transfer inside the stop.)*
*(Since, reading taken: a published checkpoint's held drive chain is encoded as a local disk chain (the base `drive-<i>.img` as its
first layer, one layer per sealed delta, only the written ranges), as a template publication encodes its disk, where the disk states
an ext4 filesystem read through its chain (so a filesystem the guest made over a base of holes counts). **Still open**: a disk whose
chain states no ext4 filesystem (a whole disk, or holes the guest never formatted) and every drive past the first stay blobs of the
closure, holding the base alone; and memory the backend says nothing of (the simulated backend's) is a dense blob.)*

*(Found on Firecracker, reading taken: a checkpoint names each overlay lower image where the node that captured it decoded it,
`<its data directory>/decoded/<name>`, so a restore on another node opened a path of that node (outside its jail, and on a real
cell not present at all). A restore now points each image at the same name in its own decoded store, which holds every template
image it registered; one it does not hold is left as named and the restore fails. A drive that stands on a served device opens
it through a node the driver makes in the run directory, as the memory device does, never through `/dev`.)*

### A registered template's pull names no root and no copies

[lifecycle/create.md](../lifecycle/create.md#the-pulls-refusals) has a node pull a registered template it does not hold, and
[control-plane/templates.md](../control-plane/templates.md#registration) records the template's durable location and binds a copy of every
object at registration; but `RegisteredTemplateRef` carries the origin's ID, the artifact and the manifest digest only, and a reader of an
origin reads an object only by the physical copy a root binds ([artifacts/publication.md](../artifacts/publication.md#object-keys-and-copies)).
The registration body names its disk chain document's copy as its root and no publication root exists for it, so the node can find neither
the template's chain document nor its layers' copies. The node also builds no VM of a registered guest runtime yet (a tools drive, a kernel
and overlay images by digest). **Meanwhile**: a start of a published snapshot reads the root its ready descriptor's `object_url` names, through
the remote process, and fetches each blob at the copy the root binds (the bytes the root carries are written in place); a start that pulls a
registered template is refused `unsupported` naming this gap. A reading that closes it: the reference carries the template's durable location
(the chain document's copy) and the copy of each object its manifests name, as the registration bound them. **Resolved in `specs/`**:
`RegisteredTemplateRef` and `StoreTemplateRecord` carry `durable_location` (`origin://<origin>/objects/<name>.<copy>`, the registration's
`root`) and `copies`; the store records both at registration and hands them to every create and every pushed target. What remains is the VM:
the node still builds no VM of a registered guest runtime (a tools image and a kernel by digest, a whole-disk root), so a pull is refused
`unsupported` naming that alone.

### Resolving a published snapshot's record fields

A restore of a published checkpoint records the checkpoint locally (template, shape, size, hooks, source sandbox), and neither the ready
descriptor nor the root names the source sandbox or the hooks. **Meanwhile**: the shape and size are taken from the fetched closure's own
VM description once it is laid out (the descriptor's `vcpus`/`mem_mib` stand only until then); the source sandbox recorded is the sandbox
the restore creates; both hooks are recorded present, since a guest that holds no hook answers that none ran. A checkpoint whose
publication stores its memory as a chain is refused `unsupported`: this engine restores memory from a file (no remote memory device yet).

### What a node claims of a condemnation

[artifacts/collection.md](../artifacts/collection.md#on-the-node) has a node claim "every candidate it may still read or name" and pin what a
restore admitted during the walk will read; the candidates are object keys (`blobs/<name>`, `roots/<digest>`), and the node keeps no index
of the origin objects its live sandboxes' chains name. **Meanwhile**: a node claims the objects its publication store and decoded store hold
and the roots its publication store keeps, records the condemnation with those claims before it answers, answers a redelivery from the
record, and in `enforce` mode refuses (retryably) a fetch of an unclaimed candidate, so the start asks again for current copies. A fetch that
began before the record is not pinned: if the collector deletes what it reads, it fails and is retried.

### A local fork's children at the restore gate

[node/admission-and-capacity.md](../node/admission-and-capacity.md) has a fork child "its coordinator named this node" wait for a place at
the restore gate. **Meanwhile**: a standalone node's own fork treats each child as such a child: it waits, within its budget, for the place a
leaving restore frees (oldest child first), rather than ending the fork on a full gate.

### What the store's maintenance tool does

[operations/README.md](../operations/README.md#command-line) lists `agentrun-store-maintenance` with `--config FILE` (or flags) and
`--check`, [control-plane/README.md](../control-plane/README.md) gives it the online backup, the integrity check and the restore drill, and
[operations/runbooks.md](../operations/runbooks.md#restore-the-control-store) leaves the store's durability to PostgreSQL's replication and
point-in-time recovery; no page says what a backup holds, what the check reads or what the drill restores into. **Meanwhile**: the tool takes
the store's own database flags and three commands. `backup --to FILE` is a logical copy read in one snapshot on either backend (a header,
every row of the layout as a JSON line by table and key, a trailer with each table's count), written beside its name and renamed once it is
on disk. `integrity` opens the database at its layout, runs SQLite's `integrity_check` and `foreign_key_check` (PostgreSQL holds every foreign
key as a constraint and owns its storage's recovery) and reads every table in one snapshot. `drill --from FILE` loads the backup into a fresh
SQLite file of its own, foreign keys checked at the commit, checks it and compares its counts with the trailer's; the live database is never
touched, and a PostgreSQL backup drills the same way. `agentrun-store --check` checks its flags and the files they name and opens no database.

### Which transactions hold a PostgreSQL reader's horizon back

[control-plane/store.md](../control-plane/store.md#stamps-the-horizon-and-feeds) sets a PostgreSQL reader's horizon one below its
snapshot's `xmin`, which every open transaction of the whole cluster holds back, not only the store's. A store that shares its cluster with
other work sees its feeds wait for that work's transactions. **Meanwhile**: the store's tests run again on PostgreSQL one test at a time (a
test reads its own writes through the horizon), and a store is meant to have its cluster to itself.

### Command forms the operator pages name that the binaries do not take

The command-line table of [operations/README.md](../operations/README.md#command-line) gives `agentrund` the forms `--warm-up-templates`,
`--warm-up-toolkits`, `toolkit-build`, `layer-encode` and `remote-ask`, and `agentrun-agent` the modes `--env-exec`, `--android-init`,
`--android-ready` and `--android-exec`; [operations/runbooks.md](../operations/runbooks.md) names `agentrun-remote-image publish-tools`. The
binaries do not take them yet, and the table's `agentrund` row is cut short inside its `remote-ask` form. **Meanwhile**: the documented-commands
gate reports each of them; it passes once the binaries take them (or the pages drop them).

### A standalone node's warm key for a bare template name

[node/warm-stock.md](../node/warm-stock.md#what-warm-stock-is) keys stock by a template's artifact ID, and
[control-plane/templates.md](../control-plane/templates.md#names) gives a bare name "no warm stock", while R1's slice creates a sandbox with
`delivery.warm: prefer` on a standalone node whose templates are all bare names. **Meanwhile**: a standalone node serves
`/v1/warm-profiles` itself over its own templates (a bare name it holds; at most 8 a tenant, one a source; kept in the node database's
metadata and fed to the engine's refill), and keys their stock `local:{name}:{vcpus}x{mem_mib}:{class}:{scope}` (the scope as the warm key's,
with the profile's network where it names one) and `…:frozen` for the frozen tier; no cell ever reads these keys. A create of a boot that does
not refuse warm delivery takes first, for at most a quarter of its wait and 3 s, then boots; a deleted profile's idle stock is retired at
once, since no controller runs beside a standalone node.

### Where a node finds its guest kit

[node/control-process.md](../node/control-process.md#templates-on-the-node) builds a node-configured template's VM from the node's guest
runtime, tools drive and kernel, and [guest/boot-contract.md](../guest/boot-contract.md#tools-releases-and-pins) names `vmm.tools_drive` and
`vmm.tools_drive_envd`, which [operations/configuration.md](../operations/configuration.md) does not list. **Meanwhile**: the node file takes
both (absolute paths) and refuses a real backend whose `template.artifacts` names a template without `vmm.tools_drive`, rather than refusing
every real node without one (a managed node's templates pin their own images). At start the control process reads the drive's attestation
`<drive>.manifest`, hashes the drive against its `tools_sha256`, reads the backend kernel's `<kernel>.manifest` (a `kernel_sha256` that is
not the kernel's, or a revision that is not a whole number above 0 or `none`, fails the start; no attestation reads as no switcher), and
builds the kit from them; a node without a drive registers no template, and the node file's templates register once inventory ended. A
registration still takes no mount slot (no scratch base is prepared yet) and no whole-disk root, and its start is checked and kept in the row
but its application is not launched at boot (the engine sends no `StartApplication` from the start's shape yet).

### The form of a registered node's addresses

[contracts/schemas/internal-api.schema.json](../contracts/schemas/internal-api.schema.json) types `control_address`,
`data_plane_address` and `fact_address` of `NodeRegistrationRequest` as URIs, yet the scheduler's placement client and the admin worker's
fact streams dial `https://{fact_address}`, and the data plane's node table needs an origin URL. **Meanwhile**: a node registers its control
and data-plane addresses as URLs (`http` for a cleartext or trusted-proxy listener, `https` otherwise; the advertised address, else the bound
one) and its fact address as `host:port`.

### The answer of a node's policy catalog sync (resolved)

[contracts/node-control.md](../contracts/node-control.md#node-to-cell-calls) answers `nodes/network-policy-catalog:sync` with
`NodeNetworkPolicySyncResponse` (the catalog, the mandatory epoch, revocation and the ceiling), while the API server relays the store's bare
`NetworkPolicySyncResponse`. **Resolved**: the API server answers `NodeNetworkPolicySyncResponse`: the store's catalog, the tenant's credential
epoch (`auth_epoch`) as the mandatory epoch, whether the tenant's policy is revoked, and its ceiling pinned to the active version's content
digest, from the replica's policy snapshot. The node still takes a bare catalog (an older API server) as mandatory epoch 0. A create's binding
and a resume's network authority carry the same epoch and ceiling.

### Which tenants a node's policy maintenance visits

[node/network/enforcement.md](../node/network/enforcement.md#the-synchronization-worker) visits up to 4 tenants a pass round-robin without
naming the set. **Meanwhile**: the set is every tenant the node has synchronized (a hint brings a tenant in). The catalog exists only on a
managed node with native networking; any other node answers `network-policies:prepare` `network_unavailable` (no policy source). The
catalog is kept under `network.native.policy_directory`, else `<system_dir>/network-policies` (the configuration's comment names an `/etc`
path that is not the default it applies). It is held by `agentrun-node`, which for it names `agentrun-network-policy` (already in its closure
through the node channel) beside `agentrun-internal-api`.

### What a node states of its roots, memory and holdings

The fact plane carries the root realizations and memory backends a node serves, while the node's starts take only an assembled root and
local memory. **Reading taken**: a node states the realizations `remote_block.realizations` lists and the `device` memory backend; while
its remote process does not serve (no answer, recovering, no device), `served` and `device` are stated withdrawn and `assembled` stays
served. The inventory's revision is the process's start plus one for each change of that state, and a stream sends the moved inventory
at its next beat. Its template holdings are the start assembly's template records whose identity resolves (identity
digest: the canonical digest of the record's identity), every readiness flag false (no remote root); a node with no such records states
none, and a node composed without a holdings source sends no holdings section, so a placement does not require it to hold a template. The
images section names every checkpoint the node sealed (its memory is decoded under its own directory), none mapped. The range provider
section stays absent: the inventory is the remote process's.

### The condemnations a registration adopts

A registration's answer carries every decided condemnation not yet purged ([contracts/node-control.md](../contracts/node-control.md#registration)).
**Meanwhile**: the node holds a decided condemnation by the copies it dooms (the other candidates went back to `present`), a recorded one by
its candidates, under its mode, through the same record a delivered condemnation writes.

### When a native start's slot and admission come

[node/network/topology.md](../node/network/topology.md#build-adopt-and-release) claims the slot, journals the network `prepared`, binds
the policy and opens the gates before the VMM is lent its queue; the engine records a run's admission `open` only after the guest
answered ([lifecycle/create.md](../lifecycle/create.md) step 11 against the engine's order). **Meanwhile**: a start whose VM has a NIC
claims its run's slot, tells the network plane its facts and binds its policy before the VMM starts, and is lent a copy of the queue and
the hub; its admission is placed in an egress worker group (a refusal is a retryable `network_unavailable`), recorded `open`, queued and
its gates opened after the guest answered. Until then the guest's packets meet the closed gates. A VM with no NIC gets its run's slot at
its admission. No `prepared` journal is written: a crash leaves no record of a held slot (see the next entry).

### Slots a crashed control process held

The topology journal ("read the routes the native network journal holds") is not composed: the only record of the slots a process held
is `slot-stock.json`, written at its stop. **Meanwhile**: the record names the stocked slots and the slots runs held (with the sandbox
and run), and the next start takes both over. After a crash no record exists; the start seals the hub to no slot and the policy table to
no binding, so the guests that outlived it lose their network (fail closed) until their run restarts. The TAP reclamation and the
conntrack purge at start are not composed either.

### The policy an admission's digest names

The engine's network binding names the semantic digest of the start's policy binding, not an effective digest
([node/network/enforcement.md](../node/network/enforcement.md#policy-representation)), and nothing maps it to a composition.
**Meanwhile**: the control process resolves an admission's digest through a policy source; the composed one resolves none, so a native
run's slot stays denied (no dispatch element) and its worker refuses the admission ("no prepared policy"). A source over the node's policy
catalog binds the composition, sends each worker the content and the binding once a connection, and binds the hub's interception set.

### A slot's release when its run pauses

The release behind a pause ([node/network/enforcement.md](../node/network/enforcement.md#the-release-behind-a-pause)) has no engine entry.
**Meanwhile**: the control process watches the rows: a row that ends, is removed, is paused or archiving gives its run's slot back to the
stock (off the commit path), as does a slot whose sandbox the network plane no longer routes; a resume claims a slot for its new run.

### The mark range's form

`network.native.marks` is `first-last` in the configuration, `{prefix, mask}` in
[node/network/enforcement.md](../node/network/enforcement.md#admissions-and-marks). **Meanwhile**: the engine and the claim table use
the default range (`0x80000000`/`0x80000000`); the configured text is checked and not read. Two nodes on one host cannot hold distinct
ranges until the forms agree.

### Trusted direct routes without ports

`network.native.trusted_direct` lists networks; a trusted direct selector is a network and its ports
([node/network/enforcement.md](../node/network/enforcement.md#trusted-direct-routes)). **Meanwhile**: no direct route is installed and the
start logs a warning when the list is not empty.

### Which kernel patches a recipe applies

[guest/boot-contract.md](../guest/boot-contract.md#kernel) applies "the recipe's patch files" (the ashmem memfd change to the Android
recipe, the address space switcher to every 6.18 x86_64 recipe but Android), and `upstream/patches/linux/series` lists file names in
apply order, one a line; no page says how the series names a patch's recipes. **Meanwhile**: a comment line `# recipe: <tag>...`
in the series starts a group, and the patches after it, up to the next such line, belong to those tags; a patch before any group
belongs to every recipe. The tags are `android` and `switcher`. A series parser that drops `#` lines still reads plain names, and a
recipe whose tag the series lists no patch for is refused, so no x86_64 kernel is built without its switcher.

### The busybox pin and the init's `chmod`

[guest/boot-contract.md](../guest/boot-contract.md#tools-drive) pins busybox "by SHA-256" without a release, and links the applets
`sh mount umount mkdir rmdir pivot_root cat rm ln`, while the init's step 5 runs `chmod 1777 tmp`. **Meanwhile**: busybox 1.37.0 is
built from its release tarball pinned by SHA-256, static musl, `allnoconfig` with the init's applets on; the attestation's
`busybox_sha256` is the binary's digest. The drive links exactly the listed applets, the init runs `busybox chmod`, and the applet
check also requires `chmod`.

### What the acceptance runs take as `--base-rootfs`

[implementation/build.md](../implementation/build.md#guest-images) lets the acceptance harness take "any plain filesystem image" as
the template's root, while the init mounts every lower image as EROFS. **Meanwhile**: the base root build writes the same tree three
ways: a plain ext4 image, an EROFS layer (the lower an overlay root mounts) and an empty sparse writable disk holding `upper/` and
`work/`.

### The standard descriptors of an init with no console

With `console=off` the kernel finds no console and starts PID 1 with no descriptors 0 to 2, so the agent's first sockets would take
them and its log lines to standard error would land in a connection. No page says what the init gives the agent. **Meanwhile**: when
`/dev/console` does not open, the init opens `/dev/null` as descriptors 0, 1 and 2 before anything else (its failure messages still
go to the kernel log through descriptor 3).

### The two kernels of an x86_64 recipe

[guest/boot-contract.md](../guest/boot-contract.md#kernel) builds `vmlinux bzImage` on x86_64 and attests "the kernel". **Meanwhile**:
both are shipped, `vmlinux` without its debug sections (`objcopy --strip-debug`), each with its own `<kernel>.manifest` of the same
recipe and configuration digests.

### The agent disk's attestation file

[guest/boot-contract.md](../guest/boot-contract.md#tools-drive) writes a tools image's manifest beside it as `<image>.manifest`; the
Windows agent's disk writer writes `<disk>.attestation`, and takes the wire version it was compiled with rather than reading the
agent's bytes. **Meanwhile**: unchanged; a disk build copies the attestation to `<disk>.manifest` as well.

### The kernel patches' file names

[inventories/patches.md](../inventories/patches.md#linux) names `linux/0001-mm-answer-android-ashmem-ioctls-on-memfd-files.patch`
and `linux/aspace-switcher/0001-add-the-address-space-switcher.patch`, while the upstream series rule takes one flat list numbered
from 0001, contiguous, and applies every patch in order. **Meanwhile**: `upstream/patches/linux/` holds
`0001-mm-answer-android-ashmem-ioctls-on-memfd-files.patch` (recipe `android`) and `0002-add-the-address-space-switcher.patch`
(recipe `switcher`). The two touch no common file, so each applies alone and both apply together to the pinned commit.

### The switcher's hook lines

[sentry/switcher-kernel.md](../sentry/switcher-kernel.md#carry-rules) gives an upstream file "one hook line a function". **Meanwhile**:
the intercept of `do_syscall_64` is one statement over two lines (`if (aspace_syscall_intercept(regs, nr))` and its
`return aspace_sysret_ok(regs);`), the three fields of `struct task_struct` sit in one `#ifdef CONFIG_ASPACE_SWITCHER` block, and
each private header is included at the end of its file in such a block; every other hook is one line calling an inline of
`<linux/aspace.h>` that compiles to nothing without the option. The UMIP and vsyscall hooks extend the existing condition of their
line, as the page says, so those two upstream lines change.

### An executable mapping of a space descriptor

[sentry/switcher.md](../sentry/switcher.md#errors-of-each-request) answers `EINVAL` for an executable `mmap` of a space descriptor
(the thread's pages, the waiter page, a page of numbers). A space descriptor is a file of the kernel's anonymous inode, whose mount is
`noexec`, so `do_mmap` refuses `PROT_EXEC` with `EPERM` before the device's `mmap` runs. **Meanwhile**: the answer is `EPERM`; the
device's own check (and its `EINVAL`) stays for a mapping that reaches it, and no mapping of a space descriptor can become executable,
since the device also clears `VM_MAYEXEC` (an `mprotect` to `PROT_EXEC` answers `EACCES`). The `page` self-test accepts either answer.

### The local COW engine's settle inside Firecracker

[vmm/firecracker.md](../vmm/firecracker.md#local-cow-engine) bounds a running cut's settle at 150 ms of draining completions, and
the async engine keeps requests in flight. The engine `agentrun-cow` gives the VMM is synchronous: one request runs whole on the
thread that serves its queue. **Meanwhile**: a `LocalCow` request completes before its queue thread takes the next one, so a drive
that answers an update holds no request and the settle is immediate; the 150 ms bound only logs a warning when an update takes
longer. No submission batching across requests of one queue.

### Seccomp rules the Firecracker page calls "none new"

[vmm/firecracker.md](../vmm/firecracker.md#block-device-size) says `BLKGETSIZE64` is already allowed on the VMM thread; the pinned
upstream `vmm` filter does not allow it, and a runtime drive update or a pmem device sizes its file there. **Meanwhile**: the block
device size patch adds `ioctl(BLKGETSIZE64)` to the `vmm` filter of both architectures; every other rule the page lists is added
where its section says.

### Bounce buffers of a drive of several queues

[vmm/firecracker.md](../vmm/firecracker.md#direct-io) gives a drive at most 8 bounce buffers. Each queue of a
drive with `num_queues` has its own engine on its own worker. **Meanwhile**: the bound is per engine (per queue), so a drive of
four queues may hold 32 buffers; the buffers are allocated on first use, so an idle queue holds none.

### Write-zeroes on a raw drive and on a drive without discard

[vmm/firecracker.md](../vmm/firecracker.md#discard-and-write-zeroes) has a raw drive punch a hole for a write-zeroes request.
**Meanwhile**: `fallocate(PUNCH_HOLE | KEEP_SIZE)` for a regular file and for a block device alike; a host that answers
`EOPNOTSUPP` makes the request `VIRTIO_BLK_S_UNSUPP`; `VIRTIO_BLK_F_WRITE_ZEROES` is offered only with discard, and a guest that
did not acknowledge discard gets neither.

### Start-up proofs that boot a guest

[vmm/firecracker.md](../vmm/firecracker.md#rules-for-every-change) has the node prove each change against the binary at start. The
proofs that need no guest (data runs, discard, direct I/O) are functions of the Firecracker driver; the ones that boot a VM (the TAP
queue, pmem, the vCPU cgroup, rounds, pagemap, the memory device, hot-plug) need a guest kernel and root the node start does not yet
hand the driver. **Meanwhile**: the node takes those capabilities from the host's capability decisions, and the driver's
integration test against the binary boots a proof guest that exercises them.
*(Since, reading taken: the control process runs three of them at start against the node's own kernel and tools drive. The memory
device: a 128 MiB guest's diff snapshot is loaded by a second VMM with its memory file served from a read-only loop device, which must
answer `Running`; the hot-plug: a guest of the tools drive (`memhp_default_state=online_movable`) is plugged one 128 MiB step and
unplugged to nothing, each within its bound. Both run unjailed, as root, under `<system_dir>/proofs/`, and keep their answer in a
record keyed by the binary's and kernel's paths, sizes and modification times, so a restart over the same files does not boot them
again. `vmm.firecracker.memory_device` `off` skips the first; hot-unplug is proved only with hot-plug. **Still open**: whether a kept
answer should also expire with the host's kernel.)*

### The sentry's mount calls: generic options of a tenant `tmpfs`

[sentry/files-and-paths.md](../sentry/files-and-paths.md#mount) passes 16 `tmpfs` keys plus `uid` and `gid` and answers `EINVAL` to "any
other key", while the guest kernel's own parser takes the generic options of every filesystem's data before its own keys, so
`mount -o rw` or `async` written into the data of a `tmpfs` works natively. **Meanwhile**: the sentry also takes `rw`, `async`,
`nolazytime` and `nomand` with no change, and `ro` as a read-only superblock, as the `fsconfig` row takes them; `sync`, `dirsync`,
`lazytime`, `mand` and every other key answer `EINVAL`.

### The sentry's busy mounts by the mount an open went through

[sentry/files-and-paths.md](../sentry/files-and-paths.md#unmount-pivot-and-chroot) counts a working directory and an open file of a
busy mount "only on the device of the mount's root", so a file opened before the mount covered its directory is the covered
filesystem's. **Meanwhile**: the sentry counts them by the view mount ID their open recorded (any mount of the unmounted tree for a
detaching unmount), which says the same thing more exactly and asks the guest kernel nothing; a file with no recorded mount (a
pseudo file) counts by its path, and a mapping by its path and the devices of the tree's real mounts. A mapping does not pin a
detached place: it names no path a later lookup starts from, and the broker's lazy unmount keeps its file.

### The sentry's devpts instances

A `devpts` mount or context makes "a new instance" with its options ([files-and-paths.md](../sentry/files-and-paths.md#mount)).
**Settled**: each `mount` of `devpts`, and each `fsconfig` create of a `devpts` context, makes an instance with its own numbering and
options (`uid` and `gid` read in the caller's user namespace, the generic flags taken and dropped); its mounts and their binds and
copies hold it, and it ends with the last of them. `/dev/ptmx` opens the instance mounted at the `pts` beside the last `/dev` tree
mount of the caller's view, else the first; `pts/ptmx` opens its own instance. An open terminal holds no instance: once its instance
ends, its master still works and an open of its slave by name answers `ENOENT`.

### The sentry's descriptor mount trees after their attach

`move_mount` attaches the detached tree that an `fsmount` or `open_tree` file holds. **Settled**: a detached place is named by its
root's mount ID, so a path in a place whose root the view now holds attached (a relative lookup through the file or a working
directory in it, an `fchdir` to it, a `move_mount` from it) follows the root to where it is mounted now, through later moves too; a
file of a place whose root was attached and then unmounted resolves nothing. A `move_mount` from such a file moves the mount as an
attached one.

### The mounts a descriptor meets

[sentry/files-and-paths.md](../sentry/files-and-paths.md#lookups-in-a-view) gives a relative lookup whose directory's recorded mount
no longer holds the directory's path (a later mount covers a place above it) the recorded mount's "seen set". **Settled**: the fast
lookup of such a path (at or below the directory) resolves among the seen set, built as the page says; the walk (a path with `..`, a
link on the way, a `chroot`) still resolves in the view, and fails closed there.

### The sentry's own identity when its re-wear fails

The sentry acts in its own identity to make and remove scratch directories and to give a `ramfs` an owner, and "a failed change back
to the tenant's identity ends the process by `SIGKILL`" ([files-and-paths.md](../sentry/files-and-paths.md#file-identity)). The
host, which makes the change, has no handle on the tenant process. **Meanwhile**: the host tries the change back twice and, failing,
stops the sentry (as for a number that cannot be retired), so no tenant call is ever served in the sentry's identity.

### The seccomp probe of `WAIT_KILLABLE_RECV`

[sentry/census-probes-subsystem-arguments.md](../sentry/census-probes-subsystem-arguments.md) gave
`SECCOMP_FILTER_FLAG_WAIT_KILLABLE_RECV` as `1 << 4`, which is `TSYNC_ESRCH` in Linux; the flag is `1 << 5`. As written the probe
answered `EFAULT` natively and in the sentry, not the `EINVAL` it states. **Fixed**: the probe names `1 << 5`, and the sentry uses
Linux's values for every filter flag.

### Tenant filters: `LOG` counts as allowing

[sentry/memory-and-processes.md](../sentry/memory-and-processes.md#tenant-seccomp-filters) keeps a cache of the numbers a filter
chain always allows and three "filter allows" flags for the calls the switcher answers, without saying how `SECCOMP_RET_LOG`
counts. **Meanwhile**: `LOG` counts as allowing, since the sentry's `LOG` only runs the call; a profile that logs keeps its cache
and its published answers. A filter sees, and the cache keys, the low 32 bits of the number, as Linux reads it. Strict mode ends
the process by `SIGKILL` and leaves `rdtsc` alone, where Linux ends only the thread and turns `rdtsc` off: a known difference to
list on the page. The call metrics are counted (and timed) before the identity, the trace and the filter, as the order of
[sentry/system-calls.md](../sentry/system-calls.md#the-order-of-trace-filter-and-dispatch) gives, so a call a filter or a tracer
decides is counted too.

### The live bound of user namespaces and `max_user_namespaces`

The sentry bounds the user namespaces processes make (1,024 live, 32 levels) and serves `/proc/sys/user/max_user_namespaces`
with no value named. **Meanwhile**: the file shows the bound, 1,024, in the first user namespace (`INT_MAX` in a made one) until a
write by global root sets another number, which it then shows; the write does not lower the bound. User namespace IDs come from
the counter of the other made namespaces (from `0xF0000002`); a capability over a namespace that has ended is the first
namespace's; a `uid_map` number past 2^32 answers `EINVAL` where Linux cuts it. Every namespace keeps
its owner: the new user namespace of the same call, else the caller's; `CAP_IPC_OWNER` and an IPC change's `CAP_SYS_ADMIN` count over
the IPC namespace's owner, and a peer's `SCM_CREDENTIALS` process ID over the PID namespace's. **Since**: each user namespace has its
own limit of descendants (`INT_MAX` in a made one, the bound in the first), which a write by a holder of `CAP_SYS_RESOURCE` over it
sets; a new namespace is charged to each made ancestor within its limit and to the first within the smaller of its limit and the live
bound, and a refusal takes back the charges it took.

### An execute-only program and its user namespace

An execute-only file reopened as the sentry makes the process undumpable, and "its user namespace for `/proc` reads is the
nearest one that maps both the file's owner and group" ([memory-and-processes.md](../sentry/memory-and-processes.md#exec)).
**Meanwhile**: the image is undumpable and the `/proc` namespace rule is not applied; a sentry of one user has no other identity
and answers `EACCES` without the reopen; an unreadable file anywhere in the chain (the program, a script's interpreter, the ELF
interpreter) makes the image undumpable, a little stricter than Linux. A reused sentry thread's CPU clocks count from a base the
host keeps for it, so a new tenant thread never counts the time of the one before.

### The guest's network files in `/proc/<pid>/net`

**Meanwhile**: `/proc/<pid>/net` is one module of the network area. The guest's 21 files pass through as the guest renders them
and `unix` is written anew. They are read through the calling sentry thread's own `/proc/<pid>/task/<tid>/net`, never through
`/proc/self` or `/proc/net`. A namespace a process made shows the directory with no file. `sync` calls `syncfs` on each distinct
root descriptor of the view's mounts, covered ones too.


### The layers row of the tenant's user namespace

The row "The layers" of [sentry/integration.md](../sentry/integration.md#the-user-namespace) ends mid-sentence ("A copy is
`open_tree(OPEN_TREE_CLONE |"): a `|` inside its code span closes the table cell. **Meanwhile**: a copy is
`open_tree(OPEN_TREE_CLONE | OPEN_TREE_CLOEXEC)` of the lower's and the disk's mounts, given the layers' namespace with
`mount_setattr(MOUNT_ATTR_IDMAP)` and moved to `/run/agentrun-storage/idmap/{lower,root}`; the overlay and the direct subtrees
stand on those copies. The namespace is made as the user namespace row says, by the agent's own binary in a hidden
`--userns-child` mode, so no process of the agent forks.

### The machine ID inside a sentry's tenant tree

The tenant init makes the tree's `/etc/machine-id` "a link to the guest's machine ID file", which is
`/run/agentrun-agent/machine-id` of the guest, outside the tree the sentry shows its tenant. **Meanwhile**: the link is
`/run/agentrun-agent/machine-id`, and the tenant init binds the guest's `/run/agentrun-agent` read-only at the same path in the tree
(the agent writes the file after the tenant init), so the link resolves inside the tenant's view.

### The environment file before any environment

[guest/linux-agent.md](../guest/linux-agent.md#environment) keeps the file "present even when empty" and has `--env-exec` validate it,
but names no epoch for a guest that was never given an environment, and no status for a launch it refuses. **Meanwhile**: the agent
publishes an empty file at its start under an epoch from the kernel's random UUID, revision 0. `--env-exec` exits 125 when it
refuses (a malformed command line, a missing or refused file), 126 when the command cannot be executed and 127 when it is not
found; a launcher whose uid the image does not list gets its number as `USER` and `/` as `HOME`.

### What Android's readiness check runs

[guest/linux-agent.md](../guest/linux-agent.md#android-mode) has `--android-ready` read `sys.boot_completed`, find a default route in
"its table for the link", write back the address Android cleared and run `/vendor/bin/ipconfigstore`, without the commands or the
ipconfigstore arguments. **Meanwhile**: the check runs Android's own `/system/bin/getprop sys.boot_completed` and
`/system/bin/ip [-6] route show table all` through `--android-exec`, takes a default route over `eth0` in a table other than `main`
and `local` as the link's table, writes back the IPv4 address, gateway neighbour and default route as the network init does, and runs
`ipconfigstore` with no arguments once per check, to store what the link now holds.

### Where the macOS agent disk is laid out

The macOS and Windows agent disks share one layout under different GUIDs, and the two agents share no crate but the guest wire,
whose recorded digest covers every source of it. **Meanwhile**: the macOS agent carries its own copy of the layout
(`agentrun-agent-macos --agent-disk`), with the macOS GUIDs and `guest_os=macos`, and writes `<disk>.manifest` directly.

### What `publish-tools` reads

[artifacts/template-images.md](../artifacts/template-images.md#encoding-as-a-remote-image) gives `publish-tools` no arguments, and a
kernel's attestation names neither its backend nor its architecture. **Meanwhile**: `publish-tools --origin <toml> --image <file>...
[--kernel <firecracker|cloud-hv>:<arch>:<file>]...` reads each file's `<file>.manifest`, takes a Linux drive's architecture from its
recorded `arch` key (an agent disk is x86_64), refuses a file whose bytes are not its attestation's digest or a drive that is not
whole 2 MiB before anything is uploaded, uploads each under its content name, and prints the stage's body.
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

## Found while building the Cloud Hypervisor series

### Cells of the Cloud Hypervisor page cut at a `|`

Several table cells of [vmm/cloud-hypervisor.md](../vmm/cloud-hypervisor.md) end at a `|` inside code (the pagemap check
after the write of `0xA5`, `MAP_FIXED |`, the input kinds, the read advice values). **Meanwhile**: the series reads them
from [vmm/firecracker.md](../vmm/firecracker.md) and [node/memory/layers.md](../node/memory/layers.md#mapping): a written
page must read `PRESENT`; pieces map `MAP_PRIVATE | MAP_FIXED`; the input kinds are `Tablet` and `Mouse`; the advice is
`random` or `normal`.

### `local_cow_update` is not in the required feature table

The Local COW engine section gives the change the feature `local_cow_update`, which the page's required list leaves out.
**Meanwhile**: the binary lists it and the driver requires it with the others; `local-cow` is listed as a build feature
beside `io_uring` and `kvm`.

### Holes and zero runs of a copy-on-write restore

The mapping rule maps each kept hole and each zero run as private anonymous memory. A Cloud Hypervisor restore maps its
file over guest RAM the VMM created as private anonymous memory and has not touched. **Meanwhile**: the VMM leaves holes
and zero runs as that memory (advised against huge pages unless the VM takes them) instead of mapping it again: the same
pages, two fewer system calls each, and still no mapping of the file is split.

### The patched Cloud Hypervisor tree builds only staged

`vmm` names `agentrun-cow` for the run table, and Cargo resolves every path dependency, so the tree in the repository does
not build in place. **Meanwhile**: `vmm` depends on `agentrun-cow` always (the run table is not a local COW engine
matter), and every build and the upstream-tests gate stage the tree.

### Runtime proofs on a nested aarch64 host

Guests on the round's nested aarch64 VM stop a few seconds after boot once virtio-pci uses MSI. **Meanwhile**: the
series' memory, restore, pause and stock proofs boot their guest with `pci=nomsi` and a PL011 console; the receive path,
the rate a guest sees, and the interrupt routes a restore gives at once are proved by unit tests only, until an x86_64
or bare-metal aarch64 host runs them.

## Found while building the macOS acceptance harness

### Where a cell-level acceptance test lives

[implementation/test-strategy.md](../implementation/test-strategy.md#levels) runs integration and acceptance on Linux/KVM hosts,
and [architecture/workspace.md](../architecture/workspace.md#tests) puts integration tests in a crate's `tests/`. The node's
processes are composed by `agentrun-daemon`, but no crate composes a cell: a control-plane crate may not reach the node
(rule 8), and the daemon may not name the CLI (rule 11). **Meanwhile**: the harness that runs the acceptance scenarios on a
macOS or Linux host without KVM is an integration test of `agentrun-bench` (`tests/acceptance`, its own runner): a tools
crate may depend on any crate, and only `agentrun-bench` may depend on another tools crate. It composes the daemon's
processes, the control store, the API servers, the admin worker and the SDK in one process, runs the CLI as its built
binary, and writes a scoreboard of every scenario. A check that needs a Linux/KVM host is reported with its reason, never
run against a mock that tests nothing of ours.

### Kill points without a debugger

[implementation/fault-injection.md](../implementation/fault-injection.md#kill-points) stops a debug build at a named boundary
with a debugger and sends `SIGKILL`; the simulated backend's VMs live in the process that runs it, so a killed process takes
its guests with it. **Meanwhile**: on a host without KVM the harness stops the driver's operations at their entry and
return (boundaries the breakpoint means names) through the simulated host's breakpoints, then crashes the control process in
the same OS process: its engine halts where it stands, the stopped thread never runs again, and a new control process over
the same directories and simulated host takes inventory. The boundaries between two commits that no driver call or guest
request marks (`P4`, the encode's `E1` to `E4`) stay for the debugger harness on Linux.

### The simulated guest's workload

[vmm/README.md](../vmm/README.md#the-simulated-backend) gives the simulated backend "a deterministic regular exec"; its guest
answers readiness, the seed and the node's lifecycle requests, and refuses exec, files and PTY sessions as `unsupported`.
**Meanwhile**: the simulated host takes a workload that serves each agent-port connection in place of its built-in agent,
through a relay that carries bytes only while the guest's vCPUs run; the harness serves the agent core there over a
platform of host processes, so exec, transfers and PTY sessions cross the SDK, owner ingress, tickets and the relay as on a
real node. The built-in exec stays to be written.

### One simulated host per system directory

A `SimHost` outlives each backend over it, as a host outlives its control process, but the daemon built a new host at each
start of the control process, so a control process restarted in the same OS process found no VM. **Meanwhile**: the
daemon's simulated backend takes the process-wide host of its system directory (`SimHost::shared`); a development node
runs one control process per OS process, so nothing else changes.

### A macOS guest's second pointer

[guest/macos.md](../guest/macos.md) gives a macOS launch a tablet and a mouse, and the pointer requests of
[guest/desktop-services.md](../guest/desktop-services.md#screen-and-pointer) include wheel turns, which only the mouse
(relative axes and a wheel) carries; the node stages, moves and rewrites one pointer socket. **Meanwhile**: the VMM serves
`input` entries of both kinds and the driver's model names both, but a create and a restore describe the tablet alone,
until the pointer service lends the mouse's socket beside the tablet's.

## Found while building the node's lifecycle verbs

### What the binding digest of a native admission names

[node/network/enforcement.md](../node/network/enforcement.md#admissions-and-marks) gives an admission's `policy_digest` as the effective
digest, while the node's interfaces named a start's binding by the semantic digest of its selection alone, which no policy source can map
back to content and which does not change with the inspection profile, the DNS servers or the deny set. **Meanwhile**: a native start binds
its network in the node's policy catalog: the pins resolve to content the tenant's scope still binds (the ceiling and inline content
intersect as restrictions), the composition is checked against the profile, and the binding is kept under its effective digest
(`bindings/<digest>.json` beside the catalog's contents), which the native network's policy source resolves for the policy table and the
egress workers. A standalone node binds the inline document alone. A native node opens the catalog whether or not a cell fills it.

### A lifecycle patch and the running deadline

[contracts/api/sandboxes.md](../contracts/api/sandboxes.md#patch-kill-and-delete) says a lifecycle patch of a running sandbox restarts
nothing, without saying whether a new TTL moves the deadline it runs to. **Meanwhile**: a patch replaces the row's labels and lifecycle in
one write with its operation and leaves the running deadline where it is; the new TTL counts from the next start, touch or resume. A
standalone node's default TTL stands where the patched policy names none, as at create.

### The journal of an environment update and an application restart

[lifecycle/README.md](../lifecycle/README.md#rules-every-transition-keeps) journals a mutation before its first side effect, and
[guest/linux-agent.md](../guest/linux-agent.md#environment) makes the agent the fence of a delivery: it refuses another run's epoch and a
lower revision, an equal revision needs equal values, and it keeps a replacement's outcome under its key. **Meanwhile**: an update and a
restart are committed with their operation once the agent answered; a retry of one whose commit was lost meets the agent's answer again, so
recovery has nothing to finish. The row keeps the environment's epoch, revision and names, never its values; a patch that removes names
reads the guest's map and replaces it. A restored run's environment section is dropped (a reseed renews the epoch) and the next read asks
the guest. An update's reader group is delivered to the agent, which keeps it for the file from that revision on, and the status answers
the group the agent states; `envd_applied` is not stated until the SDK daemon's delivery is built.

### The operation of the resize after a sized resume

[lifecycle/resize.md](../lifecycle/resize.md#a-resume-that-names-a-size) derives it as `v8(resume operation ‖ "resume-resize")` without
fixing the bytes of `‖`. **Meanwhile**: `v8(H("agentrun-resume-resize", resume operation))` with the shared hash, its digest that of the
resize route over `{vcpus, mem_mib}`. A standalone node is its own API server and resizes after the restore; a node control resume checks
the size and leaves the resize to the API server.

### A pause's `reuse`

`NodePauseRequest.reuse` is a hint that a snapshot will be restored many times, never a promise. **Meanwhile**: the node accepts it and
keeps nothing of it: it prices a clone of the checkpoint at its first restore either way.

### Guest diagnostics and the memory guard at a start

[contracts/node-control.md](../contracts/node-control.md#bodies) carries `diagnostics` and `memory_guard` on a start. **Meanwhile**: a
memory guard is sent to the ready guest (`SetMemoryGuard`), and a start that turns diagnostics off asks for nothing; one that turns them on
is refused `unsupported_combination`, since the node runs no recorder (no drain, no store of samples) yet.

### An artifact's release while something holds it

`POST /internal/v1/artifacts/{id}:release` drops the node's row of an artifact nothing will consume here again. **Meanwhile**: a release
of an artifact a live row stands on, an archive owes or a publication runs on is refused, since the caller's notice raced a consumer; one
the node does not hold answers `dropped: false`.

### `artifact_unavailable` on a create

[contracts/errors.md](../contracts/errors.md#the-nodes-answers-on-the-wire) maps a create's host fault to `capacity_unavailable` and an
artifact that cannot be read now to `artifact_unavailable`, while the node answered both as capacity. **Meanwhile**: a create answers
`artifact_unavailable` as it is; a remote process or a backing that failed stays a create's host fault (`capacity_unavailable`).

### A sentry start of a node-configured template

[sentry/integration.md](../sentry/integration.md#the-node) checks the backend, the guest and the tools pairing at create. **Meanwhile**: a
node-configured template checks its start's sentry options and the pairing at registration and keeps the rewritten boot line and the sentry
flag in the held template, and a boot checks the pairing again against the kit of the running process; a restore is not checked.

### Network slots of a simulated node

Every create of a cell asks for one native network slot (`native` is the only egress mode), and a node sells slots only
with its native network, which needs Linux (TAP queues, nf_tables, network namespaces); a managed node on the simulated
backend therefore could take no create of its cell. **Meanwhile**: a node on the simulated backend sells its configured
slots (`admission.max_network_slots`) with no native plane, as the backend takes a jail's TAP queues structurally: the
cell's placement and the node's ledger count them, and no guest gets a network. A real backend sells slots only with
its native network, as before.

## Found while validating on Linux

### A link target of 4,096 bytes

[artifacts/template-images.md](../artifacts/template-images.md) reads symbolic links of at most 4,096 bytes, and the EROFS
writer keeps such a target whole. Linux reads a link target back cut to 4,095 bytes (its path limit less the terminating
NUL), so a guest sees a link one byte shorter than the layer named. **Meanwhile**: the writer keeps what the layer holds;
the kernel checks of the images expect the cut target. Owner: none; the image build may instead refuse a target longer
than 4,095 bytes.

### A ZFile block that does not compress

The OverlayBD differential of [artifacts/formats.md](../artifacts/formats.md#interoperability) runs AgentRun's ZFiles
through the pinned upstream release (1.0.18). A 64 KiB block that LZ4 cannot shrink is written as LZ4's bound
(65,794 bytes for the corpus's incompressible block), and upstream's reader refuses it ("inner buffer offset (0) +
compressed size (65794) overflow"); at 4 KiB the same data reads. The format names no stored (uncompressed) block.
Upstream's reader holds a frame in a 65,536-byte buffer, and no LZ4 frame of 64 KiB that does not compress fits it:
upstream's own writer writes the same frame, and its own reader refuses it. **Reading taken**: the writer keeps
LZ4's output (as upstream's does) and the format adds no stored block; a disk layer is written at 16 KiB, where every
frame fits upstream's buffer, and a memory generation's 64 KiB frames are read only by AgentRun. The differential's
64 KiB extraction passes where upstream reads AgentRun's ZFile, or refuses its own ZFile of the same layer alike.
Owner: none; a stored block would need upstream to read one first.

## Found while running the acceptance scenarios on the simulated backend

### A second kill of an ended sandbox

[lifecycle/delete-expiry.md](../lifecycle/delete-expiry.md#kill) has a node answer a kill of an `ended` row `not_held`
and says a second kill under another key "answers `404` or `410` from the row or the anchor";
[contracts/api/sandboxes.md](../contracts/api/sandboxes.md) and `specs/openapi/public.yaml` say a repeat of
`DELETE /v1/sandboxes/{id}` answers the final record. **Reading taken**: the node's engine and its control verb keep
`not_held` (resolution reads the row or the anchor); a standalone node's public API, which is the resolver there, answers
the ended row's final record with `200`, and a read of the ended sandbox answers `410 gone` while the row exists.

### A kill whose VMM outlives its `SIGKILL`

The driver's `kill` answers `still_running` when the process outlives `SIGKILL` for the kill exit bound
([vmm/README.md](../vmm/README.md)), while a node's kill commits `ended` once the VMM has its signal
([lifecycle/delete-expiry.md](../lifecycle/delete-expiry.md#kill), V21). **Reading taken**: the node's kill sends the
signal with `end` (a signal that cannot be sent is the "kill that cannot stop the VM"), waits at most 2 s for the exit,
and a VMM still alive then ends the run logically: the commit keeps its CPU and memory charged to the VMM, and its exit
releases the launch and the handle.

### The step budget of the shed before a pause

The pre-pause reclaim runs each step within `reclaim.step_budget_ms` (500) ([node/memory/README.md](../node/memory/README.md));
the agent wire bounds `step_budget_ms` to 60,000. The node had sent a capture hook's bound (600 s), which the agent's
schema check refuses. **Reading taken**: the node sends `reclaim.step_budget_ms`, clamped to the wire's 1 to 60,000, and
bounds the exchange by the steps' budgets. `reclaim.steps` is not yet read: the node sends `sync`, and `drop_caches`
where the pause asks.

## Found while building the cell's lifecycle and stock

### A template registration's manifest digest and runtime

[control-plane/templates.md](../control-plane/templates.md#registration) checks "the inline manifest against `manifest_digest`" and refuses a
backend "the guest runtime's profile does not run", but names neither the digest's bytes nor where the runtime is read. **Reading taken**:
the digest is SHA-256 over the manifest's canonical JSON; the runtime is the manifest's `runtime` object (system, architecture, flavor), absent
reads the store's defaults; the virtual size is the manifest's `virtual_size`, else 0. A copy is a UUIDv7 (32 hexadecimal digits) and an
object name an origin object name; the root is bound with the copies.

### Warm stock of a bare name in a cell

[control-plane/templates.md](../control-plane/templates.md#names) gives a bare name no warm stock, while a cell's native create of a bare name
boots the template its nodes configure. **Reading taken**: a cell serves stock of a bare name its nodes configure as a standalone node
serves its own, keyed `local:{name}:{vcpus}x{mem_mib}:{class}:{scope}` and `…:frozen` (no cell of another deployment reads them); a registered
template's stock takes the domain's warm key. A profile's `ready` and `creating` count its whole stock, frozen included (as its `count`
includes `frozen_count`); `frozen_ready` and `frozen_creating` count the frozen subset. A take asks at most three nodes reporting ready stock
of the create's key (running before frozen, most stock first) within a quarter of the caller's wait and 3 s.

### The warm controller's round and its tenure

The warm controller calls only while the tenure has more than a call timeout left, and its 10 s round meets the tenure's renewal (every
lease / 3 = 5 s) at the same instant: with the defaults a round always found exactly 10 s left and did nothing. **Reading taken**: a round
whose tenure holds no more than two call timeouts renews it first; a warm create waits the start timeout (a stock create returns once its
guest is ready), not the call timeout.

### A cell fork's candidates and a snapshot's end

[lifecycle/snapshot-fork.md](../lifecycle/snapshot-fork.md#fork) has the API server rank candidates for each child without naming the rank.
**Reading taken**: each child names the parent's node first; with `publish` every other admitted node follows, rotated by the slot so the
children spread; a `spread` moves the children past `max_per_node` to start off the parent's node; a child names at most 8 nodes. A
snapshot is a fork of no children that always publishes: it completes once its artifact is ready and fails with the fork source's own
error or `publication_failed`. Its operation's result names `artifact_id`, and a fork's also names `sandbox_ids` (the children that
started), where the store recorded no result. A fork source's `disposition_url` names the node by its ID (`node://<node_id>/…`).

### An archived resume's targets

[lifecycle/archive.md](../lifecycle/archive.md#archived-resume) ranks targets by host pressure, then a node that holds a decoded memory image,
then the node the sandbox left, among nodes of the checkpoint's class. **Reading taken**: the API server ranks the node that archived the
sandbox first (it keeps the checkpoint as a kept copy), then every other admitted node by its ID, passing over a reverted owner, and tries at
most 3; it runs the attempt within the caller's request (180 s) rather than a detached task; a target that refuses before any effect is
reverted and the next tried at a higher tenancy; one whose outcome is unknown leaves the anchor pending for the settler and answers
`503 restoring`. The restored run's execution is the derived execution of the attempt, which the node takes from the request, so a replay of
the resume on the target answers the run (the same digest) or `idempotency_conflict`.

### A checkpoint published as it lies

The node's publication jobs ordered an `encode` with no artifact row, so every encode answered "the node no longer holds the sealed
artifact", and the remote channel answered a step's whole record where the node reads its outcome. **Reading taken**: an order with no row
publishes the closure as it lies: every regular file of the checkpoint's directory a blob, the backend's checkpoint manifest (the driver
names it; else the directory's one JSON file) stored as its canonical bytes, memory and disk as the closure holds them; the channel carries
the step's outcome alone.

### Template targets a node accepts

[contracts/node-control.md](../contracts/node-control.md#template-targets) checks `disks_not_served` per entry. **Reading taken**: a node pulls a
registered template into its decoded store, so it refuses no entry for disks it does not serve; the accepted set is kept for the process's
life (a restart accepts the next push).

### A create miss's synchronization

[node/network/enforcement.md](../node/network/enforcement.md#the-synchronization-worker) synchronizes a create miss within the request's
deadline. **Reading taken**: a native start (a create, a placed create, a fork child, a take) whose binding names a version its tenant's
scope does not hold waits for its tenant's place in the sync gate (at most 128 waiters), checks again (the sync it waited behind may have
filled it), then synchronizes asking for the missing references, within the start's own budget; a failed sync refuses the start
`network_unavailable`.

## Found while reviewing the local copy-on-write path

### The depth of a chain headed by a sealed writer

[node/disks/format.md](../node/disks/format.md#validation) refuses "a chain deeper than `MAX_LAYERS - 1` sealed files above the base",
while its chain index holds `count` up to 32 ("a full chain is 32 sealed files once its writer is sealed") and
[node/disks/chains.md](../node/disks/chains.md#depth-limit) lets a writer stand on 31 sealed deltas. Read literally for every chain, a pause
of a guest at the depth limit seals its writer into a chain of 32 and then refuses to hold, fold or index it. **Reading taken**: the
validation bounds a *writer's* chain (at most 31 sealed files below a writer); a chain headed by a sealed file holds at most 32. Nothing
stands a writer on a chain of 32: a cut is refused before it, and a hold of 32 folds to `hold_most`.

### The rounds of a multi-queue drive update

[node/disks/operations.md](../node/disks/operations.md#multi-queue-drives) has each engine join an update and "leave the update before its next
request", and says nothing of an engine that serves no request before the next update, nor of a round a VMM abandons when one queue
refuses. A Firecracker drive hands each update to every worker and never asks the idle ones to leave, so its second update of an idle
drive was refused, and a round abandoned part-way left the gate refusing every later round. **Reading taken**: the gate counts joins of
one *round*; the round that applies closes itself (its joined count returns to zero), an engine that left a round before it applied takes
its join back, and an engine that joins while still holding a join of an earlier round leaves that one first. Nothing applies half joined
(the joined count must reach the attached count within one round), and no flag outlives a round. A switch whose child is the writer the
drive serves (what a queue computes from the writer it served before the last update) is that writer's seal.

### Allocation a failed change leaves

[node/disks/operations.md](../node/disks/operations.md#zero-and-discard) marks the engine after a failed zero so every later zero punches,
because allocation under a block that reads as zero would come back as data in a rebuilt map. A data write that fails after part of it
reached the payload (`ENOSPC` on its second segment, an error after a partial block's first edge) leaves the same: allocation under a block
whose owner it did not change, which a later zero did not punch, so the zeroed range read the failed write's bytes after the next reopen
or the node's seal. An unseal kept the sealed map but not the payload under it, so a sealed `zero` over allocation became `data` once the
writer was rebuilt. **Reading taken**: a failed data write marks the engine as a failed zero does (a switch clears the mark: the child is
new); an unseal (by the engine or the node) first punches the allocation of every block its map does not call `data`, so the writer's
rebuild reads as the sealed file did. The punch is idempotent and changes nothing a reader of the sealed file sees, so an unseal that dies
part-way leaves either file whole.

### A fold's blocks of zeros

[node/disks/chains.md](../node/disks/chains.md#fold) has a fold copy each block once from its newest owner. **Reading taken**, for density:
a `data` block whose bytes are all zero (a guest that wrote zeros rather than discarding) stays a hole in the fold under a `data` map byte,
which a sealed file reads as zero; and a map page every folded delta inherits whole is passed over without reading its blocks.

## Found while building publication, toolkits and the standalone catalogs

### What a standalone node answers for the catalogs it keeps nothing in

[contracts/api/README.md](../contracts/api/README.md#surfaces) gives a standalone node the cell's routes "for what it can do" and
`unsupported_combination` for the rest, but does not say which of the catalogs a standalone node can read. **Reading taken**, for
availability (a client that lists before it acts keeps working against either surface): `GET /v1/templates` (the caller's own registered
names: a standalone node has none, its templates being bare names of its configuration), `GET /v1/network-policies` (it binds the inline
document alone) and `GET /v1/toolkits` (a build needs the cell's settlement) answer an empty page; a registered template's `GET` and
`versions` answer `404`; every write of those catalogs, and an export, answers `unsupported_combination`. `GET /v1/snapshots` lists the
tenant's `snapshot` checkpoints the node sealed, and a delete releases one and answers its final record `purged`; a repeat of a delete
after the release answers `404`, since the node keeps no tombstone. A sandbox's `network-policy`, `usage`, `exports` and
`diagnostics/sentry-dumps` are served from the engine on both surfaces.

### A run's binding revision before any live update, and usage a backend cannot read

[contracts/api/sandboxes.md](../contracts/api/sandboxes.md#network-policy) reads a run's desired, prepared, active and last-applied
revisions, and the record already answers `binding_revision: 1`. **Reading taken**: a run's binding is revision 1, `applied`, until a live
update moves the row's recorded revision; a run with no native network answers the digest of the empty binding its record states. A
read of a sandbox that is not running is `409`. For usage, a VM the node holds whose backend has no reading of its leaf answers zero host
counters rather than refusing the guest's part; a guest that does not answer within 5 s leaves `guest` out.

### The toolkit image's writer, and the children's command lines

[node/toolkits-and-exports.md](../node/toolkits-and-exports.md#build) runs `mkfs.erofs --tar=f` over the filtered stream. **Reading
taken**, as the template layers already do: the builder's own EROFS writer, which writes the same profile (4,096-byte blocks, no inline
data, no extra devices), deterministic from the operation's UUIDv5 (OID namespace) and the `ar-noinline` label, on every host the node
builds on. The filter also refuses a name a layer would read as a whiteout (`.wh.`), and keeps FIFOs. The pages name the children
`agentrund toolkit-build` and `agentrund layer-encode` but not their flags: `toolkit-build --operation UUID --out FILE --work DIR
[--owner UID:GID] [--max-image-bytes N]` reads the source's tar on standard input; `layer-encode --plan FILE --out FILE --direct-out FILE`
reads a JSON plan (the cut's chain directory, its newest sealed delta, the base image, the version's layers top first); both take
`--netns PATH --user UID:GID --heap-mib N` and print one JSON line.

### A layer from a sandbox: a copied-up file's other names

[artifacts/template-images.md](../artifacts/template-images.md#layers-from-a-sandbox) resolves "a copied-up file whose lower inode has
other names" to each name the guest still sees, linked to the copy, without saying how the encoder knows a file was copied up.
**Reading taken**: an upper file is a copy-up where it carries `trusted.overlay.origin` (overlayfs writes it at a copy-up) or is a
metadata copy; one written anew over a removed name carries neither, and links nothing. After the walk of `upper/`, the encoder walks the
version's merged view once (bounded by the encode's entry bound) for the other names of each such version inode, and writes each name the
merged view still shows (no upper entry at it; every upper ancestor a plain directory, neither opaque nor redirected) as a hard link to
the copy, first writing each parent the layer does not name with the version's attributes. The encoder keeps the links among the upper's
own names (a second name of one disk inode is a hard link to the first). A file's redirect is honored only beside a metadata copy or a
copy-up's origin.

### The warm-up's two forms

[node/control-process.md](../node/control-process.md#warm-up-run) gives `--warm-up-templates <file>` and `--warm-up-toolkits <file>` and
starts "no control-plane client", while [operations/runbooks.md](../operations/runbooks.md#warm-up-a-node) runs the flags with no file and
"reads the cell's pushed set". **Reading taken**: each flag's file is optional; a set named by no file is read once from the cell's internal
read of it (`/internal/v1/templates/distributed`, `/internal/v1/toolkits/pushed`) with the node's token, which no other client of the run
uses. The run binds the control listener, fetches each pushed toolkit image through the remote process (which must run: start its unit
first) and checks its digest. A distributed template of another backend or of an origin the node does not read is refused; at `head` its
documents are read, and at any other level its root and images are decoded into the decoded store and its pinned tools image and kernel
placed in the tools pool, as a start's pull fetches them, so its first start fetches nothing. **Meanwhile**: the warm-up composes no
engine, so the template's record is installed by that first start (the holdings section names it from then on), the `hot` level holds the
whole disk as `disk` does, and no startup checkpoint is held; the refusal of a store that holds a sandbox is not checked yet.

### The codec of a memory generation and of a disk layer

[artifacts/formats.md](../artifacts/formats.md) makes `zstd:1` a memory generation's default and allows `zstd:N` (1 to 22) for disk
layers, while [operations/configuration.md](../operations/configuration.md#the-node-file) lists `snapshot.disk_object_compression` as
`lz4` or `none` and no memory setting. **Reading taken**: both settings, and a publication order's compression, take `lz4`, `zstd:N` or
`none`; the memory default is `zstd:1` and the disk default `lz4`; `agentrun-remote-image --object-compression` takes `zstd:N` too.

### Which layers a pause folds at the memory chain's limit

[node/memory/layers.md](../node/memory/layers.md#memory-chain-folds) has a pause fold a hold's memory chain "only at `MAX_LAYERS`", and a fold
join "only the local layers above the newest remote part", without saying which of them. The node folded nothing, so the pause after a
layered guest's 31st restore left a chain of 32 layers that no writer could stand on. **Reading taken**: once the held chain is 32 sealed
layers deep, the pause folds the local layers above the newest remote or filled part by the hold's tiers (`fold_fanin`, `hold_most`), as a
disk hold's are; the first such fold takes every local layer (one level), later ones only the layers sealed since, so a block is copied
about once per tier. The background fold at `FOLD_AT` (below) keeps a running chain short, so this fold is the backstop.

## Found while building mobility and protection

### The handoff's closure between the peers

[decisions/migration.md](migration.md#mg-3-peers-only) moves a handoff's bytes only over the peer transport, and the target imports the
closure from the source (`artifacts/{id}:hold`). The remote process carries the import (`import_peer`) and the provider, but a node does not
state its peer endpoint to the cell yet (the range provider section of its facts, `ranges:discover`), so no target can name the source as a
peer. **Meanwhile**, for availability (a move that works where the peers are not stated, and a closure that outlives its source): the
handoff's publication is the archive's (the handoff class, ahead of every background job) and stores its objects in the origin; the
commit carries the durable location beside the holders; the target's hold checks the closure's CPU template and deadline; the restore
reads the closure through the origin, as an archived resume does. The cost is the origin's write on the stop's path, which MG-3 removed;
what changes when the peers are stated is the hold (an import from the named holder) and the restore's read (the imported attempt).

### A paused handoff's target and its activation

[lifecycle/migration.md](../lifecycle/migration.md#paused-transfer) has the target of a paused transfer install the checkpoint and keep
the sandbox paused "and start no VM". **Meanwhile**: the target restores the checkpoint and pauses the run at once on its own checkpoint
(its archive delay armed from the restore's plan), so it briefly runs the guest; a restore answered `paused` at the attempt's tenancy is
`running` to `restore-status`, which is what the handoff's confirm reads. Installing a paused row from the fetched closure without a VM
needs the start path's row to be written from a remote checkpoint's record.

### Which operations a handoff's attempts restore under

The handoff plan names one `restore_operation_id`, and a later attempt of the recovery is assigned an operation of its own, but no page
derives either. **Reading taken**: the `n`-th attempt (from 0) restores under the resume attempt of the migration's operation at `n + 1`,
and its execution is that attempt's resume execution, so any replica's `advance` names the same attempt and a confirm names its run.

### When an evacuation's node counts as drained by its operator

[lifecycle/migration.md](../lifecycle/migration.md#evacuation) refuses an evacuation unless the API server "sees it drained by its
operator", but an API server holds no fact stream. **Reading taken**: the API server refuses an evacuation only for a cell that states no
migration settings or a node it does not admit; the admin worker's sweep starts no migration while the node's held stream shows its
admission open (and records since when), which is where the drain is seen.

### The migration settings of a cell

[operations/configuration.md](../operations/configuration.md#migration) lists the settings with start values and "none has a built-in
default". **Reading taken**: they are keys of the API server's `[migration]` section beside its token file; a section that states none
admits the migrator and refuses every migration and evacuation as not offered; one that states some must state all, and a contradiction
(`rounds_secs + stop_timeout_secs >= deadline_secs`, `hold_margin_secs < restore_lease_secs`, more than 32 rounds) refuses the start.

### What tells a migration that a handoff rolled back

The rollback reports an outcome (`archives:fail`'s `outcome`), while `archives:fail` names an archived pause's operation and a failure from
the archive's list. **Reading taken**: a handoff's `archives:fail` names the migration as its operation; the API server ends that
migration with the reason its failure maps to (`expired` is `stop_timeout`, `publication_failed` is `source_failed`, `target_failed` is
`target_failed`, `resumed` is `aborted`, `not_converging` is `not_converging`) and the outcome given; a migration whose handoff committed
stays the store's to settle.

### Whether a record says it survives a node failure

The public `survives_node_failure` follows the sandbox's replica period, which a node record did not carry. **Reading taken**: the node
record carries the run's `replica_period_secs` (added to the internal schema), and the public record answers `true` where it is set.

## Found while building the pause of the disks alone and the memory folds

### What a checkpoint of the disks alone holds, and its boot fingerprint

[lifecycle/pause-resume.md](../lifecycle/pause-resume.md#local-resume) has the node check "the checkpoint's boot fingerprint against its
own boot of the template" and calls a checkpoint sealed on disk when "the manifest exists and decodes", but a pause of the disks alone has
no VMM to write a manifest, and no page defines the fingerprint. **Reading taken**: the node writes the manifest itself,
`disk-checkpoint.json` (mode 0400) in the checkpoint directory: the VM's description at the pause (from the driver, else the VM's owner
manifest), the template reference, and the fingerprint, a SHA-256 of the template's kernel, command line, guest runtime, agent wire and
network profile. It is staged before the driver ends the VM, so a crash after the end finds a checkpoint whose manifest decodes and
recovery seals it (ending an adopted VM first), as it does a memory checkpoint. A resume whose fingerprint differs from the node's boot of
the template now is refused `artifact_unavailable` and the row stays paused. The disks' bases are linked as `drive-<i>.img` and the
sealed writers held as a memory pause's are; nothing of memory is written.

### A guest whose agent does not freeze before a pause of its disks

Step 10 of a local pause has a filesystem-only pause freeze the guest's filesystems, and its failure column rolls the pause back. No
guest agent of this round answers `quiesce_guest` yet (the Linux agent answers `unsupported`), so read strictly every such pause would be
refused, an expiry's included, which retries without end. **Reading taken**, for availability: the node asks for the freeze; where the
agent does not freeze, it thaws (in case part froze), asks the guest to sync (the reclaim's `sync` step, as a memory pause's shed does),
logs it, and takes the disks as a power cut after the sync leaves them. A freeze that succeeds is thawed only where the VM runs on (a
failed end); a VM that ends frozen needs no thaw. **Since**: the Linux agent answers `quiesce_guest` and `thaw_guest` (each writable
block filesystem once per device, outermost first; a failed freeze thaws what it took and answers an error; a failed thaw stays
tracked; a restore's seed thaws what a capture froze, so it answers `thaws_at_reseed: true`), checked on an aarch64 Firecracker guest:
a write to the frozen root's disk waits until the thaw. The sync fallback stays for an agent that does not freeze.

### What a cold boot restarts

The local resume of a checkpoint of the disks alone "starts the application from the row's boot record", and the agent's environment page
has "a disk-only boot applies the boot record again", but the row's `boot` section is written by nothing and the row keeps the
environment's names, never its values. **Reading taken**: the boot record holds the environment's values (they stay on the node, as the
guest's map does) and the template's application start. A create writes it: the map it delivered where it knows the guest's whole map
(a boot's, or what a restore replaced its map with; none for a restore that delivered none or a take), and the start a boot launches. A
pause of the disks alone reads the guest's map again before it commits `pausing` (a guest that does not answer keeps the record), and
the checkpoint's `disk-checkpoint.json` carries the record, so a cold boot elsewhere applies it. A cold boot, once the agent answers,
delivers the map as its run's first revision under the new epoch (committed with `running`), then launches the application and waits
for its readiness; a failure ends the VM and the row stays paused. A cold boot asked to restart an application is `invalid` where the
record holds none, and is the boot's own launch otherwise.

### The limits of a cold boot that names vCPUs

[lifecycle/resize.md](../lifecycle/resize.md#a-resume-that-names-a-size) has a cold boot's vCPU change "need limits (400), which replace the
row's"; the row keeps no limits and the node's resume carries none. **Reading taken**: the cold boot keeps the limits of the VM the
checkpoint recorded; the API server's re-derived limits reach the VM by the ordinary resize after, which finds the size already reached.
An archive of a pause of the disks alone publishes the checkpoint as it lies (its node manifest, `disk-checkpoint.json`, is the
closure's manifest; the disks go as a memory pause's do) and commits `resume_mode: cold_boot`; its archived resume, on any node, boots it
where the node resolves the template with the same boot fingerprint (else `artifact_unavailable`, not applied), applying the boot record
the manifest carries.

### The run plan's given-back pages and a chain over a part

The run plan of [node/memory/capture.md](../node/memory/capture.md#the-run-plan) hands spans of given-back pages over base data back to
the base first, and copies a merge's pages from a part's device. The VMMs report no given-back ranges to the node yet, and the node's
engine reads no part device. **Meanwhile**: the plan classifies each page as the writer's, a lower layer's (data or zero) or the base's
(data or hole), merges the cheapest pair first (lower pages, zeros and the gap's base pages and holes are its cost; two zero spans over a
gap with no base data merge for nothing), and fills the writer's spans through the engine (a read through the chain, a write; a discard
for each covered zero) before the writer is sealed; a chain that stands on a remote or filled part is sealed as the VMM wrote it. The
table counts a layer's zero pages between its data in the layer's run, and zero runs apart only by holes of the base as one, as the
derivation's rules say. The base's data is sought once per base file (keyed by its device, inode, length and change time, at most
256 kept) and reused by every later seal over it. **Still open**: the Firecracker driver records the given-back ranges in its
checkpoint manifest (`discarded`), but step 3's hand-back of given-back spans over base data to the base would have the table map the base
under a lower layer that owns those pages, which no ownership map expresses and the table, a function of the maps, cannot derive: the
hand-back needs either a writer mark that reads through to the base or a table that is not the maps' function. Until that is decided
the plan does not take given-back ranges. *(Since, reading taken: the plan classifies each page by its owner below the writer, so a
page given back "over base data" is one no lower layer owns and the base holds data at; one a lower layer owns with data is given
back over a layer, and one that already reads as zero below stays as it is. The hand-back of step 3 is then the writer not marking
those pages: the table, still a function of the maps, maps the base there, and no lower layer is mapped under. The plan takes the
Firecracker driver's given-back ranges (the capture's `given_back`, the manifest's `discarded`), marks each over data owned zero,
and, above the cap, leaves the smallest spans made only of pages given back over base data unmarked first, at most count − cap of
them, before any merge.)* A chain over a remote part stays unplanned on this build: its merge's pages are read from the
part's device, which only the remote process serves (Linux).

### Where a running guest's memory fold waits

[node/memory/layers.md](../node/memory/layers.md#memory-chain-folds) has "one worker of the driver" fold a restored chain of `FOLD_AT` local
layers into `memory.fold.<name>` while the guest runs. **Reading taken**: the local assembly (which lays the chain out) runs that worker,
one thread started at the first fold, queued in restore order; the fold is written in `merging/` and renamed to `memory.fold.<head>` in
the VM's directory, changing no name the VMM was lent. The next capture renames it onto the head's name and removes the other folded
names before it plans and seals the writer, so the hold links the fold in place of the layers. A capture that comes before the fold ends
seals over the layers; the late fold is left in the directory, which goes with the VM.

## Found while building diagnostics, the application at boot and toolkit builds

### Where the diagnostics store's statements live

[node/store.md](../node/store.md#the-diagnostics-store) keeps `diagnostics.sqlite` apart from the node stores, while
[architecture/crates.md](../architecture/crates.md) confines SQL to the stores' backend modules. **Reading taken**: the diagnostics
store is a module of `agentrun-node-store` (its statements in the backend module, its one writer thread beside them), opened by the
engine at its start; the engine's drain, its offers and the range read are the engine's. A store that does not open leaves the node
recording nothing: a drain and a read then answer `unsupported_combination`, and every other path runs on.

### What a drain asks of a guest the node cannot tell runs a sentry

[guest/linux-agent.md](../guest/linux-agent.md#diagnostics) asks the sentry's report with each drain of a sentry guest. **Reading
taken**: the row's `diagnostics` section records whether the boot's template runs the sentry, and only then does a drain ask for
`sentry`; a restore records no sentry (its checkpoint names none), so a restored sentry guest's reports are not drained. A batch the
writer's full queue drops leaves its offer unconfirmed; the offers of runs no longer drained are forgotten at the next listing.
**Meanwhile**: the node record answers no `diagnostics` (the field stays absent), so a restore specification carried to another node
does not carry the recording.

### Who checks an application's readiness at a boot

[lifecycle/create.md](../lifecycle/create.md#create-by-boot) has step 18 start the template's application and wait for its readiness
check, and the agent's wire has a launch answer `running` "whose readiness the node owns", without saying how the node checks. **Reading
taken**: the node runs the start's probe itself, every `period_ms` within the readiness timeout and the attempt's deadline: a `tcp` probe
is a forward to the guest's port, an `http` probe a `GET` over such a forward that answers 2xx, an `exec` probe an execution through the
agent that exits 0. An unanswered probe is tried again; a probe that does not pass in time fails the start as a guest fault. The start's
`env` is delivered as the sandbox's environment beneath the create's own (the agent launches the application with it); a node-configured
template whose start names an `argv` must name its readiness (registration refuses one without), and warm stock starts the application
under no environment, which a take's restart replaces.

### The Linux agent's application beside the core's processes

[guest/linux-agent.md](../guest/linux-agent.md#the-application-and-its-replacement) keeps the application under the reserved name
`template-start` of the agent's executions. **Meanwhile**: the Linux agent launches it on its birth threads outside the core's process
table, so an execute naming `template-start` is not refused, the metrics' `supervised` list does not name it, and its output is read
and dropped; its restart policy runs (10 s doubling to 300 s, reset by a run of 600 s) and so does its liveness, under the same holds
as a named execution's. A reseed after a restore keeps the environment's epoch.

### A toolkit build's fetch, formats and stored copy

[node/toolkits-and-exports.md](../node/toolkits-and-exports.md#build) fetches the source "through a resolver that answers no denied
address" without naming the denied set, and stores the image "in the durable origin under its digest". **Reading taken**: a build
refuses a host off its allow list (the endpoint's too), and a host that resolves to any loopback, link-local (the instance metadata
address included), unspecified, multicast or broadcast address, checked before the origin client resolves it again; no redirect is
followed; an S3 source is read path-style at its endpoint and signed with SigV4 where it carries a key. The image is stored as a new
physical copy, `objects/sha256:<hex>.<copy>`, whose key the build answers as `origin`; at most 2 builds run at once (a third answers
`capacity_unavailable`, retryable) and an ended build's result is kept an hour (the `zip` and `directory` sources: below). **Meanwhile**: the child runs with a bounded heap and enters no network namespace nor account the node names.

### Which publications encode their memory

[artifacts/encode.md](../artifacts/encode.md#what-is-encoded-and-when) encodes a standalone memory image as a seed at publication, and a
layered checkpoint's memory as one generation over its lineage, which the control process encodes into the publication store.
**Reading taken**: a publication's order whose memory plan nobody settled asks the backend whether the checkpoint holds every page in its
own memory file; where it does (a Firecracker checkpoint of the `image` form, whose regions the driver derives from its description and
lay back to back to the file's size), the memory is encoded as a seed under `snapshot.memory_object_compression`. **Meanwhile**: the
memory of a `diff` or `layered` checkpoint is still published as a blob of the closure; the control process's encode of a lineage into
the publication store is not built.

## Found while building registered starts, mount slots and zip toolkits

### A registered template's image manifests and the copies of its pinned tools

[artifacts/template-images.md](../artifacts/template-images.md#root-layouts) has an upper's chain name its layers and image of metadata by
manifest digest, and `agentrun-remote-image publish` uploads only blobs, so a node that pulls a registered template could find the root's
chain document (its durable location) but not the manifests that name the images' chain documents. Likewise
[guest/boot-contract.md](../guest/boot-contract.md#tools-releases-and-pins) has the node fetch a pinned tools image or kernel "from its durable
origin by digest", while an origin is read only at a physical copy and a release names none. **Resolved in `specs/`**: the registration's
`lower_manifests` are kept on the version (`StoreTemplateRegistration`, `StoreTemplateRecord`) and handed to each start
(`RegisteredTemplateRef.lower_manifests`, at most 5); a node takes each image's manifest by the digest the root's chain names and checks
each chain document against its name. `ToolsImage` and `ToolsKernel` carry the `copy` the release's upload wrote, which `publish-tools`
now fills; a pin without one is booted only from the pool.

### A manifest's digest at a registration, and a version's disk size

[artifacts/README.md](../artifacts/README.md#the-manifest-and-content-identity) makes a manifest's digest the SHA-256 of its frozen
encoding (keys in table order, `parent` kept as `null`), while the API server checked a registration's manifest against its sorted
canonical JSON, which no real manifest passes, and took the version's disk size from a `virtual_size` member no manifest has. **Reading
taken**: a registration's value that is an artifact manifest is rebuilt into its one encoding (`Manifest::from_json`: members in any order,
an absent `parent` read as its `null`, as canonical JSON drops it); a value that is no artifact manifest keeps the canonical-JSON check.
Each of `lower_manifests` must be an artifact manifest. **Resolved in `specs/`**: `TemplateRegistration.virtual_size` (the root disk's
bytes, which `publish` reports from the chain document) is what each start of the version is charged at least; a registration without it
falls back to the manifest's member, else 0, and a node refuses a start below its template's disk.

### The VM of a registered template, and the tools pool

[guest/boot-contract.md](../guest/boot-contract.md#tools-releases-and-pins) has every boot of a registered version take its pinned image
and kernel, and the node build the VM. **Reading taken**: the node keeps a guest base from its file (the backend's kernel and base command
line, the machine's default size, the disks' access-time mode), built whether or not `vmm.tools_drive` is named. An overlay root boots a
guest of the root's runtime (else the node's Linux runtime) on the pinned tools drive and, where the version pins one, its kernel (else the
node's); a guest of another architecture than the node's is `node_infeasible`. A whole disk boots its runtime's firmware on the pinned agent
disk with no kernel; the driver's description check refuses a backend that boots none. The root and each image are decoded into the
decoded store by their assembly; the pool keeps each pinned file as `<data dir>/tools/<hex>.img`, fetched at its copy, hashed before it is
placed and made `0444`; a held template's start reads no document. Every boot records its tools image's digest on the row, which the
facade reads. **Meanwhile**: the pool evicts nothing and the push owner does not hold the images of staged and active releases ahead of
starts; a registered start carries no application, no sentry and no hooks (the cell sends none of the version's start yet); a replica
learns a new release at its next policy poll, not at the registration's read-back.

### Mount slots and scratch bases of a node-configured template

[node/control-process.md](../node/control-process.md#templates-on-the-node) has a registration take no live mount yet prepare the scratch
bases, and [control-plane/templates.md](../control-plane/templates.md#mount-slots) gives a version slots each create binds. **Reading
taken**: a node file's template declares slots (the domain's `MountSlot`, checked together at registration and kept in the row); each
create of the template binds its provider mounts to them before anything is admitted (a mount of no slot, a changed fixed field, more access
and an unbound required slot are `invalid_request`); warm stock binds none. The Linux agent answers `place_nfs_placeholders`: an empty
read-only `tmpfs` (`size=4k`, `nodev,nosuid,noexec`, source `agentrun-placeholder`) at each path where nothing is mounted, its directory
made first, a path already mounted left as it is; a path that is not absolute and plain, or is above or below `/dev`, `/proc`, `/sys` or
the agent's `/run/agentrun*` trees, refuses the request. A boot of a template with slots asks
`place_nfs_placeholders` of every slot's path once its guest is ready, before its live mounts. **Meanwhile**: a registration prepares no
scratch base, since a template names no scratch disk shape: a base is built at the first start of its shape.

### A toolkit's zip source

[node/toolkits-and-exports.md](../node/toolkits-and-exports.md#build) lists `zip` among a build's formats without the archive's rules.
**Reading taken**: the archive is read in memory through its central directory; each entry stored or deflated is checked against its size
and CRC; a Unix archiver's mode, directories and symbolic links are kept, another host's entries become files of mode 0644 and directories
of 0755; zip64, encryption, another method, a device node, an absolute, empty-component or `..` name, and more than four times the source
bound unpacked are refused. The tar stream then passes the child's filter as any other. A `directory` source is an `s3://<bucket>/<prefix>`
at its endpoint (another scheme is refused), listed with ListObjectsV2 page by page, each request signed with SigV4 where the source carries
a key; the prefix's own marker and keys ending in `/` are no entries, a key outside the prefix refuses the listing, the listed sizes and the
count are checked against 64 MiB and 65,536 entries before any object is read, and an object that is not its listed size is refused.

## Found while building remote reads (M6)

### Who writes a served disk's device descriptor

[node/disks/roots.md](../node/disks/roots.md#served-bases) has the owner record name "the device and its descriptor", and
[node/disks/format.md](../node/disks/format.md#device-descriptor) makes the descriptor's inode the device's lease, linked into each VM's
chain directory. The remote process's owner record names the block device in both places. **Reading taken**: the control process writes
the descriptor itself in the run's chain directory, from the identity of the descriptor the open handed over (number, size and disk
sequence read with the block ioctls), with an alias that links the device node and the chain document's digest as its content; the
writer stands on it. The descriptor the run holds is the node's lease of that incarnation. **Meanwhile**: the remote process keeps no
count of descriptor links; a root device retires when its backing closes.

### A memory device's members and the founder's grants

[node/memory/layers.md](../node/memory/layers.md#the-memory-device-as-a-source) keys a memory device by its generations and shape so
that every restore of the same generations shares one device. **Reading taken**: the key hashes each presented generation's object
names (a content name's digest text, an assigned name's text) and sizes, the regions as the geometry and the device's shape; a member
joins only a `presented` device, a failed one tells every member (each backing ends, so its keeper ends the VM with `backing_lost`),
leaves the key, and stops on a thread of its own. The process's one-second probe checks every shared device for a failed queue.
A replacement process's reopen joins the device another member already took back by its device ID.

### How a restore's reads find the holders it was told

[artifacts/remote-reads.md](../artifacts/remote-reads.md#holders-a-restore-is-told) seeds the manifest's digest and each chain
document's, while discovery answers holders by the digest of the object read. **Reading taken**: a backing's broker finds holders by its
specification's `source` (the checkpoint's manifest digest, which the seed names) for every object of its chain, and reads them through
the peer client after its local sources and origins; a broker of no backing finds each object by its own digest. Fills and the closure's
file fetches still read no peer.

### Served memory beside a published disk the node does not serve

The table of [node/disks/roots.md](../node/disks/roots.md#laying-out-a-published-disk) decides a published disk by the realizations a
start allows, which the authorized descriptor does not name yet. **Reading taken**: a node whose remote process serves devices (its
`Hello` names a device recovery and it serves) serves every published disk chain and every memory chain of a closure it does not hold
(`served.json` in the closure, holes for the files the chains stand for); a node that serves none lays disks out as before and refuses a
chained memory as unsupported. The keepers run in the control process with the judgment of the remote crate; they read no kernel count
of requests in flight yet, so a hung backing is ended only when the remote process records it ended.

### The selected result outside a handoff

[artifacts/encode.md](../artifacts/encode.md#the-selected-result) owes a pending encode only for a Diff capture, which no plan makes
while the pager is off except a handoff's held capture. **Reading taken**: the node keeps the `memory_encodes` rows, settles them from
the row by the selected-result protocol under one singleflight per artifact (kill points E1 to E4), installs the artifact projection in
the checkpoint's record (`memory_chain`) and the sandbox projection in the paused row's snapshot, and a kill of the paused sandbox ends
its row. The encoder is the caller's: no capture of this build writes a pending row yet.

### A node's peer endpoint and the cell's range members

[control-plane/facts.md](../control-plane/facts.md#peer-discovery) builds members from each node's provider inventory in its facts.
**Reading taken**: a node states its peer endpoint (ID and the address its provider is bound at, the advertised data-plane host where
it is bound to every address) in its registration, as the remote process records it in `remote.peer-endpoint.json`; the API servers
answer `ranges:discover` with members drawn from the admitted incarnations that stated one (128 a page, valid 120 s) and no hints; a
managed node reads every page each minute into `remote.range-members.json`. A handoff's holder is named by the endpoint its incarnation
registered, and the target's hold imports the closure from it into the publication store, falling back to the origin where no holder
states one or every import fails. **Meanwhile**: an endpoint bound after the node registered is stated at its next registration.

## Found while finishing the disks-alone pause, the archive commit and the reverted handoff

### The fallback of an expiry whose hook aborts

[lifecycle/pause-resume.md](../lifecycle/pause-resume.md#a-nodes-own-pause) has `on_expiry_abort: filesystem_only` take a disk-only pause
that runs no hook, and the row records no hook declaration. **Reading taken**: the guest's `run_hook` answer carries the hook's
`on_expiry_abort`, so the node reads it from the abort itself; the fallback is the own pause `expiry-disk-pause` at the same anchor, with
a hook bound of zero (a capture given no time for its hook runs none), carrying the row's archive as the expiry's pause would; a fallback
that fails kills the sandbox with `end_reason: hook_aborted`.

### When an archive call is sent again

[lifecycle/archive.md](../lifecycle/archive.md#archive-stages-on-the-node) sends a commit again after 2 s, doubling. A call whose answer is
dropped runs to the cell client's timeout, so counted from the call's start the wait had passed and the commit went out again at the
next pass. **Reading taken**: the wait counts from the failure.

### A reverted handoff target

[lifecycle/migration.md](../lifecycle/migration.md) reverts a target that fails after the commit, and
[lifecycle/archive.md](../lifecycle/archive.md#settling-a-pending-restore) fences a target that knows no restore. **Reading taken**: the
`advance` fences a target that knows no restore past its lease and acts on the fence's answer (`running` confirms; `fenced` or `failed`
reverts), and after reverting an admitted target asks it to discard the attempt's run (`discard-superseded-run` with the exact instance,
tenancy and execution), best effort: the reverted owner on the anchor is the positive evidence. A node's fence counts a paused row at
the tenancy (a paused handoff's target) as restored. The node's discard follows the six steps of the obsolete-run check; a repeat of a
discard that ended the run answers `discarded` from its internal kill's record.


## Found while building template publication from a sandbox

### The digest of `:template`

[contracts/api/sandboxes.md](../contracts/api/sandboxes.md#template-publication) gives `POST /v1/sandboxes/{id}:template` an idempotency key,
while the operation names of [contracts/identity.md](../contracts/identity.md#canonical-request-digest) list no route for it.
**Reading taken**: its operation name is `sandboxes.template`, beside the other sandbox verbs, and its operation derives from the tenant,
the sandbox and the key as every keyed sandbox mutation does.

### What a publication order and its outcome carry

[artifacts/template-images.md](../artifacts/template-images.md#layers-from-a-sandbox) has the node keep the version's layers it does not
change and name the source's objects, but the node keeps no manifest or copy of a registered template once it pulled it, and the
`template_published` disposition named neither the uploads' copies nor the root's durable location. **Resolved in `specs/`**:
`NodeTemplatePublishRequest.source` is the source version's `RegisteredTemplateRef` (the node reads its documents through its resolver,
refuses a sandbox that did not boot it and an origin that is not its), and `NodeTemplatePublished` carries `copies` (`new` for what the
publication stored, the source's copy for what it keeps), `durable_location`, `virtual_size` and `startup`, the sealed descriptor of the
version's startup checkpoint. The worker seals, publishes and readies that checkpoint, then registers the version with it in one
registration (`startup` of `StoreTemplateRegistration`), with the source's tools release and no mount slot (the request names none).

### Which version a sandbox booted

The store reads a template by owner and name, while a sandbox's record names its version by artifact. **Reading taken**: the API server
looks for the artifact among the versions the caller may read of the name the publication registers, then among the names of the
artifact's owner (at most 1,024); a sandbox of a node's own template booted no registered version and is refused
`unsupported_combination`.

### The writable disk of a published version

Step 6 builds the writable disk "from the child's second stream". **Reading taken**: `mkfs.ext4 -d` reads the tar stream itself
(e2fsprogs 1.47.1 and later), each entry's owner taken from its header, with the image builder's recipe (UUID and hash seed of the
version's identity, times of the guest's `/`); a host whose `mkfs.ext4` reads no tar stream (macOS) refuses the publication there.

### The frozen cut's row, its kill points and a start that finds one

[node/disks/chains.md](../node/disks/chains.md#frozen-cuts) has the cut row record the obligation to resume and thaw the guest and
"maintenance or the next start" mend it, without the row's home or the kill points of the steps.
**Reading taken**: the row is a `rootfs_cuts` row of kind `template_publish` in phase `guest_pending` (the backend and generation of the
run); a start mends every such row after its inventory and before it asks its guests (a guest whose vCPUs are paused answers no settling
ask): the vCPUs resume, the guest thaws, the row goes. The node's kill points are `TP1` (row written), `TP2` (frozen and paused), `TP3`
(cut), `TP4` (row discharged, chain pinned) and `TP5` (uploaded). **Meanwhile**: maintenance does not mend a row between starts; the free
extent sweep the page asks before the cut is not asked (the guest wire offers no trim of its own); a build sandbox carries no `build`
role on its row and a start's inventory does not end one, the node ending it at once after its capture; `memory: source` is refused
`unsupported_combination`.

## Found while building the live network policy update

### Where a transfer goes

[contracts/node-channels.md](../contracts/node-channels.md#the-network-channel) lists `PolicyTransfer` among the network channel's messages
and [node/network/README.md](../node/network/README.md#process-split) gives admissions to the egress workers alone. **Reading taken**: a
transfer goes on the feed of the worker group that serves the admission (its replacement placed in the same group at `PREPARE`) and waits
for that connection's `PolicyTransferAck` of the operation, replacement and phase until the update's deadline; a connection that ends fails
every transfer waiting on it. The network process (owner ingress) is never sent one and still answers one as serving no admission. A node
whose admissions no worker serves (no native network) refuses an update `unsupported_combination` before any side effect.

### A transfer that fails before its commit

[node/network/enforcement.md](../node/network/enforcement.md#live-policy-updates) has "a failed transfer" close both marks. **Reading
taken**, for availability: an update the kernel did not commit (a refused stage, a worker that does not prepare, a commit whose evidence
reads back uncommitted) is abandoned: the worker is sent `CLOSE`, the replacement's mark is cut in both gates, the hold chain goes and the
evidence is written again stating the binding that stands, which keeps its revision; the update fails `network_unavailable`, retryable,
and the binding reads `applied` with the failure. Only a failure after the commit (a publication the worker does not acknowledge, or a
commit whose evidence does not read) closes both marks; a later update of a closed binding is a repair, a fresh admission under its digest.

### The fields a live update leaves open

**Reading taken**: the run fence of the evidence is the SHA-256 of `<sandbox ID>:<execution ID>`; the hold chain's serial is the revision
the update moves to; an update to the digest that stands moves the revision alone, with no kernel change; at most 32 updates prepare at
once on a node, one past them refused `capacity_unavailable`, retryable; the update's kill points are `NP1` (staged), `NP2` (committed,
before the replacement is recorded) and `NP3` (published, before the outcome). A restart settles an update it finds in flight by the
kernel's evidence: a commit of its operation and replacement mark is applied, a close of its operation stays closed, anything else is
abandoned and journaled not applied. A standalone node's `PUT` names a selection alone: its update keeps the inspection profile and the
DNS servers of the binding that stands, and the cell's API server sends the owner the run's own egress mode, required capabilities,
adapter profile and inspection with the selection pinned as a create's. The canonical request digest of the public `PUT` takes the
operation name `sandboxes.network_policy.update`, which [contracts/identity.md](../contracts/identity.md#canonical-request-digest) lacks.

### The sockets a transfer retags

`PREPARE` "retags proven surviving sockets". **Reading taken**: every flow registers its guest-side socket at its accept, and its
upstream socket once it connects, with what it proved: the node's own server (a live mount's forward, the export server), its
destination, or its destination and the name a TLS hello verified. The worker holds a duplicate descriptor of each (two descriptors a
proxied flow beside the six of its budget). At `PREPARE` each proven flow is judged again under the replacement's policy, the deny set
first, with no lookup; one that passes has each socket given the replacement's mark (`SO_MARK`), so it passes the gates once the commit
opens that mark; any other flow is cut, among them every flow still being recognized, every HTTP flow (judged request by request, its
upstream reconnects under the replacement) and every DNS flow. A `CLOSE` of a transfer the worker never published gives each retagged
socket its previous mark back; after a publication the replacement shares the registry and the export table follows its key (the
previous key names both). Between `PREPARE` and the commit a retagged socket carries a mark not yet open, so its packets wait for TCP's
retransmission.

## Found while running the acceptance scenarios on real KVM

### The KVM check on an arm64 host

[vmm/host-qualification.md](../vmm/host-qualification.md) asks for exactly one KVM module kind: `kvm_intel`, `kvm_amd` or
`kvm_pvm`. An arm64 host has no vendor module: the core `kvm` module (usually built in) serves `/dev/kvm`, so every arm64 host was
refused. **Reading taken**: on an architecture without vendor modules (arm64) the core module counts as the one kind, named `kvm`; on
x86_64 the rule stands.

### Which account the VMM-account check judges

The `vmm_accounts` check judges whether "a VMM account" can use the binary, the kernel, `/dev/kvm` and each node directory, but no page
says which account a check made before any VMM exists stands for, and the probes were never given one (the check refused every host).
**Reading taken**: the first account of the configured backend's range (`account_base`, which owns no file), a member of
`account_group` and of `/dev/kvm`'s group as the host names them; a group the host lacks is left out.

### What a VMM reads of the tools

[vmm/jail.md](../vmm/jail.md#filesystem-ruleset) grants read of "the tools store" but a node-configured template boots the node
file's `vmm.tools_drive`, which may lie anywhere, and Cloud Hypervisor's ruleset was given no read-only directory at all.
**Reading taken**: both backends grant the kernel's directory, the directories of `vmm.tools_drive` and `vmm.tools_drive_envd`,
and each data directory's `tools/`, `decoded/` and `materialized/` (the first one's `scratch-bases/` too).

### The chain directory a VMM may write

[node/disks/chains.md](../node/disks/chains.md) names a VM's chain directory `vms/<backend id>/` and
[node/disks/roots.md](../node/disks/roots.md) gives a pooled VMM a `vms/<id>` in every root, which its ruleset grants. The node lays a
start's writers out before any process is taken, in `vms/<sandbox>.g<generation>/`, and links `vms/<backend id>` to it only once the
VM runs, so a VMM's ruleset granted a directory its VM's chain was never in. **Reading taken** (until a start takes its process before it lays out its disks): a VMM spawned for a start is
granted the chain directory of the start's writable drives; a pooled process, made for no VM, serves only a start that has none. The
driver gives each writer to the VMM's account at the claim and at every switch to a new writer, and shares the chain directory's
other files (the sealed deltas) with `account_group` to read.

### The base a restored drive stands on

A restore laid each held chain over `<checkpoint>/drive-<i>.img`, a link the checkpoint keeps of the store's file, which no VMM may
read. [node/disks/chains.md](../node/disks/chains.md) says a base that is a link of a store's file is found by (device, inode) among
the store's top-level files and reached by a symlink to the store's file, any other raw base hard-linked into the run directory.
**Reading taken**: as written, over the tools and decoded stores of the node's data directory; the scan is not cached.

### The name of a sealed delta when the checkpoint is staged

A capture writes into the staging directory `.<checkpoint>.tmp`; a sealed delta is `<hold>.d<i>.cow` with the hold named for the
checkpoint directory. **Reading taken**: the hold of a staging directory is its final name; the Firecracker driver named the delta for
the operation, which the node never found.

### The memory form of each capture

[node/memory/README.md](../node/memory/README.md#memory-forms-of-a-checkpoint) makes every capture but a startup build's
Layered, a booted guest's over the empty base, while the node asked every capture for an image, which Firecracker allows only at a
booted guest's first capture, so a second snapshot, a capture after a resume and a fork of a resumed guest all failed. **Reading
taken**: a booted guest's first capture is an image (the VMM writes the pages written since boot into a sparse file of the guest's
size: the same bytes as a layer over the empty base, at no copy); every later capture is a layer. A restore of an image stands a
memory writer on it (the image linked into the run's chain directory as `memory.base`, a writer of its size over it), and a guest
that runs on after a capture stands a new writer on what that capture held (its image, or the sealed layer laid out as the hold
keeps the chain). The node asks for a layer exactly where the run stands a writer. A node over Cloud Hypervisor, which writes full
images, stands none. The simulated backend now refuses an image where Firecracker does.

### The base command line a node file leaves out

[guest/boot-contract.md](../guest/boot-contract.md) gives a default base command line; the node used an empty one, so every guest
printed its boot on a serial console. **Reading taken**: the default is the page's line without the `root=` the driver renders
(`agentrun_root` names the root here).

### Disk queues on Cloud Hypervisor

[vmm/cloud-hypervisor.md](../vmm/cloud-hypervisor.md) gives a writable disk `disk_queues` (4) queues; the pinned VMM refuses
`vm.boot` of a disk with more queues than boot vCPUs ("Queue count (4) must not exceed boot vCPUs (1)"), so every guest of fewer
than 4 vCPUs failed to boot with an empty log. **Reading taken**: as on Firecracker, one queue per boot vCPU up to `disk_queues`.

### A create whose node failed it after its report

A create a node took (`creating`) leaves the scheduler's charge once the node's state report shows it; when the node then failed
the create for a host fault, the scheduler's requeue found no charge and the API answered `500 internal`. **Reading taken**: such a
create enters its tenant's queue again with the grant of its failed attempt (the next grant raises its generation), and is retried
or answered `capacity_unavailable` as any host fault is.

### An egress worker of a removed node

A worker's unit restarts always; once its node's system directory is gone the unit failed every 200 ms forever (`226/NAMESPACE`:
its bound paths are gone). **Reading taken**: the unit restarts on every exit but three it can never recover from: its executable
gone (`203`), its sandbox's paths gone (`226`), and a worker that finds its version's settings file gone (`78`, which it answers
before anything else).

### The vCPU cgroup proof's VM

[lifecycle/resize.md](../lifecycle/resize.md) defines the vCPU cgroup proof but no page says what the VM boots. **Reading taken**: at
control-process start, before the node serves, a VM of 2 vCPUs and 128 MiB in a resizable process whose `vcpus` child is capped at
one, booted on `vmm.firecracker.kernel` with no drive and `console=off panic=0` (its kernel stops at its missing root and its vCPU
threads stay); the proof passes when both `fc_vcpu` threads, and no other thread named for the VMM, are in the child. The memory
hotplug proofs stay unrun: a sandbox whose memory grows or shrinks is refused.

### `SetOnlineMemory` in the Linux agent

**Meanwhile**: the agent waits until the plugged memory is online (`System RAM (virtio_mem)` ranges of `/proc/iomem`) and answers;
it does not yet commit the ranges to its reclaim, raise `/dev/shm` or write `memory.max` of `user` again. `SetOnlineVcpus` is as
written.

## Found while running the sentry on the switcher

### Opens of `/proc/<pid>/fd/N`

[sentry/files-and-paths.md](../sentry/files-and-paths.md#opens) gives each kind of linked file its open. **Reading taken**: a
directory or a FIFO of a stored view path opens by that path (a walk continues from it); a regular file or a memfd opens again
through the sentry's own `/proc/self/fd/<real>` with the open's own flags, keeping the file's view mount (a write or truncate of a
mount that is read-only now `EROFS`); a socket answers `ENXIO` unless `O_PATH`; every other object is the same open file. A followed
`stat` of such a link answers its object's. A link of a tree file shows its path in the tree, `self` and `thread-self` named by the
opener's IDs; a memfd's shows the guest's `/memfd:<name> (deleted)`.

### A tenant's memory counts and the last lines of `status`

**Reading taken**: `VmRSS`, `RssAnon`, `RssFile`, `RssShmem`, `VmSwap` and `VmPTE`, the resident field of `stat` and the two counts
of `statm` come from one `STAT` of the address space at each read; the peaks rise to the highest a read saw. The six lines that end
`status` are read from the guest's `/proc/self/task/<tid>/status` of the sentry thread (through `/proc/self`, which a confined
sentry's rules name); the switches count past the base the sentry thread took with its tenant thread, kept beside its CPU clock
base, so taking the base costs no read of its own.

### `smaps`

**Reading taken**: each mapping's `maps` line, then the kernel's fields with every mapped page counted resident, private and dirty
(`Anonymous` for a private mapping of no file), `THPeligible` 0 and `VmFlags` from the mapping's rights and marks (`rd wr ex sh mr mw
me ms gd lo dc ac dd`); `smaps_rollup` sums them under one line from the first mapping's start to the last one's end. A `maps` head
ends in a space, and a name starts at column 73.

### The guest's sysfs trees and the cgroup2 line

**Reading taken**: `/sys/devices/system/cpu` and `node` and `/sys/fs/cgroup` read the guest through the descriptors the start opened
before the confinement (their confined copies when confined); the host keeps its own copies of them. A mount "with no source" is a
tree mount of the first view, which now records an empty source (`mounts` shows its type): binds and copies of it keep the empty
source, and a `sysfs` a process mounts records its own. The cgroup2 line shows where the host reads the sentry's cgroup root.

### inotify mirrors

**Reading taken**: a mirror is named by the node's path with `self` and `thread-self` named by the caller's IDs, below
`/scratch/i` of the confined sentry; an unconfined sentry answers `ENOENT`. The watch's `IN_DONT_FOLLOW` is the sentry's own lookup's:
the guest's watch through `/proc/self/fd/<n>` follows that link to the descriptor's object alone, so a watch of a link watches the
link. The instance's live watches are read from its `fdinfo` in the guest at its next mirror watch, and the records of the ones the
guest ended (an `IN_ONESHOT` watch after its event) go then, with the mirrors no live watch sees.

### The fast path the Linux platform serves

**Reading taken**: the Linux space now serves results that land at the enter (four slots and 2,048 bytes of page 1, flushed before any
other memory, I/O, fork or map request, a fault answering `EFAULT` once), the published answers of `getpid`, `gettid` and
`sched_yield`, and carried calls: `read` and `pread64` of a regular file, memfd, pipe or FIFO; `write` and `pwrite64` of a regular file
or memfd with no `RLIMIT_FSIZE`, or of a pipe or FIFO that is non-blocking or takes at most 4,096 bytes; `lseek` of a regular file,
memfd or directory. Since: argument copies by the call table, the FPU part of a frame, the blocking socket write with its least
count, and the futex answer with the space's waiter table. Not yet: the file answers and sinks (the pages of numbers) and the other
carried calls of the table.

### A script with no newline

**Reading taken**: a `#!` line of a file shorter than 256 bytes ends at the file's end, as the guest kernel's zero-padded buffer
ends it; a longer file whose first 256 bytes end no name answers `ENOEXEC`.

### The parent of a process of the sentry's process 1

**Reading taken**: `status` and `stat` show the parent as `getppid` answers it: 0 for the sentry's process 1, which no process sees.

### The blocking opens of a FIFO

**Reading taken**: a blocking write-only open whose real open answers `ENXIO`, of a FIFO, tries again every 20 ms; a blocking
read-only open waits for a write open of the same FIFO through the sentry since it began, or for input or a hang-up on its descriptor,
polling every 20 ms. A writer that is already open when the reader begins, with nothing written, keeps the reader waiting until it
writes or another writer opens: a known difference.

### A new terminal's termios

[sentry/io-and-pseudo-files.md](../sentry/io-and-pseudo-files.md#terminals) gives a new terminal the older gVisor defaults (`ICRNL`,
`HUPCL`, no `ECHOKE`, no `VSTART`, `VSTOP`, `VREPRINT` or `VDISCARD`), and says they differ from a Linux pty slave's; gVisor's tests at
the pin expect the Linux pty's, so the case passes natively and fails in the sentry. **Reading taken**: a new terminal has the Linux
pty's termios: `c_iflag` `ICRNL | IXON` (0x500), `c_cflag` `B38400 | CS8 | CREAD` (0xbf), `c_lflag` with `ECHOKE` (0x8a3b), and the
control characters `VSTART` ^Q, `VSTOP` ^S, `VREPRINT` ^R and `VDISCARD` ^O. Flow control, `VREPRINT` and `VDISCARD` stay unserved:
the flags and characters are stored and the bytes are data.

### `RESOLVE_NO_XDEV` through a magic link

The pages refuse every magic link under `RESOLVE_NO_XDEV`; Linux refuses one only where its object lies on another mount than the
walk's. **Reading taken**: a link to a file of the same pseudo tree (`/proc/self/fd/N` naming `/proc/self/status`) is no crossing; a
link whose object has a view path crosses where another mount holds that path; any other object (a pipe, a socket, an anonymous file)
crosses.

### The options of a tenant `tmpfs` in `mounts` and `mountinfo`

The pages show a mount's flags and no filesystem options. **Reading taken**: a tenant `tmpfs` shows the options it was mounted with
(`mode=`, `size=` and the rest it took), its owner only where it is not root, in the reader's user namespace, as Linux does.

### A zombie's `status` and `exe`

**Reading taken**: a zombie's `Threads:` counts its leader (1), its `exe` link is gone (`ENOENT`), and `SigIgn` and `SigCgt` show the
process's actions (ignored, caught) rather than zero. A named shared anonymous mapping shows `[anon_shmem:<name>]` in `maps`.

### A confined sentry's own process ID

A confined sentry runs as the child of its own PID namespace, so the process ID read before confining it is not the one `O_ASYNC`
owners must name (`F_SETOWN_EX` refused `ESRCH`, and no `SIGIO` reached the watcher). **Reading taken**: the host reads the process ID
again after confinement.

### The credentials of a stream part that carried no identity

[sentry/network-and-ipc.md](../sentry/network-and-ipc.md#sender-identity) kept the sender of a read that exactly filled its
buffers for the next read, but the guest cannot tell whether the part had a rest: the next part, written while the reader had no
`SO_PASSCRED`, came with no identity, and a part with named credentials sent before the reader asked for them shows PID 0 for its
rest too. **Reading taken**: a send with a token to a paired end records the part's length there, in the stream's order; a read that
takes a token takes that length, and the rest of the part keeps its sender for exactly its bytes; past them, a part the guest shows
with PID 0 is nobody's and any other the peer's. A bound socket's listener is keyed by its socket file, looked up through the held
directory (the walk follows no magic link), so connections made through a path pair their halves as a socket pair does, and an
accepted connection keeps its listener's name in `/proc/net/unix`.

### Writes of `ip_local_port_range`

gVisor's stress and port-exhaustion cases narrow `/proc/sys/net/ipv4/ip_local_port_range`. The `/proc/sys` rules make `net/*` the
guest's, read-only to a tenant (an open for writing `EACCES`). **Reading taken**: it stays read-only: the guest's network
namespace is the agent's and the guest's services' too, and a tenant changes none of its settings. The 37 cases are listed
known failures with that reason.

### Change sources

[sentry/architecture.md](../sentry/architecture.md#change-notification) names change sources and their watches; nothing had built
them. **Reading taken**: the host name, the domain name and every other sysctl are three sources of the sentry, a view's mounts a
fourth of each view (raised by each change of its table). A `/proc/sys` file, `mounts` and `mountinfo` keep a watch from their
open; `poll` answers a change once (`POLLIN | POLLPRI | POLLERR | POLLRDNORM`) and else the file's own events, and an `epoll`
watches the watch's eventfd and answers the change once, `EPOLLERR` always among it. An `epoll` interest asking the file's own
readable events gets them only with a change.

### `mountinfo` roots and parents

**Reading taken**: a bind shows its root as the bound directory's path below its filesystem's root (a bind of a bind adds its
own path); the root of a namespace shows parent 1, an ID no mount has (mount IDs are even, the cgroup2 lines odd above 1), as a
namespace root over a hidden mount shows it, so a program that looks for the kernel's first root filesystem does not find it.

### Detached trees as targets

[sentry/files-and-paths.md](../sentry/files-and-paths.md#the-descriptor-mount-api) refused a move into a detached tree; Linux
6.18 takes a detached tree onto a place of another one. **Reading taken**: a detached tree a descriptor holds moves onto a place
of another detached tree of the same view (`ELOOP` into itself); an attached mount still does not. A descriptor whose mount a
detaching unmount took out answers `EINVAL` as a place. `open_tree` of a regular file holds that file (an `O_PATH` open of it),
and `/proc/self/fd/N` of a regular file names its view place for the mount calls.

### Fresh `proc` and `sysfs` in a child user namespace

The reveal rule of the mount rules was not built. **Reading taken**: in a view a child user namespace owns, a fresh `proc` or
`sysfs` (by `mount` or `fsmount`) needs a mount of the tree's root that shows it whole: its locked read-only flag (or a
read-only superblock) needs a read-only new mount, and no locked mount below it may cover anything but the empty `/proc/fs`; the
new mount keeps that mount's locked read-only flag. Else `EPERM`.

### The dump flag of a script and the memory's user namespace

**Reading taken**: only the program that runs and its ELF interpreter decide the dump flag; an execute-only script whose
interpreter the caller may read stays dumpable. An image that some file of the exec makes undumpable belongs to the nearest user
namespace (from the caller's) that maps that file's owner and group; an attach or a peek of an undumpable image needs
`CAP_SYS_PTRACE` over that namespace. A fork keeps the dump flag and the namespace. An exec whose filesystem context a live thread
of another process shares is unsafe, as the kernel's `LSM_UNSAFE_SHARE`.

### `fs.nr_open`

**Reading taken**: a written `fs.nr_open` bounds `RLIMIT_NOFILE` at `setrlimit`; a descriptor table takes numbers up to the soft
limit, bounded only by the most `fs.nr_open` may become (2,147,483,584).

### Argument copies

**Reading taken**: the Linux platform writes the call table's descriptors at each thread's first enter and answers a handler's
lookup from the copies of the thread's last system call exit of the same space; a fault, a signal, a kick, another enter, a
drop (traced exit, slow signal delivery, exec) and a thread's reuse end them.

### The FPU part of a frame and the blocking socket write

**Reading taken**: the Linux platform leaves a frame's FPU save, restore or init in page 0 for the next enter of the same space,
never beside an armed call and at most one; a settle or a thread's reuse takes it back, and an enter consumes it. A `write` of one
non-empty range to a blocking socket whose bytes the sentry need not see (no credential token, no netlink rewrite, no message one
request would cut, no ICMP or IPv4 UDP datagram past 65,535 bytes) is carried as `sendto` with `MSG_DONTWAIT | MSG_NOSIGNAL`, its
least count its length; a short count or any error comes back and the sentry writes the rest, waiting with the socket's send
timeout. The futex answer publishes once the space's waiter table is mapped and declared at its first futex call; the waiters of private
words of the space count in it. The file answers and sinks (the pages of numbers) are built since; see
[The pages of numbers in the sentry](#the-pages-of-numbers-in-the-sentry).

### Socket timeouts of `read` and `write`

**Reading taken**: a blocking `read` or `write` of a socket served by the sentry waits until the socket's `SO_RCVTIMEO` or
`SO_SNDTIMEO` (`EAGAIN`), as `recvfrom` and `sendto` do; a close of the descriptor by another thread changes nothing.

### Scoped `..` races

**Reading taken**: under `RESOLVE_BENEATH` or `RESOLVE_IN_ROOT`, every `..` (at the floor too) answers `EAGAIN` when a rename
anywhere, or a change of the caller's view's mounts, came since the call's start, as the kernel checks its rename and mount
sequences.

### A thread's end and its children

**Reading taken**: the end of a thread of a process that lives on passes the children it created to another live thread and
sends each its parent-death signal, as the kernel does at the end of the creating thread. A finite `RLIMIT_CPU` set by
`setrlimit` or `prlimit64` puts the process on the CPU tick.

### The tracer of a process's first thread

**Reading taken**: where the first thread of a process is traced by a thread of another process than the parent, its end is held
for that tracer: the parent's wait finds the zombie and waits on, and hears of it once the tracer's wait reaped the end or the
tracer ended. A non-leader's `exec` gives `VFORK_DONE` after the wait of a `vfork` parent, where the tracer asked it; `SYSEMU`
as it was when the call stopped decides the skip; a `PTRACE_KILL` ends a signal-delivery stop with its signal dropped; a detach
with a signal delivers it.

### The leader's `PIDFD_THREAD` pidfd

**Reading taken**: as the pages say, it polls the process's pipe, so it reads at the process's end whatever the first thread's
own end; a thread whose `exec` takes the process's ID makes its own `PIDFD_THREAD` pidfds read and hang up. A process whose first
thread ended while others run shows the state `Z` in its `stat` and `status`.

### mqueue mounts

**Reading taken**: an mqueue mount lists the queues of the reader's IPC namespace (the mounter's in Linux), each a file of the
queue's owner and mode, size 80; an open of one is the queue's file (the access check of `mq_open`), a read gives its status
line, and an unlink unlinks the queue. Its root is `01777`. A queue's file polls its eventfd, with `POLLRDNORM` and `POLLWRNORM`
beside a ready `POLLIN` and `POLLOUT`. `CAP_DAC_READ_SEARCH` grants an open of a queue for reading.

### The cost of a recursive bind's copies

**Open**: a copy of a real directory mount takes a guest mount of its own (one broker copy each), so a recursive bind costs one host
mount per mount below its source. gVisor's `MountTest.MaxRecursiveBind` doubles a tree 16 times (65,536 copies): Linux takes 0.35 s
under TCG, the sentry more than 200 s, nearly all of it in the copies. Should a copy of a mount whose flags equal its source's share
the source's guest mount (as an `ENODEV` copy shares the root), taking its own only when a remount changes its flags?

### Delivery of a `SIGKILL` to a stopped process

**Reading taken**: a `SIGKILL` waits in the queue before job control sets the process running and wakes its threads; a woken stopped
thread found no `SIGKILL` yet and returned to the application (gVisor's `PidfdTest.WaitMultipleStates` saw `CLD_EXITED`). In Linux
both happen under the signal lock.

## Found while building exports, toolkit mounts and live mounts in a guest

### The export server's reader of an image

[architecture/crates.md](../architecture/crates.md#the-crate-table) names `ErofsImage` in `agentrun-layer-codec` and gives the egress
worker layer-codec, while the reader lives in `agentrun-image-builder`, which a process crate does not link. **Reading taken**: the
egress worker carries its own reader of the plain layout a toolkit image has (4,096-byte blocks, flat plain or flat inline data, no
compression, chunks or devices), with positioned reads of the image's descriptor; a node ID is the inode number a handle carries. The
worker keeps an image while a table names it, forgets it when no table does, and trusts the control process's check of its digest.

### Listing positions and the parent of an image's root

[node/toolkits-and-exports.md](../node/toolkits-and-exports.md#export-server) gives an image's entry "the cookie of the position, in the
directory's data, of the entry after it". **Reading taken**: an entry's position is the byte offset of its 12-byte record in the
directory's data (its block's start plus 12 for each record before it); the last entry's cookie is the directory's size, and a `.`
the directory omits is listed at its size with the cookie size + 1. The `..` of an image's root is its tree's root (file ID 1). A
`READ` lets the owner read whatever its mode, root read anything and execute what anyone may; `ACCESS` never grants a write.

### What the node tells a guest of its servers

The agent's NFS requests name the server's address, and no engine path knew the guest's gateway. **Reading taken**: the network plane
answers the node's gateway (the second address of the guest subnet, one for every slot) and each guest target carries it. A live mount
is the server's `/`; its remount generation crosses the wire as the tenancy in the high 32 bits over the execution generation, each held
to its half. A writable toolkit mount's upper is under `/run/agentrun-storage/root/toolkit-uppers/<toolkit>` where the root's disk is
mounted there, else under `/var/lib/agentrun/toolkit-uppers/<toolkit>` on the root itself (a whole disk).

### An export call's commit and its retry

**Reading taken**: an export holds its image first, then commits the row (kill point `X1` after it), then adds the entry to the
worker's table (an `ExportAdd` that waits for its `ExportAdded`, each image handed over first), then has the guest mount the tree and
look the name up. The call writes no journal: the same toolkit and name again answers the exports as they are after bringing the table
and the guest to the row again, so a retry finishes a call a crash or a worker cut. A restart restates each open admission with its
row's table, an export recorded after the admission opened included; a reconnect of a worker's feed restates the plane's, which the
call extended. A take of warm stock holds the images before any stock moves, opens a fresh admission with the table (stock's own
admission carries none) and has the guest mount the toolkits after its live mounts. **Meanwhile**: a restore on another node does not
carry toolkit mounts or exports (its specification's are not admitted). *(Since: a restore of a specification (an archived resume, a move's
target) takes its toolkit mounts, export path and exports at their indexes; a restore of a published snapshot through
`NodeRestoreSnapshot*` still carries none, since those starts name no toolkit field on the wire.)* *(Since, reading taken: no wire
field carries them, since the page has a create from a checkpoint take the checkpoint's toolkits and the API server holds none of
them: the node's checkpoint record keeps the captured run's toolkit mounts, export path and exports, the publication writes them as
the root's `toolkits`, and a restore that fetches the publication keeps them in the fetched closure's record. A create from a
checkpoint whose start names none takes the checkpoint's, holds each image and serves the same indexes; a start that names its own
(a restore of a specification) keeps them.)*

### An overlay over an NFS lower on the test host

The Ubuntu 7.0 kernel of the build VM refuses an overlay's copy-up from an NFS lower (`EOPNOTSUPP`), so on that host a write to a file
of a writable toolkit mount fails while a new file succeeds. The pinned guest kernel copies up from the export server's tree: in a
Firecracker guest a writable toolkit mount took a changed file and a new one, the tree's file unchanged. **Meanwhile**: a toolkit's
upper on a host kernel is not a supported layout; nothing runs a toolkit mount outside a guest.

## Found while building the live mount provider

### The crate of the mount server

[architecture/crates.md](../architecture/crates.md#the-crate-table) names no crate for the verification provider's daemon, whose
writable NFSv3 server and S3 client are a data path that `agentrun-mounts` (no SQL, no VM, no store client) should not own.
**Reading taken**: `agentrun-mount-server` (`crates/runtime/mount-server`) holds the daemon, its control protocol and manifests, the
NFSv3 and MOUNT programs over a session's volume, the S3 side (through `agentrun-origin`) and the node's blocking client;
`agentrun-daemon` composes the provider (`ServerProviders`, one client and so one daemon for every configured provider) and runs the
daemon as `agentrund mount-server`. Its fake S3 store and NFS client are behind the `test-support` feature.

### A live mount's store, credential and namespace

The pages give a provider `endpoint`, `region`, `product` and `cache_max_bytes`, and a mount a `volume` and `subpath`, but not how they
map onto a store or what the credential file holds. **Reading taken**: the volume is the bucket, the subpath a prefix in it
(`<subpath>/`); `product = "aws"` addresses the bucket by virtual host, any other by path; an absent region signs `us-east-1`. The
credential file is `key=value` (or `key: value`) lines naming `access_key_id` and `secret_access_key` (an `aws_` prefix taken too); a
mount with no credential is refused at its start. A server lists its prefix once at its start and every 30 s after, taking in what
other writers changed (a key that appeared or went, a file of another size or time, its cached bytes dropped) and never touching what
it owes the store; a directory is a marker object (`dir/`) or implied by the keys under it, and an implied one that loses its last entry
is given a marker so it stays. The store keeps no mode or owner: a file is 0666 and a directory 0777, owned by root, until a `SETATTR`
changes them for the server's life; links, symlinks and devices are refused (`NFS3ERR_NOTSUPP`), and a rename uploads each file under
its new key and deletes the old one, since the store has no rename.

### When a live mount's writes reach the store

"A write reaches the server before the guest is answered" and "each uploads what it holds and stops" leave open when a write reaches the
store while the server runs. **Reading taken**: a `WRITE` answers `FILE_SYNC` once the bytes are in the session's cache (a whole-file
cache under the daemon's directory, never synced: the verification provider promises nothing past its process); a file is uploaded
once quiet for 2 s, at once past the cache bound, and every owed file, delete and marker at the stop, which answers only once the store
has them all. A stop whose upload fails keeps the server unserving with its volume and credential in memory, so the plane's next release
sends it again; a daemon that dies leaves the cache's journal, which the session's next start (the reconciliation's reacquire, or a
resume's acquire, both of which carry the credential) adopts and uploads. Clean files leave the cache least recently used first past
`cache_max_bytes`; an owed file, and the file a read is serving, never does.

### The guest's unmounts around a capture

[node/mounts.md](../node/mounts.md#pause-and-resume) has the agent unmount each live mount strictly before egress closes under
`detach_on_pause`, and the scratch disks' table names the captures that drop the disks, but no engine path sent either. **Reading
taken**: before a pause's admission closes, the guest unmounts (`unmount_nfs`) each live mount under `detach_on_pause` and, where the
capture may leave this memory or this node (an archived pause, a move, a pause of the disks alone), each scratch disk (`unmount_block`,
in name order); a snapshot (any snapshot may be a fork's source) unmounts both, keeps the live mounts' servers, and has the guest mount
both again after the capture. A busy mount refuses the capture as `not_capturable` (`live_fs_busy`, with the holders the guest named)
with the guest running on, after mounting again what was unmounted; a capture that fails after the unmounts sets the live mounts up
again (their servers acquired again where the capture released them), reopens the admission with their forwards and has the guest
mount them and the parked disks again, under keys of the operation so a later attempt is not answered from an earlier one.
**Meanwhile**: a restore of a capture that dropped the disks lays out their checkpointed drives as before and sends no `mount_block`, so
its guest keeps the parked paths until the disks are mounted again; the devices a capture's unmount named are held in memory alone.
*(Since, reading taken: the seal of a capture that drops the disks (a pause that archives, moves or takes the disks alone, and every
snapshot, since any may be a fork's source) holds no chain of a scratch drive and links the drive's shared base into the checkpoint
as its image, so every restore of it lays a fresh writer over the base: the guest finds an empty disk with the declared root again.
A restore of the run's own checkpoint (a resume, a cold boot of the disks alone) has the guest mount each scratch disk from the
restored VM's drive with its fresh root before the live mounts, computed from the declarations and the restored layout, not from
memory; a disk the capture kept the agent answers as mounted.)* *(Since, reading taken: the eligibility table's "a checkpoint
whose device mounts differ fails the compatibility check" and the scratch disks' "after a capture that drops the disk, the guest finds
an empty disk with the declared root again" together say how a disk follows its sandbox: on the checkpoint's drive, fresh over the
base the seal linked into it, not as a mount the start adds. So a restore's scratch disks are carried by its source, as a template's
mounts are by its version: those its start names (an archived resume or a move's target names its record's), else those its
checkpoint's capture dropped, which the checkpoint record now names (a fork's child, a create from the checkpoint). They must be
exactly the checkpoint's scratch drives, in name order and of their sizes, or the restore is refused as `unsupported` before any side
effect; a request may not add another. The node builds no base, delta or ledger row for a carried disk (the drive carries it), keeps it
among the sandbox's mounts (and in the row's mounts section, which a restarted process reads back) so the run's captures drop it,
and has the guest mount each from the restored drive after readiness, before the live mounts. An archive's commit now releases the
ended sandbox's mounts, as an ended run does. A recovery that seals a capture again reads whether it drops the disks from its journal
(a pause's archive, move or disks-alone request; every snapshot drops them). **Still open**: a publication's root carries no scratch
disk, so a fork's child or a create from a published snapshot on another node, which names none, restores the drive and leaves the
path parked on its read-only `tmpfs`; should the root carry the dropped declarations as it carries the toolkits?)*

### Live filesystems in a boot and at a capture

**Reading taken**: a boot joins each live filesystem's virtio-fs device to its specification after the template's, and the readiness
barrier has the agent mount each by its tag (`mount_filesystems`, `coldplug`, waiting up to 10 s for the device) before the scratch
disks; any other start still refuses one before any side effect. **Meanwhile**: the checkpoint of a VM with live filesystems (detach each
device, wait until the guest reports it absent, reattach after) is in `agentrun-mounts` but no engine path drives it, so a sandbox with
a live filesystem is not captured (`not_capturable`, `live_fs_checkpoint`). *(Since, reading taken: a capture drives it after the live
mounts' unmounts and before the scratch disks': the guest unmounts each filesystem strictly (`unmount_filesystems`), the driver
detaches its device, whose detach returns once the VMM no longer lists it (which it drops once the guest gave it up), so the guest
reports nothing more; a run that goes on (a snapshot, a refusal, a failed pause) has each device attached again, its socket lent
from the exporter's path, and the guest mount it again (`mount_filesystems`, `restore_reconcile`). A restore of the run's own
checkpoint attaches each device to the restored VM, which holds none, and has the guest mount it. `live_fs_checkpoint` now refuses
only a DAX window or a backend without hotplug and vhost-user (Firecracker). A detach whose rollback fails is `indeterminate`: the
capture fails with that disposition and quarantines the sandbox with its VM held, as a capture in doubt does; the rollback lends each
socket from the exporter's path as an attach does (it lent none before, so a rollback of a detached device always failed). **Still
open**: whether the exporter's daemon outlives a paused VM's disconnect is the exporter's.)*

## Found while running migrations and the VMM process pool on Firecracker

### A jailed VMM and a memory device's node

A restore whose memory is a started memory device names `/dev/ublkbN`, which the jailed VMM cannot open: its account holds no
access to the host's device. **Reading taken**: the driver makes a block-device node of the same device number in the run directory
(user 0, mode 0440, shared with the VMM's group, as every device node of the jail) and loads from it. The VMM asks a block device its
size (`BLKGETSIZE64`), which Landlock (ABI 5 and later) refuses on a device beneath no rule that grants `ioctl_dev`; since a pooled
VMM's ruleset is fixed before any restore names its device, the run directory's rule grants `ioctl_dev` (the VMM makes no device
node anywhere, so the only devices there are the node's). **Still open**: the start-up proof of the memory device runs its VMMs
unjailed, so it proves the binary and the kernel, not the jail; whether it should run under the jail of a VMM account.

### How often a node reads its range members

The cell hands each member entry 120 s and the provider admits no caller whose entry passed; a node that read its members each
minute admitted a new peer (a move's target) only up to a minute after it joined, and a wall clock that stepped forward (a host that
slept) expired every entry at once. **Reading taken**: a node reads its members every 2 s, writes them when an endpoint or incarnation
changes, and writes the same members again once the wall clock comes within 60 s of the earliest written expiry. A hold sent again
(a commit the API server did not answer in time, sent again every second) imports the closure again under a fresh attempt; the
import links every object the node already holds (its hydration store, its publication store, and the objects it installed from
earlier imports) and fetches only the rest, so a repeated hold costs a lookup per object, not the closure. A provider that
answers a caller `busy` because it is no member logs the caller, since the answer carries no reason on the wire.

### When a start takes its VMM process

A pooled VMM process is spawned with the jail of its shape (its NICs' TAP queues and whether its memory is resizable), so a start
must know its TAPs before it takes a process. **Reading taken**: a start lends its network first, takes a process of its shape from
the driver (`take_process`, which spawns one where no pooled process fits; a driver without a pool answers none), lays its run out
into that process's directory with `vms/<sandbox>.g<generation>` as a link to it, and hands the process to `start`; a start that fails
before the driver claims the process gives it back (`give_back_process`), which ends it. A release removes the link and the directory.
Cloud Hypervisor keeps its own pool, which its `start` takes from after the layout, since it hands its VMM the layout's
files by path and gives the chain to the process it takes; the simulated backend has no process to take. Both answer none.

### Committing plugged memory to reclaim

`SetOnlineMemory` waits for the plugged memory, then writes the workload's `memory.max` (and `memory.high` under the sentry) again
from the new `MemTotal`, rebases the memory guard, and raises `/dev/shm` (never lowers it) where the command line did not size it.
The plugged ranges are committed to reclaim only where a DAMON context runs (`kdamonds/0` `on`): the guest's ranges of `System RAM`,
those within 1 GiB joined, written as the context's target regions and committed. The agent's start runs that context where the
command line names `agentrun_reclaim_min_age_ms` (see the reclaim pacer below), so a guest whose memory grows commits its ranges.

## Found while building the pages of numbers

### The pages of numbers in the sentry

The kernel side (the slot read around a counted take of the file, the file answers of `read`, `pread64`, `lseek` and `fstat`,
sinks, the answer counts, and the four self-test groups of the `page` program) was already in the switcher patch at revision 30,
and its groups passed on the default and the KASAN kernels; the sentry's slots are written to that interface, so no revision
was added. **Readings taken** on the sentry side:

- The interface `Numbers` carries the mapping of a later page (`more(fd)`) and the space's end (`ended()`), in place of
  `Space::more_numbers` and of the table's weak reference of the space: a table holds the pages it took, so a clear is a plain
  store with no upgrade of a shared count, and it learns the space's end from the pages themselves.
- An open names a number with no look at the address map (the pages' rule), which would let a thread of a process whose `vfork`
  child still runs name a slot that the child's own table gives another meaning. A clone that shares the map but not the table
  clears the parent's slots and records the shared map in the parent's table; while another holder keeps that map, an open
  names nothing. A call's ask reads the map's count as the pages say.
- The ask runs at every served `read`, `pread64`, `lseek` and `fstat` of a regular real file (after the call's own checks; for
  `fstat`, after its answer was written), whether or not the call is carried: `fstat` is not carried by the sentry.
- A memfd counts as a regular file: the guest's file is regular, on tmpfs.
- The sink's `write` is published with the same answer kind as the four file calls (kind 10).
- `Space::answered()` reads the page's answered count; no statistic consumes it yet.

## Found while building the sentry's dump tool

### The dump's lock list and the sentry's own locks

The dump lists a thread under a lock where its chain holds the standard library's contended lock, keyed by the `futex` word the
thread waits on ([sentry/confinement.md](../sentry/confinement.md#dumps), step 5). The sentry's own locks are `parking_lot`'s (the
workspace's code rules forbid `std::sync::Mutex`), whose waits park on a word of the waiting thread, not of the lock: such a wait
shows its frames but joins no lock line. **Reading taken**: the list follows the page (the standard library's lock only); naming a
`parking_lot` lock would need its address, which the frames do not carry. **Still open**: whether the sentry's hot locks should be
listed by another key (for example, the first frame past `parking_lot`'s slow path).

### Smaller readings of the dump and the panic record

- The `locks waited for` header is printed even when no thread waits; a frame outside the image is its bare address (`0x...`); a
  thread whose `stat` no longer reads (it ended while the dump read) is passed over; a build ID that is absent prints empty.
- CIEs of the augmentations `zR`, `zPLR` and `zPR` (with `S`) are read: the toolchain's unwinding build gives every function with a
  landing pad a personality and an LSDA, so a reader of `zR` alone would miss most of the sentry.
- The panic record's frames walk by `.eh_frame` from the hook's own registers over a copy of at most 64 KiB of the thread's stack
  (the C library's bounds of a thread other than the first), at most 40 frames, and fall back to the scanned return addresses
  where the walk finds fewer than 3; a frame past the image's code ends the list.
- The image's base, of the `start` record's `base`, a `fault`'s `offset` and the panic record's frames, is the image's first
  mapping (file offset 0), as the dump's header names it, rather than the start of the text; the `start` record carries the build
  ID read from the sentry's own note segment.
- The fault handler's `fault frames` record is not written yet: it runs on the alternate stack in a signal handler, where the C
  library's stack-bounds call (which allocates and may lock) is not safe; the bounds would have to be recorded at each thread's
  start.

## Found while building the startup checkpoint build on the node

### What a startup build's disposition carries

`templates:prepare-startup` answers `202` and the worker reads the build's outcome from `operations/{id}/disposition`, which has no
field of its own for a startup build. **Reading taken**: the node answers the sealed checkpoint as `fork_source_sealed` (the capture
is a fork source with no children): the build sandbox, its execution, `continuation: continued`, and the staged artifact's descriptor;
the worker's reading of a seal takes `fork_source_sealed` or `pause_sealed` alike. The capture and the build sandbox's end journal
operations derived from the build's, so a node that restarts has no disposition for the build, as the page says. The node keeps at
most 4 builds at once (a fifth is refused `capacity_unavailable`, retryable), and answers an ended build from memory for an hour.

### The parts of a startup build the node does not run yet

- **Images as pmem.** A registered template's pull builds its VM with the images as read-only drives; the build boots it the same
  way. Mapping the decoded images (or the devices that serve them) as pmem for the build, the hydration fill before a build over a
  VMM that maps no served device, `build_fill_stall_secs`, and the refusal of `hydrate: false` there are not written. `hydrate` is
  accepted and changes nothing yet.
- **The backend's shed.** Where `template.startup_reclaim.steps` names steps, the page has the backend shed the guest's free pages
  after the agent's steps (Firecracker's free page hinting run, Cloud Hypervisor's wait for its anonymous memory to hold). The driver
  has no such call; the build runs the agent's steps and the stop only.
- **The recorder.** The build captures its memory as an Image the VMM writes; the node does not encode it into a chain or serve it
  as a memory device at build time (the publication encodes it later), so the condition of the record step does not hold and no
  recorder runs: the chain has no recorded order.
- **The role `build`.** Rows carry no role. A build sandbox's lifecycle is a kill at the build's budget plus 300 s, which bounds a
  sandbox a restart forgot; the inventory does not end build sandboxes before the node serves.
- **The request's class and memory compression.** The node does not check that it is of the class the request names (the API server
  picked it by class); the publication encodes the memory with the node's `snapshot.memory_object_compression`.

### The cell's side of startup checkpoints

- **Which node builds.** The request's `class` is a sandbox class (the build's workload class), not a node class: the build's node
  class is the class of the node the API server picks, and the artifact the build seals states it (the request to the node names
  no class). **Reading taken**: the API server picks from its node table, which knows each node's restore format, CPU templates and
  sold memory but not its free memory, its holdings of the template's bytes, its runtime or the origins it reads. It takes the node
  that sells the most memory among those with room for the build's memory; "nearest the template's bytes, then most free memory"
  waits for the table to carry the placement view's facts. A version that holds 8 classes builds only on a node of one of them,
  else `invalid_request`; no node with a class or no room is `capacity_unavailable`.
- **The build's start.** The build boots the version under its owner with the cell's default network, lifecycle and the create
  ceiling as its budget; the firmware's one shape a runtime may name is not checked. The operation records no sandbox (the build
  sandbox is not a tenant's sandbox) and completes at `artifact_ready`.
- **A startup restore's version.** The latest version is read first, from the catalog; only when it has no ready checkpoint does
  the API server list the versions the caller may read (at most 64 pages of 100) for the highest one that has. A missing checkpoint
  under the create's guest network shape is `snapshot_not_ready`; no node of the table of any ready class is
  `snapshot_not_restorable`. The class count is of the table's nodes, not of live placeable ones of the policy's virtualization
  kind, and placement then takes a node of the class (CPU template and restore format family).

### The cell's side of toolkits and exports

- **The build's node.** Nodes state no capability for toolkit builds (a node builds where it keeps an artifact root and runs from
  an absolute path). **Reading taken**: the API server sends the build to the node of its table that sells the most memory; a node
  that cannot build answers `unsupported` and the operation fails at the worker's grace. The plan names the node, so a replay sends
  the build to the node the first request picked, if it is still admitted.
- **The key and the replay.** The request's identity holds no source key (`access_key_id`, `secret_access_key`,
  `session_token`) and no query or fragment of the URL or the endpoint; the key goes only into the build sent to the node. The
  worker cannot send the build again (no record keeps the key), so a send that fails is answered to the caller, whose retry under
  the same key sends it again; the node answers the build its operation started. The build's deadline is the operation's
  acceptance plus 300 s, so a replay names the same one.
- **Defaults.** `extract` is `true` where the request does not name it (an archive is unpacked; a `file` ignores it); `owner` is
  `0:0`; the host check compares the URL's (and the endpoint's) host, without user or port, to the allow list, case aside. A host
  not on the list is `invalid_request`.
- **A create's checks.** The path check covers the toolkit mounts, the export path and the live mounts; the version's mount
  slots are checked by the node only. A create from a snapshot that names toolkit mounts or an export path is
  `unsupported_combination`; a startup restore takes them (the checkpoint carries none). A take of warm stock carries them.
- **Exports.** The API server resolves the toolkit (ready, the caller's) and relays the export to the owner; the key is checked
  as a digest only: the node answers the same toolkit and name with the exports as they are, so a replay needs no journal.

## Found while building the guest agent's hooks, reclaim, supervision and diagnostics

### Where hooks and supervision live

**Reading taken**: [crates.md](../architecture/crates.md) names `Hook` and `Supervisor` in `agentrun-agent-core`, so both run in
the core and the macOS agent has them too. A platform gives the hook's process the sandbox environment and says when the checks of
supervision are held (the Linux agent: while its freezer holds the guest). The node hands the hooks over (`SetHooks`) on a boot
before the application and on a cold boot from its boot record; a start whose hooks do not parse fails registration.

### A hook's key within a restore

**Reading taken**: the core remembers a `run_hook` answer under its key like every remembered request, and a new restore (a seed
that writes a machine ID) forgets the answered `run_hook` keys. A hello retried within the same restore keeps them, so a retry
takes the answer, while the same key after a restore runs the hook again
([guest/linux-agent.md](../guest/linux-agent.md#hooks)).

### Readings of `ReclaimGuest`

- `drop_caches` writes `3`; `compact_memory` writes `1`; each step that blocks runs on a thread of its own and answers `timed_out`
  past its budget.
- `fstrim` sweeps the writable, trimmable `/dev` filesystems once per device, excluding scratch drives, as one line of bytes from a
  cursor, in ranges of 128 MiB (the VMM's discard cap). Outside a named round the least extent is 1 MiB.
- `stop_reclaim` turns off DAMON context 0 where one exists, else the `damon_reclaim` module where it is enabled, and answers
  `unsupported` where neither is there; a kdamond still running at the budget answers `failed`. It records the hold and the floor
  (the file pages at the stop).
- The start's reclaim step runs only in an agent that is the guest's PID 1. Its context's scheme is DAMON sysfs's: `paddr`,
  action `pageout`, `nr_accesses` 0 to 0, a minimum age of the given age in aggregation intervals, the quotas and watermarks of
  the boot contract's reclaim module, and one `anon` filter that matches (so anonymous pages are left alone). A write the kernel
  refuses during the start is logged and the agent starts without reclaim.
- The pacer counts a reclaim's run in its looks since the start it saw, and the bytes given back between two looks; the first look
  of a run has no difference and is not quiet. The module is paced only once a look found it enabled. A stop the pacer makes records
  the floor as a capture's stop does; a capture's hold keeps it from starting until the seed releases it.
- A seed's reclaim age is written to the context's scheme at the next look and committed at once where the context runs; where no
  reclaim runs at all, a seed's age starts the context then (once per guest run).

### Supervision beside the template's application

The supervision of named executions has liveness (TCP or HTTP), restarts with a 10 s pause doubling to 300 s and reset by a run of
600 s, and a SIGKILL 10 s after the SIGTERM of a liveness end. Its checks are held while the guest is frozen and from a
`before_checkpoint` run until the next `after_restore` run or 600 s past the run's wait. The template's application keeps its own
restart and checks its declared liveness the same way: the same probe, threshold, SIGTERM and SIGKILL 10 s later, the same holds,
and the initial delay again after a restore's seed; a liveness end counts as a failure for `on_failure`. It is not named in the
`supervised` list (see the application beside the core's processes).

### Readings of the diagnostics recorder

- Memory the kernel cannot reclaim is the workload cgroup's `anon + shmem + kernel` of `memory.stat` against `memory.max`, or the
  guest's `AnonPages + Shmem` against `MemTotal` where the agent made no workload cgroup. CPU busy is permille of all CPUs' time
  since the look before. A look samples whatever the watermark says when a kill is new, the memory guard acted or the workload's
  `memory.events` changed.
- A look below the watermark reads no process, for its cost; so a process's CPU in a sample is since the sample before, or since
  the process started where no sample saw it.
- An answer that drains the sentries keeps 128 KiB for samples (512 KiB less the drain's 384 KiB); one that does not keeps 508 KiB.
  `kernel_tasks` is not sampled.
- The answer's offer also names where each sentry's log was read to; one sequence of offers serves both, and a restore forgets the
  samples and offers but keeps the log cursors.
- The OCI runtime's index is parsed and listed by `SentryIndex` of `agentrun-sentry-control`, which the agent's diagnostics and
  the OCI runtime's lister both use; the writer stays in `agentrun-sentry-oci`, the only process that writes entries.
- **Still open**: the agent starts no sentry of its own, so `sentries` lists only the OCI runtime's sentries, and a request of the
  lease paces no watchdog.

## Found while building the rounds of a running handoff

### What carries a round's memory to the checkpoint

[lifecycle/migration.md](../lifecycle/migration.md#4-rounds-while-the-guest-runs) and
[node/memory/capture.md](../node/memory/capture.md#the-stop-after-rounds) encode each round as one more generation of a chain
named for the handoff's checkpoint, and the held capture's Diff over that chain as a pending encode. No publisher encodes a
generation above a seed yet (the publication encodes a whole image only, and publishes any other memory as a blob of the closure),
and a held capture taken after rounds holds only the pages written since the last round. A checkpoint whose rounds no chain
carries would lose their pages. **Meanwhile**: the publisher states whether it carries rounds (`Publication::encodes_rounds`); a
handoff takes rounds only where it does and its closure goes to its peers, and every other handoff takes none and its stop
captures every page. The node's rounds (harvest, root cut, encode seam, `archives:handoff-round`, the stop rules, give back,
record and recovery) run against a publisher that encodes them; the remote process's encode of a round and of the stop over the
rounds' chain is still open.

### Smaller readings of the rounds

- The rounds run after the guest's `before_checkpoint` hook and before the `pausing` commit, so the hook's writes are in the
  rounds; rounds that abort run `source_resumed`, as an aborted hook does.
- A round's target fetch that fails (the cell or the target refused it, or no answer came) is a round that failed: every round is
  given back and the stop captures every page, rather than failing the move. Rounds that cannot be given back refuse the capture:
  the guest runs on and the migration is told `source_failed`, `running_on_source`.
- A root cut a driver refuses as unsupported (the root is no local chain) ends the cuts and the rounds go on; any other refusal is
  read as no room in the root's chain and ends the rounds `deepest`. Each cut takes an operation of its own, since a driver names
  the sealed delta by it.
- The record of the rounds is a file beside the checkpoint's staging directory, written by rename after each round and before
  each harvest. Recovery's run of the pause reads it: a round in flight disagrees with what the VMM may hold, so the capture is
  refused and the guest runs on (`running_on_source`); a whole record has its rounds given back and the stop captures every page.

## Found while building the persistent root-disk checkpoint and the maintenance loop

### A root served from a device has no chain document to encode over

[node/disks/chains.md](../node/disks/chains.md#the-persistent-root-disk-checkpoint) links a device base's descriptor into
the capture's hold and encodes the held chain over it. A descriptor names only the assembly digest of the chain the device
serves. The node keeps no map from that digest to a chain document, so it cannot reference the served chain's layers.
**Reading taken**: a root served from a device is refused (`unsupported`) before the guest is touched, wherever the VM's
description names a delta drive the node can walk. Only a root over a file base is captured. Its base is linked into the
hold, or copied across filesystems, and encoded as the chain's first layer under its content name. The publication store's
index of encoded files reuses that layer at every later capture. A registered template's layers are therefore sent, not
referenced. Naming them needs the template's chain document at capture time, which the frozen cut does not carry yet.

### Smaller readings of the root-disk checkpoint

- The chain's room is not checked before the freeze when the node cannot walk the root's current writer. The driver's cut
  then refuses before it changes the disk, and the guest is resumed and thawed. A frozen guest is the cost, not a broken
  chain.
- The guest is not trimmed before the lock: the frozen cut owns no trim step yet.
- A capture whose sandbox left the captured execution before its export can never install its head. It is released and
  recorded `abandoned` with that reason, rather than retried forever as a capacity miss.
- `rootfs_heads` revision 1 replaces a head of a lower execution by comparing execution IDs (UUIDv7, so time-ordered).
- The backing's read record does not become the manifest's prefetch yet: the parent's hint stays (an image base has none).
- No maintenance ledger exists on the node yet, so exports and compactions take no background charge. They run one at a
  time on the maintenance thread.
- Retirement removes only assigned-name objects that no head names and no unfinished cut still owns. A content-named object
  may be another publication's, so its candidate row is dropped and the object stays.
- A delta the guest wrote nothing to (a cut with no writes since the last one) encodes to a layer with no mapping, which the
  chain format refuses. A publication now leaves such a delta out of the chain.
- A publication past its depth ceiling folds its tail in the disk encoder. The publication store must hold every folded
  layer whole. A tail that reaches an inherited layer the node does not hold is still refused as too large. A running
  handoff's round does not yet prepare the fold with a slot reserved for the stop.

## Found while building Cloud Hypervisor's layered captures

### The memory form of each capture on Cloud Hypervisor

"The memory form of each capture" above left a Cloud Hypervisor node standing no memory writer, so every capture wrote the
guest's whole memory, while [vmm/cloud-hypervisor.md](../vmm/cloud-hypervisor.md#written-pages) carries layer captures, a cold
guest's zero baseline and the dirty log after a capture. **Reading taken**: a Cloud Hypervisor node stands writers as a
Firecracker node does, and the driver chooses what the VMM is lent:

- An image of a guest that runs on its boot's private memory is written as a layer at offset 0 over a zero baseline
  (`memory_zero_base`, the VMM's pagemap lent after it) into the checkpoint's `memory-ranges`, made empty at the boot memory
  plus the whole virtio-mem region: a sparse file with the bytes of a full image, after which the dirty log can start.
- A layer goes into the writer at its payload offset: the dirty log's pages where the log runs, the pagemap's private pages over
  the restore's source before it does, and, for a booted guest whose log never started, every present page over a zero
  baseline (a superset of what it wrote, which a layer over the earlier image may hold).
- Shared memory (a guest with filesystems), and a guest restored with no copy-on-write source, take no layer: the capture
  writes upstream's whole memory file and answers an image, whatever form the node asked, so the node seals no writer.
- A restore over a base with no layer (a writer stood on an image) maps the base as an image, its holes anonymous.
- A cold guest's first round records the dirty log before it asks, as the first capture does.

### The frozen cut on Cloud Hypervisor

[node/disks/chains.md](../node/disks/chains.md#frozen-cuts) says Cloud Hypervisor refuses both frozen cuts before the guest is
touched. The driver now has every step of one: `vm.pause`, the root's cut by `vm.local-cow-update` (switch) while the vCPUs
stand, `vm.resume`. **Reading taken**: a template publication's frozen cut runs on Cloud Hypervisor as on Firecracker. A
publication whose root chain stands on a served device stays refused, for the reason "A root served from a device has no chain
document to encode over" gives. The persistent root-disk checkpoint keeps its own refusal until its owner lifts it.

### What `memory: source` captures, and when

[artifacts/template-images.md](../artifacts/template-images.md#layers-from-a-sandbox) captures the source "with its disk in one pause"
for a publication with `memory: source`, and the layer encoder refuses an ext4 cut that was not frozen. **Reading taken**: the version's
images still come from the frozen cut. The publication then captures the source itself as the version's one startup checkpoint: its
memory and its disks in one pause, an online snapshot after which the guest runs on. No build sandbox boots. The checkpoint holds the
source's own disks (its version's lowers and its sealed upper), never the new version's images. A source with a scratch disk is
refused before the guest is touched. The registration records the checkpoint as produced by its source. A `boot` of such a version is
refused `unsupported_combination`, as its prepare already was. The cell knows no scratch disk of a sandbox, so that refusal comes from
the node. Warm boot stock is refused only where its build goes through a create's boot.

## Found while building the encode of a layered checkpoint's memory

### A lineage over a published base is encoded as a seed

[artifacts/encode.md](../artifacts/encode.md#what-is-encoded-and-when) encodes a layered checkpoint's memory as one
generation over the chain of its lineage. A checkpoint keeps only the base its oldest layer stands on (`memory.base`). It
does not record the published chain, if any, that the base was laid out from. **Reading taken**: the node encodes the
lineage when it builds the publication's encode order, into the publication store the remote process reads. It reads the
hold's layers over the base, each page from the layer that holds it, and encodes one generation that owns every page: a
seed under `snapshot.memory_object_compression`. Its objects are named by content, so an encode after a restart names
the same chain. The order then carries the chain as sealed, standing for `memory.base`, and the artifact row it
carries names the chain. A base laid out from a template's published chain is therefore sent again rather than
referenced, until a checkpoint records its base's chain. A layer chain that stands on a remote part, whose pages only the
part's device serves, is refused, and its memory stays a blob of the closure, as before.

### Smaller readings of the lineage encode

- The backend states a layered checkpoint's regions through a new driver call, `memory_layers_layout`. Firecracker answers
  it from its manifest. Cloud Hypervisor answers neither this call nor `memory_image` yet.
- The encode runs in the publication's ensure, once per artifact. A second ensure waits for it and finds the job the
  first one wrote. A failure that can clear (a disk or a store) refuses the ensure as `artifact_unavailable`, so the
  caller tries again.

### The round relay and the target's fetch

- The API server relays a round only for the migration's source incarnation (its operation's `source_node`), for the
  sandbox the operation names, while the operation is not terminal; the target's call is bounded by the nearest of the
  round's `deadline_at`, the migration's deadline and 20 s. A target that refuses or does not answer fails the call, which
  the source reads as a failed round (see above).
- The target refuses a memory chain whose `subject` is not the path's checkpoint, and a chain document whose bytes are not
  its digest; it tries the round's holders that state a peer endpoint in turn, the source being the one the cell names.
  The memory chain's objects (state, bitmaps, data) go in one fetch and the disk chain's layers in another; objects the
  hydration store holds already are not fetched again, which is how a later round fetches only its new generation.
  `rootfs_base` is not read: every content-named layer is asked and the store skips those it holds. Only content-named
  objects are fetched; an assigned (writer-named) object is no peer's to serve by digest. At most 2 rounds are fetched at
  once per node process, each on a blocking thread; one that finds no turn before its deadline is refused
  `capacity_unavailable`.
- **Still open**: the round's part (placing each round's generation into a part under the base) is not built; the
  restore reads the fetched objects from the hydration store.

## Found while lifting the small refusals of takes, restores and environment updates

### A take's source policy, recording and protection

[contracts/node-control.md](../contracts/node-control.md) gives a take `source_policy`, `diagnostics`, `memory_guard` and
`replica_period_secs`, and [node/warm-stock.md](../node/warm-stock.md#the-take) validates the source policy without saying what stock
satisfies it. **Reading taken**: stock is built from what the node holds (a template it holds, or a local checkpoint of one), so every
source policy admits it; the take records the policy in the row's start. A take with a memory guard tells the guest after the owed
`after_restore` hook and before an application restart; its replica period and its recording bind on the `running` commit, so the
replica rounds and the diagnostics drain pick the run up as they do a create's. A row keeps no class, so a taken run's recording names
`latency_sensitive`.

### An archived restore that restarts the application

[lifecycle/archive.md](../lifecycle/archive.md) admits `restart_application: true` with a guest profile that allows a template start.
**Reading taken**: the node asks no profile ahead; the agent of a profile with no template start refuses the replacement, which fails
the restore `start_failed` as a replacement that is not ready does. The application is replaced under the environment the restored memory
holds, and the answer's `application_start` is `started`. A restore with `activation: pause` and `restart_application` is `invalid`: it
runs no application to replace. The restore's recording is the request's `diagnostics`, else the restore spec's. The API server sends
the stored resume's flag with each attempt and waits for the restart's bound.

## Found while building the encode of a running handoff's rounds

### Which guests take rounds, and what the first round lies over

[node/memory/capture.md](../node/memory/capture.md#rounds) encodes each round as one more generation over the round before. It
encodes the first round over the chain the guest was paged from, over its lineage's chain, or over the chain of no page
written for a booted guest. A running node does not name the chain a restored guest was paged from. **Reading taken**: only
a guest whose memory is a booted guest's takes rounds: a boot of a template, served neither from a warm stock nor from a
checkpoint, and never paused since. Its first round holds every page it wrote since it booted, so it is encoded as a seed in
which each page it did not copy reads as zero. That is the extension over the chain of no page written, with that chain
folded in. Every other running handoff takes no round, and its stop captures every page, as for the guests the design
already lists.

### Where the rounds are encoded

The publisher that carries rounds is the node's remote publisher. It encodes each round into the node's publication store,
the one the remote process reads: the memory under `snapshot.memory_object_compression` and the root's chain at the
round's cut under `snapshot.disk_object_compression`. A root over a base that is not a file, or one that does not encode,
leaves the round's `rootfs_chain` empty, and the target fetches the disk at the stop. The memory generations are named by
content, not by assigned names. A generation encoded again names the same objects, so a retry needs no selected result.
A round's document names a placeholder VMM (`rounds`) and an empty VMM state. The stop's generation names the capture's
regions, VMM and state.

### What a round owns

A round's generation owns the pages its file holds data in: the backend writes each copied page at its image offset into a
sparse file, and the holes are the pages it did not copy. Only a filesystem that shows holes page by page can say this, so
an extension over a round is refused on any other. A 16-page probe beside the file checks this, and on macOS (APFS) it
always fails. There the second round fails and gives every round back, and the stop captures every page. A round does not
read the backend's set to find its pages, because mapping the set's guest addresses to image offsets needs the backend's
memory layout. A page the copy could not read (the guest gave it back) is a hole, so it keeps the page beneath. Each round
leaves one generation free for the stop and is refused where none would stay.

### The stop over the rounds

When the held capture is taken, the record of the rounds names their chain. The node then owes a pending encode for the
checkpoint (`memory_encodes`, owned by the pause), whose record names that chain as its parent. A record that names
another checkpoint, or a round still in flight, ends the seal: the VM ends and the run fails, rather than publishing memory
that is short. When the archive builds the publication's order, the publisher encodes the capture's diff as the last
generation over the rounds' chain, and the order carries it as sealed, standing for the diff file. The backend states the
diff's layout through a new driver call, `memory_diff_layout`, which Firecracker answers from its manifest. An encode that
fails refuses the ensure as `artifact_unavailable`, and the archive tries again. A diff is never published as a blob,
because a blob would lose the rounds' pages.
