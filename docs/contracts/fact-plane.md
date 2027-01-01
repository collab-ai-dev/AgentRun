# Fact plane

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The node fact stream as a contract: the service, opening and versions, frame kinds, the inventory, state report sections and their change encoding, the roster entry, its canonical bytes and set digest, deltas and resets, dictionaries, compression and frame bounds |
| Owner area | contracts |
| Depends on | [contracts/README.md](README.md#versioning), [control-plane/facts.md](../control-plane/facts.md), [contracts/placement.md](placement.md) |

## Service

`agentrun.node.v1.NodeFacts.Subscribe`: a bidirectional gRPC stream a consumer opens to a node's fact address, with the node control token as
`authorization: Bearer`. The placement channel ([contracts/placement.md](placement.md)) carries the same fact payloads inside its own frames, with
no roster. Types and field numbers: [schemas/facts.proto](schemas/facts.proto), with the section digests' definition.

1. The consumer sends `FactSubscribe`: its consumer ID, cursor 0, the fact wire version and the state sections it reads.

2. The node refuses another major with `failed_precondition` (`retry-after: 5`), and a subscription naming no section or an unknown one with `invalid_argument`,
before it sends any fact; past its stream limit it refuses `resource_exhausted` with `retry-after: 5`.

3. The node sends the inventory, a full state report, and (on a fact stream) a roster reset.

4. The consumer rejects an inventory whose node ID or incarnation is not the one it dialled.

## Frames

| Direction | Message | Meaning |
|---|---|---|
| Node → consumer | `inventory` | Catalog, allocatable, [capabilities](#capabilities), CPU templates, origins, restore formats, the memory backends and root realizations served now and those withdrawn while the remote process is down, the agent wires it restores, live mount providers and their limits, the peer endpoint key |
| Node → consumer | `state` | A state report: full, or the changes since the last one on the stream |
| Node → consumer | `roster` | A roster delta or reset |
| Node → consumer | `compressed` | One of the three above, deflated |
| Consumer → node | `subscribe` | Opens the stream; accepted once |
| Consumer → node | `ack` | A cumulative ack; the node answers it at once with a state report and any roster delta (an ack doubles as a probe) |
| Consumer → node | `resync` | The consumer's state stopped following the node's; the node answers with a full report at once |

`sequence` rises strictly on each stream; a frame that does not advance it is refused. Dictionary additions ride in the report or delta that first
uses them.

## Capabilities

What a node can do beside what the other fields of its inventory say, by name. The registration carries the same list. A sender that needs one
asks no node that does not state it, and its refusal names what is missing.

| Name | The node | Asked by |
|---|---|---|
| `backend.<vmm>` | Runs this VMM (`firecracker`, `cloud-hypervisor`, `simulated`) | A boot of a registered template, a startup build |
| `guest.<system>`, `guest.<system>.<architecture>` | Boots guests of this system (`linux`, `android`, `windows`, `macos`) and architecture. A node boots one, that of its guest base | The same. A template whose root names no runtime is a Linux guest, and asks for `guest.linux` alone |
| `capture.disk` | Takes the disk of a guest that runs on, apart from its memory ([node/disks/chains.md](../node/disks/chains.md#frozen-cuts)) | A publication of a template from a sandbox: the sandbox's own node states it, or no operation is written |
| `disk.versions` | Its backend cuts a disk of a running guest under a name that stays, so a data disk there keeps versions ([node/disks/versions.md](../node/disks/versions.md)) | A create that names `data_disk` or `disk_versions` |
| `build.toolkit` | Builds toolkit images and stores them in the cell's durable origin ([node/toolkits-and-exports.md](../node/toolkits-and-exports.md#build)) | A toolkit build, by the API server and by the settlement worker |
| `guest-link.<name>` | Gives its guests this network link: the guest's MAC, the MTU, the gateway's MAC and the addresses, named by 16 hex digits ([node/network/topology.md](../node/network/topology.md#the-guest-link-of-a-snapshot)) | A restore of a memory that holds a link |
| `virt.hardware`, `virt.pvm` | Is of this kind | Every start, by the tenant's policy or the memory it restores |
| `egress_connect_v4` and the other network requirements | Reaches this on its network | A sandbox whose effective network needs it |

A restore asks for no guest: the restore format, the CPU template and the network link say which nodes read its memory.

## State report sections

| Section | Content | Travels as |
|---|---|---|
| `totals` | Capacity and queue revisions, committed and offered resources, ticket and offer counts | Whole |
| `tenants` | Committed per tenant | Upserts and removed ordinals, with the digest of the whole map |
| `host` | Pressure, host memory (in 1/64 steps), the busy share of the CPUs (in 64ths), how much of its stocks of VMM processes and network slots stands ready (in quarters, rounded up), traffic degraded, draining, drain progress (`open`, `draining`, `empty`) | Whole |
| `counts` | Running, paused and in-flight sandboxes | Whole |
| `holdings` | Template holdings and their revision | Upserts and removals, with a digest |
| `images` | The memory images the node holds decoded | Whole |
| `warm` | Idle and creating warm stock per tenant and key, running and frozen | Upserts and removals, with a digest |
| `disk` | Free disk | Whole |
| `range_provider` | The node's provider inventory | Whole; an empty section withdraws the node's hints |
| `mounts` | Live mounts held per provider, running or paused | Whole |

Each report carries `state_seq` (the state published), `base_seq` (the state of the last report on the stream; 0 for a full report) and
`beat_seq`. A section is present where the reader reads it and it differs from the base. A beat with nothing changed carries its sequences alone (18
bytes framed). A reader applies a report only to the state named by `base_seq`:

| Report | Outcome |
|---|---|
| Full | Replaces the state |
| `base_seq` is not the state held; a digest differs after a section applies; a removal of an entry not held | Gap: the reader sends `resync` once and keeps the state it applied last. It ignores every report before a full one, and ends a stream that brings none within three beats |
| Malformed, or an unknown ordinal | The stream ends |
| Otherwise | Applied in place |

## Limits

A reader keeps every list of every node and creates look things up in them, so one node must not make them long. A message past a limit is malformed:
it is refused whole when it is decoded, and the stream ends. A node keeps within the same limits before it publishes: of too many templates it leaves out first
those it holds no bytes of, and of too many checkpoints the oldest.

| What a node states | At most |
|---|---|
| A name (template, origin, capability, CPU template, snapshot format, mount provider) | 240 bytes, never empty |
| Resources of its catalog; every resource it sells is in the catalog | 64 |
| Capabilities | 64 |
| Qualified CPU templates; restore formats; mount providers | 32 each |
| Agent wires; origins | 8 each |
| Templates in `holdings`. A node with more states those it holds bytes of first and sets `cut`: one the list leaves out is then not known to be missing, and no create is kept from the node for it | 4,096 |
| Checkpoints in `images` | 4,096 |

## Roster

A **roster entry** has eight fields: the 128-bit sandbox key, the tenant ordinal, the execution UUID, the lifecycle state, the expiry rounded up to
600 s, the birth node tag (empty when it is the reporting node's own), the tenancy, and the node's roster sequence at the entry's last
change. Ended entries are not sent.

**Canonical bytes**: 73 fixed bytes, the same for every consumer (never the per-connection ordinals):

| Bytes | Field | Encoding |
|---|---|---|
| 0..16 | Sandbox key | The sandbox ID's `{id}` value, 16 big-endian bytes |
| 16..24 | Tenant | The first 8 bytes of SHA-256 over the tenant ID's ASCII text |
| 24..40 | Execution | UUID bytes; zero where the entry has none (a paused sandbox) |
| 40..48 | Tenancy | u64 little-endian |
| 48..56 | Roster sequence | u64 little-endian |
| 56 | State | u8: `creating` 1, `restoring` 2, `running` 3, `snapshotting` 4, `pausing` 5, `paused` 6, `resuming` 7, `forking` 8, `rolling_back` 9, `killing` 10, `archiving` 11, `quarantined` 13, `warm` 14. Warm stock no take has handed to a caller is 14 from the end of its build, frozen stock too: a reader never takes it for a sandbox its tenant paused |
| 57..65 | Expiry bucket | i64 little-endian, Unix seconds: `ceil(expires_at / 600) * 600` by Euclidean division; 0 for no expiry, and 0 also for a sandbox its node may pause with no caller (its lifecycle names `on_expiry: pause`, or a nonzero `idle_timeout_secs`) ([D-52](../decisions/register.md#deviations-from-sandbox-lab)) |
| 65..73 | Birth node tag | 8 ASCII bytes, **always stated** (the wire form elides the reporting node's own tag; the canonical form never does) |

The entry hash is the first 16 bytes of SHA-256 over those bytes, read as a little-endian u128. **The set digest** is the count of entries and the sum of
their hashes modulo 2^128: an insert, a remove or a replace folds in constant time.

A `RosterDelta` states `from_seq`, `to_seq`, `reset`, upserts, removed keys, and the count and digest of the node's whole roster at `to_seq`.

| Delta | Outcome |
|---|---|
| A reset with `to_seq` at or below the cursor of an initialized view | Ignored |
| A reset whose staged digest matches | The set is replaced; every entry held before is reported removed |
| Incremental before any reset; `from_seq` above the cursor; `to_seq` not above `from_seq` | Gap: resync |
| `from_seq` below the cursor | Ignored as a duplicate |
| Staged digest differs from the declared one | Digest mismatch: resync; the view is unchanged |
| Otherwise | Applied |

The node's journal coalesces changes by sandbox and holds at most 5,000; a cursor below its low-water mark is served a reset. A consumer that needs a resync
drops the stream and dials again at cursor 0. **The expiry bucket** (seconds) can delay a reap and never brings one forward.

**A write the roster does not show sends nothing.** A touch inside one bucket, like every write of a row that changes none of the other
fields, leaves the entry with its sequence, the digest and `to_seq` as they are, and wakes no stream: `to_seq` is the sequence of the roster's
last change, not of the node's last write. An answer of the node to a verb states the row's own sequence, which may be above its
entry's: the entry is then the older statement of the same facts, and the answer stands. A touch that crosses a bucket is one entry.

## Dictionaries

| Dictionary | Capacity | Introduced by | Cleared | Exhausted |
|---|---|---|---|---|
| Tenant | 65,536 ordinals: far above the sandboxes a host holds, so that every tenant of a dense node is named at one time | The report or delta that first uses a tenant | A roster reset, or `tenants_reset` on a full report, on both ends | The node reseeds: a delta that finds none left goes as a reset, a report as a full report; a fresh dictionary that cannot hold every live tenant ends the stream |
| Warm key | 65,536 ordinals | The report that first uses a key | `warm_keys_reset` on a full report | The node reseeds with a full report; more keys than a fresh dictionary holds ends the stream |

Tenants and keys that came and went keep their ordinals until a dictionary is cleared, so a long connection runs out of them however few are live: that
costs one full report, never the connection (`agentrun_stream_dictionary_restarts_total{plane}` counts them). Ordinals are per connection and never rebound between two clears; a consumer refuses an ordinal it was not told about, an ordinal bound to two tenants, and one at
or past the capacity.

## Refusals

A reader refuses these whole and ends the stream, so that a node on which nothing would ever be placed is a node with an error:

| Statement | Refused when |
|---|---|
| Inventory | It has no CPU part or no current CPU template; a memory backend or a root realization is both served and withdrawn; a member of an enumeration is unspecified or unknown; the node tag is empty; two mount providers have one name; it sells a resource its catalog does not name; a list is past its bound |
| Provider inventory | A digest is not 32 bytes, or is named twice in one list; more than 1,024 manifests, roots, documents or bindings; more than 32 addresses; a validity that is not 1 to 120 seconds |

A provider inventory holds while its sample is at most 5 seconds ahead of the reader's clock and its validity has not run out. The node, the scheduler and
the API server judge it by one function (test `a_statement_from_a_clock_that_runs_ahead_does_not_hold`).

## Compression and bounds

A frame is at most 4 MiB on both channels. A sender compresses an inventory, report or delta over 512 bytes when the zlib container (RFC 1950) at deflate level 1 makes it smaller; the
envelope names the inner kind and its uncompressed size; a receiver refuses a promised size over 8 MiB before it allocates, and a payload that inflates to
another size.

## Vectors

`vectors/fact-plane/` holds roster entries with their canonical bytes and hashes, a set digest over several entries, a reset and an incremental delta with
expected outcomes (applied, duplicate, gap, digest mismatch), a full and a change report with their applied state, a dictionary overflow, and a compressed
envelope with a lying size.
