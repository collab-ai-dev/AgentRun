# Contracts

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | Every contract of AgentRun and its home, the encodings they share, the versioning rule of each kind, the change rules, and the golden vectors |
| Owner area | contracts |
| Depends on | [contracts/identity.md](identity.md), [contracts/errors.md](errors.md), [vectors/README.md](../vectors/README.md) |

## What a contract is

A contract is a format that two components of different builds, or a component and a stored
object, both read. Every contract has exactly one page here and at least one valid and one invalid
golden vector under [vectors/](../vectors/README.md). There is **one protocol per channel**: no
dual protocol, no migration bridge, no dual read or write.

## The contracts

| Contract | Between | Encoding | Page |
|---|---|---|---|
| Identities and canonical digests | Everyone | Text and bytes | [identity.md](identity.md) |
| Errors and refusals | Everyone | JSON | [errors.md](errors.md) |
| Public API | Clients, API servers, standalone nodes | JSON over HTTP/1.1 and HTTP/2 | [api/README.md](api/README.md) |
| E2B facade | The E2B SDK, API servers, guest daemon | E2B's JSON; Connect RPC | [e2b-facade.md](e2b-facade.md) |
| Data-plane ticket | API servers or standalone nodes (sign); ingress (verify) | Signed text | [tickets.md](tickets.md) |
| Node control API | API servers and the admin worker to a node | JSON over HTTP | [node-control.md](node-control.md) |
| Node registration and archive authority | A node to the API servers | JSON over HTTP | [node-control.md](node-control.md#node-to-cell-calls) |
| Fact plane | A node to each consumer that dials it | Protobuf over gRPC (HTTP/2) | [fact-plane.md](fact-plane.md) |
| Placement protocol | A scheduler to a node | Protobuf over gRPC (HTTP/2), bidirectional | [placement.md](placement.md) |
| Store API | API servers, admin worker and collector to the control store | JSON over HTTP | [control-plane/store.md](../control-plane/store.md#access-roles) |
| Node channels | Control process to remote process; control process to network process | Length-prefixed protobuf frames over a Unix socket, with descriptor passing | [node-channels.md](node-channels.md) |
| Peer transport | Remote process to remote process | HTTP/2 over TLS 1.3 with raw Ed25519 keys | [peer-transport.md](peer-transport.md) |
| Guest wire | Node and clients to the guest agent | Length-prefixed protobuf frames over vsock, after an HTTP upgrade | [guest-wire.md](guest-wire.md) |
| Sentry control channel | Guest agent to the sentry | Fixed binary frames over a Unix socket | [sentry/confinement.md](../sentry/confinement.md#control-channel) |
| Desktop protocol | Desktop gateway, network process, desktop helpers | JSON frames | [guest/desktop-services.md](../guest/desktop-services.md#protocol) |
| VMM API extensions | Control process to Firecracker or Cloud Hypervisor | The VMM's HTTP API, extended | [vmm/firecracker.md](../vmm/firecracker.md), [vmm/cloud-hypervisor.md](../vmm/cloud-hypervisor.md) |
| Local disk delta | VMM engine, control process, encoders | Binary file layout | [node/disks/format.md](../node/disks/format.md) |
| Memory layer and run table | VMM, control process, remote process | Binary file layout | [node/memory/layers.md](../node/memory/layers.md#formats) |
| Portable objects (layers, generations, manifests, roots) | Encoders, durable origins, every reader | Binary and canonical JSON | [artifacts/formats.md](../artifacts/formats.md) |
| Node store and control store schemas | One process each | SQL | [node/store.md](../node/store.md), [control-plane/store.md](../control-plane/store.md) |

## Shared encodings

| Encoding | Rule |
|---|---|
| Integers in binary layouts | Little-endian unless the layout says big-endian. Hash inputs are big-endian ([identity.md](identity.md#the-shared-hash)). |
| Integrity | CRC32C (Castagnoli, polynomial `0x1EDC6F41`, reflected, initial `0xFFFFFFFF`, final XOR `0xFFFFFFFF`) on every stored block and every stored metadata object. It is checked where the block is decoded; a bad block is fetched again on its own. SHA-256 is used only where a name must resist a tenant's crafted collision: content digests, derived identities, request digests. |
| Protobuf | proto3, in the files of [schemas/](schemas/) (`common.proto`, `facts.proto`, `placement.proto`, `peer.proto`, `agent.proto`, `remote-channel.proto`, |
| `net-channel.proto`); JSON contracts have JSON Schema files there (`agent-operations.schema.json`, `internal-api.schema.json`, `desktop.schema.json`). A unary request and a stream's opening message in each direction carry `ContractVersion version` (`major`, `minor`) as field 1. **Unknown fields are ignored**: never acted on, never an error; a relay forwards a message's bytes, never a re-encoding. |  |
| JSON on the wire | UTF-8; request objects refuse unknown fields; integers only; times are integer Unix milliseconds (`*_at_ms`); durations carry their unit in the field name |
| Canonical JSON | The `canon` rule of [identity.md](identity.md#canonical-request-digest): keys sorted by byte value, no insignificant whitespace, integers only |
| Frames | A 4-byte big-endian payload length, then the payload. A reader refuses a length above the contract's bound before it allocates. |

## Versioning

| Contract kind | Version form | Rule |
|---|---|---|
| Public API | `major.minor.patch` in the contract; the major in the path (`/v1`) | A minor adds optional fields and enum values a client may ignore. A breaking change moves the major and ships with every SDK in one release. The server serves one major. |
| Node channels | `major.minor` in field 1 | Same major, any minor: the ends talk. Another major: each end refuses the peer, and the node treats it as down until both run one major. A build speaks only its own major. A major change needs a drained node and a joint upgrade of both units. |
| Guest wire | `major.minor` | A node speaks to every agent of the majors it carries, at any minor ([guest-wire.md](guest-wire.md#versions)). A checkpoint restores only on a node that speaks its agent's major. |
| Fact plane, placement, peer transport | `ContractVersion` in field 1 (peer transport: also the path's `/1`) | As the node channels: same major, any minor. The node answers another major `failed_precondition` (a fact stream with `retry-after: 5`); a consumer refuses a stream or answer of another major and re-dials. |
| Node control API, store API | The path major (`/internal/v1`) | One major; a breaking change upgrades the cell's control plane and nodes together, nodes last |
| Persisted binary formats | A magic and a format version in the header | A reader refuses an unknown magic or a newer version; there is no migration. A format change is a new version that new writers write and new readers read; an old object stays readable as long as the reader carries its version. |
| Stores | A layout number | A database of another layout is refused at open; there is no migration chain |

## Change rules

1. A wire field changes on its contract page first.

2. A change of a contract changes, in one change: the page, its vectors, every producer and every
consumer, and the reason in [decisions/register.md](../decisions/register.md) when the change is
architecture-defining.

3. A missing field is fixed at the contract, never inferred around in code.

4. Generated code is never edited by hand; the build checks the generated files against their
inputs.

5. A contract's every enum value has a producer and a consumer.

## Vectors

[vectors/README.md](../vectors/README.md) lists every vector file, the page that defines its format,
and its expected decode or refusal. `docs/tools/check_vectors.py` decodes every vector with
decoders written from these pages.
