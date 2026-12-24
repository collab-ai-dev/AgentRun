# Public ingress

| Field | Value |
|---|---|
| Status | Normative. Proposed target design; no implementation exists. |
| Scope | `agentrun-ingress`, the stateless public proxy that lets a client reach a port of a sandbox without knowing its node: origins and ticket carriers, the request flow, retry rules, owner resolution and its caches, forwarded metadata, errors, stop and drain, what it never does, invariants, failures and settings |
| Owner area | control-plane |
| Depends on | [contracts/tickets.md](../contracts/tickets.md), [node/network/ingress.md](../node/network/ingress.md), [control-plane/anchors.md](anchors.md) |

## Purpose

The public ingress verifies the caller's ticket offline, finds the owner node from the sandbox ID, and forwards the request to that node's owner ingress. **It
holds no tenant, node or store credential, and it never changes any state**; the owner node stays the authority for whether it holds the sandbox and for every
lifecycle decision. It is data plane, not control plane.

| Property | Public ingress | Owner ingress |
|---|---|---|
| Process | Stateless replicas outside the nodes | The node's network process |
| Ticket profile | `ingress`, one port | `connect` for agent and port streams; `ingress` for the forwarded route |
| Traffic | HTTP/1.1 and WebSocket to one port | Agent stream, raw port stream, forwarded HTTP and WebSocket |
| Knows the owner | From hints: route cache, node table, API resolution | From its own route table |
| Wakes a paused sandbox | Never | Yes: the only wake point |
| `not_here` | Passes it to the next candidate | Answers it for a sandbox its table does not hold |

A client that holds a connect ticket dials the owner's data-plane address directly: the create, take, resume, restore and rollback answers and a single-sandbox `GET` name it in `data_plane`; a ticket renewal names none.

## Origins

| Origin | Request form | Ticket carrier |
|---|---|---|
| Path origin | `/sandbox/{sandbox_id}/{port}/{path}` | A `cap` query parameter once, then the `__Secure-agentrun-cap` cookie |
| SDK origin | Host `<port>-<sandbox_id>.<sdk_domain>`, any path | `X-Access-Token`, exactly one |

A request with `cap` gets a cookie scoped to `/sandbox/{id}/{port}/` (`HttpOnly`, `Secure`, `SameSite=Lax`, the ticket's remaining lifetime), and `cap` is removed
from the forwarded path. **The path origin refuses the SDK daemon's port (49983)**: a cookie a browser attaches by itself must never reach a root daemon. The SDK
origin refuses a `cap` query. The request log omits the query.

## Request flow

1. Check header size (64 KiB), one `Host`, unambiguous framing, and that an upgrade is a complete WebSocket handshake.

2. Parse the route and take the ticket from the origin's carrier; refuse more than one `Authorization` header (a caller's single `Authorization` travels to the owner, which strips it before the guest with the cookies).

3. Verify the ticket and require the `ingress` profile for this sandbox and port ([contracts/tickets.md](../contracts/tickets.md)).

4. Take a connection permit, or answer `429 connection_limit`.

5. Derive the client address: the peer, or the last untrusted hop of `X-Forwarded-For` when the peer is in `trusted_proxy_cidrs`.

6. Seal the forwarded metadata, set the capability header to the verified ticket, and remove every cookie (and `X-Access-Token` on the SDK origin).

7. Send the request to the next owner candidate's `/internal/v1/ingress/{id}/{port}/{path}`; a marked `not_here` or a connection that never opened passes to the next,
up to three candidates.

8. Any other answer, a guest's own 421 included, goes to the client; a `101` is bridged byte for byte. An upgrade answered
without `Sec-WebSocket-Accept` is refused and logged: the client would refuse that handshake, and the proxy never computes the
value for a guest that may serve no WebSocket.

### Waits

Three bounds cover one attempt, each for its own phase:

| Phase | Setting | Past it |
|---|---|---|
| The connection to the owner: TCP and TLS handshake together | `owner_connect_timeout_ms` (300) | Nothing was sent; the next candidate |
| Between two frames of a request's body that has not ended | `request_idle_timeout_ms` (620,000) | `504 outcome_unknown` |
| From the end of the request's body to the owner's response head | `response_header_timeout_ms` (120,000) | `504 outcome_unknown` |

There is one deadline, the last frame of the body plus the bound of its phase; the owner waits for its guest by the same rule with bounds of
its own ([node/network/ingress.md](../node/network/ingress.md#settings)). **The proxy's bounds are above the owner's**, so that the owner,
which knows what happened to the request, answers first: `request_idle_timeout_ms` is above the node's `stream_idle_timeout_secs`, and
`response_header_timeout_ms` above the sum of the node's waits: four times its `handshake_timeout_ms` (the route before and after a wake, the
guest's dial, the forwarder's answer), 60 s for the wake, and its `response_header_timeout_ms`: 110 s with the shipped values. No message
carries one side's bounds to the other; a test compares the example files that ship.

### Connections to owners

For a cleartext owner the proxy picks one
of 8 client pools by the owner's address (at most 64 idle connections to an owner, each at most 30 s); for a TLS owner one of 8 HTTP/2 clients by owner and sandbox,
an upgrade being an extended CONNECT stream whose `200` it answers the client as `101`. A dead node under a silent stream is found by TCP
keepalive on a cleartext connection (15 s idle, 5 s between 3 probes) and by HTTP/2 pings on a TLS one. `TCP_USER_TIMEOUT` is not set: it
would also end an upload to a living guest that pauses.

### Retry rules

| Outcome at a candidate | Next |
|---|---|
| No connection, TLS handshake included, within `owner_connect_timeout_ms` | Nothing was sent; take the body back; try the next |
| The dial of a TLS owner given up because the client that started it left | The same owner once more: requests to it share one connection, and a client that leaves says nothing about the owner |
| Marked `not_here` before any of the body went | Take the body back; try the next. A body that was polled and gave no frame yet did not go |
| Marked `not_here` after some of the body went | Ask an API server: a sandbox absent, archived or deleted is answered so; else `503 owner_unavailable`, the owner found for the client's retry |
| Any failure or timeout after the request went | `504 outcome_unknown`; **never sent again**, because the owner may have acted on it. Its `retryable` is true only for a method with no effect by contract |

## Owner resolution

| Source | Content | Kept |
|---|---|---|
| Route cache | Owners an API server named for sandboxes that left their birth node | Bounded; an entry goes when its node is passed |
| Node table | Node tag → data-plane address of the admitted node with that tag | Refreshed every `node_table_refresh_secs`, and for an unknown tag at most every `unknown_tag_refresh_ms`; written to `node_table_file` with no durability barrier |
| API owner resolution | `GET /internal/v1/data-plane/sandboxes/{id}/owner?not_here=...` | Into the route cache |

Order: the cached owner (if not tried); a remembered tombstone; the node the ID's tag names; any other remembered refusal; an API server, naming the nodes that answered
`not_here` (one question per sandbox and candidate set at a time). A node an API server names that this request already passed is no candidate and is not kept.
The proxy remembers `gone` for 60 s, absent, attempt-cancelled and explicit-resume-required for 2 s, `restoring` and `owner_unavailable` for the given `Retry-After`.
Given while an unreachable node was among the candidates, only `owner_unavailable` is remembered, for at most 1 s and while that node stays marked
([below](#owners-that-do-not-answer)): the cut may be this replica's own. **The node tag is a hint and never decides the owner.**

The caches are split by sandbox into up to 64 shards, each with its own lock on a cache line of its own and its length outside the lock, so that a read of an empty shard
takes no lock: in a healthy cell nearly every sandbox is on its birth node and the caches are almost empty. A full shard lets its oldest entry go. Evidence (sandbox-lab): with
one lock per cache a lookup at 64 threads took 74 µs; with the shards 1.2 µs ([provenance.md](../provenance.md#measurements), M-17).

### Owners that do not answer

A node that opens no connection is marked unreachable for 1 s; one that took a request and gave no answer head is marked silent for 5 s. Any answer head clears both. A broken
upload marks nobody. **A mark changes the order of the steps and never refuses a request**, so one lost packet does not take the sandboxes of a healthy node away:

| An API server, asked first | The marked owner |
|---|---|
| Names another node | Is left aside; the other node is used and kept as the route |
| Names the same node, or none answers | Is used |
| `not_found`, `gone`, `explicit_resume_required`, `owner_unavailable` | Is left aside; the refusal is the answer |

A sandbox is asked about once in the time of its owner's mark. So a hung network process costs a restored sandbox one request, and a dead node one dial a second for each
replica, not one for each request.

## Forwarded metadata

The proxy and every owner share one 32-byte key. The proxy writes `x-agentrun-forwarded-for`, `-proto`, `-at` and `-signature`, each exactly once.
`-at` is the issue time in decimal Unix seconds; `-signature` is the unpadded base64url of an HMAC-SHA256 whose input is ten fields in this order, each
as an 8-byte big-endian length then its bytes, with no separator:

| # | Field |
|---|---|
| 1 | The version tag `agentrun-forwarded-v1` |
| 2 | The issue time, as the decimal text of `-at` |
| 3 | The client address, as the text of `-for` |
| 4 | The scheme, `http` or `https` (the text of `-proto`) |
| 5 | The sandbox ID |
| 6 | The port, in decimal |
| 7 | The method |
| 8 | The path and query as forwarded (after `cap` is removed) |
| 9 | The `Host` header's value, or empty |
| 10 | The ticket the proxy verified |

Vectors: `vectors/forwarded-metadata/`. The owner removes the four headers, refuses a set whose time
is more than `forwarded_metadata_max_age_secs` (30) from its own clock in either direction or whose signature is wrong, and regenerates `X-Forwarded-For`, `X-Forwarded-Proto`,
`X-Forwarded-Host` and `Forwarded` for the guest.

## Errors

| Condition | Status and code |
|---|---|
| Malformed request or route | `400 invalid_ingress_request` |
| No ticket, bad signature, unknown key, expired, another claims version | `401 invalid_capability`, `capability_expired`, `unsupported_capability_version` |
| A ticket of another profile, sandbox or port; the SDK port on the path origin | `403 capability_scope_denied`, `sdk_port_needs_sdk_origin` |
| The replica's connection limit | `429 connection_limit` |
| Absent, archived, deleted or restoring, as an API server answered | `404 not_found`, `409 owner_unresolved`, `410 gone` or `503 owner_unavailable` |
| No reachable owner, draining, API unreachable or misconfigured | `503 owner_unavailable`, `Retry-After: 1` |
| The request went to an owner and no answer head came | `504 outcome_unknown` ([contracts/errors.md](../contracts/errors.md#data-plane-errors)) |

## Stop and drain

A stop closes admission, lets relays finish for `drain_secs` (10), then ends what is left and waits up to 2 s. A client whose stream ends reconnects to another replica;
replicas stand in for each other. Metrics are served on a second listener (`--metrics-listen`, `127.0.0.1:2681`) that only the operator's collector reaches.

## What it never does

- Wake, resume or restore a sandbox.

- Hold a tenant bearer, a node credential, a store or Redis client, or a ticket seed.

- Carry control traffic: its only calls to the control plane are two read-only routes.

- Send a request twice once any of it went to an owner.

- Decide that a sandbox is gone: only an API server's answer says so.

## Invariants

1. A ticket names a sandbox, never a node, a run or a limit.

2. Only the owner's **marked** 421 means "not here": a guest can answer 421 itself.

3. The node tag is a hint and never decides the owner.

4. The proxy's control-plane credential admits two read-only routes and nothing else.

5. A request whose body went to an owner is never sent to another.

## Failures

| Failure | Behavior |
|---|---|
| No API server answers | Route by the node table and route cache; a sandbox that left its birth node and is not cached answers `503` |
| No node table yet | Every request asks an API server; `/readyz` answers `503` |
| The kept table file unreadable | Start without it and read one |
| An owner node down | Passed over, and left aside while [marked](#owners-that-do-not-answer); an API server is asked for the next candidate |
| An owner that takes requests and never answers | The request ends at its bound; the next one asks an API server first |
| An owner restarting its network process | The owner answers a retryable `503`, which reaches the client |

## Settings

| Key | Meaning |
|---|---|
| `listen`, `public_scheme`, `trusted_proxy_cidrs` | Listener, the scheme sealed into metadata, peers trusted for `X-Forwarded-For` |
| `ticket_keys` | `kid` and Ed25519 public key of every ticket key; at least one |
| `metadata_key_file` | 32 bytes, unpadded base64url, a regular file of at most 16 KiB with no group or other permission, not a symlink |
| `owner_connect_timeout_ms`, `request_idle_timeout_ms`, `response_header_timeout_ms` | 300 (1 to 5,000), 620,000 and 120,000 (100 to 3,600,000); [Waits](#waits). The first is below the third |
| `max_connections`, `drain_secs`, `clock_skew_secs` | Bounds |
| `sdk_domain` | Serve the E2B SDK origin under this domain |
| `control_plane.endpoints`, `service_token_file` | API server origins and the one service token |
| `control_plane.node_table_file`, `node_table_refresh_secs`, `unknown_tag_refresh_ms`, `route_cache_entries`, `lookup_timeout_ms` | Owner finding |
