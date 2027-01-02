# Owner ingress

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The network process's data-plane listener: its transports, the routes it serves, the order of its checks, the route table and how a session meets a sandbox's state, sessions bound to a run, wake of a paused sandbox, the SDK route, desktop routes, the hot upgrade, logging and settings |
| Owner area | node |
| Depends on | [node/network/README.md](README.md), [contracts/tickets.md](../../contracts/tickets.md), [control-plane/ingress.md](../../control-plane/ingress.md), [guest/linux-agent.md](../../guest/linux-agent.md#vsock-ports) |

## The listener

The network process serves the node's data-plane listener, `network.ingress.listen` (`127.0.0.1:8443`),
under `network.ingress.transport` and a TLS identity of its own (`network.ingress.tls`; the control process's
keys are none of its business). Transports: `loopback-cleartext` (default, a public ingress on the same host),
or TLS ([security/isolation.md](../../security/isolation.md#transport-between-processes)). It serves HTTP/1.1,
and HTTP/2 with extended CONNECT (RFC 8441): the public ingress keeps HTTP/2 connections to a TLS owner, and an
upgrade arrives as a CONNECT stream whose `:protocol` names it. The owner turns it into the HTTP/1.1 `GET` with
`Upgrade` it stands for before it checks anything, and answers the guest's `101` as `200`. There a `200` says that the tunnel is open, so a guest
that answers without switching is marked with its own status in `x-agentrun-not-switched`, and a `2xx` of it travels as `501`; the public ingress
gives the client the guest's answer. A connection carries
up to 4,095 streams and is pinged every 20 s. Up to 4,096 of them may be reset before the process accepted them; one more ends the
connection. The HTTP/2 library ends it at 21, which guards a listener that strangers reach: here twenty clients that give up while the process
gets no processor would cut the streams of every other sandbox on the connection. Every accepted connection sets `TCP_NODELAY`
([security/isolation.md](../../security/isolation.md#transport-between-processes)).

At most `max_node_connections` + 1,024 connections are open; the next one waits in the kernel's backlog until one ends. A connection that does
not say within `handshake_timeout_ms` whether it speaks HTTP/1.1 or HTTP/2 is closed.

A refusal given before the body of an HTTP/1.1 request was read reaches a peer that is still sending: the connection closes its own side first, and
takes what still comes for at most 10 s ([control-plane/ingress.md](../../control-plane/ingress.md#connections-of-clients)).

**One stream stops only itself.** The streams of a connection belong to many tenants. Both ends of this hop give each stream a window of
512 KiB and the connection the largest window there is, 2^31 - 1 bytes, which is above all stream windows together; a sender keeps at most
128 KiB of a stream that its connection does not take. With the HTTP library's windows, two uploads that nobody read stopped every stream of the
connection. Evidence (AgentRun): M-357.

Both ends of the hop, and the owner's client to the guest, take heads of the same size, so that a request passes a TLS owner as it passes a cleartext one
([control-plane/ingress.md](../../control-plane/ingress.md#heads)).

Bytes that nobody reads then wait in the process. A stream is stalled when bytes for its reader are ready and the reader took none for
30 s. One sandbox has at most 64 stalled streams and the process 1,024; past either the one that stands still for the longest time ends
(`agentrun_net_stalled_streams_total`). The public ingress does the same for the streams its clients do not read
(`agentrun_ingress_stalled_streams_total`). A tunnel that is quiet both ways is not stalled.

**Owner ingress is the final authority on whether this node holds a sandbox.** The public ingress routes by a
hint; a wrong hint costs one `not_here` and a retry.

## Routes

| Route | Ticket profile | Carrier | Target |
|---|---|---|---|
| `GET /v1/sandboxes/{id}/agent`, `Upgrade: agentrun-vsock` | `connect` | `Authorization: Bearer` | The guest agent's vsock port (1024) |
| `GET /v1/sandboxes/{id}/ports/{port}`, `Upgrade: agentrun-vsock` | `connect` | `Authorization: Bearer` | Guest `127.0.0.1:<port>` through the agent's forwarder (vsock 1025); the owner answers `101` only after the agent's `OK`, and an `ERR` answers `503` |
| `/internal/v1/ingress/{id}/{port}/{path}` | `ingress` for that port | Capability header and sealed forwarded metadata | The same forwarder, as HTTP/1.1 or WebSocket |
| `GET /v1/sandboxes/{id}/screen` | `connect` | `Authorization: Bearer` | The display, answered as PNG: the VM's framebuffer (macOS), or what the guest's `screencap` writes (Android) |
| `POST /v1/sandboxes/{id}/pointer` | `connect` | `Authorization: Bearer` | The VM's tablet socket, and the guest's desktop helper for the wheel (macOS); the guest's `input` (Android) |
| `POST /v1/sandboxes/{id}/accessibility` | `connect` | `Authorization: Bearer` | The guest's desktop helper (macOS) |

## The order of checks

0. Refuse, with `400 invalid_ingress_request`, what two servers could read differently: a body whose end is stated twice or in a form that
is not understood, and on the internal route a path with a `.` or `..` segment (plain or encoded) or a query that still has the `cap` of the
client. The public ingress refuses the same by the same code; the owner is the last server before the guest, whoever sends. An encoded
separator (`%2F`) passes both: the interfaces of package registries use it.

1. Verify the ticket's signature, key, expiry and scope, offline ([contracts/tickets.md](../../contracts/tickets.md)).

2. Answer `not_here` (421, marked with `x-agentrun-owner-not-here`) for a sandbox the route table does not
hold, **before** it reads a body, wakes the sandbox or reserves a session. The agent and port routes give
the same refusal as a 503 `owner_unavailable`.

3. Where the route is on its way to running, or its sandbox pausing, wait for the next route
([Routes on their way to running](#routes-on-their-way-to-running)), then check it again as in step 2.
The agent, port, internal and desktop routes all wait here.

4. For the internal route, open and strip the forwarded metadata
([control-plane/ingress.md](../../control-plane/ingress.md#forwarded-metadata)). Check a call on [the SDK route](#the-sdk-route) by its method, path
and headers. Then ask whether the sandbox's state takes a session or a wake: a request that is refused anyway wakes nothing and learns nothing of
the state.

5. Reserve a session within `max_sandbox_connections` (959) and `max_node_connections` (65,536).

6. For a paused sandbox, wake it ([Wake](#wake)); on the SDK route, take a pass through its gate. From here the route of the run that is
reached decides, and nothing that was read of the one before.

7. Bind the session to the run it reaches, and dial the guest through the VMM's hybrid vsock socket. One bound,
`handshake_timeout_ms`, covers the dial and the forwarder's answer together. A client that asked for an upgrade and does not complete it within
5 s of the answer gives its session back. Only the route moves a sandbox to
another run: a request that read an older route by then is refused (`503`, `Retry-After: 1`; nothing was sent to the guest) and ends no
session of the new run.

8. Relay bytes. An agent stream ends when either peer is silent for `agent_silence_secs` (45; both ends send a
keepalive after 15 s of quiet, so this judges liveness, never whether a command prints). **Only a peer that could have spoken is judged
silent**: one whose bytes wait here because the other side takes none is not. A side that takes nothing of what waits for it for 300 s ends the
stream as well. A port stream
ends after `stream_idle_timeout_secs` (610) with no byte either way. Its caller may name another bound in `x-agentrun-stream-idle-secs`, 60 to
86,400, of which the node grants at most `port_stream_idle_max_secs` (86,400): the desktop gateway does, for a desktop with a still picture sends
nothing, and the gateway's own pings tell whether its browser is there. A stream held so to a real guest still echoed after 900 s without
a byte, and one with no bound of its own had ended after 610 s ([M-374](../../provenance.md)). A silent answer to a plain request ends by
the same bound (`agentrun_net_silent_exchanges_total`): a guest that says nothing more, or a client that stopped reading, holds no session for ever,
and the sandbox may pause for idleness. **An event stream must send something at least every 10 minutes**; a comment line is enough.

The owner strips `Authorization`, `Cookie` and the capability header before the guest. It removes every header in which a client may claim
where it came from (`Forwarded`, `X-Forwarded-For`, `-Proto`, `-Host`, `-Port` and `-Server`, `X-Real-IP`, `X-Client-IP`, `True-Client-IP`,
`CF-Connecting-IP`, `Fastly-Client-IP`), and writes `X-Forwarded-For`, `-Proto`, `-Host`, `X-Real-IP` and `Forwarded` from the sealed metadata.

**Failures toward the guest.** A dial that opened no stream to the guest port, or a guest that closed the stream before the
request went, answers 503 `owner_unavailable`, with a `reason` where the guest's forwarder said why (`guest_port_refused` where nothing listens on
the port; [contracts/errors.md](../../contracts/errors.md)). Every refusal for a bound that passes by itself carries `Retry-After: 1`. Once the request went, no answer head within its bound or a broken connection answers
504 `outcome_unknown`: the guest may have acted on it.

**Responses.** Every answer from a guest, plain HTTP or the head of an upgrade, has its hop-by-hop headers removed with every
header its `Connection` field names (except `Upgrade` on an upgrade), `Set-Cookie` removed, every `x-agentrun-` header removed
(a guest cannot speak for the node that serves it, so only the owner's own `not_here` carries its marker, and only the owner's own refusals
`x-agentrun-refused`: the data-plane code, or `port_closed` where the guest runs and nothing listens on the port), and
`Referrer-Policy: no-referrer` added. The version is each hop's own: a guest that answers in HTTP/1.0 ends neither the node's connection
nor the client's. Headers that act on a whole browser origin are removed too, because sandboxes share one on the path origin
([control-plane/ingress.md](../../control-plane/ingress.md#origins)): `Service-Worker-Allowed`, `Clear-Site-Data`, `Strict-Transport-Security`, `Alt-Svc`,
`Public-Key-Pins`, `Public-Key-Pins-Report-Only`, `NEL`, `Report-To`, `Reporting-Endpoints` and `Origin-Agent-Cluster`. `Sec-WebSocket-Accept` belongs to the key: a request that carries `Sec-WebSocket-Key`, over
HTTP/2 too, gets the guest's value, and one without a key gets none, because the owner made the key the guest answered.

## The route table

The control process projects each sandbox row into a **route** after each commit, in commit order: the
lifecycle state, tenancy, execution ID, resume mode, the VMM's vsock socket, the data-plane state, and the SDK
route. The control process routes a `warm` row as `creating`, with the row's run, tenancy, socket and SDK
route, so a take changes that route to `running`; the channel names no warm state. Frozen stock is routed as
its row's paused state, which no session reaches without a ticket that only a take issues. A terminal row keeps
a route, and owner ingress answers `not_here` for it; an unchanged projection sends nothing. A network process that has heard no full state answers every request with a
retryable 503.

**A route that this build cannot read is a closed route and not a missing one**: its sandbox takes no session (`503`, retryable,
`agentrun_net_routes_unreadable_total`). `not_here` would send the caller to the control plane, which names this node again.

The **data-plane state** (`open` or `held`) is not in the row: the control process holds it for a guest in a state
no session may meet, and the last release opens it. A row committed during a hold keeps the route held.

| Lifecycle state | A new session |
|---|---|
| `running`, `snapshotting`, `forking` with the data plane open | Reaches the guest |
| `paused` with resume mode `memory_restore` | Wakes it |
| `paused` with `auto_resume = false`, or with resume mode `cold_boot` | 409 `explicit_resume_required`: an explicit resume still resumes it |
| Every other state | Refused (`agentrun_net_session_refusals_total{reason="state"}`; a hold counts `held`) |

A guest keeps its data plane through an operation on its sandbox: a snapshot or a fork does not cut sessions. **A snapshot that has the guest
unmount something holds the data plane from before the first unmount until everything is mounted again**
([lifecycle/snapshot-fork.md](../../lifecycle/snapshot-fork.md)): a program that a new session started in between would write beside the mount, or
keep the empty directory open. A snapshot that takes nothing from its guest holds nothing, since its guest stops for some milliseconds. A
control process that ends in between does not hold the data plane when it starts again; it has the guest mount what it lacks.

### Routes on their way to running

The node answers a create, a take, a resume and a rollback on channels that nothing orders against the route
feed, so a caller can arrive before the route that ends the operation. A route is **on its way to running**
when its lifecycle is `creating`, `restoring`, `resuming` or `rolling_back`; the list is closed, and every
other state, `warm` included, is not on its way. A request that meets such a route waits:

1. It takes a deadline of now plus `network.ingress.handshake_timeout_ms` (5,000).

2. It registers with its shard's notifier, then reads the route again, so no change between the read and the
wait is lost. Each of the route table's 64 shards has one notifier; every insert, removal and
restatement of the shard wakes all its waiters.

3. A route that is no longer on its way goes on to step 2 of [The order of checks](#the-order-of-checks). A
route that ended, or a sandbox no longer routed, is `not_here`. A table that has heard no full state
answers 503.

4. At the deadline the request goes on with the route it holds, which refuses it for its state, retryably.

**A request that meets a `pausing` route waits in the same way**, for the next route: `paused`, which it then wakes where
traffic may wake the sandbox, or `running`, where the pause failed. A client may call a sandbox that is still pausing: the E2B
facade shows `pausing` as paused ([contracts/e2b-facade.md](../../contracts/e2b-facade.md)), and an SDK that finds it paused
calls it at once, expecting the call to resume it. A pause longer than the wait is refused for its state, retryably.

A waiting request holds a task and no session: the session limits are taken after the wait. The waits are
bounded by time and by the streams of their connection, with no count of their own. Waits are counted as
`agentrun_net_session_route_waits_total{outcome}`, `moved` or `timed_out`. No lifecycle path waits for its
route to land. Evidence (sandbox-lab): historical measurement M-280: before route waits, 1 to 95 of 1,000
creates had their first call refused for `creating`, 0.3 to 1.1 ms after the create's answer at the median.

### Sessions of a sandbox that is to pause

Before the node pauses a sandbox because nobody uses it, it asks the network process (`Idle`,
[contracts/node-channels.md](../../contracts/node-channels.md#the-network-channel)). The answer is the sandbox's activity as a beat
states it. Where it is not busy, new sessions wait from the answer on, in the same way as for a route on its way:

1. **The answer and the hold are one step.** A session is counted before it binds to its run, and it binds under the lock that
the answer is given under. So it is either counted in the answer, or it finds the hold and waits.

2. The hold ends with the next route that says another state than `pausing`: `paused`, which the request then wakes, or
`running`, where the pause failed or was given up. It lasts at most 5 s where no route comes, and each request waits for its own
`handshake_timeout_ms` at most. One that had its session already keeps it while it waits.

3. A request about the SDK daemon's health, or one that points at a desktop, does not wait once it has read the route: it is
refused, retryably.

A process that handed over to its successor still takes requests on the connections it has, so both are asked.

**Limit.** The target of a restore from an artifact holds no route until its first row commit, which comes
before its VM starts; a request that reaches the target in that window, which can only be one that does not
follow the restore's answer, is answered `not_here`, and the public ingress resolves the owner again
([control-plane/ingress.md](../../control-plane/ingress.md)).

## Sessions bound to a run

A session belongs to one run (tenancy and execution ID). A route that names another run, a route the control
process removes, and a restated state that leaves a sandbox out or names another run end the sessions open on
the old run at once; the next request after a run change drains them. A paused sandbox keeps the run it paused on,
but **a pause ends every stream that is open on it**: the VM behind the stream is gone, and the resume brings up another, with a new connection to
its guest. The streams have a second to hand over the bytes that they hold, and then end as `run_ended`. What a client does next is a new request,
which wakes the sandbox where its policy lets traffic do that.

## Wake

A request for a paused sandbox whose resume mode is `memory_restore` asks the control process to resume the run
it found, on the channel (`Resume`). A sandbox whose archive is in flight (`archiving`) is woken as a paused one: the resume
settles the archive first, on the node ([lifecycle/pause-resume.md](../../lifecycle/pause-resume.md)), and one that was archived
in the meantime is answered `409 explicit_resume_required`. The request waits up to 60 s for the answer (`Resumed`). The control process runs it in
the start lane, as every other start, under an operation ID derived from the sandbox and the paused execution
([contracts/identity.md](../../contracts/identity.md#operations): a traffic resume of a paused run), so every request that asks during one pause
joins one resume. At most four wakes for each place of that lane wait or run (a constant); past it a wake is refused at once with the
seconds to wait, 1 to 10, so a burst of traffic to paused sandboxes does not stand in front of every other start of the node. A resume that left the sandbox paused as it was is begun again by the next request: a node that was full for a moment, or a
restore that failed, does not keep the sandbox asleep.

A refusal says whether only an explicit resume helps (`409 explicit_resume_required`), and else how long to wait (`503` with
`Retry-After`, at least 1 s). Its reason can name a path of the host, so it stays in the control process's log, under the number of the ask. Before the owner answers a refusal it
reads the route again: a sandbox that another resume brought back in the meantime is served, and one that ended is `not_here`. A wake resumes only on the owner node: a
sandbox paused with its memory on another node is not this node's, and its route answers `not_here`.

## The SDK route

A sandbox whose template runs the E2B SDK daemon has an **SDK route**: a request for the daemon's port must be one
of the SDK's process, filesystem or `/files` calls (the allow list in
[contracts/e2b-facade.md](../../contracts/e2b-facade.md#the-sdk-route-of-the-owner-node)). The owner adds the daemon's
credential as `X-Access-Token` and strips it from the response. While the daemon starts or restarts, the route is closed.

**The gate.** Beside a sandbox's sessions stands one gate, under one lock: whether the route is open, for which run, epoch and credential, and how
many requests are through. A request takes its pass before the dial, in the same step that finds the gate open, and the pass holds the credential. The
task that owns the connection to the guest holds the pass, and drops it after the connection.

| Event | What happens |
|---|---|
| The same daemon is stated again (a checkpoint, a control process that reconnects) | Nothing: no stream is cut |
| The route closes, or names another run, epoch or credential | Every pass ends: a dial is given up (`503 route_closed`), a request without an answer gets `504 outcome_unknown`, an answer under way ends with an error. No client delays this |
| The last pass of a closed epoch is gone | The owner says so (`SdkClosed`): from then on nothing of that epoch reaches the guest. It says it again whenever the closed route is stated again, and with the next beat where it could not be sent |
| A request meets the closed route of a running sandbox | It waits up to 2 s for the next daemon, then looks at the route again from the start; at most 32 wait for one sandbox. Where none came, too many wait, or the route has been closed for 5 s, it gets `503 route_closed`. Nothing of it was sent |
| A paused sandbox whose route is closed | The call wakes it like any other: the pause says nothing of the run to come |

**One write.** The owner sends the two lines of a forward's dial ([contracts/guest-wire.md](../../contracts/guest-wire.md#port-forwarding)) and the
request behind them in one write: neither the VMM nor the agent reads past its line, so the request waits in the socket until the port takes it, and
a call pays one round trip into the guest where it paid three. What became of the dial is known only afterwards, and decides the answer:

| The dial | Answer |
|---|---|
| The agent refused the forward, or the VMM gave no connection to the agent | `503 owner_unavailable`: the port got nothing, so the caller may send it again |
| The guest was reached and then nothing more was heard, or no answer came within `handshake_timeout_ms` | `504 outcome_unknown`: the port may have got the request |

`GET /health` asks whether the sandbox runs and changes nothing: it does not wake a paused one (`409 explicit_resume_required`), and its session is no
activity for the idle pause.

## Desktop routes

The route of a sandbox names the system whose desktop its guest shows (`desktop_system` of the channel: macOS, Android or none), in every state. The owner
checks the ticket and the route table as for the agent route, and refuses a guest without that desktop as `unsupported` (409).

| Route | What the network process does | A session, and a paused sandbox |
|---|---|---|
| Screen | Reads the picture's rows on its blocking pool, converts them to RGB, and encodes PNG with the Up filter and deflate's fastest level. The answer's `ETag` names the picture, and `If-None-Match` with it answers `304` where the screen is still the same: it is read and not encoded | No session, but use of the sandbox: the idle pause counts from its end. A paused sandbox is refused `owner_unavailable` and not woken: who only looks wakes nobody |
| Pointer | Checks every action of the request, then does them in order with the waits that each needs | As the screen |
| Accessibility | Checks the request (at most 8,192 bytes) against the guest's system and the bounds of [guest/desktop-services.md](../../guest/desktop-services.md#macos), **then** wakes a paused sandbox, runs the helper with the request on its standard input, and answers its JSON | A session, as an agent connection |

**A macOS guest's screen and pointer are the VM's own devices**, so they work in a guest whose agent does not. What needs the guest runs a program there: the
network process opens a connection of its own to the guest's agent, starts the program with the wire's `execute`, sends its input with the end of it, and reads it to its exit.
A program that is past its time or writes more than it may is killed. **An Android guest has no display device**: `screencap` writes the raw pixels and the node encodes
them, for the guest's processor is the tenant's, and touches are one line of a shell in Android, so the time between two of them is not the network's.

**What bounds a screen.** One sandbox's screen is read once at a time, and requests that wait for a read share the next one, so many clients that poll
one screen cost one encode and none of them gets a picture older than its request. The node reads as many screens at once as a quarter of its CPUs, at least one;
past that a request is refused `connection_limit` with `Retry-After: 1`. It asks four times as many Android guests at once, each for at most 20 s, and takes a picture of at most
2,048 pixels on a side whose length is exactly what its header says. The framebuffer is the file that the run directory's link names: a regular file of the display's
size, and nothing else is read as a screen.

**A pointer plan.** A display pixel is `pixel * 32767 / (pixels - 1)` on the tablet's axis, so the last pixel is the axis's end. macOS moves its pointer
only under a finger and takes a finger that stays for a long press, so every action touches and lifts:

| Action | Datagrams, each with the wait after it |
|---|---|
| Touch | `ABS_X`, `ABS_Y`, `BTN_TOOL_FINGER` 1, `BTN_TOUCH` 1, 50 ms |
| Lift | `BTN_TOUCH` 0, `BTN_TOOL_FINGER` 0, 50 ms |
| Move | Touch, lift |
| Tap | Touch, the button down for `hold_ms`, at least 80 ms, up 50 ms, lift |
| Drag | Touch at the start, the left button down 50 ms, points on the line 10 ms apart for `duration_ms` (200 ms without it; past 200 points they are further apart), up 50 ms, lift |
| Wheel | Touch, lift; then the helper turns the wheel by 50 pixels a notch, up and down or across. Evidence (sandbox-lab): macOS scrolls a tenth of a line for a turn of the VM's own mouse |

On Android a tap is `input tap`, or a swipe on one point for its `hold_ms`; a drag is `input swipe` and a wheel `input mouse scroll`, with 50 ms between two actions. The screen has no pointer to
move and no second button: both are refused, and so is a point past 1,279 on either axis (Android turns its display of 720x1280 with its application).

A sandbox does one pointer request at a time; a second one is refused `connection_limit`. A plan runs to its end when its client goes away, so no button stays down, and one that stops in the middle releases every button once.

**What a failure says decides whether a click is done twice.** Until its first press or turn of the wheel a request has done nothing, for a pointer that only moved can be moved again:

| The end | Answer |
|---|---|
| The guest has not taken earlier events, and nothing was pressed or turned | `429 connection_limit`, to send again |
| The guest's agent, or Android, cannot be reached now, and nothing was pressed or turned | `503 owner_unavailable`, to send again |
| Something was pressed or turned, or may have been: a full device or the end of the run in the middle, a line that Android ended with an error, a program whose end is not known | `504 outcome_unknown`, never to send again |
| The guest has no such program, or its helper may post no events | `409 unsupported` |

**Accessibility.** One request of a sandbox runs at a time, so what one presses is there for the next to read; the others wait, and each has 60 s in all.

| The helper | A read (`tree`, `element_at`) | An action |
|---|---|---|
| Status 0 with an answer that fits the request | `200` | `200` |
| Status 1: the element is gone or is another one now, or a grant is missing | `409 guest_refused` with its words | the same |
| Status 75: the application did not answer | `503 owner_unavailable`, to send again | `504 outcome_unknown`: it may have obeyed |
| Its start was not answered: without its request it does nothing | `503 owner_unavailable`, to send again | the same |
| Any other end | `504 outcome_unknown`, to send again | `504 outcome_unknown`, never to send again |

Counted in `agentrun_net_desktop_screens_total`, `agentrun_net_desktop_pointers_total` and `agentrun_net_desktop_accessibility_total`, each by its outcome.

## What a pause and a restart do to a stream

| | A pause | A restart of the control process | A restart of the network process |
|---|---|---|---|
| A command, a PTY | Its connection ends with the VMM; its session stays in the guest's memory, and goes on after the resume | Goes on | Its connection ends, its session stays; the next connection reads on from its offset |
| The desktop helper in the guest | It is in the checkpoint: after the resume it finds its input at an end | Goes on | It serves one request and ends with it |
| A read of the screen or the elements | Fails, and may be asked again | Goes on | Fails, and may be asked again |
| A pointer request, an action on an element | Its outcome is [unknown](#desktop-routes) once it began | Goes on | Its outcome is unknown once it began |

**A pause waits for none of them**, and a stream never holds one up. A request that finds the sandbox paused is judged by what it does: a screen and a pointer request are
refused `503`, retryable, and wake nothing, for whoever only looks never wakes a sandbox; a command and a request for elements wake it where the sandbox's policy lets traffic do
that. So a terminal that connects again by itself after its connection ended undoes the pause. A snapshot, a fork and a route that is held for a moment end no stream of the
sandbox that runs on.

## Hot upgrade

`SIGUSR2` to the network unit starts a candidate that inherits the listeners and receives the control state, then
becomes the unit's main process; agent streams reconnect at the handoff, and other sessions end after `node.stop_drain_secs` (10):
the predecessor stops accepting at the handoff and drains its connections for that long, then ends the rest. A stream that HTTP/1.1
upgraded has left its connection, so the drain waits for the open sessions as well, and the process gives those that it ended a second to
close (a constant). The candidate has
15 s (a constant) from its start to its readiness; past it the candidate is killed and the old process resumes accepting.
The unit keeps the listeners across a restart in the service manager's descriptor store (`FileDescriptorStoreMax=3`,
`FileDescriptorStorePreserve=yes`) and sets `NotifyAccess=all`. **A kept listener serves only where the node file still puts it**: a
start whose address (or channel path) is another tells the service manager to close the kept one (`FDSTOREREMOVE=1`), waits until it
has (`BARRIER=1`), binds the new one and gives it to the store; each of the three listeners is judged alone. A candidate moves no
listener: one whose configuration puts a listener elsewhere refuses the upgrade, and the operator restarts the unit. A stop does not wait for a
candidate: it ends the candidate and drains. The data listener
queues 4,096 connections (a constant; the kernel takes `net.core.somaxconn` where that is less, which the start logs), also one that
was kept: at a restart they wait there, and a connection past the queue is asked for again only after a second. Candidate and predecessor talk over an inherited socket pair:
the candidate sends `P` and waits for the predecessor's `C`, which the routes the predecessor serves follow as one framed `State`;
once the candidate serves, it sends `R` and waits for `A`, all
within the 15 s. **The predecessor names the candidate as the unit's main process before it sends `A`** (`MAINPID=<the candidate's>`,
`READY=1`, then a wait until the service manager took both, 5 s at most): a main process that exits ends its unit, and a predecessor
with no connection exits at once. Where a later step fails it names itself again before it ends the candidate. A successful candidate refuses another
upgrade until its predecessor exits: at most one active process and one draining predecessor. **The handoff needs no control
process**: the control state a candidate receives is its predecessor's, so an upgrade completes while the control process is down
or restarting. Once the candidate serves, the predecessor tells the control process (`HandedOver`), which dials the candidate at once,
states the node to it, and keeps the old connection as well until the predecessor drained: a wake that a request there began still gets
its answer, and its sessions still count as activity. **No process says that an SDK route is drained while another one may still hold
requests of it**: from the moment the predecessor sends its state, neither of the two says `SdkClosed`; the candidate says it for every
closed route once the predecessor exited, and the predecessor says it again where the upgrade failed. The
candidate feeds the unit's watchdog from its start, as the main process it becomes: it inherits the watchdog's period without the
predecessor's `WATCHDOG_PID`, which would name the period another process's. Continuity is best
effort, not a guarantee for every stream. `SIGHUP` reloads the ticket keys.

**A signal is caught before it can end the process**: `SIGHUP` and `SIGUSR2` from the process's first moment, so that a reload or an upgrade asked
of a process that still reads its configuration is done once it serves; `SIGTERM` and `SIGINT` before the process says that it is ready.

## The channel to the control process

The control process dials the network process's socket and states every route, with the credential of each guest's SDK daemon
([contracts/node-channels.md](../../contracts/node-channels.md#the-network-channel)).

- **It says nothing to a stranger.** Before the first byte it reads who serves the socket, and ends the connection where that is neither the account
of the network process nor root. The directory of the socket (mode 0700) is the first defence, this the second. The network process judges the
control process's account the same way.

- **A connection that never served is dialled again more slowly**: after 100 ms, then twice as long each time, 1 s at most. The first beat of a connection
makes the next wait 100 ms again. Two builds of different majors would otherwise exchange the whole state 20 times a second for as long as they differ.
Why a process refuses is logged once and not for each try.

- **A network process that stops reading** is let go of once 64 MiB wait for it, and one on whose connection no beat comes is let go of after the grace that
degrades the node's traffic. The next connection states everything.

The process counts the threads that it may need (its serving threads, 64 for work that waits, 32 of its libraries) and refuses to start where
`pids.max` of its cgroup or an ancestor, `kernel.pid_max` or `kernel.threads-max` allows fewer: a thread that cannot start fails the work of a busy moment.

## Logging

Debug logs distinguish agent and port upgrade failures, lifecycle cancellation, process stop, relay errors and
byte counts. They record the sandbox and the fixed target, **never request headers, credentials or payloads**, and
run only at an upgrade failure or a stream's end: the relay loop adds no logging work.

## Settings

| Key | Default |
|---|---|
| `network.ingress.listen`, `advertise` | `127.0.0.1:8443` |
| `network.ingress.transport` | `loopback-cleartext` |
| `network.ingress.max_node_connections`, `max_sandbox_connections` | 65,536, 959. More than 959 of a sandbox is refused: a VM's vsock device has 1,023 connections, and 64 of them stay the node's, which probes, captures and pauses a sandbox whose clients took all of theirs |
| `network.ingress.handshake_timeout_ms` | 5,000; it also bounds a wait for a route on its way to running, the dial of the guest and its forwarder's answer |
| `network.ingress.response_header_timeout_ms` | 30,000, from the end of the request's body to the guest's response head |
| `network.ingress.stream_idle_timeout_secs` | 610, for a port stream or an answer with no byte either way, and between two frames of a request's body |
| `network.ingress.port_stream_idle_max_secs` | 86,400, the most that a caller may name in `x-agentrun-stream-idle-secs` |
| `network.ingress.agent_silence_secs` | 45 (at least twice the keepalive interval) |
| `network.ingress.forwarded_metadata_key_file`, `forwarded_metadata_max_age_secs` | `/etc/agentrun/ingress-forwarding.key`, 30; the file holds one key, or two while the cell changes it |

A port stream reaches the guest through the vsock relay and the agent's forwarder, not through its NIC. Evidence
(sandbox-lab): 980 MiB/s up and 661 MiB/s down at 2.1 and 2.6 vCPU seconds a GiB on a shared host, bounds
([provenance.md](../../provenance.md#measurements), M-11).
