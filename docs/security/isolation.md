# Isolation

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The layers that confine a guest, the boundary inside a guest, what keeps a guest from its own node, credentials kept out of the guest, the confinement of every node process, safe path resolution, transport between processes, and what the control plane never carries |
| Owner area | security |
| Depends on | [vmm/jail.md](../vmm/jail.md), [node/network/enforcement.md](../node/network/enforcement.md), [guest/linux-agent.md](../guest/linux-agent.md#identity-and-confinement), [security/keys-and-credentials.md](keys-and-credentials.md) |

## The boundary

**The VM is the boundary to the host and to every other sandbox.** Each layer below holds without the layers after it. A guest built with the sentry adds a layer in
front of the guest kernel; until the sentry and its patch have had a security review, the VM stays the boundary this design relies on.

| Layer | What it does |
|---|---|
| Hardware virtualization | The guest runs under KVM (or PVM) in a VMM process |
| Account | A VMM runs under an account of its own, numbered from its process ID, with no capability (its spawn reads the sets back and fails where one is not empty) and `no_new_privs`: code that escapes the guest into it can make, enter or change no namespace, mount, link or nf_tables table |
| Landlock | Required on every node (ABI 4 or later; [D-18](../decisions/register.md#deviations-from-sandbox-lab)). Each VMM holds a ruleset of its own from before its `exec`: it executes its binary, reads the guest kernel and the immutable inputs every VMM reads, works in its run directory, and reaches no other VM's files |
| Descriptors and environment | Standard descriptors on `/dev/null` and only what the node gives it (its slot's TAP queue, its vCPU cgroup); an empty environment |
| Namespace | The node's one empty network namespace, never the host's and never the hub; a copy of its slot's TAP queue is its one way out; its seccomp filter allows only the TUN commands a VMM needs on that descriptor |
| Gates | The guest's frames pass only while its generation is in the hub's `guest_open`; a socket's reply only while its mark is in `open` |
| Anti-spoof | In the hub, a frame from a TAP carries the guest MAC and address |
| Policy table | Nothing is forwarded from the hub or to it, nothing of it reaches the node, and no egress worker sends to a denied address, whatever process runs and whatever a policy says |
| Host gate | A packet with an admission mark leaves the host only while the mark is open; the network account sends nothing upstream without a mark |
| Userspace policy | Intercepted DNS, HTTP, TLS and TCP are judged before any upstream byte |
| cgroups | Each VMM in a leaf held to its memory and CPU |

A VMM writes no directory the node trusts: its run directory is root's, and what the VMM makes in the one directory it owns the node moves out before the guest runs. The
node uses no jailer, chroot, or mount or PID namespace for a VMM ([vmm/jail.md](../vmm/jail.md)). The only path from a client into a guest is owner ingress, over the VMM's
vsock socket and, for a desktop guest, its framebuffer and pointer sockets.

## Inside the guest

| A process that runs | Holds | Reaches |
|---|---|---|
| As root, unconfined (the agent; an exec naming no user) | Every capability of the guest | Everything in the guest |
| As a user, unconfined | What its IDs and groups give it | What their modes give it |
| Hardened | No capability, `no_new_privs`, the agent's filter | Its IDs' reach, without vsock, non-routing netlink, `io_uring`, mounts or terminal injection |
| Sandboxed | bubblewrap's namespaces as its user, no capability, the filter | The image read-only, its workspace, loopback only with a private network |
| In the sentry | What its identity gives it inside the sentry | The guest kernel only through the sentry ([sentry/README.md](../sentry/README.md)) |

The agent serves only peer CID 2; the node opens no listener for guest-initiated vsock. The guest kernel's features no sandbox needs (CPU mitigations, SELinux, debugfs) are off
unless the node keeps them: the mitigations guard one tenant's processes from each other inside one guest; the host kernel's and KVM's own guard one VM from another, except
across the two hardware threads of a core. **In a sentry guest the template decides** (`sentry_options`): there the mitigations also guard the sentry and the guest kernel from
tenant code, and with them off the switcher's return stack buffer fill does nothing and no IBRS guards the sentry, so the sentry is no boundary against a speculative attack.

## What keeps a guest from its own node

**A guest cannot reach an address of its own node, whatever its policy allows.** Three rules hold it, none depending on the operator's deny file:

1. TCP, UDP and pings are proxied from the host namespace, and before it dials the proxy asks the kernel whether the node holds the destination and refuses if it does.
Behind the proxy's verdict the kernel drops what it sends to the ranges of rule 3.

2. The hub forwards nothing. A packet that left it for a node address all the same would take the input hook, where the policy table's `from_hub` chain drops it
(but established or related state and IPv6 neighbour discovery).

3. The deny set always holds the unspecified, loopback and link-local ranges (the metadata address among them), and the private ranges unless the operator opens a part by name
([node/network/enforcement.md](../node/network/enforcement.md#the-deny-set)).

## How long a sandbox keeps a network ceiling

An operator tightens a tenant's `network_ceiling` with a higher `auth_epoch`
([contracts/api/admin.md](../contracts/api/admin.md#tenants)). Every later start takes the new ceiling: a create, a resume, a
restore, a migration and each child of a fork. A node refuses a start that names an older epoch than the one it knows.

A sandbox that runs already keeps the ceiling it started under until it is paused and resumed, or until a live policy update.
Without either it keeps the old one to its TTL, or for as long as its caller extends it. Two actions close the gap at once:
revoke the old ceiling's policy version, which closes every running binding of it
([node/network/enforcement.md](../node/network/enforcement.md#a-policy-that-is-revoked-under-a-sandbox)), or end the tenant's running sandboxes.

## Credentials kept out of the guest

| Credential | How |
|---|---|
| A caller's `Authorization`, cookies, ticket | Owner ingress strips them; the public ingress drops every cookie and replaces the capability header |
| The SDK daemon's credential | Owner ingress adds it to requests for the daemon's port and strips it from answers |
| Node tokens, the ticket seed | Never sent to a VMM or a guest; the network unit cannot read them at their paths and sees only the VM directories of the system directory, and no data directory |
| A toolkit source key | Taken out of the request first, sent to the building node only, held in a type that prints no secret, recorded nowhere |
| A live mount credential | Passed to the mount server over a socket only the node's account reaches; no command line, environment, copy, log or guest holds it |

## Node processes

| Process | Account | Privilege |
|---|---|---|
| Control | root | Builds slots and the policy table; spawns VMMs; `NoNewPrivileges` and a `CapabilityBoundingSet` of what it uses (every VMM inherits that bound); no Landlock (it mounts slot namespaces and reaches VMMs an earlier process started) |
| Remote | root | `NoNewPrivileges`, a bounding set; `CAP_SYS_PTRACE` only until it has taken the `userfaultfd`s of the guests that the process before it paged ([takeover](../node/memory/layers.md#takeover)), before its ruleset and its first thread; [a Landlock ruleset of its own](#the-rulesets-of-the-node-processes) |
| Network | `agentrun-net` | `CAP_NET_BIND_SERVICE`, `CAP_DAC_OVERRIDE`; `NoNewPrivileges`; `@system-service` system-call filter, with the three Landlock calls named beside it ([operations/units-and-manifests.md](../operations/units-and-manifests.md#node-units)); no namespace creation; [a Landlock ruleset of its own](#the-rulesets-of-the-node-processes) |
| Egress workers | `agentrun-net`, transient units | `CAP_NET_RAW`, `CAP_SYS_ADMIN`, `CAP_NET_BIND_SERVICE`; `NoNewPrivileges`; network namespaces only; [a Landlock ruleset each](#the-rulesets-of-the-node-processes) |
| Public ingress | `agentrun-ingress` | No capability; `NoNewPrivileges`; read-only configuration |

Each drill starts the control and remote processes under exactly their unit's bounding set, so a capability a process uses and its unit drops fails a drill.

### The rulesets of the node processes

The network process, each egress worker and the remote process hold themselves to a Landlock ruleset while they have one thread, so every
thread they start later is held too. What no rule grants is denied, whatever the account and its capabilities would allow. All three scope signals and abstract Unix
sockets (ABI 6), but the sockets where the service manager's own is abstract.

| Process | Reads | Writes | Runs | TCP |
|---|---|---|---|---|
| Network | The directories of the node file, of the ticket keys, of the forwarding key and of its own TLS files; the run directory (a desktop's framebuffer); `/proc` and the system's memory and CPU facts | `<run_dir>/net` | Its own executable's directory, for a hot upgrade | Binds the data and metrics ports; dials nothing (it reaches a guest over that guest's Unix socket) |
| Egress worker | `/proc` and the system's facts; it read its settings and the address denials before | Its own directory and the audit file's | Nothing | Open: it dials what its guests dial |
| Remote | The directories of its keys, credentials and TLS files, and of the templates that the node file declares; the resolver's files; the host's trust store | The system, data and run directories, the sparse cache, the device marks, a filesystem origin; `/dev` and `/sys` | Nothing | Open |

A rule names the directory of a file that is read again, never the file: a rotation replaces the file, and a rule holds the one that was there. So a secret of
another process that lies beneath such a directory stays in reach, unless the unit hides it (`InaccessiblePaths=`). The shipped drop-in hides each secret the example node file names.

| `node.landlock` | Effect |
|---|---|
| `off` (default) | No ruleset; the log says so at every start |
| `auto` | A ruleset where the kernel has Landlock ABI 4 or later. The log names each secret of another process that stays in reach, and why a process runs without a ruleset |
| `on` | A process that no ruleset can hold refuses to start: an older kernel, a secret of another process in reach, or a remote process whose origin credentials come from a program (`kind = "process"`: the program would run under the ruleset) |

A ruleset is for the life of its process and passes to the programs that it starts. The candidate of a hot upgrade is held by its predecessor's ruleset and adds its own, so a node file that names
a new directory or port takes a restart of the network unit, not a hot upgrade. The kernel stacks 16 at most: a later candidate runs under those before it.

## Safe path resolution

Every path that a tenant, an artifact or an image names is resolved so that no link or `..` leaves its root:

| Where | Rule |
|---|---|
| A tree a build writes (OCI layers, toolkit sources) | `openat2` with `RESOLVE_IN_ROOT`; a `..`, an absolute path, a hard link to a path not written before, a parent that is no directory refuse the input |
| A file the sentry opens | `openat2` from a root descriptor with `RESOLVE_BENEATH`, `RESOLVE_NO_XDEV`, `RESOLVE_NO_MAGICLINKS`; a type check after the open refuses a device |
| A workspace commit | A walk by descriptor with `O_NOFOLLOW`; each file checked by `fstat` of what was opened |
| A mount endpoint | A directory opened with `O_NOFOLLOW |
| A secret file | A regular file, at most 16 KiB, no group or other permission, opened without following a symlink |

## Transport between processes

Every listener that carries a bearer token, a ticket or forwarded metadata names a transport:

| Transport | Serves | Refused at start where |
|---|---|---|
| `loopback-cleartext` (default) | Cleartext | The listen address is not loopback |
| `trusted-proxy` | Cleartext that something in front encrypts | Never |
| `permissive` | Mutual TLS or cleartext, told apart by the first byte | The process names no identity |
| `tls` | Mutual TLS only | The process names no identity |

| Listener | Peer certificate |
|---|---|
| Node control API, node fact and placement listener, the control store | Required |
| Node data plane (network process, its own identity), API servers | Checked where presented (tenants reach them) |
| An API server's `api.internal_listen` | Required |

**A platform token needs a certificate.** On an API server the token of a node, the public ingress, the warm controller, the migrator, an operator or the metrics scraper is
refused (`403 forbidden`) where the TLS connection showed no certificate of the cell, so a token that leaked opens nothing from the outside. A tenant needs none. This is the
default where the transport is `tls`; `api.platform_certificates = "optional"` serves such a call, and `agentrun_api_platform_calls_without_certificate_total{role}` counts it in both
cases: move a cell by watching that count stand still. With `trusted-proxy` the server sees no certificate, so `required` refuses the start. `api.internal_listen` gives the
internal routes a listener of their own: the public one answers `404` for them, and a network rule can then separate the two.

**A node cannot send the cell elsewhere.** A node states its addresses at its registration, and its control token and the environment of its creates
follow them. An API server therefore refuses (`403 forbidden`) an `http://` address where its own hops are TLS, and an address that is loopback, link-local, multicast,
broadcast or unspecified; `node_addresses.allowed_cidrs` replaces those ranges by the networks of the cell. Nodes on the host of a server that listens on a loopback address
may be there too. What is more than a scheme, a host and a port is refused (`400`), by the control store as well. The API server asks again at each dial, of the address the name resolved to,
so a name that changes its answer gains nothing. With `node_addresses.require_name` the certificate of a node must also carry the URI name `agentrun-node:<node_id>`: a
certificate that another node lost then opens nothing in its place. Turn it on once each node's certificate has the name.

The admin worker, the collector and the public ingress hear those addresses from the control plane and dial them with what is as good as a token: the node's control token, and
the tickets and requests of tenants. Each asks the same rule at each of its dials, by a `[node_addresses]` section of its own, the admin worker by its `--node-` flags. Its defaults follow how the process reaches the control
plane: over `https://` to every store or API server, `http://` nodes are refused; at a loopback address, nodes may be on the host too. The ingress has no `require_name`:
the table it routes by holds the nodes' tags and not their IDs.

**A token leaves its host over TLS only.** A process that dials the control store or an API server takes the transport from the URL's scheme: `https://` needs the process's
identity, and `http://` to an address that is not loopback is refused at the start and by `--check`. An operator whose network encrypts the path says so by `trusted-proxy`
(`store.transport` of an API server, `store_transport` of the collector, `--store-transport` and `--api-server-transport` of the admin worker).

Every connection is TLS 1.3; a peer's certificate must chain to the CA, and the bearer token, ticket or metadata still names its role. **No request waits for a handshake**:
clients keep HTTP/2 connections, ping them idle every 20 s, close them after 600 s unused (an API server its connections to nodes and stores after 3,600 s), and
resume sessions from tickets. A connection holds what its peer showed at its handshake, so it takes no new request once it is an hour old, give or take a tenth: a
certificate and an authority that were replaced end with it, but for a stream that stays open. One request an hour to a peer waits for a resumed handshake. When a node answers an API server's fact stream, the server opens its kept connection to the node's control API at once
(a `GET /livez`, 2 s at most, 32 at a time), so the first pause, kill or restore it sends waits for no handshake. Peer reads use raw Ed25519 keys instead of
certificates ([contracts/peer-transport.md](../contracts/peer-transport.md)).

**Listener and client bounds.** A TLS listener does the work of at most 256 handshakes at once, and a connection takes one of those
places only when its first message is whole: a peer that sends nothing keeps no other from its handshake. Up to 4,096 connections wait for that
message (or for the first byte at a `permissive` listener), each 5 s at most; the handshake then has 3 s. An address has at most 64
connections that are not handshaken, 1,024 at a node's data plane, whose peers each stand for many clients; one more is closed. At most 1,024
handshaken connections are queued, and an accept error backs off 50 ms. The certificate is chosen after the first message, so a renewed one is
used at once. The listener offers ALPN `h2` then `http/1.1` and issues stateless session tickets, keeping no session
state. A client bounds a dial as a whole, TCP connect and TLS handshake
together (10 s, with at most 1 s for the connect; the public ingress takes its own connect bound for both), keeps at most 32 idle connections to a peer, pings every 20 s with a 10 s timeout (idle connections too; an API server's placement connections every 10 s with a 5 s
timeout), and speaks TLS 1.3 only.

**No Nagle on a relay.** Every accepted connection of the owner ingress, the public ingress and every internal TLS listener,
every internal HTTP client connection, the egress worker's streams and the peer range transport set `TCP_NODELAY`; a failure
to set it is logged and the connection kept. A relay sends small frames back to back (an answer, then an exit frame), and
under Nagle the second waits for the first one's acknowledgement, which a Linux peer delays up to 40 ms: before, every exec
waited about 41 ms; `/bin/true` went from 20.06 ms to 0.52-0.62 ms at p50, with the agent's rewrite (M-341). A toolkit
export's reply leaves in one write for the same reason (M-352).

## What the control plane never carries

Control-plane processes carry no data-plane byte; the public ingress calls the control plane only on two read-only routes; a control credential is never accepted on a data-plane
route, and a ticket never on a control route.

## Limits

| Limit | Note |
|---|---|
| The two hardware threads of a core are shared between VMs | The host's SMT setting is the operator's |
| A hardened or sandboxed process has no Landlock ruleset in the guest; a workspace view is reachable to a guest user who knows its ID | Known |
| The nodes of a cluster trust each other for artifact reads | Known ([contracts/peer-transport.md](../contracts/peer-transport.md#provider-authorization)) |
| Sandboxes that one person opens by path URLs share a browser origin: a page of one reads what another answers, and uses its ticket | `browser_domain` gives each port of each sandbox an origin of its own ([control-plane/ingress.md](../control-plane/ingress.md#origins)) |
| No security review of the sentry or its kernel patch | The VM remains the boundary |
