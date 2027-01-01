# Egress workers

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The processes that carry a guest's intercepted TCP and UDP: groups, assignment and versions, interception by flow kind, HTTP and TLS checks, UDP sessions, DNS judged by answers, a network's DNS servers, the resolver cache, egress audit, mount and export forwards, recovery, resource limits and settings |
| Owner area | node |
| Depends on | [node/network/enforcement.md](enforcement.md), [contracts/node-channels.md](../../contracts/node-channels.md#the-network-channel), [node/mounts.md](../mounts.md) |

## Groups and versions

An **egress worker** is a process, run as a transient systemd service under the network account, that
owns the TCP and UDP flows and the pings of a bounded **group** of VM executions
(`network.native.workers.max_executions`, 50). An ingress restart does not stop the workers.

- An execution key is (network epoch, sandbox ID, generation); an admission key or a policy transfer does
not move an execution to another group.

- A new execution goes to a ready group of the active version: assignment updates memory and queues
an existing feed; **it starts no process and writes no file**. The hub's descriptor and the toolkit
images are opened by the feed's writer as it writes their frames, so an open that takes long holds
neither the create nor another group's feed. A worker with 4,096 frames waiting for it, beyond what its
connection began with, loses the connection, and the next one states what holds. Exhausted ready capacity returns a
retryable error before the admission opens its gates.

- A group is **ready** while its worker is heard: from the start or the inspection that its process
answered until its feed ends or a dial of it fails, and again from the next frame. The worker beats
each second from the loop that applies what it is sent, and a connection that says nothing for 5 s is
ended. A group that is not ready takes no new execution and counts as no spare. **What it serves
stays with it**, because its worker may live and hold the listeners. After 25 s, longer than the
worker's own watchdog and the service manager's restart take, the silence is ended: an empty group is
stopped; a group with executions gets a new process under its own name, to which its admissions are
stated again. Where that process does not start, the old one is gone all the same, and the executions are
placed in other groups.

- An admission that its worker refused, or that found no place, is offered again after 1 s and then
twice as long each time, 30 s at most, its policy's documents with it. The start it belongs to does not wait for
that: only a start whose guest mounts through the worker waits for the worker's answer, and a refusal ends
its wait.

- The supervisor keeps `workers.spare_groups` empty groups of the active version prepared, starting them
one at a time off the create path; 0 (the default) keeps as many as `node.max_concurrent_restores`
executions fill (21 for 1,024), so a burst of restores up to the node's bound finds its groups ready.
Each prepared group is an idle process. A silent spare is replaced, and at most as many as the spares again are
started for silent ones, so a version whose workers end as they start costs a bounded number of processes. A node is not ready before a group has a place: where no group
taken back has one, its start prepares one group of the candidate, which makes it active, and leaves
the other spares to the background; a start whose first group does not start is refused
([node/control-process.md](../control-process.md#start-order), step 17).

- An execution's place is released when its worker answers the retirement of its last admission, by the link
that reads the answer; no periodic pass holds places. The answer says that the admission's last socket closed
([contracts/node-channels.md](../../contracts/node-channels.md#the-network-channel)), and nothing takes its place: a retirement
is not confirmed by being asked for again, nor by time. An admission that closed and opened again in one run
leaves two for a while, and one place. A place taken for an admission that was then not recorded goes back
at once, since nothing retires it.

- A **version** is the executable, the worker's settings (its memory bound among them) and the contents of the
two address lists together. The supervisor keeps the executable once by its digest and the version's settings beside
its own copies of the lists, which the settings name; a worker that starts again reads these and nothing that an
operator edits. Each file is written beside its place and then named. What no group, no active version and no
candidate names is removed as the node starts and whenever a process stopped.

- The supervisor looks at the installed executable each second. One that was replaced and stood still from one look to
the next is retained and offered as a **candidate**. A changed setting or list is taken as the control process starts,
since the kernel's sets and the running sandboxes' policies change with it. A change that is taken back ends its candidate.

- A candidate gets as many groups as there are spares while the active version serves on. It takes over, which the
control process logs, once that many of its workers are heard, or with its first group where the active version has no
place at all. Old groups keep their executions, accept no new ones, and stop after their last ends, across a restart of
the control process too. For 60 s the empty ones stay: where no worker of the new version is heard for 10 s in that time,
the old version is active again.

- A candidate fails where a group of it does not start, or is not heard within 25 s. Its groups are stopped, the active
version loses no place, and the version is not tried again until the executable changes or the control process starts again.

- With `workers.max_processes` reached, one empty group of the older version makes room for each group of the candidate,
once the ones before it are heard; the last group with a place goes only where nothing else can, and creates are then refused as
retryable until the new one is heard. With every process serving executions the candidate waits, which is logged
and is `native_worker_version_blocked`. An empty group beyond the spares, as a burst leaves them, stops after 300 s.

- A unit's name holds 16 hex digits of the digest of the node's system directory, so several nodes of a host
tell their units apart. As it starts, a node stops a unit of its own that no record names: nobody could say what it serves.
A group whose start is refused has its unit stopped before its record is removed: the service manager may have made the
unit and be restarting it by its policy. A unit that does not stop keeps its record and is stopped again each second. Starts and
stops run apart from each other and from every feed, and a client of the service manager is ended after 25 s.

- A path that a unit names has no quote, backslash, colon, dollar sign or control character: the service manager reads
these as its own even in quotes, and a node with such a path is refused at its start. A space or a percent sign is taken as it is.

## Interception

On an `Admit`, the owning worker checks the hub descriptor's device and inode, resolves the policy digest,
and binds a TCP listener and a UDP socket in the hub at each listener address of the generation's port
(four sockets for dual stack), each marked with `SO_MARK` before `bind`. One slot serves one admission.
A thread kept for the hub makes the sockets, so no flow waits for an admission that opens. The management loop goes on
meanwhile: it beats and answers questions, and the messages that change an admission wait in their order behind the one that opens.
An address is not shared (`SO_REUSEADDR` is not set for UDP, and does not share a TCP listener): the bind waits at most 1 s for the
end of an earlier admission of the worker at the same address, and is refused where a socket still holds it.
A listener's backlog is 4,096: a handshake past it loses its end, and its connection tracking entry stays for days.
The worker reads no link: the `Admit` carries the TAP's counters as the control process read them, and the
worker keeps them as the admission's usage baseline ([Usage](#usage)).
The listener reads the pre-NAT destination with `SO_ORIGINAL_DST` and refuses a flow to the listener
address itself. **Every upstream socket carries the admission's mark and connects from the host
namespace**, so it leaves the host only while the host gate is open. A flow past
the sandbox's limit (`workers.max_flows_per_sandbox`, 1,024) or past its part of the worker's places
([Resource limits](#resource-limits)) is refused before a task is spent on it.

Node-wide address denials are judged before any protocol byte is read. Inspected TCP uses bounded content
recognition, independent of ports 80 and 443. An address-authorized flow may connect upstream before
recognition but sends no client payload before authorization; unrecognized prefixes use address
authorization at EOF, at the recognition size bound, or at `network.native.inspect_timeout_ms` (5,000);
recognized HTTP and TLS never downgrade after a parser failure. **The recognizer** reads at most 64 bytes of the client's
prefix: a first byte 22 with version major 3 and minor at most 4 is TLS (the ClientHello is then read up to 18,437 bytes); a
prefix starting `SSH-` is opaque; HTTP is a token of method characters, a space, and then `/`, `*`, `http://` or `https://`,
or the method `CONNECT`; anything else is opaque. An address-authorized flow whose upstream becomes readable before the
client sends anything is opaque (a server-first protocol). A flow that is not address-authorized must be recognized within
`inspect_timeout_ms`, or it is refused. A DNS answer is followed through at most 16 aliases and 256 answers.

| Kind | Identity the flow can prove | Check |
|---|---|---|
| DNS (UDP and TCP 53) | The query name | The name satisfies every policy layer; every answer address is judged as a (name, address) pair |
| Recognized HTTP, any port | One normalized `Host`, agreeing with any absolute URI | Its port equals the original port; trusted resolution includes the original address |
| Recognized TLS, any port | The ClientHello's SNI (the outer one where it offers ECH) | It resolves through the node's resolver to the original address |
| Opaque TCP, general UDP (QUIC included) | The original destination | CIDR and port selectors only |
| A flow to a live mount's or the export server's gateway port | — | Goes to that server with no policy decision ([Forwards](#forwards)) |

- **A claimed name is judged before anything is asked about it**, as a DNS query of the guest is: a lookup tells whoever
serves the name's zone what the guest wrote in it. An HTTP request's port is compared before the lookup too.

- **An alias needs no rule that allows it, and every rule that denies it counts** (`alias_denied`): with the flow's address,
transport and port for a flow, with every address of the answer for a DNS answer. A flow keeps the aliases its name went
through, so a live update judges them again with no lookup.

- A destination under a NAT64 prefix has two addresses, its own and the IPv4 one it embeds. A deny of either refuses it, and
each document of the policy allows it by either ([enforcement.md](enforcement.md#the-deny-set)).

- A ClientHello that names no server is judged by its address alone, as an opaque flow is. So a rule that denies a domain
does not hold a client back that hides the name; one that must not reach an address needs a rule about the address.

**HTTP/1.** Each request is validated before DNS or connect: duplicate `Host` fields, conflicting URI
authorities, userinfo, invalid ports, `CONNECT`, `Upgrade` and unsupported versions are refused; one
normalized `Host` is regenerated and an origin-form target forwarded; `Connection` cannot nominate `Host`,
framing fields or `Upgrade`; hop-by-hop headers go in both directions; request trailers are discarded;
conflicting `Content-Length` values are refused. The version and the end of the upstream's connection are
that hop's own: the guest's connection takes the next request, on a new upstream connection where the first ended.
An upstream connection ends with the guest's, also where its server has stopped reading.
The worker answers a request that it does not forward itself, the body naming the reason: `400` for one it
refuses, `403` for one that the policy denies, `502` where the upstream takes no connection or fails. A refusal
does not wait for the connect that the flow began with, and a connect that failed is not tried again for the
request that waited for it.

**A server may close a kept connection just as a request goes out on it**, and no check before the write sees
that. A request that was not written goes out once more over a new connection; so does one that was written and
has no answer, where its method is idempotent (`GET`, `HEAD`, `OPTIONS`, `TRACE`, `PUT`, `DELETE`) and it has no
body. Any other gets `502`, and nothing is sent a third time. A connection unused for 4 s is not used again, which is
shorter than the usual limits of servers. **A server may also answer before it has read an upload.** The guest's next
request can be read only past that body, so a server that has not taken the rest 1 s after the end of its answer loses its
connection, and the guest's ends too, its answer whole. A guest that resets its connection while a request waits for its
server is noticed within 5 s.

**TLS and ECH.** An inspecting binding gives its guest no ECH configuration: the DNS proxy answers with the
header and question alone where an answer holds an `SVCB` or `HTTPS` record with an `ech` parameter. A guest
that gets a configuration another way is judged by the cover name.

**Relaying.** Opaque TCP and TLS after its inspected prefix are carried from socket to socket, preserving
half-close: a short message is read and written at once, and a direction that carries more moves pages through a
nonblocking pipe of its own. HTTP keeps its codecs and checks.

**How a flow ends.** Each direction ends on its own: a server that answers and then resets the connection has
still given its answer, which reaches the guest first. An end that is not the one its two ends wanted is passed on
as a reset, never as an end of the stream, so a program can tell half an answer from a whole one; this holds for the
answer to an HTTP request too. Where one end is lost, the other goes on while it takes a byte in each 60 s.
**A flow keeps its place until the kernel holds nothing of it**: a socket closed with bytes that its peer did not take
would live on for minutes, charged to the worker, where no count of flows sees it. So the worker waits until each
peer has acknowledged what it was sent; one that takes nothing for 60 s loses the rest by a reset. A cut (a
retirement, or a live update that denies the flow) waits for nobody, so a confirmed retirement holds for the
kernel's queues too.

**UDP.** Each datagram is received with its kernel-supplied original destination (missing or truncated
metadata is refused). Sessions use a mailbox of two datagrams (one, where it is larger than 16 KiB), connected upstream sockets, payload buffers allocated
after readiness, and an idle timeout. ICMP errors read from an upstream socket's error queue go back to the
translated guest tuple; a PMTU error keeps the mapping. QUIC domain inspection and HTTP/3 termination are not
built: QUIC is judged by address.

**UDP source ports.** The worker leases ports of the host: a lease is a socket that the kernel bound to a free port, without
address reuse, and that takes no datagram, so no other program gets the port. Up to 64 sessions share a lease, each with
another remote address and port. A closed tuple (the source port and the remote end) cools for `udp_reuse_delay_secs` (120)
before a session gets it again, so a late answer never reaches another sandbox; the lease ends with its last tuple. A
session drops a datagram that its remote end did not send: until its socket is connected it takes any datagram of the port.

**The workers of a host lease at most three quarters of its ports**, of `net.ipv4.ip_local_port_range` as it is when a worker
starts, so the host's own programs always find one. The number is divided as it is used: a worker claims blocks of 32 ports of a
family, and gives a block back once it has another to spare. A claim is the name of an abstract Unix socket
(`agentrun/udp-ports/<4 or 6>/<block>`), which a network namespace has once and frees with the process, so workers of any version
need not know of one another. The last quarter of the blocks is for workers that hold fewer than 8. A worker that gets no block
goes on with the leases it has, looks again after 1 s, and counts it (`agentrun_egress_udp_port_shortages_total`); a session that
no lease has room for is refused with `udp_ports`.

### Pings

A guest's echo requests come to its worker, and no ICMP of a guest is forwarded. The hub lets a guest send 10 a second
past a burst of 20 ([enforcement.md](enforcement.md#the-hubs-packet-path)). The worker holds one raw socket a family on the
guest's TAP, which takes echo requests alone, with the address the guest named: no other guest's packet wakes it.

- Each pair of address and identifier is a **session**, of which a guest has 8 a family at once; it takes a flow place, ends
  10 s after its last message, and is judged by its address as ICMP (`icmp`, `icmpv6`), with the deny set and the node's own
  addresses before the policy, as a datagram is.

- The session asks over a **ping socket** of the host with the admission's mark and the guest's hop limit. The kernel gives
  that socket an identifier no other has and hands it the answers to its own requests alone. So the pings of two guests of one
  snapshot, which agree in address and identifier, never meet, neither in the hub (their zones) nor on the host.

- An answer goes to the guest as from the address it named, with the guest's identifier. So does an ICMP error a request met,
  quoting the request as the guest sent it: a route trace works, but each hop shows the destination's address.

- A ping socket needs the worker's group in the host's `net.ipv4.ping_group_range`
  ([topology.md](topology.md#host-requirements)). Without it the worker says so once and answers no ping.

### DNS over UDP

**A DNS query over UDP is no session.** It takes no flow place and no leased port. At most 64 queries of a sandbox wait for an
answer at once; one more is dropped, and the guest's resolver asks again. So a dead DNS server holds up no other flow.
Answers leave by a reply socket in the hub for each server address that the guest names, of which the listener keeps 8.

## The policies of a worker

A connection brings a policy as its documents, then the binding that composes them, then the message that names the
binding: an `Admit`, or the `PREPARE` of a live update. **A worker holds a policy for as long as an admission runs under it**,
so a thousand updates of a sandbox leave one policy behind, and two policies that share a document share its memory.

- The last 32 documents and the last 32 bindings that came are held too, since what uses them comes next. The control process
remembers which documents it sent on a connection and does not send those again. Before there are more than 32 it sends
`ForgetPolicyContent` and starts anew, so both sides always agree on what the worker has. The small binding goes before every
message that needs it.

- The documents of all the policies a worker holds take at most 64 MiB, counted as they lie in memory: a document of 1 MiB takes
several. Past it another binding is refused, and with it the admission or the update that names it; those that run keep theirs. After
any refusal the control process sends every document again with the next try.

## A live update in the worker

An update is a `PREPARE`, which decides, and a `PUBLISH`, which acts
([enforcement.md](enforcement.md#live-policy-updates)). Between them stands the kernel's commit, after which the gates pass
the new mark alone.

1. **`PREPARE` gives marks and cuts nothing.** The worker judges each open flow under the new policy by what the flow proved:
its destination, and the name that its request, its ClientHello or its DNS answer gave. A flow that passes gets the new mark on both
its sockets, and so does one that has proved nothing yet; the listeners get it too. A flow that the new policy denies keeps the old
mark. An inspected HTTP connection between two requests has no name to judge, so it goes on; if its idle upstream connection
may not be kept, that one connection keeps the old mark. One socket that does not take its mark fails the preparation.

2. **A flow that comes meanwhile waits** for the end of the update before it gets its verdict, `connect_timeout_ms` at most, and
is judged once by the policy that stands then. What was judged before, and connects only now, gets the mark of its own verdict.

3. **`PUBLISH` cuts the flows that the new policy denies**, closes the idle upstream connections left behind, whose guest's
next request makes another, and judges by the new policy from then on. An update that is given up puts every mark back, and
no guest has noticed it. A flow that does not take its old mark back is cut.

A replacement is a later admission of the same execution; a worker refuses any other. The `PREPARE` of another operation takes
the place of one still open: the control process gave that one up and could not say so. The live mounts and the export server
that a guest reaches can change while its admission runs, with no listener bound again.

## DNS judged by answers

1. The hub translates port 53 to the listeners of the slot's generation, whatever address the guest asked.

2. The listener authorizes the query name before it asks upstream.

3. It forwards the query over a marked socket, over the transport the guest used, to the network's DNS
servers, or to `network.native.dns_resolver` where the network names none.

4. A UDP answer may be as large as the query's EDNS record offers, or 512 bytes without one; larger is
refused.

5. The response must keep the transaction ID, opcode, question name, type and class. A datagram that does not is passed over
and the answer waited for. Bytes after the last record, two aliases of one name, and an alias beside an address of one name are
refused: another reader may take the message another way.

6. No rule denies an alias that the answer goes through, and every address of the Internet class in any section passes the deny
set and every policy layer for the query name.

7. On an inspecting binding, an answer holding an ECH configuration, or a service record that cannot be read, reaches the guest
as its header and question alone.

8. A refusal at any step answers the guest `REFUSED`.

**A network's DNS servers.** A create names one to three servers, each an IP literal and a port (53 by
default). The guest is not changed: its resolver configuration keeps the node's address and the proxy chooses
the upstream. The API refuses a host name, a duplicate, a fourth server, and an unspecified, loopback,
link-local, multicast or broadcast address; placement requires egress of each server's family. An IPv4 address
written as a mapped IPv6 one (`::ffff:192.0.2.53`) is that IPv4 server, also in the search for duplicates. A node refuses
a server inside the deny set (by its address or by the IPv4 address a NAT64 prefix embeds) and a node address,
as `unsupported_combination`. **Every query asks the permitted servers in order**: an I/O error, the end of an
attempt, `SERVFAIL`, `NOTIMP` or `REFUSED` moves it to the next; each attempt has the shorter of 700 ms and its
share of `network.native.dns_timeout_ms` (5,000), and the last server has the rest (its answer, of any code, is the
query's); a network with no servers forwards once with no attempt bound. **700 ms keeps the next server's answer inside
the guest's own resolver timeout**, also after two servers that do not answer (1.4 s): the agent writes
`options attempts:2 timeout:2` into the guest's `resolv.conf`. glibc waits 2 s for each of two tries; musl takes
`timeout` for the whole lookup and sends again after `timeout / attempts`, so it waits 2 s in all. `timeout:1` left
a musl guest 300 ms after one silent server, which a loaded host exceeded, and none after two. A first server that
does not answer delays each query by one attempt. Where the last server gives no answer, the guest hears the last answer
of another one. **The worker looks at each server again before a query**: one that has come to be an address of the node, or
is in the deny set, is left out with a record. Where none is left the query is refused; it never goes to the
node's own resolver, which is not to hear the network's names. The servers are bounded by the deny set only, not by the tenant's
ceiling, and nothing probes them.

**The resolver cache.** Guest DNS forwarding does not fill it. HTTP requests and new TLS connections validate
their claimed names through a cache shared within the owning worker, keyed by normalized name, query type and
the network's server list. Only associated Answer records establish destination membership; the parser follows
bounded CNAME chains and refuses cycles. Where an answer ends at an alias without an address, the resolver asks for that alias,
16 aliases and `dns_timeout_ms` for all of it. A truncated UDP answer is retried over TCP. The transaction ID is random. Positive entries expire at
the minimum TTL of the chain, capped at one hour; zero-TTL answers and failures are not cached; expired entries
never serve. At most 4,096 entries and 4 MiB across 16 shards; same-key lookups share a bounded flight (16 per
shard, past which a lookup fetches alone and is never refused). A failure is the answer of all who wait for a flight; where the
flow that flew was cut, one of those who wait flies again. No synchronous lock crosses DNS I/O. DNS expiry
governs new requests, not an established connection's life.

## Egress audit

A policy's `audit` is `none` (default), `metadata` or `full`.

| Event | Protocol | Fields beside the sandbox, tenant, run, admission, policy and time |
|---|---|---|
| `decision` | `tcp`, `tls` | `decision`, `reason` of a refusal, `ip`, `port`, `name`, the SNI, `ech` where offered |
| `decision` | `http` | The same, `method`, `path` without the query; at `full` the request's header names |
| `decision` | `udp`, `icmp` | `decision`, `reason` of a refusal, `ip`, and `port` for `udp`: one a session |
| `decision` | `dns` | `decision`, `reason` of a refusal, `name` (also of a refused query), `answers`: the addresses; a refused DNS server's `ip` and `port` |
| `decision` | Any | `limited` with `reason` `sandbox_flows` or `worker_flows` where the flow got no place, `sandbox_udp_tuples`, `worker_udp_tuples` or `udp_ports` where a UDP session got no source port, `sandbox_dns_queries` where a query was dropped, `sandbox_echoes` where a ping found 8 sessions; as often as the denial log admits, since a guest repeats such a flow as fast as it sends |
| `end` | `tcp`, `tls` | `bytes_up`, `bytes_down`, `duration` (ms), and `reason` where the flow did not end as its two ends wanted: `unreachable`, `reset`, `stalled` or `cut` |
| `end` | `udp`, `icmp` | `bytes_up`, `bytes_down` (payload), `duration` (ms), and `reason` where the session did not end by its idle time: `unreachable` or `cut` |
| `end` | `http` | `method`, `path`, `status` or `reason` (`upstream_unreachable`, `upstream_failed`, `http_target`, `reset`, `cut`), `duration` (ms) to the response head |

A `flow` number joins one flow's records; **no record holds a payload**. Every flow, session and request that was
allowed has exactly one `end`, however it ends. A flow that its address let connect and that ended before it
showed what it speaks is recorded as an allowed `tcp` flow: something of it left the host. A DNS query has its
decision alone.

A flow queues its record in a bounded queue (`network.audit.queue_records`, 8,192) and goes on; the records of an
admission share its subject, and the text is made by the writer: one thread per worker, which appends JSON lines to
`<network.audit.file>.<worker id>` (mode 0600), up to 1,024 records a write, renaming the file to `.1` past
`network.audit.rotate_mib` (64). A record that finds the queue full is dropped, one that the file does not take is
lost, and each is counted (`agentrun_egress_audit_records_total{outcome}`: `written`, `queue_full`,
`write_failed`); the log names a file that takes nothing once a minute. Audit requires an inspected binding. A flow
that is not audited reads one field and builds no record.

A node with no audit file refuses a sandbox whose policy audits, a live update to such a policy, and a node file
whose default policy audits (`unsupported_combination`); a worker without one refuses such an admission. A sandbox
that runs keeps its network where the file's setting is taken away.

**Retention.** A worker ends with its group and leaves its two files. The control process looks at them at its
start and once an hour: of the files whose group is gone it removes those last written more than
`network.audit.keep_days` (7) ago, then the oldest until those of all groups together take at most
`network.audit.keep_mib` (4,096). It touches no file of a group that is there, so what these take is bounded by the
groups times two times `rotate_mib`, and no name that is not `<network.audit.file>.<worker id>` with or without
`.1`. Whoever needs the records longer collects them before.

Exec, file and port operations through owner ingress are not recorded, and nothing makes the file tamper-evident.

## Forwards

An admission may carry **forwards**: for each live mount of the sandbox, the gateway port the guest reaches its
server at (from 2049, one per mount in name order, at most 16) and the server's loopback address; and the
export server's address for its toolkits ([node/toolkits-and-exports.md](../toolkits-and-exports.md#export-server)).
A TCP flow to a forward's port is relayed to the server on a socket that carries the admission's mark, as every socket of an admission does, so the
host's output gate ends the forward when the admission closes; it skips the egress policy and the deny
set (the node chose the server) and counts against the flow budgets. The socket's source is `127.77.0.2`, the one address from which
the kernel lets a worker reach the node's loopback ([enforcement.md](enforcement.md#the-policy-table)). A reopened admission keeps its forwards; a
resume admits the forwards of its new servers.

## Usage

**The control process reads a guest TAP's counters, and the owning worker counts with them.**

1. At its first read the control process takes a read-only view of sysfs on a thread inside the hub
(`fsopen("sysfs")`, `fsconfig_create`, `fsmount` with read-only, `nosuid`, `nodev` and `noexec`): a mount
held by one descriptor and attached in no mount namespace. It replaces the view when the hub's identity
changes, and refuses a descriptor that is not the admission's namespace.

2. From then on any of its threads reads the TAP's four statistics files (`rx_bytes`, `rx_packets`,
`tx_bytes`, `tx_packets` under `class/net/<tap>/statistics/`) through that descriptor. The TAP name must
be one path component. A read enters no namespace and takes no lock another process holds; the four
reads are not atomic together.

3. It reads the TAP as it writes each `Admit`, off the create's path. A worker that does not serve that
admission yet keeps those counters as its baseline, with the time it took them. A worker that serves it
keeps the baseline it has, because a slot's TAP outlives the sandboxes the stock hands it to. A policy
transfer keeps the baseline too.

4. With each usage ask the control process reads the TAP again and sends those counters. The worker
answers at once, ahead of queued admissions, with the difference from the baseline; a counter below its
baseline counts zero. The TAP's received bytes are what the guest sent.

5. An admission or an ask whose counters could not be read has no traffic. At most 64 asks wait at a
time; an ask whose connection ends is answered with nothing.

A worker reads no link: the hub's table of every link costs the kernel every TAP of the node for one line,
and a request for one link over rtnetlink takes the host's `rtnl` lock, which every slot build and destroy
holds. Usage counts from the moment the control process writes the `Admit`, after the gates opened, so
frames a guest sent before that moment are in the baseline and are not counted. Evidence (sandbox-lab):
historical measurement M-279: in a burst of 1,000 creates the workers' CPU fell from 27.25 to 3.15 CPU
seconds when the reads moved; a read of the hub's whole link table cost 15 to 24 ms of CPU each.

## Recovery

Group records live under `<system_dir>/egress-workers/groups`, with retained executables and settings beside them;
a group record is written when its process is prepared, before it can receive an execution, and names the host's
boot; **no assignment makes a durable write** of its own: the group stands in the admission's record. At control start:

1. A record of an earlier boot is removed: no process outlives a boot.
2. Every other group's worker is asked for its inventory, 16 at a time, 2 s each. The control process checks that what
listens at the socket is of the account the group's directory belongs to and is the process it says it is, and that it
names the group and its version. A group that answers is ready.
3. Of one that does not answer, the service manager is asked. A unit with no process (`inactive` or `failed`) is started
again under its name and version before the node is ready; one that does not start is dropped. **A unit that may live is
left alone**: its group is not ready.
4. Each execution that an inventory names has its place back in that group, before the control process publishes the full
state that retires unlisted admissions. An admission that no inventory names is placed in the group its record names, whether that
worker is heard or not, so no second worker binds the addresses a silent one may hold; it goes to another group
only where the recorded one is gone. A group whose worker gave no inventory is not dialled before recovery has restated
every admission: a state that names less than the worker serves would end the rest. Its silence counts from then.
5. A retirement of an admission that no inventory names is asked of every group whose worker was not heard yet, and is
confirmed once each of them answered it or is gone. What an inventory names and recovery did not restate is retired like any
other admission, its place held until the answer.

A worker holds a lock beside its socket (`management.lock`) as long as it serves: a second process of a group ends as it
starts, and takes the socket from no one. A lost management connection
leaves authorized traffic running. systemd restarts a crashed
worker under the same group and retained executable; the management feed replays its admissions, each with
the TAP's counters read again, which the restarted worker takes as a new baseline with a later start time, so
usage counted before the crash is not reported again; connections lost in a crash are not restored. A
restart of the control process keeps each worker's baselines: an admission sent again counts on. It
keeps each execution in the group whose worker serves it, whatever version is active, and the flows and
listeners the worker has: an admission stated again as it is served binds nothing, the first state a
worker is sent names what its inventory held, and what a worker serves beyond the admissions recovery
restated is retired once inventory ends. A live policy update that the restart interrupted goes on or is given up by what the
kernel committed ([enforcement.md](enforcement.md#live-policy-updates)). The worker's watchdog is fed by its runtime, whatever its control
connection does: a runtime that turns no more is restarted, and a control process that reads nothing ends no flow.

## Resource limits

| Limit | Default |
|---|---|
| Executions per group (`workers.max_executions`) | 50 |
| Worker processes (`workers.max_processes`) | 256 |
| Flows per worker (`workers.max_flows`) | 12,800, of which each of the 50 executions has a part of 128 for itself |
| Worker memory (`workers.memory_max_mib`, systemd `MemoryMax`) | 2,560 MiB: every flow at its worst (184 KiB) and 230 MiB for the rest, of which 64 MiB are policies. The owner's decision of 2026-12-27, which replaces 256 MiB (at 8,192 flows it did not hold). It reserves nothing: with the budget below, 50 guests of bulk transfer took 76 MiB at the peak (M-63) |
| Flows per sandbox (`workers.max_flows_per_sandbox`) | 1,024, or what its create named |
| UDP payload buffers | One of the process, into which every datagram is received; a datagram that waits is held at its own length, at most 2 a session |
| Receive queue of a UDP session | 96 KiB (a 48 KiB option the kernel doubles) |
| UDP source ports per worker and family | 8,192, with at most 64 sessions on each |
| UDP source ports per host and family, all workers together | Three quarters of the kernel's range: 21,152 of 28,232 by default |
| UDP tuples per worker, open and cooling | 32,768, of which each of the 50 executions has a part of 327 for itself |
| UDP tuples per sandbox, open and cooling | 8,192 |
| DNS queries over UDP of a sandbox that wait | 64, each of at most 4,096 bytes |
| UDP session idle timeout | 60 s |
| Connect timeout (`connect_timeout_ms`) | 10,000 ms |
| Socket buffer budget per proxied TCP connection | 256 KiB: four socket queues of 32 KiB (a 16 KiB option the kernel doubles) and two pipes of at most 64 KiB, each made at the first long read of its direction; a flow holds 4 descriptors (2 sockets, each once more for a live update) and 4 more for its two pipes. The listener asks for the option before it listens, so the guest's side of a flow has it too; a socket the kernel gives more is refused |
| HTTP buffer of an inspected connection | 32 KiB on each side, which bounds a request's head (`431` past it). Such a connection takes two of the flow places, which pay for its worst case: about 366 KiB, with an upload and a download that nobody reads |
| Head of an HTTP request | 60 s from the start of the connection or the end of the last answer, so an idle guest connection ends then too |
| Policy documents of a worker | 64 MiB in memory; the last 32 documents and the last 32 bindings that came are held for a message still to come |
| Wait of a new flow for the end of a live update | `connect_timeout_ms` |
| DNS over TCP | A message of 12 to 4,096 bytes, all of it within 5 s of its length; a connection without a query ends after 10 s, and holds no buffer while it waits |

A worker uses a current-thread runtime, at most six blocking threads (two, plus four for the reads of an export
image that its own thread does not answer from the page cache) and at most four that make its sockets in the hub, which end 10 s after the last one; logging and audit have a thread and a
bounded queue each; it reserves no core. Its unit restarts always after 200 ms,
with a 20 s watchdog, 20 s to start, 10 s to stop, `LimitNOFILE` 1,048,576 and `TasksMax` 32, more than twice the 13 threads it can have. **The buffer budget's
measured cost** (M-63): bulk throughput with 50 guests about four times below kernel autotuning, and one flow at a
100 ms round trip about 0.15 MiB/s, because explicit socket buffer options disable TCP autotuning; it is the price of
bounding a flow's memory, and a reversal candidate where long paths matter.

**The places of UDP tuples** are shared as the flow places below, and a tuple keeps its place until it has cooled: a sandbox that
opens and closes sessions as fast as it can uses up its own number and nobody else's. To one remote address and port there is
a tuple for each port at most, so a sandbox past its part gets only the lower half of the ports to it (4,096); the upper half
is for the sandboxes inside their part. When a sandbox leaves, its cooling tuples count among the common ones as soon as those
have room, and its part is free for the next sandbox.

**The flow places.** Half of a worker's flows are split into equal parts, one for each execution it may serve; the other half
goes to whoever asks first, up to the sandbox's own limit. A flow takes a place of its sandbox's part while one is free, so
nothing one sandbox does refuses another its part, and the part of a sandbox that is not there stays free for one that
comes. The sandbox's limit is the worker's own, or the one its create named (`limits.flows.open`), which its admission carries
as `open_flows`. The channel's version does not move for that field: both ends ship in one node release. A place comes back when the flow has ended for the kernel too. A sandbox admitted while the flows of a retired one still end shares the
common half until they did: the total holds at every moment. The refusal says which bound it was: `sandbox_flows` or
`worker_flows`. A place stands for 184 KiB, what a relayed connection takes at most when both ends write little by little and
neither reads (161 KiB, measured on sandbox-lab: the kernel charges a socket for whole buffers). The node refuses
`max_flows` below twice `max_executions` (a part would be empty) and a `memory_max_mib` below
`max_flows` × 184 KiB + 230 MiB.

`workers.max_executions` (50) is a candidate size: loads of 1, 10 and 50 guests ran, and
the 51st went to another worker. **Spare groups are measured**: with 2 spare groups, 900 of 1,000 restores of a burst
failed (M-64), so the default prepares one group for every 50 restores the node admits at once (21 at the defaults);
an idle spare is a process of about 10 to 20 MiB, 3 threads and 16 descriptors. The other figures are design goals,
not measured. Each worker serves metrics on a private Unix socket beside its management socket, of the same name with
the extension `metrics` (`management.metrics`).

**What a worker serves now** it tells there too, as `GET /admissions`: `{"worker": {"id", "version", "max_executions"}, "pid",
"admissions": [{"sandbox", "epoch", "generation"}]}`. The management socket takes one connection at a time, the control
process's, so nothing else may ask there. The worker's account and root alone open the socket:

```sh
curl --unix-socket RUN_DIR/net/e/GROUP/management.metrics http://localhost/admissions
```

## The worker executable and its unit

1. **Source executable.**

   - `network.native.workers.binary` if set.

   - Otherwise the control process's **`argv[0]` as given, which must be absolute**, or the node refuses to start: "network.native.workers.binary is required when agentrund is not launched by absolute path".

   - It is deliberately neither `/proc/self/exe` nor a canonicalized symlink, so that replacing the installed file is seen as a new candidate.

   - `network.native.net_uid` must resolve to a host account: systemd starts a unit only under an account it can resolve.

2. **Retention.**

   - Hash the source in 1 MiB reads, and copy it into a temporary file only where its digest is not there yet.

   - The fingerprint `(ino, len, mtime, mtime_nsec)` must be equal before and after, or the copy fails with "worker executable changed while being retained".

   - Name it `<system_dir>/egress-workers/objects/<sha256>/agentrund`, mode 0555. One of another length there is what a host that went down left, and is replaced.

   - Modes: `objects/` and `versions/` 0755; `groups/` 0700.

3. **Version.**

   - Version = SHA-256 over `agentrun-egress-worker-version`, the length of the executable's SHA-256 in hex and that hex, then for `settings.json` and each list its name's length, its own length, its name and its bytes; every length is a big-endian u64.

   - Stored in `versions/<version>/`, each file with mode 0444: `settings.json`, the deny file as `deny.0` and the internal allow file as `internal-allow`. The settings name the copies by these names, relative to their own directory, so the digest does not depend on it.

   - Lists that do not parse are refused before they become a version.

   - Group record `groups/<uuid>.json` = `{schema: 1, id, version (64 hex), binary (64 hex), unit, boot_id}`, validated at recovery.

4. **Command.** `systemd-run --quiet --collect --unit=agentrun-egress-<16 hex of the SHA-256 of system_dir>-<uuid-simple>.service --service-type=notify --property=… -- <system_dir>/egress-workers/objects/<binary>/agentrund egress --settings <…/versions/<v>/settings.json> --id <group uuid> --socket <socket>`.

   - The worker directory is `<run_dir>/net/e/<uuid-simple>`, owned by `net_uid`, mode 0700.

   - The worker serves its metrics on a private Unix socket, mode 0600.

   - `systemd-run` answers once the worker said `READY=1`, which it says with its management socket bound; the supervisor
     waits for that, 25 s at most.

5. **Properties:**

   - `User=<net_uid>`, `Restart=always`, `WatchdogSec=20s`, `RestartSec=200ms`, `TimeoutStartSec=20s`, `TimeoutStopSec=10s`, `StartLimitIntervalSec=0`, `LimitNOFILE=1048576`, `TasksMax=32`, `MemoryMax=<memory_max_mib of the version's settings>M`;

   - `CapabilityBoundingSet` and `AmbientCapabilities`: `CAP_NET_RAW CAP_SYS_ADMIN CAP_NET_BIND_SERVICE`;

   - `NoNewPrivileges`, `ProtectSystem=strict`, `ProtectHome`, `PrivateTmp`, `PrivateDevices`, `ProtectControlGroups`, `ProtectKernelTunables`, `ProtectKernelModules`, `RestrictNamespaces=net`, `RestrictAddressFamilies=AF_UNIX AF_INET AF_INET6`, `RestrictSUIDSGID`, `LockPersonality`;

   - `TemporaryFileSystem=<system_dir>:ro <each data_dir>:ro`, `BindReadOnlyPaths=<egress-workers cache>`, `ReadWritePaths=<worker dir>`;

   - `InaccessiblePaths=-<ticket seed> -<admin token> -<control token> -<node token>`;

   - `BindReadOnlyPaths` for the policy directory where it lies outside the visible tree; no installed list is bound, since the version holds its own;

   - `ReadWritePaths` for the audit file's directory; every path in double quotes.

## Further bounds

| Bound or behaviour | Value |
|---|---|
| When the inspect deadline starts | An address-authorized flow may stay idle with no deadline; its deadline starts at the first client byte. Any other flow's starts at accept |
| ClientHello read | 2,048-byte reads until 18,437 bytes, all within `inspect_timeout` |
| Pre-recognition connect | Started at once for an address-authorized flow, which goes on with it after recognition ("dropping it could send a second SYN"). It ends with its flow and within `connect_timeout`: a guest that is gone, or a client refused, leaves no connect behind |
| Accept failure | Logged; the loop sleeps 50 ms and goes on |
| Denial log | Per admission, a token bucket of 20 with 10 a second refill; a held-back denial is counted, and the next written line carries the count. Every denial is still counted in the metrics |
| HTTP/1 server and client | hyper's http1 settings but for the buffer of 32 KiB and the 60 s for a head. No limit on the time to an answer: a request waits as long as its guest and its server do |
| Opaque and TLS relay | No idle timeout |
| Relay | A read of less than 4 KiB is written on at once, with no buffer that the flow keeps. After a longer one the direction splices socket → its own pipe → socket, `SPLICE_F_NONBLOCK`, at most 64 KiB a call; the pipe is the kernel's default, `O_NONBLOCK` and close-on-exec, and is empty before the next read. Past the kernel's soft limit of pipe pages for the workers' account (`fs.pipe-user-pages-soft`, 64 MiB) a new pipe has two pages, and a worker that gets none copies. A byte of urgent data is stepped over. EOF shuts down the other side's write half. **The task yields after every 256 KiB moved** |
| UDP with a full mailbox | The datagram is dropped and counted with the decision `capacity`; so is one of more than 16 KiB while another waits |
| UDP sessions | A sweep every 1 s drops closed sessions. A session takes a flow place for its life |
| UDP reply path | An unconnected transparent socket in the hub, bound to the guest's original destination with `SO_REUSEADDR` and the admission mark. An ICMP error is re-sent from a raw `IP_TRANSPARENT` ICMP or ICMPv6 socket bound to the destination address |
| A policy preparation that timed out | Retryable after 1 s |
| Export RPC auth | Credential and verifier at most 400 bytes; machine name at most 255; at most 16 groups. A name at most 255; a call name at most 1,024; a MOUNT path at most 1,024; a symlink at most 4,096; a handle at most 64 bytes on the wire |
