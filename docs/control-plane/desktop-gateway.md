# Desktop gateway

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | `agentrun-desktop-gateway`, which lets a browser reach a desktop guest's RDP session over the data plane: what it is, the browser client, the first frame, its checks, its bounds and what it never holds |
| Owner area | control-plane |
| Depends on | [guest/desktop-services.md](../guest/desktop-services.md), [contracts/tickets.md](../contracts/tickets.md), [node/network/ingress.md](../node/network/ingress.md) |

## What it is

The gateway adapts a browser's WebSocket to the ticketed guest **port stream** of the owner node (owner ingress, `GET /v1/sandboxes/{id}/ports/{port}`). **The host
decodes and transcodes no desktop frame**: the browser runs the protocol client. Each gateway loads immutable assets before it serves; it starts no per-sandbox process and needs no control-plane credential, database or shared session store, so replicas serve the same
guests, and a reconnect opens another transport to the retained desktop session.

## Browser client

The page is a small script around the pinned web component of the IronRDP project, which decodes frames in WebAssembly, draws them and sends input
([decisions/control-plane.md](../decisions/control-plane.md#cp-28-the-browsers-rdp-client-is-the-web-component-of-ironrdp)).

1. `agentrun desktop browser` opens the desktop and writes the link to a new file that only its owner reads; the SDK's `desktop_link` gives it to a program. The link is `browser_origin`, a `#` and the launch data: the unpadded base64url of a `BrowserDesktop`
([contracts/schemas/desktop.schema.json](../contracts/schemas/desktop.schema.json)). A browser sends what stands behind the `#` to no server.

2. The page takes the launch data out of the address before it does anything else, and keeps it in memory only: no cookie, no storage. A reload forgets the desktop.

3. The page's **first WebSocket frame** carries the ticket, the owner endpoint and the certificate pin of the guest's listener.

4. The RDP password stays in the browser's protocol client and its NLA exchange with the guest.

| Event | What the page does |
|---|---|
| A lost connection whose [close code](#close-codes) allows it | Says why and offers `Reconnect`. It never connects by itself: two pages of one desktop would take it from each other |
| Windows says why it ends the session: a sign-out, an administrator | Shows the reason. There is nothing to reconnect to |
| Until the ticket's end | Shows until when the link can reconnect. After it, the page names the command that makes a new link |
| A new link in the same tab, of the same sandbox | Replaces the launch data; a session that runs goes on |
| A new link of another sandbox while a session runs | Asks before it leaves the session |
| Four hours without a key or the pointer | Asks whether somebody is there, and disconnects after 5 minutes without an answer: an open desktop keeps its sandbox awake |
| `Disconnect` | Ends the connection. The programs of the desktop go on |

Nothing of the person's computer reaches the guest but keys, the pointer and the size: the clipboard is off, and the page may use no camera, microphone or file.

## Checks

| Check | Rule |
|---|---|
| Origin | Exactly one `Origin` header, equal to `browser_origin`: 403 otherwise. The gateway does not check `Host`, for the origin alone says which page asks |
| Path | `/connect` with no query, 400 otherwise, and no file of the page with one, 404: a ticket in a query would stand in the log of a proxy |
| Owner endpoint | One of the operator's ([Owner endpoints](#owner-endpoints)) |
| Port | The fixed RDP port |
| Ticket | The owner verifies it for the named sandbox and the RDP port before it opens the guest port. A link carries a `port` ticket of the RDP port, which lives a working day and opens nothing else ([contracts/tickets.md](../contracts/tickets.md)) |
| Guest TLS | TLS with NLA required; the listener certificate's pin and the TLS handshake signatures verified |
| Refused | Arbitrary destinations, preconnection blobs, VMConnect, server-authentication overrides |
| Listener | Binds loopback; a reverse proxy on the same host or in the same pod terminates HTTPS and keeps the public origin; plain HTTP only for a loopback development origin |

## Two stages of admission

| Stage | From | Bound | When it is reached |
|---|---|---|---|
| Negotiation | The upgrade | `max_negotiating`, and 4 for one client address (IPv6: one /64) where a trusted proxy names it | 503 with `Retry-After` |
| Session | The owner's `101`, which proves the ticket | `max_connections`, and `max_sessions_per_sandbox` for one sandbox | An RDCleanPath error, 503 and 429 |

A socket that has proved nothing takes nothing from the sessions, and ends after 5 s without a first frame. While the owner and the guest answer, the
gateway watches the browser: one that leaves ends its request to the owner at once, so that no sandbox wakes for nobody.

The gateway asks the owner to let the port stream rest for a day ([node/network/ingress.md](../node/network/ingress.md)): a desktop with a still picture sends
nothing, and the gateway's pings tell whether its browser is there. An open desktop so keeps its sandbox awake.

## Owner endpoints

They come from `owner_endpoints`, or from `owner_table_file`: the table of the cell's nodes that the [public ingress](ingress.md) of the same host keeps. The gateway
looks at its configuration, the table and `owner_ca_file` every 10 s and takes a change without a restart; `SIGHUP` makes it look at once. Sessions go on, those to a
node that left the list included. A file that it refuses changes nothing. A change of another key needs a restart, and refuses the reload.

## Settings

| Key | Range | Default | Meaning |
|---|---|---|---|
| `listen` | Loopback | `127.0.0.1:2683` | The page and the WebSocket |
| `metrics_listen` | | `127.0.0.1:2684` | `/metrics`, `/livez`, `/readyz` |
| `metrics_token_file`, `metrics_open` | | none, `false` | One of them is needed where other hosts reach `metrics_listen` ([operations/metrics.md](../operations/metrics.md#where-metrics-are-served)) |
| `browser_origin` | One origin | Required | The page's origin |
| `owner_endpoints` or `owner_table_file` | One of the two | Required | The nodes a browser may name |
| `owner_ca_file` | Absolute | The host's roots | The authority of the owners' certificates |
| `assets_dir` | Absolute | Required | The page |
| `trusted_proxy_cidrs` | | None | Whose `X-Forwarded-For` names the client |
| `max_connections` | 1 to 4,096 | 128 | Sessions |
| `max_sessions_per_sandbox` | 1 to 64 | 4 | Sessions of one sandbox |
| `max_negotiating` | 1 to 1,024 | 64 | Sockets without an accepted ticket |
| `owner_timeout_secs` | 5 to 120 | 60 | The owner's answer, with the wake of a paused sandbox |
| `negotiation_timeout_secs` | 5 to 120 | 20 | Everything else before the RDCleanPath answer |
| `io_timeout_secs` | 5 to 120 | 20 | One write |
| `heartbeat_secs` | 5 to 60 | 20 | Between two pings |
| `silence_secs` | 30 to 600, at least twice `heartbeat_secs` | 90 | Without a word of the browser. A ping waits behind the pictures on their way, so a slow link answers late |
| `lame_duck_secs`, `session_drain_secs` | 0 to 300, 0 to 3,600 | 5, 0 | [Stop](#stop) |

What the guest has ready goes to the browser as one message of at most 64 KiB; the first byte waits for nothing. After 256 KiB a session lets the others of its
thread run, so that a key press does not wait behind a neighbour's pictures.

Fixed limits: a WebSocket message and frame of at most 1 MiB, a write buffer of at most 2 MiB, an RDP handshake of at most 16 KiB each way, a request head of at most
16 KiB within 10 s, and 75 s for an idle connection of the proxy.

## Refusals

A refusal before the upgrade is an HTTP status. After it, it is an RDCleanPath error and a close with 1008. After the RDCleanPath answer there is only a close: no RDP
byte follows it.

| Reason | Answer |
|---|---|
| `origin` | 403, no upgrade |
| `admission` | 503: no place, or a stop |
| `sandbox_sessions` | RDCleanPath 429 |
| `first_frame`, `destination`, `access` | RDCleanPath 400; a `/connect` with a query is `first_frame` too, with 400 and no upgrade |
| `browser_left` | None, for nobody would read it |
| `owner_endpoint` | RDCleanPath 403 |
| `owner` | RDCleanPath with the owner's own status: 401 for a ticket, 404 and 503 for a sandbox |
| `owner_unreachable` | RDCleanPath 502, target unreachable |
| `timeout` | RDCleanPath 504: no first frame in 5 s, or a wait beyond `owner_timeout_secs` or `negotiation_timeout_secs` |
| `x224_request` | RDCleanPath negotiation error: the client asked for no NLA |
| `x224_response` | RDCleanPath negotiation error, with the guest's own confirm where it is well formed |
| `guest` | RDCleanPath 502 |
| `certificate_pin`, `tls_signature`, `tls` | RDCleanPath TLS handshake error, with an alert for a wrong certificate: the desktop was closed or forked, and the link is old |

## Close codes

| Code | Reason | Meaning | Reconnect |
|---|---|---|---|
| 1000 | `guest closed` | The guest ended the session: a close, a logoff, a fork | No |
| 1001 | `gateway stopping` | The replica stops; another one serves | Yes |
| 1002 | `browser protocol error` | A broken WebSocket frame | No |
| 1003 | `binary messages only` | A text message | No |
| 1008 | `refused` | After a [refusal](#refusals) | No |
| 1009 | `message too large` | Over 1 MiB | No |
| 1011 | `guest stream failed` | The guest's TLS failed | Yes |
| 4000 | `browser silent` | No answer for `silence_secs` | Yes |
| 4001 | `write stalled` | A write took longer than `io_timeout_secs` | Yes |
| 4002 | `desktop transport ended` | The stream was cut with no word of the guest: the node ended it, or the sandbox was paused. The desktop is still there, and a new connection wakes the sandbox | Yes |
| 4003 | `replaced by a new connection` | The same desktop was opened elsewhere. A desktop has one connection, and two pages that reconnect would take it from each other for ever | No |

A page reconnects only while its ticket is valid.

After its close the gateway reads on until the browser answered it, for at most 2 s, and drops what comes: a socket closed over bytes that nobody read is reset, and a
browser that was moving its mouse would learn of the reset and not of the code. It does not wait for a browser that was closed for its silence.

## Stop

| Phase | `/readyz` | New sockets | Sessions | Ends |
|---|---|---|---|---|
| Lame duck | 503 | Served | Go on | After `lame_duck_secs` |
| Drain | 503 | 503 | Go on | When none is left, or after `session_drain_secs` |
| Close | 503 | Not accepted | Closed with 1001, spread over 3 s, so that their browsers do not come back in one crowd | When none is left, or after 10 s |

`/livez` answers 200 until the process ends. Both are on the metrics listener, for the paths of the public one belong to the page.

## Page delivery

`node build.mjs --out <new directory>` in the page's directory, beside the sources of `agentrun-desktop-web`, writes the directory that `assets_dir` names. It takes the RDP
client from the npm registry at the version and the digest of the lock file, runs no script of a package, and gives the same bytes for the same inputs and the same Node. `SOURCE.txt` lists the packages, their
digests and the digest of each file. With `--gateway <agentrun-desktop-gateway>` the gateway's own `--check` loads the result.

The build writes compressed forms (`name.br`, `name.gz`) beside each file. The gateway serves the best one that a browser takes, compresses nothing itself, and refuses to
start over a form without its file. A file whose name holds 12 or more digits of its own SHA-256 may be cached for ever; every other file is asked for each time and answered
with `304` while it is the same. The page's policy allows scripts and WebAssembly from its own origin only, connections to its own WebSocket only, and inline styles, which its RDP
component writes; it runs in no frame. The RDP client's package holds its WebAssembly as a `data:` address; the build makes it a file of its own, so the policy needs no
right to load such addresses, and the browser compiles the module while it loads.

## What it never holds

A tenant bearer, a node credential, a ticket seed, a store client, a desktop password, or a decoded frame. Logs carry the session's request ID, which the owner's log
names too, the sandbox, the client's address where a proxy names it, the time and a fixed reason, and no credential.
