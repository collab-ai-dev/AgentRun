# Identity and canonical encodings

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | Every identity of AgentRun: its derivation, canonical encoding, validation, uniqueness scope and lifetime; the shared hash construction; canonical request digests |
| Owner area | contracts |
| Depends on | [contracts/README.md](README.md), [lifecycle/README.md](../lifecycle/README.md), [artifacts/formats.md](../artifacts/formats.md) |

## Purpose

Two parties that must name one thing alike **derive** the name. Neither mints it alone. This page
defines every identity once. Other pages use the names defined here and link here.

## Rules for every identity

1. An identity has one spelling. A parser refuses every other spelling. No identity is case
insensitive.

2. A derived identity is a function of fields that both parties hold. Its derivation uses the
construction in [the shared hash](#the-shared-hash).

3. The time in an identity is a **time hint**. It orders identities and keeps store keys local.
No admission, retention, fencing or lateness decision reads it. A request states its own
lateness bound (`not_after`).

4. An identity that a public request may carry is listed in [Public and internal](#public-and-internal).
A run identity (tenancy, execution) is internal and no public request carries it.

5. Every derivation has golden vectors in [vectors/identity/](../vectors/identity/README.md).

## Encodings used by identities

| Encoding | Definition |
|---|---|
| base36 | Digits `0-9` then `a-z`, value 0 to 35. Lower case only. A fixed-width field is left-padded with `0`. Text order of two fixed-width fields equals numeric order. |
| UUID text | 32 lower-case hexadecimal digits, no hyphens (`simple` form). A parser refuses hyphens, braces and upper case. |
| UUID bytes | 16 bytes, big-endian, RFC 9562 layout |
| UUIDv7 layout | Bytes 0..6: 48-bit Unix milliseconds, big-endian. Byte 6 high nibble: `0x7`. Byte 8 high two bits: `0b10`. Other bits: random or derived. |
| UUIDv8 layout | Bytes 0..16 from a digest, then byte 6 high nibble set to `0x8` and byte 8 high two bits set to `0b10` |
| u64 text | Decimal, no sign, no leading zero except for `0` |

## The shared hash

Every derived identity uses `H(domain, f1, ..., fn)`:

```
H(domain, f1..fn) = SHA-256( len(domain) || domain || len(f1) || f1 || ... || len(fn) || fn )

```

`len(x)` is the byte length of `x` as an 8-byte big-endian unsigned integer. `domain` is an ASCII
string listed in the table of each identity. A domain string is part of the identity and never
changes. Integer fields are encoded big-endian at their stated width. A UUID field is its 16
bytes. A text field is its UTF-8 bytes.

Two layouts turn a digest `d` into a 128-bit identity:

| Layout | Bytes 0..6 | Byte 6 | Byte 8 | Other bytes |
|---|---|---|---|---|
| `v8(d)` | `d[0..6]` | `(d[6] & 0x0f) \| 0x80` | `(d[8] & 0x3f) \| 0x80` | `d[i]` |
| `v7(t, d)` | `t` as 48-bit big-endian Unix ms | `(d[6] & 0x0f) \| 0x70` | `(d[8] & 0x3f) \| 0x80` | `d[i]` |
| `keep(s, d)` | `s[0..6]` | `(s[6] & 0xf0) \| (d[6] & 0x0f)` | `(s[8] & 0xc0) \| (d[8] & 0x3f)` | `d[i]` |

`keep(s, d)` keeps the layout of a source UUID `s`: a derivation from a v7 source carries its time
hint, and a derivation from a v8 source carries none.

## Identity table

| Identity | Canonical text | Derivation or source | Validation | Uniqueness scope | Lifetime |
|---|---|---|---|---|---|
| Tenant ID | 8 base36 characters | The control store draws it uniformly from `[0, 36^8)` by rejection sampling when an operator registers a tenant name. A collision draws again, at most 8 times, then the registration fails closed. A standalone node reads its tenant IDs from its configuration. | Exactly 8 characters of `[0-9a-z]` | The cell (control store); the node (standalone) | Forever; never reused |
| Tenant name | 1 to 63 characters of `[a-z0-9-]`, first and last alphanumeric | The operator | As stated | The cell | Until the tenant is retired |
| Node ID | 1 to 63 characters of `[a-z0-9-]`, first and last alphanumeric | Operator configuration | As stated | The cell | As long as the operator keeps it |
| Node tag | 8 base36 characters | The node draws it once for its node ID, uniformly, and stores it in its node database. The control store binds it at the first accepted registration. Before that acceptance a tag taken by another node is drawn again; after it, never. | 8 characters of `[0-9a-z]` | The cell: one tag names at most one node, and one node bears one tag | As long as the node ID |
| Instance (boot incarnation) | UUID text | UUIDv7 layout. Time: the host's boot time in seconds (`btime` of `/proc/stat`) times 1000. The 74 other bits: bytes 6..16 of the host's boot ID (`/proc/sys/kernel/random/boot_id`), with version and variant set. An operator may pin it in the configuration for a host whose boot does not define the run (a pod). | UUID text, version 7 | Global | One host boot |
| Process epoch | UUID text | A random UUIDv7 that each start of the control process mints | UUID text | Global | One process start |
| Sandbox ID | `ar1-{tenant}-{id}-{tag}`: 47 characters | See [Sandbox ID](#sandbox-id) | See [Sandbox ID](#sandbox-id) | Global | Forever; never reused |
| Tenancy | u64 text | 0 at birth. Only the anchor's resume transition raises it, by one ([control-plane/anchors.md](../control-plane/anchors.md)) | u64; overflow refuses the transition | One sandbox | The sandbox's life |
| Execution | UUID text | A node mints a random UUIDv7 for each create. A local resume's execution is its operation ID, so recovery that retries the resume, or finalizes an adopted resumed VM, keeps one execution. A rollback's execution is the request's `execution_id`, which the caller chooses. An archived restore's execution is derived: `v8(H("agentrun-resume-execution", attempt operation))`. | UUID text | One sandbox | One run |
| Run | The pair (tenancy, execution) | As above | Both fields present | One sandbox | One run |
| Execution generation | u64 | A node-local counter on one sandbox row. The node writes 1 when it writes the row (a create, a restore, a fork child). Each later start on the row adds one (a local resume, a rollback, a cold-boot resume, a paused handoff's adoption, a take of frozen warm stock), and the end of the run adds one. Recovery of an interrupted resume or rollback accepts the row's value or one more | u64 | One sandbox row on one node | The row; never leaves the node |
| Roster sequence | u64 | `((ms since 2026-01-01T00:00:00Z) << 20) \| counter`. The counter has 20 bits and resets each millisecond. A node resumes at `max(stored floor, clock)` and stores a floor 30 s ahead of what it hands out. | u64 | One node incarnation | Never moves backwards within an incarnation |
| Request ID | UUID text | A random UUIDv7 that the first receiver mints when a request carries none | UUID text | Logs | One request; never part of any semantic digest or identity |
| Idempotency key | 1 to 256 bytes, each in `0x21..=0x7e` | The caller | As stated; otherwise `invalid_request` | One tenant | The retention of its operation's owner after the operation ends ([contracts/api/README.md](api/README.md#idempotency)) |
| Operation | UUID text | See [Operations](#operations) | UUID text | Global | Its record's retention |
| Tools release | 1 to 64 characters, the first of `[a-z0-9]`, the rest of `[a-z0-9._-]` | The operator | As stated | The cell | Until retired; a pinned release is kept |
| Backend ID | `fc-` or `ch-`, 16 lowercase hex digits, `-`, a decimal sequence from 1 | The control process: the hex digits are a random u64 it draws at each start, the sequence counts the VMMs it starts | As stated | One node | One VMM; it names the VMM's run directory and cgroup leaf |
| Offer | UUID text | A random UUIDv7 the node mints for each ready offer ([contracts/placement.md](placement.md#messages)) | UUID text | One node | The offer's TTL |
| Condemnation | u64 | The control store assigns one more than the largest of the origin's condemnations, in the transaction that writes it | u64 > 0 | One origin | Until purged |
| Archive attempt | UUID text | A random UUIDv7 the node mints when an archive attempt starts and at each retry, journaled in the archive row with its `commit_not_after` before the publication ([Operations](#operations)) | UUID text, version 7 | Global | Until the control store drops the settled attempt |
| Disk version | `dv1-{sandbox}-{uuid}`: 84 characters | A random UUIDv7 that the node mints for each take attempt, journaled in the take's row before the cut. Never derived from the idempotency key: a repeat is found by that row and by the record's digest | As stated; the sandbox ID must parse, the UUID is the 32 lower-case hexadecimal digits, and nothing stands before or after | Global | Until the version is dropped, expires, or its sandbox ends; a durable version until its own end |
| Attempt | The sandbox ID of the attempt | `attempt_id` below | Sandbox ID | Global | The attempt |
| Semantic digest | `sha256:` + 64 hexadecimal digits | See [Canonical request digest](#canonical-request-digest) | As stated | One operation | The operation's record |
| Template name | `{tenant}/{name}`, the routes' `{owner}/{name}` with `owner` the tenant ID; `name` is 1 to 128 characters of `[a-z0-9._-]`, first character alphanumeric | The tenant | As stated | The cell | Until deleted |
| Template version | `{tenant}/{name}@{n}`, `n` a u32 from 1 | The control store assigns `n` as one more than the highest version of the name, in the registering transaction | As stated | One template name | Forever; a version is immutable |
| Artifact ID | `art1-{tenant}-{uuid}` or `art1-pub-{tenant}-{uuid}` | See [Artifact ID](#artifact-id) | As stated; the tenant must parse | Global | The artifact's life |
| Checkpoint | An artifact ID of kind `snapshot` | A capture names it. A recovery checkpoint derives it: [Artifact ID](#artifact-id) | As artifact ID | Global | The artifact's life |
| Content digest | `sha256:` + 64 hexadecimal digits | SHA-256 of the canonical bytes of a manifest ([artifacts/formats.md](../artifacts/README.md#the-manifest-and-content-identity)) | As stated | Global | Forever |
| Assigned name | `uuid7:{tenant}-{uuid}` | The writer of an object that a guest's writes make (a memory generation's data, frame index and bitmaps of an extension; a disk layer of a sealed delta) assigns a random UUIDv7, with the tenant whose guest wrote the bytes. A writer installs a name only where no object holds it, so a name stands for one byte string. Nothing checks an object against an assigned name: its blocks carry CRC32C. Every other object is named by the SHA-256 of its bytes (`sha256:` + 64 hex). | As stated | Global | The object's life |
| Chain identity | `sha256:` + 64 hexadecimal digits | The SHA-256 of the chain's canonical document (a disk chain's block manifest or a memory chain's memory manifest). A remote part is named by (chain identity, first generation, last generation). ([artifacts/formats.md](../artifacts/formats.md#chains)) | As stated | Global | Forever |
| Physical copy | `{assigned name}.{copy}`; `copy` is UUID text, version 7 | The uploader mints `copy` for each upload of an object to an origin | As stated | One origin | Until its delete lands |
| Admission generation | u64 | A scheduler counts how many times its fairness admitted one operation | u64 | One operation on one replica | The operation |
| Network slot generation | u32 | See [node/network/topology.md](../node/network/topology.md#slots) | u32 | One node | One slot use |

## Sandbox ID

A sandbox ID is `ar1-{tenant}-{id}-{tag}`:

| Part | Width | Meaning |
|---|---|---|
| `ar1` | 3 | Format version. Never dropped. |
| `{tenant}` | 8 | The tenant ID. A tenant's sandboxes form one key range. |
| `{id}` | 25 | 128 bits as fixed-width base36. `36^25 > 2^128`, so 25 characters hold every value. |
| `{tag}` | 8 | The node tag of the **birth node**: the node that minted the ID |

The length is 3 + 1 + 8 + 1 + 25 + 1 + 8 = 47 characters. `{port}-{sandbox_id}` for a port of up
to 5 digits is at most 53 characters, so it fits one 63-character DNS label.

Validation, in order:

1. The length is 47 and the separators are at positions 3, 12 and 38. Otherwise
`invalid_length` or `invalid_format`.

2. Every other character is in `[0-9a-z]`. Otherwise `invalid_character`. Upper case and signs are
refused, so one ID has one spelling.

3. `{id}` decodes to a value at most 2^128 - 1. Otherwise `out_of_range`: the text names no
sandbox.

In binary form `{id}` is 16 big-endian bytes, the tenant 8 ASCII bytes and the tag 8 ASCII bytes. A roster entry's canonical bytes
hash the tenant instead ([contracts/fact-plane.md](fact-plane.md#roster)).

The tag is a **routing hint**. It never decides an owner: a sandbox that leaves its birth node has
an anchor that names its owner ([control-plane/anchors.md](../control-plane/anchors.md)).

### How a sandbox ID is born

| Birth | `{id}` | `{tag}` |
|---|---|---|
| A create attempt of a managed cell (boot, restore or take) | `keep(operation, H("agentrun-create-attempt", tenant, operation, target instance))` | The target node's tag |
| A fork child | `v7(accepted_at, H("agentrun-fork-child", tenant, operation, accepted_at as u64 ms, slot as u32, target instance))` | The target node's tag |
| A create on a standalone node | A random UUIDv7 | The node's own tag |
| A startup build's sandbox | `keep(operation, H("agentrun-create-attempt", tenant, operation, target instance))`, as a create attempt | The build node's tag |
| A startup build's recorder | `keep(operation, H("agentrun-build-recorder", tenant, operation, target instance))` | The build node's tag |
| A fork child on a standalone node | `keep(operation, H("agentrun-local-fork-child", tenant, operation, slot as u32, node instance))`, `operation` the fork's mutation operation | The node's own tag |

`tenant` is the 8 ASCII bytes of the tenant ID. `operation` and `target instance` are UUID bytes. A fork child's `slot` is its index among
the fork's children, 0 to `count - 1`.
The create request carries no sandbox ID. The node that accepts it checks the request's target
instance against its own first and then derives the same ID that the scheduler derived. So:

- a repeated delivery of one attempt to one node names one sandbox;

- two attempts on two nodes never share an ID;

- a scheduler with a stale view of a node gets a refusal, never a second name;

- a fork child refused by one candidate takes a new ID on the next candidate.

## Operations

| Operation | Derivation |
|---|---|
| A mutation that carries an idempotency key | `v8(H("agentrun-mutation", tenant, resource, key))`. `tenant` is the caller's tenant; on an operator route that names a sandbox (a migration), it is the tenant in that sandbox's ID. For `POST /internal/v1/migrations`, `resource` is `migrations`; the semantic digest names the sandbox, so one key on two sandboxes is `idempotency_conflict`. `resource` is the target's text: a sandbox ID for a route on a sandbox, a template name for a route on a template, the target's own ID for a route on any other single resource (an artifact ID for `/v1/snapshots/{artifact_id}`, a toolkit ID, a warm profile ID, and `{policy_id}@{version}` for a policy version), or the collection name (`sandboxes`, `templates`, `toolkits`, `migrations`) for a route that makes a new resource. A key reused on another resource is another operation. |
| A create (a create takes no idempotency key) | A random UUIDv7 minted by the API server; its hint is the receipt time |
| An archived-resume attempt at tenancy `t` | `v8(H("agentrun-resume-attempt", request operation, t as u64))`. `t` is the tenancy the attempt assigns: the archived anchor's tenancy plus one. A handoff's first restore attempt takes the migration's operation as the request operation and the source's tenancy plus one |
| A handoff's pause of its source | `v8(H("agentrun-handoff-pause", migration operation))` |
| An archive attempt (an archived pause's, an archive delay's or a handoff's commit) | A random UUIDv7 that the node mints when the attempt starts and journals with its `commit_not_after` before it publishes; a retry mints a new one. The commit and the abandon carry it. It is not an artifact ID |
| A migration an evacuation starts | A mutation of `migrations.create` under the sandbox's tenant, whose key is `evac-{instance}-{sandbox}-{window}`: `instance` the node instance UUID as 32 lowercase hex digits, `sandbox` the sandbox ID text, `window` the admin worker's Unix time in seconds divided by 60, in decimal. Another try after one that failed has `-{failed_at}` behind it: the `at` of the failure in the evacuation's row, in Unix milliseconds |
| A node's own pause (expiry, idle or a lost network) | `v8(H("agentrun-own-pause", sandbox ID text, cause, anchor as i64, attempt number as u32))`. `cause` is `expiry-pause`, `auto-pause` (idle) `expiry-disk-pause` (the disk-only pause after a hook abort at expiry) or `network-lost` (the run's network slot is gone, and its next run has another). `anchor` is what makes the pause the one it is: the row's expiry deadline for an expiry cause, the execution generation for a lost network, the time the sandbox went quiet for an idle one, as the row records it. A local resume keeps the tenancy, so the anchor, not the tenancy, tells a later pause from an earlier one. The attempt number counts from 0; after a restart the node reads the journal from attempt 0 up to the first attempt not recorded as failed |
| A node's internal kill | `v8(H("agentrun-internal-kill", what, sandbox ID text))`, its request digest the SHA-256 of `what` and the sandbox ID joined by `/`. `what` is `end-failed-restore/<operation>` (the kill that ends a failed archived restore) or `discard-superseded-run/<tenancy>/<execution>` ([lifecycle/archive.md](../lifecycle/archive.md)). The same kill asked again carries the same ID, so it is answered from its row |
| A traffic resume of a paused run | `v8(H("agentrun-traffic-resume", sandbox ID text, tenancy as u64, execution))` |
| A replica round | `v8(H("agentrun-replica-round", sandbox ID text, tenancy as u64, round as u64))` |
| An operation that follows another: a warm refill after a take | `keep(source, H("agentrun-warm-refill", source))` where the source is v7; otherwise `v7(fallback, H("agentrun-warm-refill", source))`, `fallback` the API server's clock in Unix milliseconds. A later follow-on kind names its own domain the same way |

An operation's record lives in the store of the component that owns it: a node operation in the
node store ([node/store.md](../node/store.md)), a cluster operation in the control store
([control-plane/store.md](../control-plane/store.md#operations)).

## Artifact ID

An artifact ID is `art1-{tenant}-{uuid}` for a private artifact and `art1-pub-{tenant}-{uuid}`
for a published one. The owner and the publication are part of the ID and never change. A denial
of a read answers as an absence, so an ID reveals nothing of another tenant.

| Artifact | `{uuid}` |
|---|---|
| A recovery checkpoint of sandbox `s` at tenancy `t`, taken by pause operation `p` (an archived pause's operation, a node's own pause's, a handoff's pause of its source, or a replica round's: each as [Operations](#operations) derives it) | `v8(H("agentrun-archive-artifact", s as text, t as u64, p))`. The node that publishes it and the API server that commits it derive the same ID; no node mints one. |
| The durable artifact of disk version `v` | `v8(H("agentrun-disk-version-artifact", v's sandbox as text, v's UUID))`, in the tenant's private space. Derived from the parsed ID, never from its text. The node that uploads it and the API server that commits it derive the same ID. |
| An artifact an operation makes on a managed cell (a fork source or snapshot, a startup checkpoint, a published template version and its startup checkpoint, a toolkit) | `v8(H("agentrun-operation-artifact", operation, purpose))`; `purpose` is the ASCII text `fork-source`, `startup-checkpoint`, `template-publish`, `template-publish-startup` or `toolkit`. The API server derives it when it accepts the operation, so a retry of the operation names the same artifact |
| Any other artifact on a managed cell | A random UUIDv7 that the API server mints |
| Any other artifact on a standalone node | A random UUIDv7 that the node mints |

A managed node never mints an artifact ID: a second issuer would be a second trust root.

## Canonical request digest

A replay is compared by the semantic digest of its request:

```
digest = "sha256:" + hex( SHA-256( "agentrun-request-v1" || 0x00 || route || 0x00 || canon(body) ) )

```

- 

   `route` is the route's operation name from this table; a route outside it takes no key, so it has no digest:

| Operation name | Route |
|---|---|
| `sandboxes.pause`, `.resume`, `.rollback`, `.resize`, `.touch`, `.snapshot`, `.fork` | `POST /v1/sandboxes/{id}:<verb>` |
| `sandboxes.patch`, `sandboxes.kill` | `PATCH`, `DELETE /v1/sandboxes/{id}` |
| `sandboxes.environment.update`, `sandboxes.application_restart`, `sandboxes.exports` | `PUT .../environment`, `POST .../application/restart`, `POST .../exports` |
| `sandboxes.disk_versions.take`, `.rules`, `.amend`, `.delete` | `POST .../disk-versions`, `PUT .../disk-versions/rules`, `PATCH`, `DELETE .../disk-versions/{version}`. The digest of an amend and of a delete covers the version that the path names |
| `snapshots.delete` | `DELETE /v1/snapshots/{artifact_id}` |
| `templates.delete`, `templates.distribution`, `templates.startup` | `DELETE`, `PUT .../distribution`, `POST .../startup` on `/v1/templates/{owner}/{name}` |
| `toolkits.create`, `toolkits.delete`, `toolkits.distribution` | `POST /v1/toolkits`, `DELETE /v1/toolkits/{id}`, `PUT .../distribution` |
| `network_policies.publish`, `.revoke`, `.retire` | `PUT`, `POST .../revoke`, `DELETE` on `/v1/network-policies/{policy_id}/versions/{version}` |
| `warm_profiles.put`, `warm_profiles.delete` | `PUT`, `DELETE /v1/warm-profiles/{profile_id}` |
| `migrations.create` | `POST /internal/v1/migrations` |

- 

   `body` is the request body as the route defines it, with every transport-only field removed: `request_id` and deadline headers. Every other field
of the body is semantic; the path's resource is not in the body (the operation ID already binds it). A route with no body hashes `{}`.

- 

   `canon(body)` is JSON with object keys sorted by byte value, no insignificant whitespace, arrays in their order, and integers only, in plain
decimal. Strings escape `"` and `\` as two characters, the control characters 0x08, 0x09, 0x0A, 0x0C, 0x0D as `\b`, `\t`, `\n`, `\f`, `\r`, and
every other byte 0x00 to 0x1F as `\u00xx` in lowercase hexadecimal; `/`, DEL and every non-ASCII character are written as they are (UTF-8). A
request body holds no floating-point number; a duration is integer milliseconds or seconds.

- 

   An absent optional field and an explicit `null` are the same: both are removed before `canon`.

An exact replay has the same key and the same digest: it answers the first outcome. A reuse of
the key with another digest answers `idempotency_conflict` ([contracts/errors.md](errors.md)).

## Public and internal

| Identity | A public request may carry it | A public response may show it |
|---|---|---|
| Tenant ID, sandbox ID, artifact ID, template name and version, idempotency key, operation | Yes | Yes |
| Execution | No | Yes, for correlation only |
| Tenancy, execution generation, roster sequence, instance, process epoch, admission generation | No | No |
| Node ID, node tag | No | The tag is visible inside the sandbox ID |

## Vectors

| Vector | Covers |
|---|---|
| `vectors/identity/sandbox-id.valid.json` | Parsing of valid sandbox IDs into parts and the 128-bit value |
| `vectors/identity/sandbox-id.invalid.json` | Refusals: length, format, character, case, range |
| `vectors/identity/derived.valid.json` | `attempt_id`, fork child ID (managed and standalone), build recorder ID, mutation operation (a migration's included), resume attempt and execution, handoff pause, archive artifact ID, a disk version's durable artifact ID, an operation-made artifact's UUID for each purpose, traffic resume, own pause, replica round, warm refill |
| `vectors/identity/disk-version-id.valid.json` | Parsing of valid disk version IDs into sandbox, tenant, node tag and UUID |
| `vectors/identity/disk-version-id.invalid.json` | Refusals: length, format, character, case, text after the UUID, a hyphenated UUID, a sandbox ID alone |
| `vectors/identity/request-digest.valid.json` | Canonical request digests, with a field order that differs from the canonical order |
