# Glossary

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | One definition for each term that the design uses with a special meaning |
| Owner area | architecture |
| Depends on | [AGENTS.md](AGENTS.md) |

Each term has one meaning on every page. A page that needs a new term adds it here in the same change.

## System and processes

| Term | Definition | Page |
|---|---|---|
| sandbox | One isolated guest: one microVM, its disks, its memory and its network, under one sandbox ID | [product/README.md](product/README.md) |
| node | One host that runs sandboxes, with one control process, one remote process and one network process | [node/README.md](node/README.md) |
| control process | `agentrund`: owns the node store, the APIs, admission and every lifecycle transition | [node/control-process.md](node/control-process.md) |
| remote process | `agentrund remote`: serves every guest's remote memory and remote root, fills, publications and peer reads | [node/remote-process.md](node/remote-process.md) |
| network process | `agentrund net`: carries sandbox traffic from the routes the control process states; holds no durable state | [node/network/README.md](node/network/README.md) |
| VMM | The Firecracker or Cloud Hypervisor process of one sandbox | [vmm/README.md](vmm/README.md) |
| guest agent | The daemon in each guest that serves the guest wire: PID 1 of a Linux guest, a service in Windows and macOS | [guest/linux-agent.md](guest/linux-agent.md) |
| sentry | A user-space kernel process in the guest that serves the system calls of the processes it runs | [sentry/README.md](sentry/README.md) |
| cell | One control store with its API servers, workers and nodes; cells share nothing | [control-plane/README.md](control-plane/README.md) |
| standalone node | A node with `node.managed = false`: it serves the tenant API itself and mints its own IDs | [node/README.md](node/README.md#standalone-and-managed-mode) |
| managed node | A node with `node.managed = true`: it takes creates only from the control plane | [node/README.md](node/README.md#standalone-and-managed-mode) |
| API server | One stateless replica that serves the public API, the E2B facade, the internal API, the scheduler and placement | [control-plane/api-servers.md](control-plane/api-servers.md) |
| control store | `agentrun-store`: the cell's authoritative store for state that cannot be rebuilt; PostgreSQL in production, SQLite for development | [control-plane/store.md](control-plane/store.md) |
| admin worker | `agentrun-admin`: stateless fenced workers for durable operations, the reap, quota reconciliation, notices, evacuations and replica restores | [control-plane/workers.md](control-plane/workers.md) |
| collector | `agentrun-collector`: the only process that deletes from a durable origin | [artifacts/collection.md](artifacts/collection.md) |
| public ingress | `agentrun-ingress`: stateless replicas that verify tickets and forward port traffic to the owner node | [control-plane/ingress.md](control-plane/ingress.md) |
| desktop gateway | `agentrun-desktop-gateway`: the stateless browser WebSocket and RDP bridge to a desktop guest | [control-plane/desktop-gateway.md](control-plane/desktop-gateway.md) |
| operator | `agentrun-operator`: the Kubernetes controller that turns `Sandbox` and `SandboxBatch` resources into public API calls | [control-plane/operator.md](control-plane/operator.md) |
| derived state | Rebuildable state in Redis or one replica's memory: the directory, approximate quota, the deadline mirror, template reads | [control-plane/store.md](control-plane/store.md#derived-state) |
| plane | One kind of traffic and the processes that carry it: control, fact, data, or artifact bytes | [architecture/README.md](architecture/README.md#planes) |
| lane | One kind of engine call of the control process with a bound on how many run at once | [node/control-process.md](node/control-process.md#threads-and-bounds) |
| host capability | Something a process uses of its kernel, a driver or a binary, declared required or optional and decided once at start | [vmm/host-qualification.md](vmm/host-qualification.md) |

## Identity

| Term | Definition | Page |
|---|---|---|
| tenant ID | Eight base36 characters the control store draws when an operator registers a tenant by name | [contracts/identity.md](contracts/identity.md#identity-table) |
| sandbox ID | `ar1-{tenant}-{id}-{tag}`, 47 characters, stable for the sandbox's life, never reused | [contracts/identity.md](contracts/identity.md#sandbox-id) |
| node tag | Eight base36 characters a node draws once for its node ID; the routing hint in a sandbox ID | [contracts/identity.md](contracts/identity.md#identity-table) |
| birth node | The node whose tag a sandbox ID carries | [contracts/identity.md](contracts/identity.md#sandbox-id) |
| instance | The UUIDv7 of one host boot, or a pinned value; it scopes every fact and every fence of a node incarnation | [contracts/identity.md](contracts/identity.md#identity-table) |
| incarnation | One instance of a node: from a host boot to the next | [contracts/identity.md](contracts/identity.md#identity-table) |
| process epoch | A UUIDv7 each start of the control process mints, to scope kernel identifiers | [contracts/identity.md](contracts/identity.md#identity-table) |
| attempt | One create of a placement operation sent to one node, under its own derived sandbox ID | [lifecycle/create.md](lifecycle/create.md) |
| run | One VM life of a sandbox, named by its tenancy and its execution | [lifecycle/README.md](lifecycle/README.md#the-run) |
| tenancy | The highest value ever given to an owner of a sandbox; only an archived resume's anchor write raises it, by one | [contracts/identity.md](contracts/identity.md#identity-table) |
| execution | A UUID naming one run, compared for equality only | [contracts/identity.md](contracts/identity.md#identity-table) |
| execution generation | A node-local count of the starts of one sandbox row; it fences leases, the agent and device memberships | [lifecycle/README.md](lifecycle/README.md#the-run) |
| roster sequence | The clock-derived value the owner node stamps on each row change a consumer sees | [contracts/identity.md](contracts/identity.md#identity-table) |
| time hint | The leading 48 bits of an ID in the UUIDv7 layout; it orders IDs and decides nothing | [contracts/identity.md](contracts/identity.md#rules-for-every-identity) |
| operation | A durable unit of work named by a UUID, derived where two parties must name it alike | [contracts/identity.md](contracts/identity.md#operations) |
| idempotency key | The caller's 1 to 256 byte key that, with the tenant and the resource, derives a mutation's operation | [contracts/api/README.md](contracts/api/README.md#idempotency) |
| semantic digest | The SHA-256 of a request's canonical semantic fields, compared on a replay | [contracts/identity.md](contracts/identity.md#canonical-request-digest) |
| assigned name | The UUIDv7 an encoder gives an object when it writes it | [contracts/identity.md](contracts/identity.md#identity-table) |
| physical copy | One upload of an object to one origin, under a key no other upload uses | [artifacts/collection.md](artifacts/collection.md#fenced-delete) |
| owner lease | The HMAC-signed claim a VMM keeps that names its sandbox, tenant and execution generation | [node/restart-and-adoption.md](node/restart-and-adoption.md#owner-lease) |

## Lifecycle

| Term | Definition | Page |
|---|---|---|
| boot | A create that starts a guest kernel from a template version's root | [lifecycle/create.md](lifecycle/create.md#node-side-create-by-boot) |
| restore | A create or a resume that starts a VM from a checkpoint | [lifecycle/create.md](lifecycle/create.md#node-side-create-by-restore) |
| resume | Continuing a paused sandbox under its own ID: local, or from its archive | [lifecycle/pause-resume.md](lifecycle/pause-resume.md#local-resume) |
| checkpoint | The disk and memory state of a sandbox that a capture sealed | [lifecycle/pause-resume.md](lifecycle/pause-resume.md#what-the-answer-promises) |
| capture | The write of a guest's VM state, memory and disk cut into a checkpoint | [node/memory/capture.md](node/memory/capture.md) |
| seal | The commit that makes a captured checkpoint the one a row stands on | [lifecycle/pause-resume.md](lifecycle/pause-resume.md#local-pause-on-the-node) |
| local pause | A pause sealed on the node, with nothing written to the control plane | [lifecycle/pause-resume.md](lifecycle/pause-resume.md) |
| own pause | A pause the node starts itself, at expiry with `on_expiry: pause` or on idleness | [lifecycle/pause-resume.md](lifecycle/pause-resume.md#a-nodes-own-pause) |
| archive | A paused sandbox published to a durable origin and committed to the control store | [lifecycle/archive.md](lifecycle/archive.md) |
| archive commit | The one control-store transaction that makes a published checkpoint the archive of a sandbox | [lifecycle/archive.md](lifecycle/archive.md#archived-pause) |
| kept copy | The checkpoint an archiving node keeps as a refetchable copy of the archive | [lifecycle/archive.md](lifecycle/archive.md#kept-copy) |
| anchor | The control-store record of a sandbox that left its birth node, or is archived or deleted | [control-plane/anchors.md](control-plane/anchors.md) |
| tombstone | A `Deleted` anchor: the only durable source of a public `410` | [control-plane/anchors.md](control-plane/anchors.md#the-anchor) |
| pending restore | The part of an `Active` anchor that names the target of an archived resume until a confirm or a revert | [control-plane/anchors.md](control-plane/anchors.md#the-anchor) |
| confirm, revert | Exact compare-and-set writes on owner, tenancy and operation that settle a pending restore | [control-plane/anchors.md](control-plane/anchors.md#transitions) |
| fence (restore) | A target's recorded refusal of every restore of a sandbox at a tenancy or below | [lifecycle/archive.md](lifecycle/archive.md#the-target-node) |
| obsolete run | A run a node holds at a tenancy the anchor has passed | [control-plane/anchors.md](control-plane/anchors.md#obsolete-runs) |
| owner resolution | The order in which an API server finds a sandbox's owner: its view, Redis, the tag node, the anchor | [control-plane/anchors.md](control-plane/anchors.md#owner-resolution) |
| directory | Hints of where sandboxes run, in each replica's view and in Redis; no terminal state | [control-plane/anchors.md](control-plane/anchors.md#the-directory) |
| handoff | A pause that names the next owner; its commit archives the checkpoint and assigns the target in one transaction | [lifecycle/migration.md](lifecycle/migration.md) |
| handoff plan | What the API server fixes before the source stops: target, lease, attempt bounds, stop timeout, rounds | [lifecycle/migration.md](lifecycle/migration.md#3-the-handoff-plan) |
| held VM | A running handoff's source VM, kept paused until the commit is decided | [lifecycle/migration.md](lifecycle/migration.md#5-the-stop-and-hold-before-commit) |
| round (memory) | One harvest of the pages a running guest wrote since the round before, while its vCPUs run | [node/memory/capture.md](node/memory/capture.md#rounds) |
| stop | The time a user feels: from the VMM pause of a capture to the guest running again or the target running | [lifecycle/migration.md](lifecycle/migration.md#5-the-stop-and-hold-before-commit) |
| evacuation | The standing request to move every running or paused sandbox off one node instance | [lifecycle/migration.md](lifecycle/migration.md#evacuation) |
| replica | A running sandbox's latest committed protection checkpoint, recorded on its anchor | [lifecycle/protection-and-host-loss.md](lifecycle/protection-and-host-loss.md) |
| withdrawn incarnation | A node incarnation replaced by a newer one, or retired by an operator; the only evidence that its runs are dead | [lifecycle/protection-and-host-loss.md](lifecycle/protection-and-host-loss.md#evidence-that-permits-recovery) |
| quarantine | The node state of a sandbox when the node cannot prove that no VM runs under its row; only a kill leaves it | [lifecycle/delete-expiry.md](lifecycle/delete-expiry.md#quarantine) |
| budget | The time a create attempt has left to become ready, sent to the node as a duration | [lifecycle/create.md](lifecycle/create.md#cluster-side-managed-cell) |
| `not_after` | The last instant at which a node may admit a create, stated by the request | [lifecycle/create.md](lifecycle/create.md#cancel-and-lateness) |
| cancel record | A node's stored refusal of a create attempt | [lifecycle/create.md](lifecycle/create.md#cancel-a-create) |
| operation journal | The node store's `operations` table: each mutation's request, digest and outcome, written before its side effect | [node/store.md](node/store.md#operations-shard) |
| admission fence | The set of reasons that close new admissions on a node | [node/control-process.md](node/control-process.md#admission-fence) |
| boot shape | What a VMM is built with: `vcpus_max`, boot memory, resizable, `mem_max_mib`, movable memory | [lifecycle/resize.md](lifecycle/resize.md#boot-shape-and-size) |
| size | What a sandbox runs at and is charged for, within its boot shape | [lifecycle/resize.md](lifecycle/resize.md#boot-shape-and-size) |
| logical completion | The commitment point of an operation, at which it answers | [lifecycle/README.md](lifecycle/README.md#logical-completion-and-physical-release) |
| physical release | The release of a run's charge, devices, slot and files after its VMM exits | [lifecycle/README.md](lifecycle/README.md#logical-completion-and-physical-release) |
| restore seed | What a restored guest takes before it answers ready: a fresh machine ID that names the restore, the host's clock, and a reclaim age | [contracts/guest-wire.md](contracts/guest-wire.md#the-restore-seed) |
| remount generation | The number a live mount is mounted at after a resume: the run's tenancy above the node's execution generation | [node/mounts.md](node/mounts.md#remount-generations) |

## Templates and warm stock

| Term | Definition | Page |
|---|---|---|
| template | An `owner/name` with numbered immutable versions | [control-plane/templates.md](control-plane/templates.md) |
| template version | One numbered, immutable content of a template: a root, a start, and zero to eight startup checkpoints | [control-plane/templates.md](control-plane/templates.md) |
| startup checkpoint | A ready checkpoint recorded on a template version for one node class | [control-plane/templates.md](control-plane/templates.md#startup-checkpoints) |
| node class | A VMM restore format, a CPU template and a kind of node | [vmm/README.md](vmm/README.md#restore-compatibility) |
| tools release | An operator's versioned set of tools images (guest agent, init, tools, envd); a template version pins one for its life | [guest/boot-contract.md](guest/boot-contract.md#tools-drive) |
| warm stock | Ordinary sandboxes of a tenant that are ready, probed and isolated, waiting for a take | [node/warm-stock.md](node/warm-stock.md) |
| frozen stock | Warm stock kept as a paused checkpoint instead of a running VM | [node/warm-stock.md](node/warm-stock.md#frozen-stock) |
| warm key | The identity of stock: its source, start digest, shape and guest network | [node/warm-stock.md](node/warm-stock.md) |
| warm profile | A tenant's declaration of the source and count of its warm stock | [control-plane/templates.md](control-plane/templates.md#warm-profiles) |
| take | The first step of a create: a node hands one idle warm sandbox of the key to the request | [lifecycle/create.md](lifecycle/create.md#take) |
| warm ceiling | The share of a node's capacity that idle and building stock may hold | [node/warm-stock.md](node/warm-stock.md#warm-ceiling) |
| warm-up run | A run of the control process before a node joins its cell that holds the set the cell pushes and exits | [node/control-process.md](node/control-process.md#warm-up-run) |
| mount slot | A live mount a template version declares and each create binds | [control-plane/templates.md](control-plane/templates.md#mount-slots) |

## Placement and facts

| Term | Definition | Page |
|---|---|---|
| capacity ledger | The node's sum, under one lock, of live sandbox charges, live offers, inbound holds and exiting VMMs | [node/admission-and-capacity.md](node/admission-and-capacity.md#the-capacity-ledger) |
| launch ledger | The node's in-memory account of the host objects a start consumes (VMM processes, ublk devices and queues, descriptors, slots, sessions, permits), limited to one sandbox's share times `max_sandboxes`, rebuilt from the rows at each start | [node/admission-and-capacity.md](node/admission-and-capacity.md#the-launch-ledger) |
| charge | What one sandbox costs the ledger: its guest plus its overhead | [node/admission-and-capacity.md](node/admission-and-capacity.md) |
| host pressure | A node's measured level: `normal`, `elevated`, `high` or `critical`; used only to rank | [node/admission-and-capacity.md](node/admission-and-capacity.md#host-pressure) |
| fact stream | A stream of a node's facts to one consumer that dialed it | [contracts/fact-plane.md](contracts/fact-plane.md) |
| roster | The set of sandbox entries a node reports, as deltas and resets with a set digest | [contracts/fact-plane.md](contracts/fact-plane.md#roster) |
| set digest | The count of entries and the sum modulo 2^128 of the truncated SHA-256 of each entry | [contracts/fact-plane.md](contracts/fact-plane.md#roster) |
| beat | One cycle of a node's control loop | [contracts/fact-plane.md](contracts/fact-plane.md) |
| live node | An admitted incarnation whose report arrived within three beats | [control-plane/facts.md](control-plane/facts.md) |
| placement channel | The bidirectional stream between one scheduler and one node | [contracts/placement.md](contracts/placement.md) |
| wait ticket | An operation's interest in a node's queue; it reserves nothing | [control-plane/scheduling.md](control-plane/scheduling.md) |
| ready offer | A short reservation a node makes for one queued operation | [control-plane/scheduling.md](control-plane/scheduling.md) |
| fault score | A replica's measure of how much a node, or a template or origin on it, failed creates lately; it ranks and never filters | [control-plane/scheduling.md](control-plane/scheduling.md#fault-scores-and-refusal-memory) |
| approximate quota | A Redis counter acquired per create, bounded by limit plus margin, reconciled over live nodes | [control-plane/scheduling.md](control-plane/scheduling.md#approximate-quota) |
| inbound hold | A migration target's charge of the room a running sandbox takes, held before the source stops | [lifecycle/migration.md](lifecycle/migration.md#2-the-target-holds-room-before-the-first-stop) |
| admission grant | A replica's unsigned admission of one queued create: its generation, its `not_after` and its domain | [control-plane/scheduling.md](control-plane/scheduling.md#admission-grants) |

## Storage and memory

| Term | Definition | Page |
|---|---|---|
| local delta | A file of the local copy-on-write engine that holds the blocks a guest wrote over an immutable base and the sealed deltas below it | [node/disks/format.md](node/disks/format.md) |
| writer | The one delta of a disk chain that a VMM writes | [node/disks/chains.md](node/disks/chains.md) |
| sealed delta | A delta that never changes again | [node/disks/chains.md](node/disks/chains.md#sealed-means-immutable) |
| disk chain | An immutable base, sealed deltas over it and one writer at the top | [node/disks/chains.md](node/disks/chains.md) |
| chain index | The file beside a chain's newest sealed delta that names the owner of each block of the chain | [node/disks/format.md](node/disks/format.md#chain-index) |
| cut | The seal of a disk's writer and the switch of the guest to a new writer over it | [node/disks/chains.md](node/disks/chains.md#cut) |
| frozen cut | A cut taken with the guest's filesystems frozen and its vCPUs paused, because a reader of the sealed deltas needs the filesystem whole: a template publication's cut and the persistent root-disk checkpoint | [node/disks/chains.md](node/disks/chains.md#frozen-cuts) |
| laid-out disk | A published disk realized on a node as the image of its lowest layers and one sealed delta of the layers above, written from exact ownership sets | [node/disks/roots.md](node/disks/roots.md#laying-out-a-published-disk) |
| hold (of deltas) | The chain directory that keeps a checkpoint's sealed deltas alive | [node/disks/chains.md](node/disks/chains.md#holds) |
| fold | The sealed delta written in place of a run of sealed deltas, which reads as they do | [node/disks/chains.md](node/disks/chains.md#fold) |
| rebase | The move of a running chain onto a folded base, below the depth limit | [node/disks/chains.md](node/disks/chains.md#rebase) |
| delta root | The `deltas/` directory of one data directory: the local deltas, holds and pins of its shard | [node/disks/roots.md](node/disks/roots.md#data-directories) |
| data directory | One directory of the node on one disk: a shard of the templates homed there and of their guests | [node/disks/roots.md](node/disks/roots.md#data-directories) |
| system directory | The directory of the node's own state: its store, keys, records and the VMMs' control directories | [node/disks/roots.md](node/disks/roots.md#data-directories) |
| template home | The data directory a template's images are decoded in, chosen once as the template arrives | [node/disks/roots.md](node/disks/roots.md#template-home) |
| overlay root | A template layout with overlayfs over a read-only EROFS lower and an ext4 upper on a local delta | [node/disks/roots.md](node/disks/roots.md) |
| layered memory | A guest's memory as a base image mapped privately and the runs of the guest's own layers over it | [node/memory/layers.md](node/memory/layers.md) |
| base (memory) | A template's memory image: one local file on a host that holds it whole, or a memory device | [node/memory/layers.md](node/memory/layers.md) |
| part | A layer of a guest's memory over its base: local (a sealed delta) or remote (generations served by a device) | [node/memory/layers.md](node/memory/layers.md#parts) |
| run table | The runs a layered restore maps over its base, each from one layer or as zero, at most the run cap | [node/memory/layers.md](node/memory/layers.md#formats) |
| data runs (of a memory file) | The byte ranges of a base file that hold data, in order; a load is told them so its VMM finds the base's holes without a seek | [node/memory/layers.md](node/memory/layers.md#data-runs-of-the-base) |
| floor (of the reclaim) | The lowest count of a guest's file pages since its reclaim stopped; the reclaim starts again 16 MiB above it | [guest/linux-agent.md](guest/linux-agent.md#start) |
| run cap | `max(1024, memory / 4 MiB)` runs of a layered restore | [node/memory/capture.md](node/memory/capture.md#run-cap-and-joins) |
| dirty log | KVM's record of the pages a guest wrote, started while the guest is paused | [node/memory/capture.md](node/memory/capture.md) |
| pagemap scan | The `PAGEMAP_SCAN` ioctl that finds a capture's written pages without a dirty log | [node/memory/capture.md](node/memory/capture.md#first-and-later-captures) |
| flat memory image | A complete memory file the node decodes from a chain it holds whole; a restore maps it with no serving process | [node/memory/layers.md](node/memory/layers.md#catalog) |
| memory device | A read-only ublk device over a memory chain or a part, shared by every restore of it on the node | [node/ublk-devices.md](node/ublk-devices.md) |
| founder | The first member of a shared memory device: the device reads under its grants and tenant and records only its reads | [node/memory/layers.md](node/memory/layers.md) |
| lineage | A checkpoint's pair of the checkpoint whose image is its base and the published chain that realizes that image; it decides which chain a layered publication extends, and is never a restore source | [node/memory/README.md](node/memory/README.md#lineage) |
| backing | What the remote process serves for one execution: a memory backing or a root backing | [node/remote-process.md](node/remote-process.md) |
| fill | One background job that makes a remote object complete and verified on the node | [node/remote-process.md](node/remote-process.md#fills-and-hydration) |
| settled form | A form of what a node holds whole that a start opens with no device and no other process | [node/memory/layers.md](node/memory/layers.md#settled-forms) |
| scratch disk | A guest disk cloned from a shared empty base that no snapshot that may move carries | [node/mounts.md](node/mounts.md#scratch-disks) |
| live mount | A provider's volume the guest mounts over NFS from a server of its node; its data stays out of every checkpoint | [node/mounts.md](node/mounts.md#live-mounts) |
| device stock | The ublk devices a remote process adds ahead of demand, one stock per shape | [node/ublk-devices.md](node/ublk-devices.md#the-device-stock) |
| device mark | The locked file that proves a remote process lives; a sweep deletes an unstarted device only under its mark's lock | [node/ublk-devices.md](node/ublk-devices.md#device-marks) |
| demand ceiling | The most guest-blocking requests a node's remote process has in flight | [artifacts/remote-reads.md](artifacts/remote-reads.md#the-request-scheduler) |
| write-behind | The bounded rooms in which fetched runs wait for their cache writes, so no guest read waits for a disk write | [artifacts/remote-reads.md](artifacts/remote-reads.md#the-request-scheduler) |

## Artifacts

| Term | Definition | Page |
|---|---|---|
| artifact | Immutable content that a sandbox starts from or leaves behind, named by an artifact ID and described by a manifest | [artifacts/README.md](artifacts/README.md) |
| artifact ID | `art1-[pub-]{tenant}-{uuid}`: it states the owner and whether the artifact is published | [contracts/identity.md](contracts/identity.md#artifact-id) |
| manifest | The canonical description of an artifact's closure: its blobs and chains | [artifacts/formats.md](artifacts/README.md#the-manifest-and-content-identity) |
| content digest | The SHA-256 of the canonical bytes of a manifest | [contracts/identity.md](contracts/identity.md#identity-table) |
| closure | Every object an artifact needs to restore or start | [artifacts/formats.md](artifacts/formats.md) |
| layer | One immutable portable object of a disk chain | [artifacts/formats.md](artifacts/formats.md#disk-layers) |
| generation | One portable element of a memory chain: an owned bitmap, a zero bitmap and the owned pages | [artifacts/formats.md](artifacts/formats.md#memory-chain-document) |
| root (publication) | The object a publication stores last, which commits it | [artifacts/publication.md](artifacts/publication.md) |
| durable origin | An object store that outlives every node: S3-compatible, or a directory | [artifacts/remote-reads.md](artifacts/publication.md#object-keys-and-copies) |
| publication | A closure, its chains and its root, stored in a durable origin, root last | [artifacts/publication.md](artifacts/publication.md) |
| selected result | The one immutable record of a finished encode, from which every projection is installed | [artifacts/encode.md](artifacts/encode.md#the-selected-result) |
| recovery binding | The (sandbox, tenancy, pause operation) triple that makes a checkpoint a sandbox's recovery content | [artifacts/README.md](artifacts/README.md#recovery-binding) |
| condemnation | A collector's decision that a set of physical copies has no referrer, acknowledged by every admitted node before any delete | [artifacts/collection.md](artifacts/collection.md) |
| grant | One tenant in the finite set that may read an artifact | [artifacts/README.md](artifacts/README.md#ownership-and-grants) |
| holder | A node that keeps a held artifact's closure and serves it to a peer | [artifacts/remote-reads.md](artifacts/remote-reads.md#peer-discovery) |
| toolkit | A tenant's tree of files built once into one read-only EROFS image | [node/toolkits-and-exports.md](node/toolkits-and-exports.md) |
| export | A toolkit a call adds, read-only, to a running sandbox | [node/toolkits-and-exports.md](node/toolkits-and-exports.md#exports) |
| collector tenure | The lease, per origin, under which one collector may condemn and delete; a fence travels on every write | [artifacts/collection.md](artifacts/collection.md#the-condemnation-protocol) |

## Network and data plane

| Term | Definition | Page |
|---|---|---|
| hub | The one network namespace of a node that holds every jail's TAP, the uplink, and the listener addresses | [node/network/topology.md](node/network/topology.md#the-hub) |
| route on its way to running | A route whose lifecycle is `creating`, `restoring`, `resuming` or `rolling_back`; a request that meets one waits for the next route | [node/network/ingress.md](node/network/ingress.md#routes-on-their-way-to-running) |
| joined transaction | The transactions that wait for one kept netfilter socket, sent to the kernel as one batch by the caller that finds the socket free | [node/network/enforcement.md](node/network/enforcement.md#kernel-enforcement) |
| slot (network) | One guest's TAP in the hub, its addresses and its generation | [node/network/topology.md](node/network/topology.md#slots) |
| admission (network) | One lifetime of one run's permission to use the network, named by a mark | [node/network/enforcement.md](node/network/enforcement.md) |
| mark | A 32-bit socket mark, unique within a network epoch, that names an admission | [node/network/enforcement.md](node/network/enforcement.md) |
| policy table | The node's one static `nf_tables` table in the host's own namespace: nothing of the hub passes the host, and no egress worker sends to a denied address | [node/network/enforcement.md](node/network/enforcement.md) |
| deny set | The addresses a node denies every guest, which no policy overrides | [node/network/enforcement.md](node/network/enforcement.md) |
| egress worker | A process, under the network account, that owns the intercepted TCP and UDP flows of a bounded group of VM executions | [node/network/egress-workers.md](node/network/egress-workers.md) |
| owner ingress | The data-plane listener of the network process; the final authority on whether the node holds a sandbox | [node/network/ingress.md](node/network/ingress.md) |
| ticket | The Ed25519-signed capability that names one sandbox, a profile, a port and an expiry | [contracts/tickets.md](contracts/tickets.md) |
| `not_here` | The marked `421` with which owner ingress says that the node does not hold the sandbox | [node/network/ingress.md](node/network/ingress.md) |
| SDK route | The route of the network process to the guest's E2B daemon | [contracts/e2b-facade.md](contracts/e2b-facade.md#the-sdk-route-of-the-owner-node) |
| slot generation | One use of a network slot: its conntrack zone, generation mark, transit addresses and listener port, given out again only after the sweep | [node/network/topology.md](node/network/topology.md#slots) |

## VMM and guest

| Term | Definition | Page |
|---|---|---|
| backend | One VMM implementation behind the driver interface: `firecracker`, `cloud-hypervisor` or `simulated` | [vmm/README.md](vmm/README.md) |
| process pool | Pre-spawned, unconfigured VMM processes with a listening API socket | [vmm/README.md](vmm/README.md#process-pool) |
| CPU template | A normalized CPU feature set, named by its content digest | [vmm/jail.md](vmm/jail.md#cpu-templates) |
| jail | What confines one VMM: its account, cgroup leaf, seccomp filter, filesystem ruleset and network slot | [vmm/jail.md](vmm/jail.md) |
| tools drive | The read-only drive every Linux guest boots its init, agent and tools from | [guest/boot-contract.md](guest/boot-contract.md#tools-drive) |
| guest wire | The length-prefixed protobuf framing of the guest agent's protocol | [contracts/guest-wire.md](contracts/guest-wire.md) |
| readiness gate | The node's wait for the agent of a started or restored guest | [guest/linux-agent.md](guest/linux-agent.md#readiness) |
| hook | Template code the guest agent runs at one point: `before_checkpoint` or `after_restore` | [guest/linux-agent.md](guest/linux-agent.md#hooks) |
| envd | The pinned upstream E2B SDK daemon in a guest | [contracts/e2b-facade.md](contracts/e2b-facade.md#the-guest-daemon-envd) |
| memory guard | The agent thread that ends a process before the kernel would at the workload's limit | [guest/linux-agent.md](guest/linux-agent.md#memory-guard) |
| PVM | Pagetable-based Virtual Machine: a KVM module that serves `/dev/kvm` on a host without hardware virtualization | [vmm/host-qualification.md](vmm/host-qualification.md#hosts-without-hardware-virtualization) |
| agent disk | The tools image of a Windows or macOS guest: a FAT32 disk the guest runs its agent from | [guest/boot-contract.md](guest/boot-contract.md#agent-disk) |

## The sentry: processes, threads and the enter

| Term | Definition | Page |
|---|---|---|
| address space switcher | A guest kernel change that runs a sentry thread in an application address space and returns it to the sentry at each system call, fault or signal | [sentry/switcher.md](sentry/switcher.md) |
| application address space | The address space of one process the sentry runs; it maps nothing of the sentry | [sentry/switcher.md](sentry/switcher.md) |
| spare space | The address space with nothing mapped through which every sentry thread maps its shared pages, and on which the FPU requests run | [sentry/platform.md](sentry/platform.md#the-spare-space-and-the-vdso-place) |
| tenant thread | A thread of a process that the sentry runs; it runs on one sentry thread at a time | [sentry/architecture.md](sentry/architecture.md#threads) |
| sentry thread | A guest kernel thread of the sentry process; the worker pool gives one to each tenant thread | [sentry/architecture.md](sentry/architecture.md#threads) |
| test host | The in-memory implementation of the sentry's two platform interfaces on which its kernel crate's unit tests run | [sentry/architecture.md](sentry/architecture.md#the-test-host) |
| sharing slot | A lock around a reference to a shared, locked value, held only to copy the reference; a `clone` flag shares the value, and an `unshare` or an exec replaces the reference | [sentry/architecture.md](sentry/architecture.md#state-objects) |
| progress word | A thread's atomic word of its count of enters (bits 32 to 63) and its "in application" bit, written only by the thread | [sentry/architecture.md](sentry/architecture.md#the-thread) |
| park word | A thread's atomic word of its wait state: empty, notified, parked or polling | [sentry/architecture.md](sentry/architecture.md#waiting-waking-and-interruption) |
| timed wait | A wait with a deadline. Where its guest-kernel call arms the timer with the timer slack (a sleep, a futex wait, a semaphore operation, and a poll, a signal wait or `io_getevents` with a timeout that is not zero), a timed wait whose end passed before any sleep timed it sleeps once for the thread's slack | [sentry/architecture.md](sentry/architecture.md#waiting-waking-and-interruption) |
| work word | A thread's atomic word of its seccomp mode (the low byte) and its trace bits (bits 8 to 11) | [sentry/architecture.md](sentry/architecture.md#the-thread) |
| kick | The switcher's request that brings a thread out of its application address space; it is no signal for the guest kernel | [sentry/platform.md](sentry/platform.md#guarded-enters-and-kicks) |
| stops the sentry | Ends the sentry by a panic: the panic hook writes the `panic` record of the log and calls `_exit(134)`, and every tenant process ends with the sentry; "stops the start" is a start failure with status 1 | [sentry/architecture.md](sentry/architecture.md#waiting-waking-and-interruption) |
| carried call | A system call the sentry checks and leaves for the switcher to run in the guest kernel at the thread's next enter, so a success needs no exit | [sentry/platform.md](sentry/platform.md#carried-calls) |
| least count | The count, in the thread's page field `call_least`, below which an enter gives a carried call's result back to the sentry instead of to the application | [sentry/platform.md](sentry/platform.md#carried-calls) |
| hold (of a descriptor number) | A reference that keeps a real descriptor's number taken with no access to its file, from the dispatch that arms a carried call to the enter that runs it | [sentry/platform.md](sentry/platform.md#held-descriptor-numbers) |
| placeholder | The switcher's file that holds a closed descriptor number while a thread's enter may still name it; a call that meets it is not run | [sentry/switcher.md](sentry/switcher.md#the-placeholder) |
| retire (a descriptor number) | Put the placeholder on a held number whose file's last owner went, with one `dup3`, so the number is never free | [sentry/platform.md](sentry/platform.md#held-descriptor-numbers) |
| copied argument | An argument behind a pointer that the switcher copies into the thread's page at a call's exit, as the argument-copy table names it, so the handler reads it with no request | [sentry/system-calls.md](sentry/system-calls.md#argument-copies) |
| answer at the thread's return | A result that a handler leaves in the thread's page as its last step, which the switcher writes into the application at the next enter: at most 4 ranges and 2,048 bytes | [sentry/platform.md](sentry/platform.md#results-that-land-at-the-enter) |
| answered call | A call the switcher answers itself without leaving to the sentry: `getpid`, `gettid`, `sched_yield`, an uncontended private futex wake, `read`, `pread64`, `lseek` and `fstat` of a regular file that the pages of numbers name, and `write` to a sink | [sentry/switcher.md](sentry/switcher.md#answered-calls) |
| pages of numbers | The pages of an address space that hold one number slot for each descriptor number of the application; the sentry writes them with no request, and the switcher answers file calls and the writes of a sink from them | [sentry/switcher.md](sentry/switcher.md#the-pages-of-numbers) |
| number slot | One 64-bit word of the pages of numbers: 0 for nothing, else a serial in bits 20 to 63 and, in bits 0 to 19, the sentry's descriptor plus one or `0xFFFFF` for a sink | [sentry/switcher.md](sentry/switcher.md#the-pages-of-numbers) |
| serial (of a number slot) | Bits 20 to 63 of a number slot: a number the sentry never gives two slots, so two equal reads of a slot prove one file | [sentry/platform.md](sentry/platform.md#pages-slots-and-serials) |
| sink | A descriptor number whose number slot names the sentry's `/dev/null`: the switcher answers its `write` with the count and reads no byte | [sentry/platform.md](sentry/platform.md#sinks) |
| direct count | One byte of an open file that counts its calls, or a sink's writes, up to 8, then holds 8 (it may have a number slot) or 255 (never) | [sentry/platform.md](sentry/platform.md#when-a-table-takes-the-pages-and-names-a-file) |
| units (of a descriptor table) | The count a descriptor table keeps while it has no pages of numbers: an open of a regular file adds 2, an ask for a number slot 3; at 64 the table takes the pages | [sentry/platform.md](sentry/platform.md#when-a-table-takes-the-pages-and-names-a-file) |
| descriptor room | The 1,024 numbers the guest kernel's descriptor table of the sentry holds from before its first thread, so no growth of the shared table waits a grace period | [sentry/platform.md](sentry/platform.md#the-room-of-the-descriptor-table) |
| kinds (of a file or a call) | The bit set (Unix 1, Internet 2, pipe 4, every 128) of the files through which a call can make a file with `O_ASYNC` signal | [sentry/platform.md](sentry/platform.md#kinds-and-the-look-after-a-call) |
| round (of the watcher) | One take and dispatch of the watcher's events under its "taking" lock, while its round counter is odd | [sentry/platform.md](sentry/platform.md#kinds-and-the-look-after-a-call) |
| wear (a file identity) | Set a sentry thread's filesystem IDs, groups and file capabilities to a tenant thread's, so the guest kernel decides each file right | [sentry/platform.md](sentry/platform.md#wearing-a-file-identity) |
| killable sleep | A sleep of the guest kernel that only a fatal signal ends (Linux's `TASK_KILLABLE`), such as a read of NFS whose server does not answer | [sentry/platform.md](sentry/platform.md#the-end-in-a-threads-place) |
| end in a thread's place | The end of a thread in a killable sleep in its application, which another sentry thread makes while the thread sleeps | [sentry/platform.md](sentry/platform.md#the-end-in-a-threads-place) |
| end word | A thread's atomic byte that says who makes its end: free 0, held 1, elsewhere 2, claiming 3 | [sentry/platform.md](sentry/platform.md#the-end-in-a-threads-place) |
| claim (of an end) | The two-look compare-and-exchange of a thread's end word from free through claiming to elsewhere, which lets another thread make its end | [sentry/platform.md](sentry/platform.md#the-end-in-a-threads-place) |
| later-look thread | The plain sentry thread, at most one a process, that goes on looking 1 ms to 1 s apart for a thread of an ending process that starts a killable sleep after the first looks | [sentry/platform.md](sentry/platform.md#the-end-in-a-threads-place) |
| old address space (of an exec) | The address space a thread left at an exec, which it keeps off the exec's path until its first wait, its end or the sweep | [sentry/platform.md](sentry/platform.md#an-execs-old-address-space) |
| old-space slot | A thread's lock around the old address space of its exec, beside the exec's monotonic time in an atomic word that is 0 while it keeps none | [sentry/platform.md](sentry/platform.md#an-execs-old-address-space) |
| sweep (of old address spaces) | The pass of the end-wait thread, at the expiry of one absolute `CLOCK_MONOTONIC` timer, that ends each old address space 10 ms after its exec | [sentry/platform.md](sentry/platform.md#an-execs-old-address-space) |
| end-wait thread | The sentry thread that waits for the end of the first process and runs each sweep; it serves no request and runs no tenant | [sentry/platform.md](sentry/platform.md#an-execs-old-address-space) |
| credential guard | A process's lock with no data, held from an exec's credential decision to its swap of the address map, and over the check of an attach and of `process_vm_readv` and `process_vm_writev` | [sentry/architecture.md](sentry/architecture.md#decisions-that-take-one-step) |
| credential ID | A 64-bit number that names a thread's credentials: a new thread of the same process shares it; any other new task, a change of credentials that changes anything and every exec take a new one; `linkat` with `AT_EMPTY_PATH` compares the opener's with the caller's | [sentry/memory-and-processes.md](sentry/memory-and-processes.md#processes-and-threads) |
| attention flag | A process's atomic flag, true exactly while the process is exiting, a thread's exec is in progress, or a stop is stopping or stopped; a thread's look at its signals takes the state lock only while it is set | [sentry/architecture.md](sentry/architecture.md#the-process) |
| refusal kind | One of the nine counted kinds of request that the sentry refuses by a rule of its own | [sentry/architecture.md](sentry/architecture.md#refusals) |
| lock class | The type that a lock guards, or a name given to a lock that is no mutex: one node of the lock-order record | [sentry/architecture.md](sentry/architecture.md#the-lock-order-record) |
| change source | A counter and a list of weak watches from which a poll of a `/proc` file or of a view's mounts reports a change | [sentry/architecture.md](sentry/architecture.md#change-notification) |
| lookup of many | The lookup of the files of a `poll` or `select` of more than 4 descriptors together, under one hold of the table's lock for each 256 | [sentry/architecture.md](sentry/architecture.md#the-threads-context) |
| held thread | A thread other than the first that ended while traced: its trace keeps it for the tracer's wait, and it counts against the bound of tasks | [sentry/signals-and-time.md](sentry/signals-and-time.md#ptrace) |
| read right | The ptrace read access that a call or a `/proc/<pid>` file needs of its target: by real IDs with the attach right's rule (`get_robust_list`, `setns` by a pidfd), or by filesystem IDs for the files of `/proc/<pid>` at their lookup | [sentry/signals-and-time.md](sentry/signals-and-time.md#ptrace) |
| timer quota | The count of POSIX timers of each user, bounded by the creating process's soft `RLIMIT_SIGPENDING` | [sentry/signals-and-time.md](sentry/signals-and-time.md#the-timer-quota) |
| adjust rule | The rule that keeps each read of a thread's user and system time from giving less of either than the read before | [sentry/signals-and-time.md](sentry/signals-and-time.md#cpu-time-that-never-goes-back) |

## The sentry: memory, files, network and I/O

| Term | Definition | Page |
|---|---|---|
| memory watch | The sentry thread that reads its cgroup's memory files and ends one tenant process before the guest kernel's OOM killer ends the sentry | [sentry/memory-and-processes.md](sentry/memory-and-processes.md#the-memory-watch) |
| held memory | Memory the guest kernel cannot reclaim without ending a process: `anon + shmem + max(kernel - slab_reclaimable, kernel_parts)` | [sentry/memory-and-processes.md](sentry/memory-and-processes.md#one-look) |
| wall (memory watch) | The memory watch's cause when held memory plus the margin reaches the soft limit, or a charge reached the hard limit | [sentry/memory-and-processes.md](sentry/memory-and-processes.md#the-judge) |
| churn | The memory watch's cause when file pages fault back in at least `max(1,024, file pages / 4)` a second for three looks in a row | [sentry/memory-and-processes.md](sentry/memory-and-processes.md#the-judge) |
| gap (memory watch) | The least time, 2 s, between two ends of the memory watch, lifted when the memory comes back | [sentry/memory-and-processes.md](sentry/memory-and-processes.md#the-loop) |
| memory soft limit | `memory.high` of the sentry's cgroup, a sixteenth below the hard limit, where the guest kernel holds an allocator back so the memory watch can act | [sentry/integration.md](sentry/integration.md#the-memory-soft-limit) |
| populate | Fault a range of a mapping in (`MAP_POPULATE`, `MADV_POPULATE_READ`, `MADV_POPULATE_WRITE`); not a node's fill | [sentry/memory-and-processes.md](sentry/memory-and-processes.md#populating-a-range) |
| data mapping | A private mapping with write protection that is not `[stack]`, which `RLIMIT_DATA` counts | [sentry/memory-and-processes.md](sentry/memory-and-processes.md#the-limit-of-data) |
| locked pages, room (of locked pages) | The pages of an address map whose mappings carry the lock mark (the kernel's `locked_vm`), and the bound on them: the caller's soft `RLIMIT_MEMLOCK` in pages, with no bound for a caller with `CAP_IPC_LOCK` | [sentry/memory-and-processes.md](sentry/memory-and-processes.md#memory-calls) |
| view | A mount namespace of the sentry: the mounts its processes see, served from copies of the real mounts in the sentry's root | [sentry/files-and-paths.md](sentry/files-and-paths.md#mount-views) |
| view mount | One mount of a view: a real mount (a directory or one file of the guest) or a sentry tree | [sentry/files-and-paths.md](sentry/files-and-paths.md#mount-views) |
| guest mount (of a view mount) | The guest kernel's mount that holds a view mount's `ro` and `noexec` | [sentry/files-and-paths.md](sentry/files-and-paths.md#the-guest-mount-of-a-view-mount) |
| view scope | The resolve flags `RESOLVE_BENEATH`, `RESOLVE_NO_XDEV`, `RESOLVE_NO_MAGICLINKS` and `RESOLVE_NO_SYMLINKS` of every open the sentry makes below a mount root or an anchor | [sentry/files-and-paths.md](sentry/files-and-paths.md#path-resolution) |
| walk's floor | The directory below which the sentry's walk never goes: the chroot root, a detached tree's root, or the directory under a resolve scope | [sentry/files-and-paths.md](sentry/files-and-paths.md#path-resolution) |
| launcher | The process that starts a sentry and gives it its binds, its descriptors and its control channel: the guest agent, the OCI runtime, or the caller of a start with a program (`--exec`) | [sentry/confinement.md](sentry/confinement.md#start-order) |
| bind (of a launcher) | A directory or one file that a launcher gives the sentry at a place of the view; the sentry takes a copy of its mount and mounts no filesystem of its launcher | [sentry/confinement.md](sentry/confinement.md#the-command-line) |
| bind point | A directory of a shared mount of the launcher's own, of which the sentry holds a read-only slave copy, so each bind the launcher makes below it later reaches the sentry | [sentry/confinement.md](sentry/confinement.md#the-command-line) |
| launcher-held mount | A mount that the launcher binds below its bind point while the sentry runs (`AddBind`), or a bind of such a mount: the sentry makes no copy of it. A launcher bind of a directory or of one file given at the start is a copy, never launcher-held | [sentry/files-and-paths.md](sentry/files-and-paths.md#the-guest-mount-of-a-view-mount) |
| floor (of a mount) | The `ro` and `noexec` attributes that the broker never clears of a guest mount, keyed by its unique mount ID | [sentry/confinement.md](sentry/confinement.md#the-floor) |
| scratch tmpfs | The sentry's own tmpfs that holds the mount points of tenant `tmpfs` mounts and of copies, and the directories of tenant `ramfs` mounts | [sentry/files-and-paths.md](sentry/files-and-paths.md#scratch-directories) |
| trash | The list of scratch names whose last mount dropped, emptied in the sentry's own identity | [sentry/files-and-paths.md](sentry/files-and-paths.md#scratch-directories) |
| seen set | The mounts a lookup from a directory's descriptor meets where a later mount covers a place above the directory | [sentry/files-and-paths.md](sentry/files-and-paths.md#lookups-in-a-view) |
| top-link hint | One of four words that name a link right below `/` that a walk found | [sentry/files-and-paths.md](sentry/files-and-paths.md#path-resolution) |
| namespace mount | The view mount that a bind of a namespace's file makes; it holds the namespace | [sentry/files-and-paths.md](sentry/files-and-paths.md#namespace-files) |
| busy (mount) | A mount below which a thread of the same view has its working directory or root, or an open file's path lies; an unmount without `MNT_DETACH` answers `EBUSY` | [sentry/files-and-paths.md](sentry/files-and-paths.md#unmount-pivot-and-chroot) |
| busy mount point | A mount point, which no `rmdir`, `unlink` or rename moves (`EBUSY`) | [sentry/files-and-paths.md](sentry/files-and-paths.md#name-changes) |
| tenant tree | The template's root at `/run/agentrun-tenant` in a sentry guest, which the agent prepares and passes as the view's `/` | [sentry/integration.md](sentry/integration.md#detection-and-the-tenant-tree) |
| tenant's range | The guest's IDs 100,000 to 165,535, to which a tenant's IDs 0 to 65535 map in a user namespace of its own | [sentry/integration.md](sentry/integration.md#the-user-namespace) |
| tenant with no root, one user | A tenant whose start says `tenant_root: false`: one user with no capability, and a sentry that runs as that user with none | [sentry/integration.md](sentry/integration.md#the-tenant-with-no-root) |
| waiter (confinement) | The sentry's parent after the confinement's fork: it waits for the sentry, holds `CAP_KILL` alone, and is the process a launcher kills to stop the sentry | [sentry/confinement.md](sentry/confinement.md#the-waiter) |
| held gate | The one-answer channel of a process that a `Spawn` with `held` makes: after the load the process waits on it until a `Release` opens it, and a gate dropped unopened ends the process as killed by `SIGKILL` | [sentry/confinement.md](sentry/confinement.md#control-channel) |
| tied process | A process that a `Spawn` with `tied` made: when the control connection that spawned it closes, the sentry drops its held gate, if it has one, and kills it | [sentry/confinement.md](sentry/confinement.md#the-server) |
| maker | The sentry's end of the channel to the process that makes what the confined sentry may not: its own broker, or the launcher's factory (`--netns-factory-fd`); it makes network namespaces, tenant `tmpfs` mounts and the guest copies of view mounts | [sentry/network-and-ipc.md](sentry/network-and-ipc.md#the-broker) |
| broker | The sentry's own maker, started before the confinement: it makes network namespaces and their helpers, each tenant `tmpfs` and each copy of a mount of a tenant's view | [sentry/network-and-ipc.md](sentry/network-and-ipc.md#the-broker) |
| helper (of the broker) | A child of the broker that holds one network namespace the broker made and makes that namespace's sockets | [sentry/network-and-ipc.md](sentry/network-and-ipc.md#the-broker) |
| credential token | An empty memfd, one for each sender identity (PID, uid, gid), sent as the last `SCM_RIGHTS` descriptor so the receiving sentry can name the sender | [sentry/network-and-ipc.md](sentry/network-and-ipc.md#sender-identity) |
| former token | A credential token that left the table of 256 senders and stays open, up to 1,024, so a message in flight still names its sender | [sentry/network-and-ipc.md](sentry/network-and-ipc.md#sender-identity) |
| file token | The write end of a pipe that travels in place of a file between two sockets of the sentry, while the sentry keeps the read end with the open file | [sentry/network-and-ipc.md](sentry/network-and-ipc.md#descriptor-passing) |
| file in flight | An open file that a file token holds while its message waits in a queue | [sentry/network-and-ipc.md](sentry/network-and-ipc.md#files-in-flight) |
| look (of file tokens) | One pass of the sentry over all file tokens, which drops the tokens of files that no process can receive | [sentry/network-and-ipc.md](sentry/network-and-ipc.md#files-in-flight) |
| unheld socket | A Unix socket whose open file no holder holds but file tokens | [sentry/network-and-ipc.md](sentry/network-and-ipc.md#files-in-flight) |
| reached socket | An unheld socket that a token of a held or unknown queue names, or that a reached socket's queue names | [sentry/network-and-ipc.md](sentry/network-and-ipc.md#files-in-flight) |
| Unix half | The sentry's record of one end of a Unix socket: stream flag, passcred, peer, token count and unread sender | [sentry/network-and-ipc.md](sentry/network-and-ipc.md#sockets) |
| shared port | An entry of a network namespace the broker made, which keeps one owner for the sockets bound with `SO_REUSEPORT` to one port | [sentry/network-and-ipc.md](sentry/network-and-ipc.md#network-namespaces) |
| ping range | The groups that may make an ICMP echo socket in a network namespace | [sentry/network-and-ipc.md](sentry/network-and-ipc.md#sockets) |
| query socket | An IPv4 datagram socket of a network namespace the broker made, made once by its helper, that serves the interface `ioctl` requests of the namespace's Unix sockets | [sentry/network-and-ipc.md](sentry/network-and-ipc.md#network-namespaces) |
| device-event socket | A `NETLINK_KOBJECT_UEVENT` socket that the sentry serves as a route socket that joins no group and receives nothing | [sentry/network-and-ipc.md](sentry/network-and-ipc.md#route-netlink) |
| creator uid (IPC) | The filesystem uid of the process that made an IPC namespace (0 for the first); it owns the namespace's directory of POSIX queues, so it may unlink any queue there | [sentry/network-and-ipc.md](sentry/network-and-ipc.md#ipc) |
| gives a splice, takes a splice | Whether the kernel's file of the same kind has `splice_read` or `splice_write`; the sentry refuses a transfer through a file that the kernel would refuse | [sentry/io-and-pseudo-files.md](sentry/io-and-pseudo-files.md#splice-tee-sendfile-and-copy_file_range) |
| end-of-file mark | A position in a terminal's queue beside its input at which a canonical read ends with no byte | [sentry/io-and-pseudo-files.md](sentry/io-and-pseudo-files.md#terminals) |

## The sentry: gates, measurements and the OCI runtime

| Term | Definition | Page |
|---|---|---|
| census | The sentry's differential workload run: each workload natively, then in the sentry, compared by status and output | [sentry/gates.md](sentry/gates.md#the-census) |
| soak (of a census workload) | The part of the gate that runs each workload a change adds or changes and compares its output for 30 rounds in both modes; each round must pass | [sentry/gates.md](sentry/gates.md#the-soak-of-a-changed-workload) |
| run again | A rerun of named parts of an earlier final regression with that run's own builds, scripts and soak list | [sentry/gates.md](sentry/gates.md#the-driver) |
| sentry-only | A workload or a test that runs only in the sentry, with no native result: it gets no verdict against native | [sentry/gates.md](sentry/gates.md#the-runtime-suites) |
| flaky (census verdict) | The sentry passed in some rounds and failed in others: the gate names it and does not fail on it, and a soak fails on it | [sentry/gates.md](sentry/gates.md#the-census) |
| free lines, fixed lines | A workload's lines that need only be the same in two native runs, against the lines a page states exactly, because a known difference matches them or each pins one rule of the guest kernel | [sentry/census-probes.md](sentry/census-probes.md#the-pages) |
| way to name a file | One of the 12 forms in which a call of the matrix of mount rules names its file: a path, the working directory, a directory's descriptor, a link, `..`, a link of `/proc`, `AT_EMPTY_PATH`, a descriptor and their variants | [sentry/census-probes-mount-rules.md](sentry/census-probes-mount-rules.md#the-ways-to-name-a-file) |
| control (of a case) | A case of a probe whose answer the probe's own setup fixes, so it shows that the setup worked | [sentry/census-probes-mount-rules.md](sentry/census-probes-mount-rules.md#notation) |
| static check of coverage | The check of the source that holds each call of the sentry's table to a row of the matrix of mount rules or to an exemption with its reason | [sentry/census-probes-mount-rules.md](sentry/census-probes-mount-rules.md#the-static-check-of-coverage) |
| identity check | The look of the guest at a serving sentry of a tenant with no root: its IDs, its capability sets and `no_new_privs` | [sentry/census-probes.md](sentry/census-probes.md#the-census-of-a-tenant-with-no-root) |
| round trip | One exit of a call to the sentry and the next enter | [sentry/costs.md](sentry/costs.md#what-one-call-costs-past-native) |
| round-trip floor | What one round trip costs past native: a call that the sentry serves itself costs at least that, whatever the call | [sentry/costs.md](sentry/costs.md#what-one-call-costs-past-native) |
| floor cases | The fixed list of the 58 cases of the group `calls` that the table of times past native marks `floor`; a later run reads the median of the round-trip floor over these cases by name | [sentry/costs.md](sentry/costs.md#what-one-call-costs-past-native) |
| time past native | A call's time in the sentry less its native time, by which the group `calls` is read instead of by a ratio | [sentry/costs.md](sentry/costs.md#what-one-call-costs-past-native) |
| kept baseline | The saved native and gVisor results of every case of the performance comparison, which later runs read instead of measuring those arms again | [sentry/costs.md](sentry/costs.md#measurement-rules) |
| calibration case, `native_now` | One of the four cases `null_call`, `stat`, `open_close` and `fork_exec`; `native_now` is their native run in the boot of a run that takes native from the kept baseline | [sentry/costs.md](sentry/costs.md#measurement-rules) |
| calls program | The static C program of the group `calls` that runs one call or a small pair N turns and prints the time of one turn | [sentry/bench-cases.toml](sentry/bench-cases.toml) |
| keeper | The OCI runtime's own small process that holds a pod's namespaces in place of `pause` | [sentry/oci.md](sentry/oci.md#the-keeper) |
| place (OCI) | The destination of a mount, or the working directory, as the links of the container's root resolve it: the path that the OCI runtime makes and passes to the sentry | [sentry/oci.md](sentry/oci.md#places-and-the-working-directory) |
| holder (of a working directory) | The longest place of a bind or a tmpfs that is the working directory or a directory above it, or `/` | [sentry/oci.md](sentry/oci.md#places-and-the-working-directory) |
| creating, unfinished | The states of a container record whose `create` started the sentry and waits for it, and of one whose `create` recorded no sentry yet | [sentry/oci.md](sentry/oci.md#state) |
| mount area | The private place in which a launcher keeps the real mounts it gives one sentry: the agent's for its sentry, and the private tmpfs `mnt/` of an OCI container's state directory | [sentry/oci.md](sentry/oci.md#mounts) |
| settle commands | The commands, run as root, that the node runs in a startup build before the snapshot; a guest of a tenant with no root refuses them | [sentry/integration.md](sentry/integration.md#the-tenant-with-no-root) |

## Contracts and engineering

| Term | Definition | Page |
|---|---|---|
| contract | A format that two components of different builds, or a component and a stored object, both read | [contracts/README.md](contracts/README.md) |
| golden vector | A committed sample of a contract with its expected decode or refusal | [vectors/README.md](vectors/README.md) |
| node channel | A Unix-socket channel between two processes of one node, versioned `major.minor` | [contracts/node-channels.md](contracts/node-channels.md) |
| kill point | A named step at which a test kills a process | [implementation/fault-injection.md](implementation/fault-injection.md) |
| usable (a create) | The point where a created sandbox's application answers its own template's ID through its service, after the node's answer, the agent's readiness and a command through the application | [implementation/benchmarks.md](implementation/benchmarks.md#populations) |
| start bound | The starts lane: the one bound on the guests a node starts at once, whatever entry asked | [node/control-process.md](node/control-process.md#threads-and-bounds) |
| drill | An acceptance run that starts real nodes on a Linux/KVM host under names of its own | [implementation/test-strategy.md](implementation/test-strategy.md) |
| deviation | A choice of AgentRun that differs from sandbox-lab's current behavior, recorded with its evidence | [decisions/register.md](decisions/register.md#deviations-from-sandbox-lab) |
