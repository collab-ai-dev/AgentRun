# Node channels

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The two channels between a node's own processes: the remote channel (control ↔ remote) and the network channel (control ↔ network and egress workers): transport, framing, peer checks, versions, every message, the records each side writes, and their fixtures |
| Owner area | contracts |
| Depends on | [contracts/README.md](README.md#versioning), [node/remote-process.md](../node/remote-process.md), [node/network/README.md](../node/network/README.md) |

## Common rules

| Rule | Value |
|---|---|
| Transport | A Unix socket in the node's run directory, mode 0600; nothing listens on a network address |
| Peer check | Each end checks its peer's uid with `SO_PEERCRED`: the remote process accepts only the control account; the network process accepts only `network.native.control_uid`; the control process accepts only the expected account |
| Framing | A 4-byte big-endian length and one protobuf message, at most 64 MiB (a reader refuses a larger length before it allocates) |
| Descriptors | Cross with `SCM_RIGHTS`: a `userfaultfd`, a block device, the hub namespace, a toolkit image. A message that carries a descriptor says so by its kind, and its sender attaches exactly one descriptor to the first byte of exactly the frames of those kinds; a receive can also take bytes of earlier frames, so the reader pairs by order: the n-th descriptor received belongs to the n-th frame of a descriptor-carrying kind. A reader takes at most 4 descriptors in one receive and holds at most 16 unclaimed; more means the peer broke the rule, and the connection ends |
| Version | `major.minor`; two ends of one major talk whatever their minors (a minor only adds); another major is refused and nothing is served until both run one major. On the remote channel and from the network process, a message of a later minor that an end does not know is skipped. **To the network process** a change it does not know (a `ToNet` whose oneof holds no member it knows) ends the connection, and the control process states everything again when it reconnects; so a new kind of change to the network process is a major, not a minor |
| Records | JSON files, each naming the channel version that wrote it |
| Fixtures | Every message and record kind of every version is pinned in the owning crate's fixtures, rewritten only under the fixture-write switch |
| Schemas | These channels are the node's own: both ends ship in one node release. Their messages and field numbers are [schemas/remote-channel.proto](schemas/remote-channel.proto) and [schemas/net-channel.proto](schemas/net-channel.proto) (field 1 of every top-level message is its version); the owning crate builds from them and pins the fixtures above; this page fixes the messages' order and their records' rules. A record a later release must read follows the version rule above: the same major reads it, skipping fields it does not know; another major is kept and not read, but for two fields of a backing owner's record, `version` and `ended`, which keep their names and places in every major: a remote process refuses to start beside a live backing of another major, and one that says `ended: true`, or that has no owner's record, is none |

Initial versions: remote channel 1.0, network channel 1.0. The remote channel is at 1.1: its minor 1 adds a root backing's recording and decoded lowers, its `image_reads`, a backing of the images alone, and the lowers' read records.

## The remote channel

`<run_dir>/remote.sock`. Every exchange is one connection: one request frame, then one answer frame. The answer is due within 5 s, except: an open and a close
60 s (an open that finds a backing an earlier control process opened closes it first; a device's stop waits for the kernel); a cancel 30 s (it waits for the
running step to stop); a flush of a memory backing's read record the remote process's own bound plus 1 s; a release of the device stock 10 min (the driver
deletes one device at a time for the whole host); a request with a caller's deadline waits 5 s past it for the remote process's reason. A remote process that
misses its bound is treated as down. These bounds are design goals, not measured. Background
work answers `accepted` at once and its outcome later on the same connection. An open keeps its connection as the backing's
handoff: the control process sends the expected VMM on it, and the backing writes one byte each time it publishes a record the
control process waits on; the connection closing is the first sign the backing ended.

| Request | Purpose |
|---|---|
| `Hello`, `Watch`, `List` | Status; a beat every 500 ms; every backing with records: one whose records name no backing the process serves is `ended`, unless an open or a close of its key runs (an open writes its records before it serves); each served backing names its devices once (`device_id`, `disk_sequence`) with the requests each answered under this process, the count a keeper judges beside the kernel's count of requests in flight |
| `OpenMemory`, `OpenRootfs`, `Close` | Open or close one execution's backing. Memberships and descriptor leases decide when an immutable disk device can retire and be reused |
| `FlushMemory` | Make a memory backing publish its read record now |
| `Fill`, `CancelFill` | Fill a job into the hydration store, keep complete disk inputs in the publication store, or bring hot ranges into the sparse cache |
| `Forget` | Withdraw ranges a hot fill brought into the sparse cache |
| `Flatten`, `CancelFlatten` | Decode one memory chain into a new file, or place the pages of later generations onto a file (`onto`), or into an empty layer the node made (`into`); `keep_writable` leaves the file writable |
| `Publish`, `CancelPublication`, `AcknowledgePublication` | Carry out, stop or forget one publication step under the job's fence |
| `Store`, `FetchFiles`, `FetchDocument`, `VerifyObjects`, `ReadRoot`, `AbortUploads` | Move bytes to or from the durable origin (`VerifyObjects` reads each object whole, keeps nothing, and answers whether it holds the bytes its digest names); the fetches carry the caller's deadline; `FetchFiles` also names its purpose (a start waits, or only later starts need the files; unspecified is refused), and `FetchWaited` on the connection of a running fetch says a start waits by now; at the deadline the remote process stops, removes what it began, and refuses as retryable (a deadline already past is refused without asking the origin). A `Store` of an object that names its copy goes on where an earlier one of the same key stopped: the remote process remembers the multipart upload of each key for 24 h, one store of a key at a time. `AbortUploads` with an empty upload ID ends what it remembers, the store that runs included |
| `HeldManifests` | State the index of manifests this node holds, for the range provider |
| `ImportPeer`, `CancelPeerImport`, `FetchPeerDocument`, `FetchPeerObjects` | Import a closure from one named peer, fence an import, or read a document or objects from one named peer |
| `SeedPeers` | Name the nodes that hold what a restore is about to read, until the seed expires |
| `ReleaseStock` | Delete every stocked device with its record, stock none until restart, stop every lower no execution is a member of |

`agentrund remote-ask --socket <path> serving|close-backings` asks the channel from a script; `close-backings` closes every backing
and releases the stock (a teardown).

**Records** (written by the remote process, read by the control process): a backing's specification, owner, armed receipt, liveness
progress, device record, removals and read hint; a memory device's record and a part's descriptor; an immutable disk base's source
metadata, device record and alias; a shared image device's record; a stocked device's mark; the peer endpoint's ID and bound address
(`remote.peer-endpoint.json`, which the control process states to its cell); the provider inventory, interests, hints and
members of peer discovery ([artifacts/remote-reads.md](../artifacts/remote-reads.md#peer-discovery)). A backing writes its records
before it answers ready and removes them at close; no record is synced.

### Records carried as JSON

A field of type `Record` in [schemas/remote-channel.proto](schemas/remote-channel.proto) carries one JSON object as UTF-8
bytes. Field names are as below; IDs use their text forms of [identity.md](identity.md); times are Unix milliseconds unless
the name says seconds; an unknown field is ignored and a missing required field refuses the request as invalid.

| Record | Fields |
|---|---|
| `PeerImport` (request `import_peer`) | `attempt` (operation ID), `holder` (this node's instance key, as the peer authorizes it), `artifact`, `manifest` (manifest digest), `root` (blob digest), `source` {`endpoint`, `instance`, `addresses` (1 to 32 socket addresses)}, `limits` {`objects` (1..65,536), `bytes` (> 0), `document_bytes` (1..16 MiB), `depth` (1..1,024)}, `deadline_unix_millis` (in the future, at most 30 min ahead) |
| `CancelPeerImport` | `attempt`, `holder` |
| `PeerImported` (answer `peer_imported`) | `attempt`, `artifact`, `manifest`, `root`, `objects` (u32), `bytes` (u64), `fetched_bytes` (payload taken from the peer, documents included; cache hits, framing and retransmissions excluded) |
| `PeerDocumentFetch` | `holder`, `source` (as above), `digest` (blob digest), `maximum_bytes`, `deadline_unix_millis` |
| `PeerObjectsFetch` | `holder`, `source`, `tenant`, `manifest` (the document of the objects' chain), `objects` [{`digest`, `size`}], `deadline_unix_millis` |
| `PeerFetched` (answer `peer_fetched`) | `objects` (the named objects the hydration store holds complete), `bytes`, `fetched_bytes`, `failure` (why the others are not among them, where some are not) |
| `PeerSeed` (request `seed_peers`) | `digests` (1 to 8 manifest or chain-document digests), `peers` (1 to 8 of {`endpoint`, `node_instance`, `direct_addresses` (1 to 32)}; a holder with no address or no endpoint ID is left out by the sender), `expires_at` (Unix seconds, at most 125 s after it is told) |

Every other record carries `version` (the channel version, `{major, minor}`); unknown fields are ignored and every enum has an
`unknown` member. A record kept on disk is named after it:

| Record | Fields |
|---|---|
| `MemoryBackingSpec` (`pager.spec.json`) | `read_admission?` ([artifacts/remote-reads.md](../artifacts/remote-reads.md#origins)), `sandbox`, `execution`, `incarnation` (the control incarnation that opened it), `manifest` (the frozen memory chain document), `source` (the pinned source), `tenant_id` (the reader), `grants` [{`blob`, `copy`}], `listener_path` (inside `state_dir`, mode 0600, one-shot), `state_dir`, `prefetch_pages`, `fault_deadline_ms`, `take_over?` ({`pid`, `start_time`, `uid`}, a replacement's only), `device?`, `playback`, `playback_install?`, `playback_budget_pages`, `first_reads?` ([first page, pages] in image pages: played back in place of the chain's recorded order) |
| `MemoryDeviceSpec` | `queues`, `queue_depth`, `max_io_bytes`, `part?` {`chain` (document digest), `first`, `last`}, `base` (with a part only) |
| `MemoryBackingOwner` (`pager.owner.json`) | `backing` (u64), `pid`, `start_time`, `sandbox`, `execution`, `incarnation`, `listener_path`, `ended` |
| `ArmedPagerReceipt` (`pager.armed.json`) | `sandbox`, `execution`, `vmm`, `image_bytes`, `generations` |
| `PresentedMemoryDevice` (`pager.device.json`) | `backing`, `device_id`, `block_device`, `part?`, `base?`; the part's descriptor is `part.m.cow` |
| A memory backing's other files | `pager.progress.json` (liveness), `pager.error` (the failure), `pager.reads` (the read record, page extents); a pager's own `pager.vm.json`, `pager.removals`, `pager.reading`, `pager.discarded` ([node/memory/layers.md](../node/memory/layers.md#takeover)) |
| `RootfsBackingSpec` (`worker.spec.json`) | `read_admission?`, `sandbox`, `execution`, `incarnation`, `manifest` (the frozen disk chain document), `source`, `tenant_id`, `grants`, `owner_path` (inside the state directory), `lowers` [{`manifest`, `grants`, `recording` (false by default; where true the device records its guest's reads), `decoded?` (the image's flat file the node holds decoded, of the chain's virtual size: the device reads it in place of the chain)}] (attach order; empty for a whole disk), `image_reads?` {`digest`, `size`} (a startup checkpoint's image-reads document, its copy among `grants`: each lower that records nothing plays back its image's record, read on the playback's own task after the device is presented, else the image's own prefetch list), `held_base?` {`image`, `layers`} (a decoded image on the node that the chain's lowest `layers` layers assemble to: the disk is read over that file and nothing is read of those layers; a file that does not open or is not of the chain's size leaves the whole chain to be read), `device_root?` (the delta root the device base must be in: a hard link stays in one filesystem). An empty `manifest` with lowers opens a backing of the images alone, which presents no root device. A lower that records nothing and names no `decoded` file is served by the node's shared device of its image, which every guest of the image on the node maps: its key is the first 16 bytes, in lowercase hex, of a SHA-256 over the JSON of (`manifest`, read admission), so every checkpoint over the image shares it; the open that founds it reads under its own grants and tenant and plays it back, a later open joins it and plays nothing, the last member's close stops it, and an open that would found more than `remote_block.lower_device.max_devices` of them is refused, retryable, before it joins any |
| `RootfsBacking` (`worker.backing.json`, written before the device exists) | `backing`, `pid`, `start_time`, `sandbox`, `execution`, `incarnation`, `ended` |
| `RootfsBackingOwner` (`owner.json`) | The above and `device_id`, `block_device`, `base` (the descriptor), `lower_bases` (each lower's block device), `lower_devices` (one for each lower, in order); a backing of the images alone names its first image's device in `device_id`, `block_device` and `base`, and its answer carries that device's descriptor |
| A root backing's other files | `worker.progress.json`, `worker.reads`, `worker.image-<i>.reads` (the read record of the recording lower `i`, as `worker.reads`, at most 16,384 runs; published by the same flush), `worker.error` |
| `BackingDevices` (`devices.json`, of either kind of backing) | The names of the shared devices it uses, by which it has them again in the next process: `device?`, `base?` (the device below a part), `images` (one for each lower, in order) |
| `HydrationJob` | `key`, `kind` (`memory`, `rootfs`), `tenant_id`, `objects` [{`source`, `name` (`sha256:<hex>`, or `uuid7:<tenant>-<uuid>` for an object its writer named), `copy`, `size`, `extents` (empty: whole)}], `hot?` (`disk` {`source`, `manifest`, `grants`, `hint`, `cap_bytes`} or `memory` {`source`, `manifest`, `grants`, `cap_bytes`}); the store is `hydration` or `publication` |
| `HydratorOutcome` | `objects` [{`name`, `fate`: `filled`, `held`, `warmed` {`fetched_bytes`}, `busy`, `failed` {`reason`}}], `hot?` {`ranges` [`HotRange`], `held_bytes`, `fetched_bytes`, `cut_bytes`, `failure?`}; a `HotRange` (also the payload of `Forget`) is {`kind`, `source`, `name`, `size`, `extents`} |
| `FlattenJob` | `key`, `manifest`, `source`, `tenant_id`, `grants`, `roots` (the only directories read), `chunks` (the sparse cache is read too, for what no root holds), `output`, `onto?` {`generations`}, `keep_writable`, `into?` {`payload`, `chain`, `steps?` {`first`, `seal`}: a layer filled in steps, each but the last leaving it unsealed with its map written whole, the last sealing it as the part from `first`} |
| `FlattenOutcome` | `key`, `end`: `flattened` {`image_bytes`, `data_pages`, `zero_pages`, `written_bytes`, `verified_bytes`}, `failed` {`reason`, `retryable` (false for a digest failure), `out_of_space`}, `cancelled` |
| A publication step, tagged `step` | `encode`: {`artifact_id`, `operation_id`, `artifact?` (none where the store no longer holds it), `memory` (`blob`; `encode` {`image` {`image`, `state`, `page_size`, `regions`, `backend`, `snapshot_format`, `cpu_template`}, `file`}; `sealed` {`file`}), `disk` (`blob`; `flat` {`blob`, `base?`, `compression`}; `local` {`base` (an image or a device binding), `deltas` (newest first), `compression`}; `cut` {`checkpoints`, `referenced`}), `tools?`, `class` (`handoff`, `background` by default)}; `send`: {`artifact_id`, `manifest_digest`, `uploads` {key to upload ID}}, always background; `round`: {`artifact_id`, `round` (from 1), `dir` (absolute), `parent?`, `lineage` (the parent is another checkpoint's chain of the tenant), `root_cut?` (the newest sealed delta, absolute), `memory_compression`, `disk_compression`} and `stop`: {`artifact_id`, `dir`, `image` (as `encode`'s, with `compression`), `parent`}, a running handoff's generations, which belong to no job: run at once outside any fence, recorded nowhere, answered `generation`. An unknown plan is refused |
| A publication outcome, tagged `outcome` | `encoded` {`content`}, `sent` {`location`, `objects`, `sent_bytes`, `present_bytes`}, `held` {`root`, `objects` (every copy the root binds: what the export holds in the store)}, `generation` {`memory_chain`, `rootfs_chain?`}, `gone` (the inputs left the node: a fact, not a retry), `failed` {`class`: `retryable`, `blocked`, `terminal`; `reason`; `open` {key to upload ID}}; kept under `<state>/publications/<artifact>` as {`kind`, `fence`, `outcome`} |
| Discovery records (control to remote) | `remote.range-provider.json` {`inventory`}; `remote.range-interests.json` {`node_instance`, `consumer_endpoint`, `sampled_at`, `interests` [{`publication_root`, `blob_document`, `artifact_id?`, `manifest_digest`, `tenant_id?`, `blob`, `operation_id?`}]}; `remote.range-hints.json` {`node_instance`, `consumer_endpoint`, and for `manifests`, `roots` and `documents` a map of digest to [{`endpoint`, `node_instance`, `direct_addresses`, `generation`, `sequence`, `read_permits`, `buffer_bytes`, `expires_at`}]}; `remote.range-policy.json` {`leaving` (its statements say that it drains, and it serves whoever names it), `draining` (it serves no one)}; `remote.range-members.json` {`node_instance`, `members` [{`endpoint`, `node_instance`, `expires_at`}]} |

### Request semantics

- **Decoding.** A request of another major is refused, not retryable; a member this build does not know answers `Unsupported`;
an undecodable frame is refused, not retryable. On the client an unknown answer member is a protocol error.

- **Opens.** While the process recovers: refused, retryable. A lock for each (kind, sandbox, execution) is tried without
waiting; held ("already opening or closing"): refused, retryable. A backing of the same control incarnation already open:
refused, not retryable. One of an earlier incarnation, or records an ended or unreopenable backing left, is closed first. The
remote process writes the read admission itself. The state directory must be `<system_dir>/{memory|root}-backings/<sandbox>-<execution>`,
the listener and owner paths directly inside it; a first open carries no takeover and no device to resume. Records are written
before `Opened`; where that answer cannot be written they are removed.

- **Close.** Refused, retryable, while the process recovers; idempotent; a backing named and since replaced is left alone and
still answered `Closed`. A close of a backing that is opening or closing waits for that lock, at most 20 s (refused, retryable,
past it), then closes what is left, usually nothing, and answers `Closed`. It waits 10 s for the backing's tasks, then abandons
them. A device's delete waits for every open of it: the control process closes its own descriptor of a root device before
it asks.

- **Cancels.** A publication's or a flatten's cancel waits 20 s, then answers a retryable refusal, shorter than the client's 30 s.

- **Fill, flatten, publish.** A request for a key already running waits for it; a fill's or publication's key must be valid.
`Store` answers `Accepted`, then `Stored`, or refused at the first object that fails. `SeedPeers` is refused (not retryable)
where the process dials no peer or the seed fails its check. `FlushMemory` is refused where no memory backing of that execution
serves; `FlushMemory` of kind `rootfs` publishes the root device's record and each recording lower's. A
backing with a recording lower is not taken back by a replacement process: it ends, and its opener opens it again. Any other
backing with lowers takes each image back by its recorded device; a shared image device another member took back already is
joined, and it plays nothing back.

- **A process that does not serve** (it recovers, or stops) answers `Hello`, `Watch`, `List`, `HeldManifests`, `SeedPeers`,
`AcknowledgePublication` and the cancels, and refuses every other request, retryably, whatever it asks.

- **A caller that leaves.** The connection of a fetch, a fill or a verification may end before its outcome: the wait for the
outcome ends with it. A fetch ends then, and so does a fill into the publication store with its last caller; a fill of the
node's own store, a flatten and a publication step go on, and the next request for the key joins them.

- **Deadlines** are wall-clock Unix milliseconds, since the two processes share no monotonic clock; the reader clamps one to at
most 24 hours ahead. An accept error sleeps 50 ms and goes on; a peer that fails the uid check loses only its connection.

## The network channel

The control process dials `<run_dir>/net/net.sock` for ingress, and one private socket per egress worker group. A newer connection
replaces the older one; messages buffered on the older one are dropped. **Routes never wait behind egress**: the network
process applies `Route`, `Unroute`, `Idle`, `Usage` and `Resumed` as it reads them; every other message (admissions, retirements,
policy changes) goes into one ordered queue per connection, at most 4,096 deep, because an admission enters
the hub to bind its sockets, and a route held behind it would answer an exec of a started sandbox as not here.

**A `Retired` is a proof, not a receipt.** It is written once the admission's listeners, flows, datagram sockets and dials ended
and their sockets closed; the worker reads and answers everything else meanwhile, and one that takes longer than 5 s is logged and
waited for. An `Admit` at the addresses or under the key of an admission that still ends waits for that end, so its bind is not
refused, which would leave its guest without a network. A retirement asked for again is answered at the same moment, once for each
connection that asked. One of an admission the worker does not serve and that has not ended lately is answered at once.

| Direction | Message | Meaning |
|---|---|---|
| To net | `Inspect` | Read process identity, worker identity and admission ownership on a separate connection; changes nothing |
| From net | `Inventory` | The answer to an inspection. An admission with a prepared policy transfer is listed under both keys, its own and the replacement's; then the inspection connection closes |
| To net | `State` | All routes, the permitted admissions and the retiring ones; the first message of a management connection. A run is served on where it or its prepared replacement is permitted; a prepared transfer whose replacement is not permitted is given up |
| To net | `Route`, `Unroute` | One row's route changed or went away |
| To net | `Admit` | Serve one admission on one slot: its TAP, its generation's listeners and their addresses, the ports of its live mounts, its export table, and the TAP's counters as the control process read them just before it sent the message, which become the usage baseline of an admission the worker does not serve yet; carries exactly one descriptor, the hub |
| To net | `ExportImage` | One toolkit image an admission's export server reads, by digest and length; carries the image opened read-only; sent before the `Admit` or `ExportAdd` that names it |
| To net | `ExportAdd` / from net `ExportAdded` | Add entries to a served admission's export table; whether it took them |
| To net | `Retire` | Stop serving one admission |
| To net | `PolicyContent`, `PolicyBinding`, `ForgetPolicyContent` | Prepare shared content and compositions, or release temporary preparation pins |
| To net | `PolicyTransfer` / from net `PolicyTransferAck` | Prepare owned sockets, publish the replacement, or close a transfer; the receipt is scoped to the connection, operation and admission pair. Listeners take the replacement's mark first: where one does not, nothing changed and the step is refused. A close of another operation than the prepared one changes nothing. An `Admit` of exactly the prepared replacement publishes it, and one of the admission that stands gives the transfer up |
| From net | `Beat` | Every second: status and session activity. An egress worker beats from the first `State` of a connection on, with its status alone; its connection is ended after 5 s without a frame |
| From net | `Resume` / to net `Resumed` | Resume a paused sandbox a request came for; the outcome |
| To net / from net | `Idle` | Whether a sandbox is idle, which is to pause because nobody uses it / its activity as a beat states it, or none where it had no session. Where it is not busy, its new sessions wait from the answer on ([node/network/ingress.md](../node/network/ingress.md#sessions-of-a-sandbox-that-is-to-pause)) |
| From net | `Admitted`, `AdmitRefused` | Whether an admission's listeners are bound and its export server serves |
| From net | `Retired` | No socket of the admission is left, in the hub or towards its upstreams |
| From net | `SdkClosed` | Nothing is left in flight on a closed SDK route |
| From net | `HandedOver` | A process that took over the listeners serves from here on: the control process dials it at once, and keeps this connection until this process drained, for its wakes and its beats |
| From net | `Refused` | This connection is refused, with a reason |
| To net / from net | `Usage` | The TAP's counters as the control process reads them now / what crossed since the admission's baseline, or none (not served here, no baseline, or no counters sent) |

A route is a projection of a sandbox row: lifecycle state, tenancy, execution ID, resume mode, the VMM's vsock socket, the data-plane
state, the SDK route ([node/network/ingress.md](../node/network/ingress.md#the-route-table)). A `warm` row is routed as `creating`; no
route names a warm state. The network process holds no record of
its own; egress worker group records are the control process's ([node/network/egress-workers.md](../node/network/egress-workers.md#recovery)).

## Vectors

`vectors/node-channels/` holds three messages with their expected decodes (the remote channel's `Hello`, the network
channel's `Unroute`, and a usage ask carrying a TAP's counters) and three encoding-level refusals (a truncated
length-delimited field, a varint of 11 bytes, a wrong wire type). The other behaviors of this page are integration tests of
the owning crates, which pin every message and record kind as fixtures: an unknown later-minor message (skipped, or ending a
network-process connection as [Common rules](#common-rules) say), a message of another major (refused), a
frame from a peer uid not allowed (refused before decode), and descriptor pairing by order.
