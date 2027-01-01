# Vectors

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The golden vectors of every format and contract: each file, the page that defines it, its expected decode or refusal, and which vectors this design produces and which an implementation owes at milestone M0 |
| Owner area | contracts |
| Depends on | [contracts/README.md](../contracts/README.md#vectors), [implementation/milestones.md](../implementation/milestones.md) |

A vector is a valid input with its expected decode, or an invalid input with its expected refusal. A binary vector `x.bin` has its expectation in `x.expected.json`;
a JSON vector holds its inputs and expectations together. `docs/tools/check_vectors.py` decodes every produced vector with decoders written from the defining pages
(standard library only) and fails where a file is not what the encoders produce from the pages and schemas of now; `--write` produces them. **An implementation's own decoders must decode every vector the same way.**

## The copy in the implementation

Code never names a path of this directory ([architecture/workspace.md](../architecture/workspace.md)). The implementation keeps a byte-identical copy of
every vector file under its own `fixtures/vectors/`, with `fixtures/vectors/MANIFEST.sha256`: one line per file, its SHA-256 in hexadecimal, two spaces, its
path, sorted by path. `python3 docs/tools/check_vectors.py --manifest` prints the manifest of this directory; a CI step compares the two and fails on any
difference, so a vector changes here first and the copy follows in the same change. Tests read only the copy.

The messages with every field are written from the schema files, so a changed contract changes their lines. A member of the internal
contract that stands in no body fails a test of the code generation. **A reviewer reads that difference:** a line that
gained a field is a minor change; a line whose field left, moved or changed its type is a breaking one ([contracts/README.md](../contracts/README.md#versioning)).

## Produced

| Files | Defined by | Covers |
|---|---|---|
| `identity/sandbox-id.valid.json`, `sandbox-id.invalid.json` | [contracts/identity.md](../contracts/identity.md#sandbox-id) | Parsing into parts; refusals of length, format, character, case and range |
| `identity/disk-version-id.valid.json`, `disk-version-id.invalid.json` | [contracts/identity.md](../contracts/identity.md#operations) | Parsing into the sandbox, its tenant and tag, and the UUID; refusals of length, format and character |
| `disk-versions/record.valid.json`, `record.invalid.json` | [node/disks/versions.md](../node/disks/versions.md#the-version-store) | The bytes of a version's record in each state and with each field that may be absent; refusals of a field, a disk and a state that nobody knows, of a missing field and of half of a record |
| `disk-versions/block-set.valid.json`, `block-set.invalid.json` | [node/disks/versions.md](../node/disks/versions.md#the-version-store) | The runs of a block set; refusals of a length, of an empty run, and of runs out of order or touching |
| `identity/derived.valid.json` | [contracts/identity.md](../contracts/identity.md#operations) | `attempt_id` from v7 and v8 operations, a fork child, the mutation operation on two resources, the resume attempt and execution, the archive artifact, the artifact of a durable disk version, the traffic resume, a node's own pause, a replica round, a warm refill after a v7 and after a v8 take |
| `identity/request-digest.valid.json` | [contracts/identity.md](../contracts/identity.md#canonical-request-digest) | Digests; a body with another field order and a null gives the same digest; a non-ASCII value |
| `node/owner-lease.valid.json` | [node/restart-and-adoption.md](../node/restart-and-adoption.md#owner-lease) | Claims with and without a tenant; a forged generation refused |
| `disk/delta-header.valid.bin`, `.invalid-crc.bin`, `.invalid-name.bin` | [node/disks/format.md](../node/disks/format.md#header) | A sealed delta header; a CRC mismatch; a parent name with `/` |
| `memory/run-table.valid.bin`, `.invalid-overlap.bin`, `.invalid-crc.bin` | [node/memory/layers.md](../node/memory/layers.md#run-table) | Layer, zero and offset runs; an overlap; a CRC mismatch |
| `artifacts/chunk-record.valid.bin`, `.invalid-crc.bin` (with `chunk-record.chunk.bin`) | [artifacts/formats.md](../artifacts/formats.md#publication-chunk-and-sparse-chunk-record) | A `CHNK` record of a 16 KiB chunk; a record of another chunk |
| `artifacts/bitmap.valid.bin`, `.invalid-crc.bin` | [artifacts/formats.md](../artifacts/formats.md#generation-bitmap) | Owned pages across word boundaries; a flipped bit |
| `network-policy/documents.valid.json`, `documents.invalid.json` | [contracts/api/network-policies.md](../contracts/api/network-policies.md#canonical-bytes) | Canonical bytes and digests with normalization (case, trailing dot, suffix patterns, CIDR host bits and aggregation, IPv4-mapped addresses, port merges); refusals, an oversize document (1,025 rules) among them |
| `tickets/tickets.valid.json`, `tickets.invalid.json` | [contracts/tickets.md](../contracts/tickets.md#vectors) | Each profile, a ticket expired inside the skew; refusals of version, key, tenant, port, unknown claim, `kid` characters, signature, expiry, size and shape |
| `forwarded-metadata/forwarded.valid.json`, `forwarded.invalid.json` | [control-plane/ingress.md](../control-plane/ingress.md#forwarded-metadata) | The MAC over the ten fields, with and without a `Host`; a field changed after signing; times outside the bound in both directions |
| `guest-wire/frames.valid.json`, `frames.invalid.json` | [contracts/guest-wire.md](../contracts/guest-wire.md) | Framed control frames (hello, a restore seed, hello_ack, a probe and its answer, a refusal, keepalive, the write-back of one disk and of the root, a hello and a hello_ack with a field of a later minor) checked against [schemas/agent-operations.schema.json](../contracts/schemas/agent-operations.schema.json); an unknown op, a 129-byte key, a hello with no wire, an unknown field in a frame behind the greeting, a process's input and output as control frames, a zero length, a length over 1 MiB |
| `node-control/bodies.valid.json`, `bodies.invalid.json` | [contracts/node-control.md](../contracts/node-control.md#bodies) | Bodies checked against [schemas/internal-api.schema.json](../contracts/schemas/internal-api.schema.json); another ID format, an unknown field, an unknown outcome, a long tenant, an empty list |
| `node-control/whole-bodies.valid.json` | [schemas/internal-api.schema.json](../contracts/schemas/internal-api.schema.json) | One body a line: each request, answer and stored record of the internal routes with every field, and each form of each choice. A nested type is whole in the first body that has it |
| `fact-plane/`, `placement/`, `peer-transport/`, `node-channels/` `messages.valid.json`, `messages.invalid.json` | Each contract's schema in [contracts/schemas/](../contracts/schemas/) | Messages encoded with fields in field-number order (a decoder accepts any order and skips unknown fields), each value in its canonical decoded form; a truncated field, an 11-byte varint, a wrong wire type. The fact plane and placement also hold each message with every field, and each arm of each frame |
| `errors/codes.valid.json` | [contracts/errors.md](../contracts/errors.md#public-codes) | Every public code, its status and retryability; checked against the page |
| `lifecycle/pause-plan.valid.json` | [lifecycle/pause-resume.md](../lifecycle/pause-resume.md#the-pause-plan) | Every row of the pause plan, a cell a member; `any`, `absent`, `N` and `N > 0` stand as on the page; checked against the page |

## Owed at milestone M0

Every vector the M0 exit names is now produced, each by a **reference encoder in `check_vectors.py` written from its defining page alone** (the
standard library, plus RFC 8032's Ed25519 for tickets and a literals-only LZ4 encoder with a full LZ4 decoder for ZFile), and checked by a decoder
there. A vector produced by an implementation's own encoder proves nothing and is not accepted; where a page leaves a byte undecided, the change that
adds a vector decides it in the page first. `check_vectors.py --m0` fails while any owed vector is missing; the M0 exit also needs the implementation's
decoders to decode every vector the same way ([implementation/milestones.md](../implementation/milestones.md)). The checker refuses a vector file it
has no decoder for.

| Files | Defined by | Covers |
|---|---|---|
| `disk/partial-write.valid.json`, `disk/zero-over-data.valid.json` | [node/disks/format.md](../node/disks/format.md#worked-examples) | Both worked examples as sealed files (sparse segments: header, map, map CRCs, payload) with each block's expected read through its parent |
| `disk/chain-index.valid.bin`, `disk/device-descriptor.valid.bin` | [node/disks/format.md](../node/disks/format.md#chain-index) | An index of two files with an owned zero; a descriptor with its alias |
| `vmm/dirty-set.valid.bin`, `.invalid-padding.bin` | [vmm/firecracker.md](../vmm/firecracker.md) | One slot with pages across word boundaries and its host address; a slot whose padding is not zero |
| `artifacts/lsmt-layer.valid.bin`, `.invalid-size.bin` | [artifacts/formats.md](../artifacts/formats.md#lsmt-layer-file) | A layer with a data run and a zeroed run, header and trailer; a trailer of another record size |
| `artifacts/zfile.valid.bin`, `.invalid-block-crc.bin` | [artifacts/formats.md](../artifacts/formats.md#zfile) | Three LZ4 blocks with their CRCs, jump table and records; a block whose CRC is wrong |
| `artifacts/root.valid.bin`, `.invalid-bundle.bin`, `.invalid-version.bin`, `.invalid-copies.bin` | [artifacts/formats.md](../artifacts/formats.md#publication-root) | A root carrying one document in its bundle; a bundle length that lies; version 3; a `copies` list that misses one object the root references |
| `artifacts/root.valid-image-reads.bin`, `.invalid-image-reads-copy.bin` | [artifacts/formats.md](../artifacts/formats.md#publication-root) | A root that names an image-reads document; one whose `copies` list misses it |
| `artifacts/root.valid-base.bin` | [artifacts/formats.md](../artifacts/formats.md#publication-root) | A root that names the image which its disk chain's lowest layer is, with no copy of it |
| `artifacts/image-reads.*` | [artifacts/formats.md](../artifacts/formats.md#image-reads-document) | An encoding in key order with its digest, and the runs a reader takes of one image; refusals of the major, the images, their runs and unknown or missing keys |
| `artifacts/manifest.*`, `artifacts/block-manifest.*`, `artifacts/memory-manifest.*` | [artifacts/README.md](../artifacts/README.md#the-manifest-and-content-identity), [artifacts/formats.md](../artifacts/formats.md#chains) | Encodings in key order with their digests (and the disk chain's assembly digest); refusals of order, unknown keys, geometry, counts and sizes |
