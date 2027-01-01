# Peer transport

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | How one node's remote process reads artifact bytes from another's: the endpoint, TLS 1.3 with raw Ed25519 keys, kept HTTP/2 connections, addresses, the three requests and their messages, provider authorization, admission and fair-share grants, priorities, limits, and what a provider must prove before it serves |
| Owner area | contracts |
| Depends on | [artifacts/remote-reads.md](../artifacts/remote-reads.md#peer-discovery), [contracts/README.md](README.md#versioning), [security/keys-and-credentials.md](../security/keys-and-credentials.md) |

## Endpoint

A node runs **one peer endpoint**, in its remote process. It dials the providers the node reads from; where the node serves its peers it
also listens on TCP at `remote_block.range_provider.bind_addr`; a node that serves no peer listens on nothing. Each connection is **HTTP/2 on
TLS 1.3**; each end proves an Ed25519 key as an RFC 7250 raw public key, the node's range identity (`remote_block.range_identity_path`,
`<system_dir>/range-identity.key` by default: exactly 32 raw bytes, the Ed25519 secret key, mode 0600). Both ends offer ALPN `h2` only. The endpoint ID is that public key in lowercase hex. No certificate and no CA. The endpoint survives
a control-process restart and runs on the remote process's serving runtime.

| Request | Request body | Answer body | Serves |
|---|---|---|---|
| `POST /artifact-range/1` | `RangeRead` | Length-prefixed `RangeAnswer`, then raw bytes | Chunks of one complete object |
| `POST /artifact-root/1` | `RootRead` | Length-prefixed `RootAnswer`, then raw bytes | One publication root, at most 4 MiB with its bundle |
| `POST /artifact-document/1` | `DocumentRead` | Length-prefixed `DocumentAnswer`, then raw bytes | One canonical document by digest, at most 16 MiB |

A `200` starts with its header message; any other status is a refusal with no body, which the consumer does not ask again.

## Messages

Every message carries `version` (`ContractVersion`, major 1, any minor; the path's `/1` is the same major) and a 16-byte `request_id`. Types and field
numbers: [schemas/peer.proto](schemas/peer.proto). A `200` answer is a 4-byte big-endian length, the answer message, then exactly the byte count it states.

| Message | Fields |
|---|---|
| `RangeRead` | `artifact_id`, `manifest_digest` (32 bytes), `blob`, `object` (the object's name as text: `sha256:<64 hex>`, or `uuid7:<tenant>-<32 hex>` for one that its writer named; any other text is a `400`), `object_size`, `first_chunk`, `chunk_count`, `offset`, `length`, `tenant_id`, consumer and provider endpoint and node instance, `max_returned_bytes`, `deadline_ms` (what the consumer will still wait, a duration from receipt), `priority` (`foreground`, `background`). An empty `artifact_id` names content by `manifest_digest` alone; a nonempty one names a registered artifact and its manifest |
| `RangeAnswer` | `status` (`served`, `refused`, `busy`, `not_held`), `offset` and `length` of the body (echoed for the consumer's check; zero on a refusal), `reason` (a refusal only), `retryable`, `granted_reads` |
| `RootRead` | `artifact_id`, `manifest_digest`, `root_digest`, `tenant_id` (the authorized reader), consumer and provider endpoint and node instance, optional `operation_id`, `maximum_bytes` (1 to 16 MiB, a ceiling) |
| `RootAnswer` | `status`, `root_digest`, `body_bytes` (at most the ceiling; zero on a refusal), `retryable` |
| `DocumentRead` | `digest`, consumer and provider endpoint and node instance, `maximum_bytes` (1 to 16 MiB) |
| `DocumentAnswer` | `status`, `digest`, `body_bytes`, `retryable` |

**No token travels**: the provider admits the caller on the endpoint its transport proved and the node incarnation that cluster membership binds
to it. `not_held` means the provider does not hold what the read names: it is hinted for a manifest as soon as one of the manifest's
objects is there, so the consumer leaves that object out at this provider for 10 s, asks it for the others, and holds nothing against it.
`busy` means not served now (the provider drains, or its serve or rate budget for this consumer is spent): asking later can be answered, and
the consumer holds it against nothing the provider did wrong. `retryable` on a refusal means the provider could not read an object it holds, rather
than deciding not to serve it.

## Kept connections

1. A node keeps at most 2 connections to each provider endpoint (design goal, not measured); range, root and document reads share them.

2. A read takes the kept connection with fewer reads in flight. Reads that find none wait for the one dial that runs, so a start's first reads cost
their provider one handshake; a second connection is dialled once four reads share the first, and no read waits for it.

3. A dial connects to every address the provider states at once; the first connection whose handshake proves the key the read names carries HTTP/2;
a connection that proves another key is not used.

4. A connection unused for 30 s is let go; one a read failed on is let go too (reads on it finish). A read fails when the peer sends nothing for
2 s (design goal, not measured), from its request to the answer's first byte and from each byte to the next. A read whose own deadline ends sooner
says nothing about its connection.

5. The provider lets go a connection that sends no request within 2 s of its handshake, and reads each request body within the same budget. A
   handshake has 5 s, and 256 run at once: a connection past them is closed at once, since nothing is known of its caller yet. After its handshake
   one key has at most 8 connections and all keys have 4,096; one past them is closed (`agentrun_peer_serve_turned_away_total`).

6. Each end pings every 10 s (design goal, not measured), and closes a connection that leaves a ping unanswered for 10 s. A consumer that gives up a
read resets its stream, and the provider lets go of that answer at once.

**Addresses.** A provider bound to one address states it; one bound to an unspecified address states the host of the node's data-plane address with
the port it bound, where that host is an IP address. Where it is a name, the node states its key with no address and logs once that no peer can read
from it: the cell names it as nobody's provider, and its peers know its key all the same and serve it.

## Provider authorization

A provider authorizes before it reads metadata or bytes; the request's own claim about its caller is not trusted.

| Mode | Selected by | Check |
|---|---|---|
| Trusted node membership (default) | No explicit list | The caller key is a current member bound to the exact node incarnation the request names; a key the view does not name, or names with a lapsed entry or as another incarnation of the node, is answered busy (the view trails the cluster by a refresh); a key that names itself another node is refused; a key that two nodes state (a copied key file) is served to neither, and is logged once |
| Endpoint allow list | `remote_block.range_provider.allowed_endpoints` | The caller key is on the list (standalone nodes) |

**The nodes of a cluster trust each other** at this layer: a provider serves only an object it holds complete and pinned under its own name, and that
name is the authority; it does not bind the object to the manifest the request names (a checkpoint's memory is read as encoded chain objects no
manifest lists). For a root, the provider first establishes root → artifact → canonical manifest from verified, locally pinned bytes; no recursive
fetch, partial file or remote lookup may satisfy that evidence. The consumer validates the digest, the embedded artifact, the canonical manifest and
its admitted descriptor before it accepts a root.

## Admission and grants

| Limit | Setting | Default |
|---|---|---|
| Bytes per range read | `remote_block.range_provider.max_read_bytes` | 4 MiB |
| The fewest reads in flight a provider grants one consumer | `remote_block.range_provider.concurrency_limit` | 8 |
| Serves in flight, each on a blocking thread | `remote_block.range_provider.limits.max_requests` | 32 |
| The share of serves background reads may hold | `remote_block.range_provider.limits.background_percent` | 50 % |
| Buffered response bytes | `remote_block.range_provider.limits.max_buffered_bytes` | 256 MiB |
| Tracked consumers | `remote_block.range_provider.limits.max_consumers` | 4,096 |
| Aggregate and per-consumer egress rate | `remote_block.range_provider.limits.rate` | 0 (unlimited) |

A provider grants each consumer its **fair share**: `max_requests` divided by the consumers with a read in flight (the asking one counted), never below
`concurrency_limit`. Admission refuses a read past the consumer's share, past `max_requests`, or past the buffer bound, as busy. Each answer, served or
busy, states the share in `granted_reads`; a draining provider sends 0. A background read is admitted only while background reads hold less than
`background_percent` of `max_requests` (and at least one); past that share it is busy. Root and document reads count as reads something waits on.

| Read | Priority it states |
|---|---|
| A guest's read; a read of metadata or of a start's bootstrap extents | Foreground |
| A background read a guest came to wait on | Foreground, from the attempt after the promotion |
| Playback, prefetch, readahead, a hot fill, a fill | Background |
| The one-byte probe of a configured peer | Foreground |

A provider serves a request in this order: read it (2 s budget, holding no serve place meanwhile); decode and admit it (identity and size checks,
authorization, last a serve place); read the bytes on a blocking thread under that place (documents from the node's materialized documents, its
publication store or a complete local origin); send the answer as the stream's flow-control window takes it. The bytes of a part count against
the buffer until the transport sent them, and the place is held until the last of them went, the stream is reset or the connection closes: a place
is held for the transfer, not for the disk read alone. A read of the disk that outlasts its request holds the place itself until the disk
answers: a disk that hangs fills the provider's places and makes it busy, and no more. A root or a document is read within 10 s. A reader that takes nothing for 5 s of a part that is on its way to it loses its connection. A connection has at
most two streams for each serve of the provider. A range is answered once its first 256 KiB are read; the rest is read in
pieces of 1 MiB, at most two of them ahead of the stream. A read that fails after the answer began resets the stream. The consumer hands each
frame on as it arrives, so a guest has its first chunk after one round trip and one piece, and a body cut in the middle leaves the bytes before the cut:
the rest is asked of another source.

## Open work

The time and the provider's CPU of a peer read over HTTP/2 on TLS are not measured
([decisions/open-questions.md](../decisions/open-questions.md#peer-transport-cost)).

## Vectors

`vectors/peer-transport/` holds a `RangeRead` and a busy `RangeAnswer` with their expected decodes, and three encoding-level
refusals (a truncated length-delimited field, a varint of 11 bytes, a wrong wire type). The provider's unit tests cover the
semantic refusals, which decode as valid protobuf: a request ID of 15 bytes, a digest of 31, a `maximum_bytes` of 0 and of
16 MiB + 1, a range past the object's size, and an unknown priority.
