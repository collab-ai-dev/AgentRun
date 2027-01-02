# Public ingress

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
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
| Browser origin | Host `<port>-<sandbox_id>.<browser_domain>`, any path | A `cap` query parameter once, then the `__Host-agentrun-cap` cookie |
| SDK origin | Host `<port>-<sandbox_id>.<sdk_domain>`, any path | `X-Access-Token`, exactly one |

A second ticket cookie with another value is refused with `400`: which one the browser meant is not for the ingress to choose.

A request with `cap` gets a cookie (`HttpOnly`, `Secure`, `SameSite=Lax`, the ticket's remaining lifetime) for `/sandbox/{id}/{port}/` on the path origin and for the
whole host on the browser origin, and `cap` is removed from the forwarded path. **Both refuse the SDK daemon's port (49983)**: a cookie a browser attaches by itself must
never reach a root daemon. The SDK origin refuses a `cap` query. The request log omits the query.

**A path URL is for the tools of one tenant; a host URL is for browsers.** A browser isolates by origin, and every sandbox of the path origin has the same one: a page of one
sandbox reads the answers of another that the person opened, with that sandbox's cookie, and they share storage, caches and service workers. On the browser origin each port of
each sandbox is an origin of its own. A cell that lets people open sandboxes sets `browser_domain`, here and in the API servers' `api_server.browser_domain`, which then name
host URLs. The domain needs a wildcard DNS name and certificate, serves nothing else, and is best on the public suffix list, so that two of its hosts are not one site to a
browser.

With `browser_domain` set, a browser that opens a URL (`GET` with `Sec-Fetch-Mode: navigate`) with a valid ticket is redirected with `303` and `Cache-Control: no-store`:

| It opens | It goes to |
|---|---|
| A path URL | The same path on the browser origin, the ticket in its `cap` |
| A host URL with `cap` | The same URL without `cap`, the ticket in the cookie: it leaves the address bar and the history |

Any other client is served without a redirect.

**No origin serves a web page's calls to the SDK origin.** A browser asks first, with an `OPTIONS` that carries no `X-Access-Token`, and gets `401 invalid_capability` like
every request without a ticket. The SDK origin is for programs; on the other two the ticket is in the URL or the cookie, and the guest's own server answers that question.

**Clients speak HTTP/1.1**, so a server that needs HTTP/2, such as gRPC, is reached on [the owner's raw port](../node/network/ingress.md) and not here.

## Request flow

1. Check the head (at most 64 KiB and 256 headers, [Heads](#heads)), one `Host`, unambiguous framing, and that a WebSocket's upgrade is a complete handshake. An upgrade to another protocol, such as `h2c`, is not taken up: the request goes on as HTTP/1.1.

2. Parse the route and take the ticket from the origin's carrier; refuse more than one `Authorization` header (a caller's single `Authorization` travels to the owner, which strips it before the guest with the cookies).

3. Verify the ticket and require the `ingress` profile for this sandbox and port ([contracts/tickets.md](../contracts/tickets.md)).

4. Take a place for the relay ([Bounds](#bounds)), or answer `429 connection_limit`.

5. Derive the client address: the peer, or the last untrusted hop of `X-Forwarded-For` when the peer is in `trusted_proxy_cidrs`. Such a peer that sends no line of it, more than
one, or a hop that is no address, leaves the client open: the request is served with the best guess, and `agentrun_events_total{event="ambiguous_forwarded_for"}` counts it.

6. Seal the forwarded metadata, set the capability header to the verified ticket, and remove every cookie (and `X-Access-Token` on the SDK origin).

7. Send the request to the next owner candidate's `/internal/v1/ingress/{id}/{port}/{path}`; a marked `not_here` or a connection that never opened passes to the next,
up to three candidates.

8. Any other answer, a guest's own 421 included, goes to the client; a `101` is bridged byte for byte. An upgrade answered
without `Sec-WebSocket-Accept` is refused and logged: the client would refuse that handshake, and the proxy never computes the
value for a guest that may serve no WebSocket.

### Heads

What the first hop admits passes every hop, over either transport to the owner:

| Head | Bound | Past it |
|---|---|---|
| A client's request | 64 KiB with its request line, 256 headers | `400 invalid_ingress_request`; past 512 headers the HTTP library answers `431` with no body, before the proxy sees the request |
| A message between the proxy and an owner | 96 KiB and 264 headers: the proxy adds the ticket, the sealed metadata and the request ID, and HTTP/2 counts 32 bytes more for each header | None that passed the first check |
| A guest's answer | 64 KiB, 256 headers | `504 outcome_unknown` with the text `guest head too large`: the guest had the request |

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

### Bounds

| Bound | Setting, default | Past it |
|---|---|---|
| Client connections of the replica, idle ones included | `max_client_connections` 32,768 | The next one is not accepted until another ends: it waits in the listener's backlog, which queues 4,096 (the kernel takes `net.core.somaxconn` where that is less, which the start logs; `agentrun_ingress_accept_waits_total`) |
| Client connections of one address, an IPv6 network of 64 bits being one, that carried no request whose ticket passed | `max_client_connections_per_address` 256, 0 for no bound | The oldest of them without a request in hand ends (`agentrun_ingress_crowded_connections_total`). A trusted proxy's connections are not counted |
| Relays of the replica: an exchange or tunnel whose ticket passed | `max_connections` 16,384 | `429 connection_limit` |
| Relays of one tenant | `tenant_share_percent` 25 of `max_connections`, only while `tenant_share_from_percent` 50 of them are open | `429 connection_limit` |
| Relays of one sandbox | `max_connections_per_sandbox`: 1,024, or a quarter of `max_connections` where that is less, and at least 64 | `429 connection_limit` |

So a tenant that is alone uses half of a replica, and no tenant fills it: the bounds hold for each replica by itself, and no call leaves it.
`agentrun_ingress_admission_refusals_total{bound}` says which of the three refused. A place costs a request about 0.15 µs, taken and given back.

The process may need a descriptor for each client connection, one for each relay to a cleartext owner and 1,024 more. It raises its own limit
to the hard one at start and refuses to start where that is too low, naming the number; `--check` only warns, for its shell's limit is not the
service's. Where none is left after all, the listener gives up one it keeps back and closes the waiting connections one by one, so that their
clients hear of it (`agentrun_ingress_shed_connections_total`, `agentrun_ingress_descriptors{kind}`).

A proxy in front that hides its clients' addresses belongs in `trusted_proxy_cidrs`, or all its clients share the bound of one address.

### Connections of clients

| A client's connection | Ends |
|---|---|
| Has begun a request's head | 10 s after the head's first byte |
| Is between two requests | `client_idle_timeout_secs` (75) after the last byte |
| Has a request, an answer or a tunnel open | `relay_idle_timeout_secs` (620) without a byte either way (`agentrun_ingress_silent_connections_total`) |
| Has a client that vanished while nothing was in flight | After four unanswered keepalive probes: 60 s idle, 15 s between them |

**On each hop the side that sends requests closes an idle connection first**, or a request meets a connection that was just closed. A balancer
in front keeps its idle connections to the proxy for less than 75 s; the proxy keeps its own to a cleartext owner for 30 s, where the owner keeps
them for 75 s.

**A refusal reaches a client that is still sending.** Most refusals come before the request's body was read. A socket that is closed with bytes
unread resets the connection, and the client may lose the answer that was on its way. So an HTTP/1.1 connection whose last request has a body that
did not end closes its own side first, then takes and drops what still comes until the client closes: at most 10 s, and 2 s without a byte. The
answer says `connection: close`, unless the body has at most 4 KiB: the rest of a longer one may lie in the sockets between, where the sender takes
it for read and the connection for idle, and its next request would be lost on it. The
owner's listener does the same, or a `not_here` on a cleartext hop would read as an owner that did not answer (`504 outcome_unknown`), and so do the
listeners of the API server, the control store and the desktop gateway. A stream of HTTP/2 ends without its connection and needs none of it.

The bound on silence covers a client that stopped reading and a guest that says nothing more: each would hold a permit, two connections and the
guest's session for ever, and keep the sandbox from pausing. It is above the node's `stream_idle_timeout_secs`, so that the owner ends such a
stream first. An event stream sends something at least every 10 minutes. `TCP_USER_TIMEOUT` is not set: it would also end a living client that
does not read for a while.

### Connections to owners

For a cleartext owner the proxy picks one
of 8 client pools by the owner's address (at most 64 idle connections to an owner, each at most 30 s); for a TLS owner one of 8 HTTP/2 clients by owner and sandbox,
an upgrade being an extended CONNECT stream whose `200` it answers the client as `101`. A dead node under a silent stream is found by TCP
keepalive on a cleartext connection (15 s idle, 5 s between 3 probes) and by HTTP/2 pings on a TLS one. `TCP_USER_TIMEOUT` is not set: it
would also end an upload to a living guest that pauses. The kernel sends no keepalive probe while sent bytes wait for an answer, so on a cleartext
connection a dead node under a client that goes on sending is found only by the kernel's own retransmission limit. Between hosts use `tls`, whose pings go on meanwhile.

A connection to a TLS owner carries streams of many sandboxes and tenants. A stream whose client reads nothing stops only itself, and too many of
them end ([node/network/ingress.md](../node/network/ingress.md#the-listener)). The connection's end cuts them all. The proxy counts the streams cut
(`agentrun_ingress_streams_cut_total{reason}`), the owner the connections
(`agentrun_net_connection_errors_total{reason}`). The reason is `no_error`, `enhance_your_calm`, `protocol`, `other` or `broken`; a request
the owner had read learns only that the connection is gone, `broken`, and the owner's own count has the reason.

### Retry rules

| Outcome at a candidate | Next |
|---|---|
| No connection, TLS handshake included, within `owner_connect_timeout_ms` | Nothing was sent; take the body back; try the next |
| The dial of a TLS owner given up because the client that started it left | The same owner once more: requests to it share one connection, and a client that leaves says nothing about the owner |
| Marked `not_here`, and the body is whole | Take the body back; try the next: the owner gave the request to nobody. A body is whole while none of it went, or while all that went is held: up to 16 KiB in 64 pieces, which the replica keeps by reference until an owner's answer (256 MiB at most, with every relay of the shipped limit waiting). So the first command of an SDK reaches a sandbox that was restored on another node. A body that was polled and gave no frame yet did not go |
| Marked `not_here` after more than 16 KiB of the body went | Ask an API server: a sandbox absent, archived or deleted is answered so; else `503 owner_unavailable`, the owner found for the client's retry |
| Any failure or timeout after the request went | `504 outcome_unknown`; **never sent again**, because the owner may have acted on it. Its `retryable` is true only for a method with no effect by contract |

## Owner resolution

| Source | Content | Kept |
|---|---|---|
| Route cache | Owners an API server named for sandboxes that left their birth node | Bounded; an entry goes when its node is passed or leaves the node table |
| Node table | Node tag → data-plane address of the admitted node with that tag | [The node table](#the-node-table) |
| API owner resolution | `GET /internal/v1/data-plane/sandboxes/{id}/owner?not_here={tag}&not_here={tag}` | Into the route cache |

Order: the cached owner (if not tried); a remembered tombstone; the node the ID's tag names; any other remembered refusal; an API server, naming the nodes that answered
`not_here` (one question per sandbox and candidate set at a time). A node an API server names that this request already passed is no candidate and is not kept.
The proxy remembers `gone` for 60 s, absent and attempt-cancelled for 2 s, explicit-resume-required for 250 ms (a caller resumes the sandbox and then reaches it at once), `restoring` and `owner_unavailable` for the given `Retry-After`, at
most 60 s; a client that asks meanwhile hears the time that is left.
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

### Questions to the API servers

`lookup_timeout_ms` bounds a question as a whole. The server that answered last is asked first, and each server gets an equal share of the time that is left, so a dead one
costs its share once. The answer is read by its code, never by its status:

| Class | Codes | Then |
|---|---|---|
| The sandbox | `not_found`, `attempt_cancelled`, `gone`, `explicit_resume_required`, `restoring`, `owner_unavailable` | It is the answer |
| The proxy's token | `unauthenticated`, `forbidden` | The next server, which may hold the new token already. When none answers: `503 owner_unavailable`, an error line at most once in 60 s and `agentrun_ingress_api_calls_total{outcome="credential"}` |
| No answer | Every other code, a body outside the contract, a connect error, a timeout | The next server |

A question carries the `x-agentrun-request-id` of the request that asked. `not_here` names at most 8 passed nodes by their tags and is a hint: when the node an API server
resolves is among them, its control process and its network process disagree about the sandbox, and the server answers `503 owner_unavailable` with `Retry-After: 1`, logs the
node and counts `agentrun_api_not_here_disagreements_total`. It drops no directory entry: the node's control process is the authority.

### The node table

A replica reads the table every `node_table_refresh_secs` (30, plus up to a tenth so that replicas do not ask together) and, for an unknown tag, at most every
`unknown_tag_refresh_ms`. Without a table it is not ready, and it asks again after 250 ms, 500 ms and then every second.

- A table that equals the held one, in whatever order, changes nothing. A new one is used at once and written to `node_table_file` by a task of its own, with no durability
  barrier: a lost file costs one read at the next start. **The file is required**: with it a replica that starts while no API server answers is ready and routes by it.
- A table without nodes replaces one with nodes only when a second API server answers it too, or the only one three times in a row.
- **A node that leaves the table takes its routes with it**: at the refresh that shows it, and at the second one for a route that an older view wrote back. So a withdrawn node
  gets no request by the route cache after two periods.
- **The WebSockets to such a node end** once it is absent for a whole period and a second API server, where there is one, does not name it either
  (`agentrun_ingress_withdrawn_tunnels_total`): a node somebody controls would not end them.

`agentrun_ingress_node_table_refreshed_timestamp_seconds` is the time of the last read; its age is what to alert on.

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
`X-Forwarded-Host`, `X-Real-IP` and `Forwarded` for the guest.

## Errors

Every answer, a guest's too, carries `X-AgentRun-Request-Id`: the UUID the client sent, or a new one. It is the ID in the logs of both hops, and it replaces one that a guest wrote.

| Condition | Status and code |
|---|---|
| Malformed request or route | `400 invalid_ingress_request` |
| No ticket, bad signature, unknown key, expired, another claims version | `401 invalid_capability`, `capability_expired`, `unsupported_capability_version` |
| A ticket of another profile, sandbox or port; the SDK port on the path origin | `403 capability_scope_denied`, `sdk_port_needs_sdk_origin` |
| A bound of the relays: the replica's, the tenant's share or the sandbox's ([Bounds](#bounds)) | `429 connection_limit` |
| Absent, archived or deleted, as an API server answered | `404 not_found`, `409 owner_unresolved` or `410 gone` |
| A restore of the sandbox is on its way, as an API server answered | `503 restoring`, with the server's `Retry-After` or what is left of it |
| No reachable owner, draining, API unreachable or misconfigured | `503 owner_unavailable`, `Retry-After: 1` |
| The request went to an owner and no answer head came | `504 outcome_unknown` ([contracts/errors.md](../contracts/errors.md#data-plane-errors)) |

## Stop and drain

A balancer learns only from its next health checks that a replica goes, so a stop has a phase in which the replica says so and still serves:

| Phase | Listener | Requests | `/readyz`, `/livez` | Ends |
|---|---|---|---|---|
| Open | Accepts | Served | 200 (503 without a node table), 200 | With the first `SIGTERM` or `SIGINT` |
| Lame duck | Accepts | Served, with `Connection: close` | 503, 200 | After `lame_duck_secs` (5) |
| Draining | Closed; connections between two requests close | 503 `owner_unavailable` with `Connection: close`, for a request whose head was half received | None can be asked | When no work is left, or after `drain_secs` (10) |
| Stopped | Closed | Every stream ends | None can be asked | When no work is left, or after 2 s |

A second signal leads to the last phase at once. The process waits at most 1 s for its own tasks after that, so a stop lasts at most `lame_duck_secs` + `drain_secs` +
3 s, and what stops the process must wait longer. A liveness probe fails while the listener is closed: its period times its failures is above `drain_secs` + 2 s. A client
whose stream ends reconnects to another replica; replicas stand in for each other.

The two health routes answer before every rule for requests, so a probe may be HTTP/1.0 without a `Host`. On a host that names a sandbox the paths are the sandbox's.

Metrics are served on a second listener (`--metrics-listen`, `127.0.0.1:2681`) that only the operator's collector reaches; off the loopback it needs `--metrics-token-file`, or `--metrics-open` ([operations/metrics.md](../operations/metrics.md#where-metrics-are-served)).

## Reload

At `SIGHUP` a replica reads its file and every secret again, checks all of it, and then installs it whole. **No connection ends for a reload**: a request keeps what it began with, and an open tunnel is
not touched. What is refused changes nothing: a file that does not parse, a secret that does not read, or a changed key that only a restart can change, which the log line names.

| Changes with a reload | Needs a restart |
|---|---|
| `ticket_keys` (a removed key's tickets are refused from the next request, remembered ones too), `clock_skew_secs`, `metadata_key_file`, `trusted_proxy_cidrs`, `[node_addresses]`, `[tls]`, every timeout, `lame_duck_secs`, `drain_secs`, and in `[control_plane]` `endpoints`, `service_token_file`, `lookup_timeout_ms`, `node_table_refresh_secs`, `unknown_tag_refresh_ms` | `listen`, `public_scheme`, `sdk_domain`, `browser_domain`, every `max_` and `tenant_share_` key, `route_cache_entries`, `node_table_file`, `[metrics]` |

A replica also looks at its secret files and its certificate each 60 s and takes a changed one with no signal, under the configuration in force; the file itself is read only when asked for. A
timeout of a client's connection holds from the next connection. New connections to owners present a renewed certificate, and the pools that began with the old one close when their last request
ends. `agentrun_ingress_reloads_total{result}` (`ok`, `refused`) counts the reloads. A pod's secrets are a copy made at its start, so there a new secret is a rollout
([security/keys-and-credentials.md](../security/keys-and-credentials.md#secret-files-in-pods)).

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

5. A request that an owner may have given to a guest is never sent to another: only the marked "not here" passes one on, with its whole body.

## Failures

| Failure | Behavior |
|---|---|
| No API server answers | Route by the node table and route cache; a sandbox that left its birth node and is not cached answers `503`. A restarted replica routes by its kept table |
| An API server that is dead, still starting or refuses the token | The next one is asked |
| No node table yet | Every request asks an API server; `/readyz` answers `503`; the table is asked for again within a second |
| The kept table file unreadable | Start without it and read one |
| The kept table file not writable | Log it at most once in 60 s; write it again at the next change |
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
| `client_idle_timeout_secs`, `relay_idle_timeout_secs` | 75 (1 to 3,600) and 620 (60 to 86,400, or 0 for no bound); [Connections of clients](#connections-of-clients) |
| `lame_duck_secs`, `drain_secs` | 5 (0 to 60) and 10 (1 to 300); [Stop and drain](#stop-and-drain) |
| `max_connections`, `tenant_share_percent`, `tenant_share_from_percent`, `max_connections_per_sandbox` | 16,384 (to 1,000,000), 25 (1 to 100), 50 (0 to 100) and by `max_connections`; [Bounds](#bounds). A cell of one tenant sets the share to 100 |
| `max_client_connections`, `max_client_connections_per_address` | 32,768 (at least `max_connections`) and 256; [Bounds](#bounds) |
| `clock_skew_secs` | 30 (0 to 300): what a ticket's times may be off by. A clock before 1970 refuses every ticket |
| `browser_domain` | Serve the browser origin under this domain; [Origins](#origins) |
| `sdk_domain` | Serve the E2B SDK origin under this domain, another than `browser_domain` |
| `control_plane.endpoints`, `service_token_file` | 1 to 16 API server origins, each once, and the one service token: a line of 16 to 4,096 visible ASCII characters |
| `control_plane.node_table_file` | Required: a path on storage that outlives the process |
| `node_addresses.require_tls`, `.allowed_cidrs` | By the transport of the API servers, and none: where an owner may be, asked at each dial ([security/isolation.md](../security/isolation.md#transport-between-processes)). A request for an owner outside is answered as one whose owner is not reached. Another rule opens new pools of connections |
| `control_plane.node_table_refresh_secs`, `unknown_tag_refresh_ms`, `route_cache_entries`, `lookup_timeout_ms` | Owner finding: 30 s (1 to 3,600), 1,000 ms (100 to 60,000), 65,536 entries (64 to 10,000,000), 2,000 ms (100 to 30,000) for a whole question |
