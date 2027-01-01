# Artifacts

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | What an artifact is, its kinds and identities, the manifest and content identity, a sealed checkpoint and its digest, what a restore trusts, registry states, restore descriptor kinds, ownership and grants, the recovery binding, and what a node holds |
| Owner area | artifacts |
| Depends on | [contracts/identity.md](../contracts/identity.md#artifact-id), [artifacts/formats.md](formats.md), [artifacts/encode.md](encode.md), [artifacts/publication.md](publication.md), [artifacts/collection.md](collection.md), [artifacts/remote-reads.md](remote-reads.md) |

## Identities kept apart

| Identity | Names | Changes when |
|---|---|---|
| Artifact ID | One registry or checkpoint artifact: an owner and a publication marker | Never |
| Content digest | The canonical manifest of an artifact's closure | Never; a manifest is immutable |
| Assigned name | One object that a guest's writes made | Never; assigned once |
| Content name | One object named by the SHA-256 of its bytes | Never |
| Chain identity | One disk or memory chain document | Never |
| Physical copy | One upload of one object to one origin | A new upload is a new copy |

A grant, a revocation, a copy repair or a policy change never changes a content identity: the
manifest carries no access policy and names no copy.

## Kinds of source

A start pins exactly one immutable source:

| Source | Identity | Owner | Access decided |
|---|---|---|---|
| Registered | Artifact ID and content digest | One tenant, for life | By the control plane, at admission |
| Content | Content digest only | None: node capacity | None |
| Checkpoint | Artifact ID only: a checkpoint a node sealed before anything read it | Governed as content is | None |

The bytes of a registered or content source are checked against the content digest. A checkpoint has
no content digest until a publication reads it; what it reads lazily is a chain, checked by the
digests of its own documents. A node-local template has an operator-configured name that never
appears in a grant or a registry row.

| Artifact kind | What it is |
|---|---|
| `rootfs` | A template version's disk |
| `snapshot` | A startup checkpoint, a fork or pause checkpoint, a recovery checkpoint, a replica |
| `toolkit` | A toolkit's EROFS image ([node/toolkits-and-exports.md](../node/toolkits-and-exports.md)) |

## The manifest and content identity

An **artifact manifest** describes one artifact's closure:

| Field | Meaning |
|---|---|
| `version` | 1 |
| `version` | 1 |
| `artifact_id` | The artifact's ID |
| `kind` | One of the kinds above |
| `tenant_id` | The owner; must equal the tenant inside `artifact_id` |
| `parent` | The parent content digest (64 lowercase hexadecimal digits), or `null`. The store takes only the digest of the parent the record holds: nothing would keep another. A recovery checkpoint has none |
| `blobs` | One entry per stored file, in this key order: `name`, `digest` (SHA-256 as 64 lowercase hexadecimal digits), `size`, `media_type`; sorted by name |

A manifest is **frozen** by validating it, sorting its blobs, and encoding it as compact JSON with the keys in the order of the table above (not
sorted); its content digest is the SHA-256 of that encoding, spelled `sha256:<hex>` on the control-plane wire. The recovery binding is not in the
manifest: the store holds it in the artifact's row and recomputes the artifact ID from it at the commit. A reader accepts manifest bytes only when they re-encode to the same bytes. Unknown
fields are refused. Limits: at most 16,384 blobs and at least 1; at most 4 MiB encoded; at most 1 TiB
per blob and 16 TiB per artifact; unique names and digests; a blob name is relative, `/`-separated,
with no empty, `.` or `..` part, no NUL, backslash or control byte, at most 240 bytes.

### A sealed checkpoint and its digest

A pause and a fork source seal a checkpoint before anything reads its files. The seal names the
checkpoint by its artifact ID and describes its closure by a **layout**: the name, size and media type
of each blob. It reads no file, so it costs a `stat` of each and does not grow with the guest. A sealed
artifact has no manifest and no content digest.

The digest exists once something has read the closure: the publication's encode step reads the blobs
it stores once, refuses a closure that is not the layout the seal saw, builds the manifest that names
every blob by its content, and answers it with its digest ([artifacts/publication.md](publication.md)).
A file that a chain stands for (a guest's memory, a disk) is a **chained file**: the publication stores
the chain, not the file; the manifest does not name it; the encode checks its length against the
layout; the publication root names it with that length for a reader to lay out as a hole.

A capture of a sandbox with an inline network policy adds one blob before its seal, `network-policy`:
the canonical bytes of the policy document, which a restore reads before it asks the control plane
([node/network/enforcement.md](../node/network/enforcement.md)).

**The canonical bytes of the VMM's checkpoint manifest.** That one blob (`snapshot.json` in the closure) embeds absolute host
paths, which differ by node and change when the closure is copied under `published/`; every other blob is canonical exactly as
stored. Its canonical bytes, over which its blob digest and size, and so the manifest digest, are computed: parse it as JSON;
rewrite every string path under the artifact root to `$ARTIFACT/<rest>`; remove every key named `node_local`, at any depth
([vmm/README.md](../vmm/README.md#checkpoint-manifests)); serialize it compactly. A published manifest therefore never holds
`node_local`.

### What a restore trusts

The anchor of a restore is the location the control plane holds: it names the publication root, and
the root names everything else.

| Step | Check |
|---|---|
| Location to root | The origin holds the root under the name in the location |
| Root to descriptor | The root names the descriptor's artifact and content digest, and the same memory and disk chains |
| Root to manifest | The manifest in the root is valid under the content digest |
| Manifest to blobs | Each blob a restore lays out arrives at the size the manifest names |
| A laid-out closure, reused | A restore takes a closure with no lock where this boot of the host laid it out or verified it and each blob is at the size its manifest names; it verifies a closure of an earlier boot by its manifest digest once, under the closure's preparation lock, and then marks it as this boot's; a blob at another size fails the check whatever the node remembers, and the closure is fetched again ([remote-reads.md](remote-reads.md#a-restores-files)) |
| Chain to artifact | A memory chain's subject is the artifact, and its document is the one the descriptor names; a disk chain's document is the one the descriptor names |
| Chain to objects | Each object of a chain is the one the chain names; each compressed block's CRC32C is checked as it is decoded |

**No step hashes the payload it reads**: what an origin or a peer sends under a name is the content of
that name, and integrity comes from CRC32C per block where the block is decoded, with a bad block
fetched again alone. A tools drive is the exception: it is hashed against its digest before import,
because it is PID 1 of every guest booted from it. The control process keeps each root, disk chain and
memory chain it read, frozen, under its digest (up to 64 MiB of each kind), so later restores of a
checkpoint read none again.

## Registry states

The control store holds one state per artifact:

| State | Meaning | Readable |
|---|---|---|
| `staging` | The record exists for one operation; the closure is not complete | No |
| `sealed` | The closure is complete on the producing node | Only under the matching operation |
| `ready` | The durable origin holds every object and the root that names them | Yes, by the access rule |
| `held` | Only peer nodes hold the closure (a handoff's checkpoint); the record names the root and the holders | Only by the handoff's restore |
| `deleting` | Released; an hour later it reaches no durable object | No |
| `purging` | A collector's condemnation has taken the record on an origin | No |
| `purged` | A collector ended the record, or no origin ever held anything for it | No |

State moves forward: `staging` → `sealed` → `ready` (or `held`), then `deleting` → `purging` →
`purged`. The one step back is `purging` → `deleting`, when a collector gives up a condemnation and no
origin holds a purge. Nothing moves an artifact back to `ready`.

### Restore descriptor kinds

A node restores from an **authorized descriptor**, whose kind is `sealed`, `committed`, `ready` or
`held`. `held` names a handoff's checkpoint that only peers hold; the node restores it by importing it
from a holder. `committed` names an artifact the owning node holds locally with no durable location;
only a node forms one, for artifacts in its own store.

## Ownership and grants

The owner is in the artifact ID. Access is decided in the control store when a start is admitted, by
one predicate:

1. A published artifact (`art1-pub-`) is readable by every tenant of the cell.

2. The owner can always read its artifact.

3. Otherwise the reader must be in the artifact's grant set.

| Rule | Value |
|---|---|
| Grantees per artifact | At most 1,024 |
| The owner in its own grants | Never |
| A published artifact's grants | None |
| The owner's `artifact_sharing` policy | `none` (default), `grants` or `publish`; it must permit the grants or the marker |
| When grants are fixed | When a template version is made; a checkpoint carries none |

A denial reads as absence. The node holds no grant table and never evaluates the predicate. The
publication marker is inside the ID, and the ready transition requires the manifest's `artifact_id` to
equal the staged ID, so the marker has the integrity of the bytes. A seal or a registration asks one
statement whether any blob it names belongs only to artifacts its tenant may not read, so a tenant
cannot claim another tenant's object by naming its digest.

## Recovery binding

A **recovery binding** is the triple (sandbox, tenancy, pause operation) that makes a checkpoint the
recovery content of one sandbox. The checkpoint's artifact ID is derived from it
([contracts/identity.md](../contracts/identity.md#artifact-id)), so the store checks the binding against the ID it is given. **Only a node-driven commit writes a recovery binding**: an archive commit, a handoff commit and a replica commit; the store
recomputes the artifact ID from (sandbox, tenancy, operation) and refuses another. No stage, seal or ready request carries it. A replica is a
recovery checkpoint by construction (its operation is the round's), so a revert of its restore may leave it as the archive; an ordinary snapshot
never becomes a recovery checkpoint.

## What a node holds

| Holding | Store | Page |
|---|---|---|
| Rows for artifacts it sealed or installed, with the layout and, once read, the manifest | Node database `artifacts` | [node/store.md](../node/store.md#node-tables) |
| Published closures, descriptors and chain objects | `published/` under the artifact root; objects in `published/objects/` | [artifacts/publication.md](publication.md) |
| Closures laid out from an origin | `materialized/` under the artifact root | [artifacts/remote-reads.md](remote-reads.md) |
| Sparse chunks and complete objects | The remote process's range caches and hydration store | [artifacts/remote-reads.md](remote-reads.md) |
| Manifests it can serve to peers | Told to the remote process | [artifacts/remote-reads.md](remote-reads.md#peer-discovery) |
| Every tools drive it imported | The tools pool | [guest/boot-contract.md](../guest/boot-contract.md#tools-drive) |

A node never holds another node's origin credentials. A managed node never mints a registry artifact
ID at will: the API server names template versions and operation artifacts, and recovery checkpoint IDs are
derived (a replica's by the node from its round's operation, which the store derives again).

## Invariants

1. An artifact's owner and publication are in its ID and never change; a denial looks like an absence.

2. Artifact state moves forward; nothing moves an artifact back to `ready`.

3. Only the archive commit writes a recovery binding.

4. A grant or a policy change never changes a content identity.

5. A write that spans stores starts from one immutable selected result ([artifacts/encode.md](encode.md)).

6. Only a collector holding its origin's fenced tenure deletes an origin object, after every admitted
node acknowledged the condemnation, and each delete names one physical copy ([artifacts/collection.md](collection.md)).
