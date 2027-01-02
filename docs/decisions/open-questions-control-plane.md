# Open questions: the cell

| Field | Value |
|---|---|
| Status | Register. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The gaps the cell's lifecycle, warm stock and registered starts met, with the reading each took |
| Owner area | decisions |
| Depends on | [decisions/open-questions.md](open-questions.md), [decisions/register.md](register.md) |

A part of [open-questions.md](open-questions.md). Each entry is a gap or a conflict that an implementation step met in this design; **Meanwhile** or **Reading taken** names what the implementation does until the owning page decides it.

## Found while building the cell's lifecycle and stock

### A template registration's manifest digest and runtime

[control-plane/templates.md](../control-plane/templates.md#registration) checks "the inline manifest against `manifest_digest`" and refuses a
backend "the guest runtime's profile does not run", but names neither the digest's bytes nor where the runtime is read. **Reading taken**:
the digest is SHA-256 over the manifest's canonical JSON; the runtime is the one the root's disk chain document names, which the registration
carries in `runtime` since the manifest names that document only by its digest; the virtual size is the manifest's `virtual_size`, else 0. A copy is a UUIDv7 (32 hexadecimal digits) and an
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
**Reading taken**: the planner of every other start lays the children out one after the other, each with the room of those before it
taken ([control-plane/scheduling.md](../control-plane/scheduling.md#what-each-replica-keeps)); a child names at most 3 nodes, and the
parent's node last where no strict `spread` forbids it. A snapshot is a fork of no children that always publishes: it completes once its artifact is ready and fails with the fork source's own
error or `publication_failed`. Its operation's result names `artifact_id`, and a fork's also names `sandbox_ids` (the children that
started), where the store recorded no result. A fork source's `disposition_url` names the node by its ID (`node://<node_id>/…`).

### An archived resume's targets

[lifecycle/archive.md](../lifecycle/archive.md#archived-resume) and
[control-plane/scheduling.md](../control-plane/scheduling.md#what-each-replica-keeps) rank the targets of a start that reads a checkpoint: an archived resume, a migration's
target, a handoff's next candidate and the restore of a replica. **Reading taken**: one function serves the four. It passes over a node the
placement step states is not placeable, or has no free sandbox slot, network slot, vCPUs, memory or sold disk for the guest, and a node
that states a class (CPU template, restore format) the checkpoint's memory does not restore on. The rest rank calm pressure first, then a
decoded image, then the node the sandbox left, then the most guests of the size that still fit, then free memory; a node with no facts yet
ranks last and its own ledger answers. At most 3 are tried. Not built: the fault board's band as the first key, the debit of this replica's
own plans before the next report, template locality and the agent wire. A migration takes the first target alone and records it with the
operation; one its target refuses ends `no_target`, and the evacuation sweep starts it again over fresh facts after 60 s, or after half of the time that is left where that is less.

An archived resume runs each attempt within the caller's request (180 s) rather than in a detached task; a target that refuses before any
effect is reverted and the next tried at a higher tenancy; one whose outcome is unknown leaves the anchor pending for the settler and
answers `503 restoring`. The restored run's execution is the derived execution of the attempt, which the node takes from the request, so a
replay of the resume on the target answers the run (the same digest) or `idempotency_conflict`.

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
taken**: a registration's manifest is rebuilt into its one encoding (`Manifest::from_json`: members in any order, an absent `parent` read as
its `null`, as canonical JSON drops it), and a value that is no artifact manifest is refused. **Resolved in `specs/`**: the registration
carries the root's disk chain document as text (`TemplateRegistration.chain`), since a document's bytes are its one spelling and its digest
is of them; the size that each start of the version is charged at least, its runtime and its layers are read from it. A node refuses a
start below its template's disk.

### The VM of a registered template, and the tools pool

[guest/boot-contract.md](../guest/boot-contract.md#tools-releases-and-pins) has every boot of a registered version take its pinned image
and kernel, and the node build the VM. **Reading taken**: the node keeps a guest base from its file (the backend's kernel and base command
line, the machine's default size, the disks' access-time mode), built whether or not `vmm.tools_drive` is named. An overlay root boots a
guest of the root's runtime (else the node's Linux runtime) on the pinned tools drive and, where the version pins one, its kernel (else the
node's); a guest of another architecture than the node's is `node_infeasible`. A whole disk boots its runtime's firmware on the pinned agent
disk with no kernel; the driver's description check refuses a backend that boots none. The root and each image are decoded into the
decoded store by their assembly; the pool keeps each pinned file as `<data dir>/tools/<hex>.img`, fetched at its copy, hashed before it is
placed and made `0444`; a held template's start reads no document. Every boot records its tools image's digest on the row, which the
facade reads. The push owner of a node that reads an origin holds, one file at a time, the pushed images and kernels its guests boot (its
architecture; for a kernel, also its backend) whose release names a copy, and every pushed toolkit image; once a push's files were each
tried, and every 10 minutes, it removes each pool file and toolkit image older than an hour that neither the push nor a target's pins name
(whatever architecture), that no row of the node that has not ended names and that is not the node's configured drive or kernel (by inode).
A push carrying no `tools` (or no `toolkits`) list lets nothing of that store go. **Meanwhile**: a restore whose checkpoint names an
evicted drive outside any row fails rather than fetching it again (the checkpoint names no copy); a registered start carries no
application, no sentry and no hooks (the cell sends none of the version's start yet); a replica learns a new release at its next policy
poll, not at the registration's read-back.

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

### The copy of a toolkit's image

[node/toolkits-and-exports.md](../node/toolkits-and-exports.md#distribution) has every fetch of an image read the durable origin, and a
build stores the image as a physical copy whose key it answers as `origin`
([open-questions-node.md](open-questions-node.md#a-toolkit-builds-fetch-formats-and-stored-copy)), while an origin is read only at a
physical copy ([artifacts/remote-reads.md](../artifacts/remote-reads.md)) and a push, a mount and an export named the image by digest and
size alone: only the node that built an image could serve it, and every other node's push owner, warm-up, start and export failed with
"no known copy on the origin". **Resolved in `specs/`**: `StoreToolkit`, `PushedToolkit`, `NodeToolkitMount` and `NodeExportRequest` carry
`copy`, the copy of the key the build answered; the store reads it from the toolkit's `origin`, the API server hands it from its catalog
to each start and export, and a node keeps it in the sandbox's row with the mount or export, so a restore of the row elsewhere fetches
the image at the same copy. A node fetches `objects/<digest>.<copy>`, checks the digest and keeps the image by digest; an image it
holds needs no copy. Rejected: a listing of the origin by the digest's prefix at each fetch, which needs no wire field but puts a list
request and the origin's list permission on a start's path. **Meanwhile**: `NodeExport` and a publication root's `toolkits` name no copy
of their own (a restore of a published checkpoint with toolkit mounts on a node that does not hold the image reads the copy the captured
mount carried, not one the root's `copies` binds), and a toolkit settled before this names no copy unless its `origin` is the key of
a copy of its digest.

## Found while running the remaining acceptance vectors on the simulated backend

### Frozen stock in the warm controller

A profile's `frozen_count` was stored but never planned, so the controller built every sandbox as running stock. **Reading taken**: a
profile keeps `count - frozen_count` running sandboxes under its running key and `frozen_count` local checkpoints under the frozen key.
The frozen key is the domain key's frozen form, or the running text with `:frozen`, as the API servers derive it. Both keys are the
profile's, so neither is retired as an orphan. A `frozen_count` above `count` is taken as `count`. A warm build of stock now answers
the stock's ID. It used to read the stock's record through the public conversion, which refuses a warm record.

### Strays and a take whose caller left

Placement emitted strays (a ready sandbox an operation went on without), but nothing killed them. **Reading taken**: each API replica
reaps its own strays. It kills the sandbox at its node under the idempotency key `stray-<operation>`, asks up to 8 times with a backoff
doubling to 2 s, and stops once the incarnation is no longer admitted. Its runs died with it. A take is sent to its node on a task of
its own, so a caller that leaves does not cancel it at the node. Where nobody receives the answer, the sandbox it took is killed the same
way (V03 (d)). V03 (e) reads "after step 7" as after the take's answer: a caller that leaves after it ends nothing.

### The failure of an archived pause

The operation of an archived pause whose publication failed ended `publication_failed` as retryable. **Reading taken**: it is not
retryable, as [contracts/errors.md](../contracts/errors.md) states. The node names `publication_failed` for every attempt whose
publication did not publish (failed, cancelled or lost), because the archive failure has no value for a passing cause. A design answer
would add one (`artifact_unavailable`), which is a wire change.

### The delayed collector's touches

V19 expects `agentrun_condemned_object_touches_total` to stay 0 on every node. The node exports no such counter, so the harness checks
the copies and the records instead: K.c1 is gone, the late delete answers absent, and K.c2 backs the ready record. **Meanwhile**: no
counter. It belongs to the node's handling of held condemnations.

## Found while running a startup build through the cell on Firecracker

### The memory backends of a build

[contracts/node-control.md](../contracts/node-control.md) gives a workload `remote_memory`, the memory backends its start accepts,
and the internal schema required exactly one. **Reading taken**: a workload's `remote_memory` holds at
most one backend and may hold none; the other requests that name memory backends still name one. The startup build's workload
names the tenant's backends, as a create's does: its recorder restores over a memory device, as a later start of the checkpoint
may.

### The operation a startup build's seal names

The store stages a startup checkpoint under the build's operation and refuses a seal that names another. The node journaled the
capture under an operation of its own and named that one in the checkpoint's descriptor, so no prepare through the cell ever
sealed. **Reading taken**: the build's descriptor names the build's operation, as the request names it.

### The replica's index of provider inventories, and the hints it answers

[control-plane/facts.md](../control-plane/facts.md#peer-discovery) has each replica keep a bounded index of the provider
inventories it sees, and answer each posted interest with hints. **Readings taken**:

- **Where the index lives.** The consumer table gives the section to the API server's own `NodeFacts.Subscribe` stream,
  which no replica runs yet: a replica sees a node's facts only through its placement worker's channel. Until it does, the
  scheduler's subscription also reads the `range_provider` section. This avoids a second stream per node, and a node states the
  section only when its inventory changes. The index is the inventories of the view's opened nodes, at most 2,048. A node
  whose stream closes leaves the index with it.
- **What a hint needs.** A provider is hinted where its statement is still valid, it does not drain, its read permits and
  buffer bytes are above zero, it is not the caller, and it is an admitted node that registered a peer endpoint. A plain
  interest is matched in the manifests, a publication root's in the roots, and a blob document's in the documents.
- **Rotation.** Up to 8 providers are answered per interest. A turn kept per replica, advanced once per request, rotates
  where the list of qualifying providers starts.
- **Expiry.** A hint expires when its statement does, at most 125 s ahead, in whole seconds.
- **The caller.** A caller that is not an admitted node is refused as forbidden, as one whose consumer endpoint differs is.
- **Bindings.** No inventory states artifact bindings yet, so no hint is excluded for a binding that differs.

### The holders a distribution answers

[control-plane/templates.md](../control-plane/templates.md) has `GET .../distribution` count the nodes holding each level
and form. It counts them from the holdings that the replica's scheduler view last read, keyed by the latest version's
artifact. The `PUT` and `DELETE` answers count them the same way. Each level maps to the flags as follows:

| Holder | Flags |
|---|---|
| `head` | `head` |
| `hot` | `hot` |
| `disk` | `encoded` or `realized`: the root whole |
| `full` | the root whole, and `hot` where the ask is `full` |
| `flat_disk_nodes`, `flat_memory_nodes` | `flat_disk`, `flat_memory` |

A node states `hot` by what the pushed level asks of its startup checkpoints. Only at a `full` ask does `hot` mean their
chains are whole, so only then does it count toward `full`. The answer always lists the four levels, each with its nodes
named once and in order. A node at two incarnations counts once.

### What a create's source policy may promise

A create could name `source_policy` (`local_only`, or the remote source classes it allows). Only `local_only` had an effect, and only on
the memory backends: the root was still served or pulled from a remote source, and the other form changed nothing. To keep the promise, a
node's resolver would skip the classes a start may not use and refuse a start that needs one, and placement would ask for a node that
holds the template whole. **Reading taken**: neither exists, so a create that names the field is refused as `unsupported_combination`. A
snapshot restore narrows its memory backends and root realizations with its own two lists. The field stays in the contract for the day the
resolver reads it. A take of warm stock carries no such field.
