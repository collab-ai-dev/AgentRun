# Open questions: found while building M0

| Field | Value |
|---|---|
| Status | Register. Proposed target design; no implementation exists. |
| Scope | The gaps and conflicts the M0 implementation met in this design, with the reading it took |
| Owner area | decisions |
| Depends on | [decisions/open-questions.md](open-questions.md), [decisions/register.md](register.md) |

A part of [open-questions.md](open-questions.md). Each entry is a gap or a conflict that an implementation step met in this design; **Meanwhile** or **Reading taken** names what the implementation does until the owning page decides it.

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

### Command forms the operator pages name that the binaries do not take (resolved)

The command-line table of [operations/README.md](../operations/README.md#command-line) gives `agentrund` the forms `--warm-up-templates`,
`--warm-up-toolkits`, `toolkit-build`, `layer-encode` and `remote-ask`, and `agentrun-agent` the modes `--env-exec`, `--android-init`,
`--android-ready` and `--android-exec`; [operations/runbooks.md](../operations/runbooks.md) names `agentrun-remote-image publish-tools`. The
binaries did not take them, and the table's `agentrund` row was cut short inside its `remote-ask` form. **Resolved**: the binaries take every one
of these forms (`agentrund` its warm-up flags, `toolkit-build`, `layer-encode` and `remote-ask --socket PATH serving` or `close-backings`;
`agentrun-agent` its four modes; `agentrun-remote-image publish-tools`), and the `agentrund` row is whole again with both `remote-ask` forms; the
documented-commands gate passes.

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

The fact plane carries the root realizations and memory backends a node serves. A start carries the realizations its request allows
(none named allows both) into the engine: a fetched disk stored as a chain is served where `served` is allowed and the remote process
serves, laid out where `assembled` is allowed, and refused before any fetch otherwise (`node_fault` with the root set where only
`served` is allowed and the node serves no disks now, else `node_infeasible`); a pull refuses a set without `served`
([lifecycle/create.md](../lifecycle/create.md#the-pulls-refusals)). A disk the closure holds as a file starts under either.
**Reading taken**: a node states the realizations `remote_block.realizations` lists and the `device` memory backend; while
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
its admission. No `prepared` journal is written: a crash before the admission is recorded leaves no record of the slot, whose TAP the
next start reclaims (see the next entry).

### Slots a crashed control process held

The topology journal ("read the routes the native network journal holds") is not composed: a stopped process records its
slots in `slot-stock.json`, and one that was killed records nothing. Its guests ran on with no network until their run
restarted, its TAPs stayed in the hub, and the zones and addresses given out after it could meet its conntrack entries.
**Reading taken**: the record of a run's admission names the run's slot, and a start with no `slot-stock.json` takes the
slots of the runs that go on over from there ([node/network/topology.md](../node/network/topology.md#restart)). A journal
beside the admission would cost every start and every recycle a write; the admission is written anyway, before the gates
open, and a run with no open admission has no traffic to keep. What it leaves out: the stock, which is rebuilt; warm stock
whose egress is withheld, which is ended and rebuilt; and a guest admitted by a version that recorded no slot, which is
denied after a crash until its next run. A slot is not taken over while its sandbox's row is paused, being killed or ended.
The TAP reclamation and the conntrack purge run at every start.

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
