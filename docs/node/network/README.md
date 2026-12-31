# Node networking

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | A node's native networking as a whole: what each process and the kernel hold, the pages of this area, the network probes and capability, restarts, invariants, failures and the network settings |
| Owner area | node |
| Depends on | [node/README.md](../README.md), [vmm/jail.md](../../vmm/jail.md), [contracts/node-channels.md](../../contracts/node-channels.md#the-network-channel) |

## Purpose

Every native guest gets a network link of its own, and the node enforces that guest's egress policy on
the host. **The kernel's gates are the authority for every flow**: the control process records which
run may use the network and opens or closes the gates; the network process serves owner ingress; egress
workers carry the guests' TCP, UDP and pings for bounded groups of executions, and judge each tenant's policy. No process on a flow's path can open what the control process closed.

| Page | Holds |
|---|---|
| [topology.md](topology.md) | The hub, slots and their generations, names, the slot stock, the TAP queue, the sweep, host requirements |
| [enforcement.md](enforcement.md) | The hub's packet path, the policy table, the deny set, policy representation, admissions and marks, epochs, live updates |
| [egress-workers.md](egress-workers.md) | Interception, DNS judged by answers, the resolver cache, egress audit, mount forwards, worker groups, versions, limits |
| [ingress.md](ingress.md) | Owner ingress: routes, sessions, wake, the SDK route, desktop routes, usage, the hot upgrade |

## Process split

| Owner | Holds |
|---|---|
| Control process (root) | Topology records, admission records, the mark ledger, the policy table, the gates, the slot stock, the route projection |
| Network process (`agentrun-net`) | The route table and owner ingress sessions, in memory |
| Egress workers (`agentrun-net`) | Served admissions, interception listeners and live TCP and UDP flows, in memory |
| Kernel | The hub, links, the policy and claim tables, gate sets, conntrack |

The network process runs as its own account, never root and never the control account, with
`CAP_NET_BIND_SERVICE` and `CAP_DAC_OVERRIDE` (its listener, the VMMs' vsock sockets, a desktop guest's
framebuffer). Egress workers hold `CAP_NET_RAW`, `CAP_SYS_ADMIN` and `CAP_NET_BIND_SERVICE` (ambient and bounding; `NoNewPrivileges`, network namespaces only) to mark sockets, enter the hub and bind the low ports of a transparent listener.
Their units hide the node's store, its secrets and every data directory that holds guests' disks or memory,
on whichever disk the operator places it: each such directory is covered by an empty read-only file system.
The control process reads each guest TAP's counters through a read-only view of the hub's sysfs that it
takes once; egress workers read no link. The network process's crate cannot name the engine or the
store: the workspace's dependency graph enforces it. **The network process and the egress workers hold
no durable state and read no store.**

## Network probes and capability

The control process of a node with native networking looks every 30 s, from the host namespace, which
address families the network is reached over: a family with an endpoint configured
(`network.probes.ipv4_endpoint`, `network.probes.ipv6_endpoint`) is reached while a connection to it opens
within 5 s, and one with none while the host has a route out over it, which sends nothing. The first look
ends before the node is a target; an answer holds for 90 s. The node's inventory states the families
among its capabilities, `egress_connect_v4` and `egress_connect_v6`, and is published again when they
change. A create that names DNS servers requires the family of each server, a mapped address counting as
IPv4, and so does every restore, migration and fork child of the sandbox: placement asks no other node,
and where no node of the domain has the family the create is refused with its name. A create that names no
server asks the node's own resolver and requires nothing.

The node reports `traffic_degraded` once the network process has not served for
30 s; placement ranks such a node last and never filters by it. The control process judges it by the
network channel's beats: the 30 s count from the last beat, or from the control process's first dial of
the channel where it has heard none, so a network process that never came up degrades the node too and a
restart or hot upgrade of either process, which a beat follows within seconds, does not. The next beat
ends it. Readiness and the state report's host section carry the same value, which is also set while a
mark epoch retires ([enforcement.md](enforcement.md)).

## Restart

| Event | Interrupts | Continues |
|---|---|---|
| Ingress hot upgrade (`SIGUSR2`) | Agent streams reconnect at the handoff; other sessions end after a bounded grace | The candidate inherits the listeners (the metrics listener with them: the predecessor answers no scrape after the handoff, and its counters end with it), receives control state, and becomes the unit's main process; egress workers keep their flows |
| Ingress restart | Owner ingress sessions | systemd keeps the data, management and metrics listeners; requests answer a retryable 503 until the control state is replayed; egress workers continue. A metrics listener that cannot be bound is logged and the process serves without one: a scrape never holds the data plane down |
| Ingress hang | Owner ingress until the watchdog restarts it: what feeds it takes every lock of the route table first. A link to the control process that stays open and says nothing for 30 s is ended and dialled again | Egress workers |
| Egress worker crash | The TCP and UDP flows of its execution group | systemd restarts the retained version; the control process replays admissions, each with the TAP's counters read again, and the worker counts its usage from them; other groups continue |
| Control process restart | Transparent resumes; unconfirmed slot reuse | Ingress keeps routes and workers keep admissions and their usage baselines; recovery adopts worker ownership before replay and recovers the TAP queues, after a kill as after a stop ([topology.md](topology.md#restart)) |
| Remote process restart | Nothing on the network path | Everything |
| Host reboot | All kernel state and every guest | The next start begins a fresh mark epoch |

## Invariants

1. The kernel's gates decide what an admission may send: a message lost, late or repeated on a channel
cannot open what the control process closed.

2. The control process records an admission's phase before it changes the kernel, so a crash leaves a
record recovery finishes, never an open gate nothing accounts for.

3. A retired admission never reopens, and a mark never repeats within an epoch.

4. A slot is reused only after its egress worker confirms the retirement, and the recycle moves it to a
new slot generation: every element, translation and conntrack entry of a tenancy is keyed by its
generation.

5. A generation's addresses, zone and port are given out again only after the sweep deleted what the
generation left in the kernel, and its addresses only 30 s later still (`REUSE_DELAY`).

6. A slot's TAP queue is lent to one VMM at a time, and the slot is reused only once every VMM it was lent
to has exited.

7. A generation with no `guest_open` element sends nothing at all, and one with no interception element
reaches no listener: isolation holds for a slot nothing has bound.

8. Nothing on a create, stop or checkpoint path waits for the network process or a worker.

9. A create and a release start no program: every kernel change is a netlink request the node sends
itself, and no build resolves a missing link name.

10. A request that meets a route on its way to running waits inside the network process for the next route,
for at most `network.ingress.handshake_timeout_ms`. No lifecycle path waits for the route to land.

## Failures

| Failure | Behavior |
|---|---|
| An egress worker refuses an admission | Logged and counted; no new gate opens |
| Retirement not confirmed, or the VMM not exited, within 5 s | The slot is destroyed and the stock builds another |
| A recycle step fails | The slot is destroyed; both its generations go to the sweep |
| The VMM binary refuses an inherited TAP | The node does not start |
| A sweep fails as a whole | Its generations wait for the next pass, 1 s later and at most 10 s; none is given out meanwhile |
| The kernel does not delete one object of a sweep | Its generation alone is set apart and swept again every 10 s; every other is given out again |
| The hub cannot be made, or its tables do not install | The node does not start |
| No ready slot and no build permit by a create's deadline | `unavailable` |
| Marks spent or the epoch retiring | A native create is `unavailable`, retry after 1 s |
| Transit pool exhausted | `capacity`, retry after 100 ms; where retired generations wait, the refusal wakes the sweep |
| A gate change fails | The admission stays `closing`; recovery or the next close finishes the cut. That of a failed live policy update is tried again by the node until it holds |
| The network of a create or a resume does not open | It fails, retryably; a resumed sandbox stays paused |
| The network of a run that goes on does not open (after a snapshot, a failed pause, a restart, a new mark epoch) | The run goes on, its network status `pending`, and the node opens it later ([enforcement.md](enforcement.md#open-and-close)) |
| A policy version of a running sandbox, or its tenant, is revoked | Its network closes and its status says why; the sandbox runs on ([enforcement.md](enforcement.md#a-policy-that-is-revoked-under-a-sandbox)) |
| A channel of another major | Nothing is served until both run one major |
| The kernel refuses a binding's element | The bind fails and leaves the slot denied |
| Topology incomplete at recovery | Recovery of that sandbox fails and is retried; its transit addresses stay held |
| The kernel refuses a joined transaction | The leader sends each part alone; only the refused part fails, the others apply |
| A guest TAP's counters cannot be read | The admission is served and its traffic is not counted; a usage ask is answered with none |
| A route on its way to running does not move within the bound | The request is refused for its state, retryably (503) |

## Settings

Each page lists its own; [operations/configuration.md](../../operations/configuration.md#network) holds
the whole table. The ones that shape every page:

| Key | Default | Meaning |
|---|---|---|
| `network.native.enabled` | `false` | Required with Firecracker (a node that runs Firecracker without it refuses to start); optional with Cloud Hypervisor and simulated |
| `network.native.guest_profile` | `dual-stack` | `dual-stack`, `ipv4-only`, `ipv6-only` |
| `network.native.ipv4_cidr`, `ipv6_cidr` | `10.240.0.0/16`, `fd42:7362:6e61::/48` | Transit pools; they never leave the host, so nodes of different hosts may use the same; two nodes of one host may not ([topology.md](topology.md#host-requirements)) |
| `network.native.guest_ipv4_cidr`, `guest_ipv6_cidr` | `169.254.0.20/30`, `fd42:7362:6e62:ffff::/126` | The fixed guest link, part of the snapshot ABI. Android guests without IPv4 need a `/126` of the operator's own global addresses: Android does not take a unique local address as global, and the node file is refused |
| `network.native.dns_resolver` | `1.1.1.1:53` | The upstream resolver of a network that names no DNS servers. IPv6 for Android guests without IPv4, which learn it from a router's advertisement alone; the node file is refused otherwise |
| `network.native.net_uid`, `control_uid`, `marks`, `claim_directory` | — | Accounts, mark range, host lock directory; two nodes on one host need distinct accounts and ranges |
| `network.serving_threads` | 16 | Workers of the network process's runtime |
| `network.metrics_listen` | `127.0.0.1:2676` | The network process's metrics |

## Open work

| Item | Where |
|---|---|
| Attributing an intercepted flow to the guest process that opened it | Excluded, needs approval ([product/capabilities.md](../../product/capabilities.md#excluded)) |
| Host-held outbound credentials | Excluded, needs approval (the same table) |
| No flow goes through an egress gateway; worker throughput, latency and density are not qualified | [decisions/open-questions.md](../../decisions/open-questions.md#egress-worker-qualification) |
| A guest's bandwidth has a ceiling on its transmit side only, and new-flow rate has none | [decisions/open-questions.md](../../decisions/open-questions.md#receive-side-limits) |
| An IPv6-only node reaches no IPv4 address a guest names itself (only names DNS64 synthesizes) | Excluded, needs approval |
