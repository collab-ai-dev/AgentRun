# Units and manifests

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | How each process is run: the node's systemd units, host setup and the host files it installs, the control plane's units, the Kubernetes manifests, and the checks that keep them in step with the binaries |
| Owner area | operations |
| Depends on | [node/README.md](../node/README.md), [security/isolation.md](../security/isolation.md#node-processes), [control-plane/operator.md](../control-plane/operator.md#manifests) |

## Node units

**Nodes are systemd services, not Kubernetes workloads.** Three units share one binary and one configuration file; none starts, supervises or ends another.

| Unit | Command | Account | Key settings |
|---|---|---|---|
| `agentrund.service` | `agentrund --config /etc/agentrun/config.toml` | root | `Type=notify`; `Restart=on-failure` after 1 s with no start limit (a clean exit is an operator's stop); no start timeout (the process watches its own steps and ends itself where one stands); stop timeout 60 s; watchdog 60 s; its listener kept in the descriptor store across a stop (`FileDescriptorStorePreserve=yes`), so a dial waits for the next start; `LimitNOFILE=1048576`; `MemoryLow=256M`, `MemoryMax=4G`; OOM score -500; `TasksMax=infinity`; `NoNewPrivileges=yes`; a `CapabilityBoundingSet` of what the control process uses (inherited by every VMM); `KillMode=process` so VMMs outlive a restart; no mount namespace and no seccomp option (a VMM outlives a restart in the namespace it was spawned in; a filter would add a check to every VMM system call) |
| `agentrund-remote.service` | `agentrund remote --config ...` | root | [node/remote-process.md](../node/remote-process.md#unit): notify, restart in 100 ms, descriptor store, 600 s to start (it takes back every served device while guests wait), watchdog 20 s, `LimitNOFILE=1048576`, `MemoryMin=4G` and no high or max, OOM score -500, no core, `TasksMax=infinity` |
| `agentrund-net.service` | `agentrund net --config ...` | `agentrun-net` | Restart always after 100 ms (a restart cuts connections and stalls no guest, so a leak ends as a restart); stop timeout 60 s; watchdog 20 s; `MemoryLow=256M` (its component request, which admission takes out of what the node sells); `MemoryMax=4G`, room for `network.ingress.max_node_connections` sessions' buffers (two 32 KiB + 64 B buffers a session; lower that limit rather than this one on a smaller host; a design goal); OOM score -500 (sandboxes die before it does); OOM score -500; `CAP_NET_BIND_SERVICE`, `CAP_DAC_OVERRIDE`; `SystemCallFilter=@system-service` with `landlock_create_ruleset`, `landlock_add_rule` and `landlock_restrict_self` named beside it (the calls of the process's own ruleset: the set of an older systemd, 255 among them, names none); a call the filter refuses fails with `EPERM` and ends no connection; `RestrictNamespaces=yes`; no device, no other process, no kernel setting, clock, module, log or cgroup of the host in reach, no memory both writable and executable, and no socket family beside UNIX, IPv4, IPv6 and netlink; `LimitNOFILE=1048576`, two descriptors for each connection; the node's secrets inaccessible at their paths; only the VM directories of the data directory visible; `LogsDirectory` for the audit; its listeners kept in the descriptor store across a stop (`FileDescriptorStoreMax=3`, `FileDescriptorStorePreserve=yes`, [node/network/ingress.md](../node/network/ingress.md)), so a node stopped for good ends with `systemctl clean --what=fdstore`; `SIGUSR2` hot upgrade; `TasksMax=infinity` |
| Egress worker units | Transient, started by the control process's supervisor | `agentrun-net` | `CAP_NET_RAW`, `CAP_SYS_ADMIN`, `CAP_NET_BIND_SERVICE`; `RestrictNamespaces=net`; `MemoryMax` from `network.native.workers.memory_max_mib` |

The accounts `agentrun-net` and `agentrun-build` come from a sysusers file; the network process refuses to start where the host has no entry
for the first, and the control process of a node that runs guests where it has none for the second, as which its children read tenants'
archives and guests' disks.

## Host setup

`agentrund --setup-host`, run as root, makes the host fit the configuration and never lowers a limit. It reads each value back,
goes on past a change that fails and names all that failed at its end, with a failed exit; run again on a host that has it all, it
changes nothing and says so. `--dry-run` prints what it would change. A setting that this kernel does not have (IPv6's, on a
kernel booted without it) is left out. The node's start and `agentrund --doctor --config FILE` name each setting below that the
host does not meet; the start changes none of them and goes on.

| Change | Why |
|---|---|
| Raise `vm.max_map_count` (1,048,576) and the neighbour table limits to at least the profile's need: `gc_thresh1..3` 4,096, 16,384 and 32,768 for IPv4, 4,096, 65,536 and 131,072 for IPv6 ([node/network/topology.md](../node/network/topology.md)) | Memory layers map many runs. The neighbour tables are the whole host's, whatever namespaces and links others make on it, and a full one fails every new address of the host; a slot adds no entry |
| Raise `net.core.somaxconn` (4,096) and `net.core.rmem_max` (4,194,304) | Every listener asks for a backlog of 4,096; a connection to an origin asks for a receive buffer of 4 MiB, which the kernel cuts to its limit without an error ([artifacts/remote-reads.md](../artifacts/remote-reads.md#the-origins-http-client)) |
| Raise `net.netfilter.nf_conntrack_max` to 512 for each of `admission.max_network_slots`, at most 2,097,152 (the default's 4,096 slots); 0, no limit, is kept | Past it the kernel drops new connections of every guest, those with few included. An entry takes 256 bytes, only while it exists. All namespaces share the 262,144 hash buckets: with more than 2,097,152 entries in both the hub's and the root's tables the kernel drops connections for the length of a bucket, so more slots need more buckets first, and a measurement |
| Set `net.ipv4.tcp_tw_reuse` to 1, exactly | A new connection may take the port of one closed at least a second ago whose other end closed too. With the kernel's 2 (loopback only) all guests of a host together open about 470 connections a second to one address and port |
| Set `net.ipv4.ping_group_range` to every group (`0 2147483647`, as systemd does), where it names none | An egress worker sends a guest's pings from ping sockets, which only the groups in this range may open. On a host with another range the group of `agentrun-net` has to be in it; without it only the guests' pings stay without an answer ([node/network/enforcement.md](../node/network/enforcement.md)) |
| Install the sysctl file for the next boot, and a modules file that loads `nf_conntrack` before it is applied (where `/etc/modules-load.d` exists) | The same values after a reboot |
| Install the modprobe file `options ublk_drv ublks_max=8192` | The ublk device limit ([node/README.md](../node/README.md)): the driver's own is 64. A module that is loaded is set at once |
| Install `05-agentrun-uplink.network`, which leaves the uplink's root end alone, and have networkd read it (where networkd is installed) | networkd would configure the link, or take the node's addresses and routes from it, by any file of the host's that matches every link: the first by name wins. A link it manages already it keeps until `networkctl reconfigure LINK`, which the setup and the start name and do not run |
| Install the udev rule, reload udev, apply it to `/dev/userfaultfd` (the VMMs' group) | For the uplink's root end and each ublk disk, make udev's program list final (no device unit, no NetworkManager), and keep each ublk disk from the storage rules' content probe and from the watch that starts it again at each close of a writer. The file sorts before the stock rules that it overrides; `scripts/doctor.sh` warns where the installed file is not this release's |
| Set KVM's `nx_huge_pages=never` as a module option, **only where the CPU reports that iTLB multihit cannot occur** | Stops KVM building a recovery thread for each VM; on a CPU the erratum reaches it would let a guest take the host down, so it is never shipped as a file. The loaded KVM is set at once; the kernel refuses that while a VM runs, and the setup then says that the value waits for the next load. A KVM built into the kernel reads no module file, so the setup names the word for the kernel's command line. **On a CPU that the erratum reaches, or that does not say, the setup removes the file that an earlier setup installed** (a disk moved to another host), and says so where the loaded KVM took it already; a file with other content stays |

**Forwarding is the operator's.** A node with native networking does not start without `net.ipv4.ip_forward` and
`net.ipv6.conf.all.forwarding` (of the families of its profile), and the setup turns neither on: it ends with the lines that do.
Where the host has its IPv6 default route from a router's advertisement, `accept_ra=2` on that link comes first: a host that
forwards takes no advertisement otherwise, and the route ends with its lifetime.

**Clocks.** The hosts of a cell, nodes and control plane, keep their clocks within 1 s of each other (any NTP client does): a create's deadline is an instant, and `placement.clock_skew_allowance_ms` allows that
much between the clock that set it and the one that reads it. Of a node whose clock runs further ahead every create is refused; the scheduler then places elsewhere, trips the node and counts it
(`agentrun_placement_clock_skew_refusals_total`).

A node that needs more threads or descriptors than the host allows refuses to start and names the limit; host setup does not raise them.

## Host files

| Path | Holds |
|---|---|
| `/etc/agentrun/config.toml` | The node's configuration |
| `/etc/agentrun/*.token`, `ticket.seed`, `ingress-forwarding.key`, TLS files | Secrets (regular files, 0600, at most 16 KiB) |
| `/etc/sysctl.d/90-agentrun.conf`, `/etc/modules-load.d/agentrun.conf`, `/etc/udev/rules.d/59-agentrun.rules`, the networkd file, the sysusers file | Installed by host setup |
| `/var/lib/agentrun` (`node.system_dir`) | The node database and shards, keys, VMM control directories, the device stock and other records the remote process shares, egress worker groups ([node/README.md](../node/README.md)) |
| Each directory of `node.data_dirs` | A shard: deltas, decoded disks, snapshots, memory images, hydrated objects; the first also the scratch bases ([node/disks/roots.md](../node/disks/roots.md#data-directories)). The tmpfiles entry creates the system directory and `vms/`; an operator who names other directories adds them |
| `/run/agentrun` (`node.run_dir`) | Sockets, VM run directories, locks |
| `/run/agentrun-host` | The host-wide claim and mark directories shared by every node of the host |
| `/var/log/agentrun-net` | Egress audit files |

## Control plane units

| Process | Unit or manifest | Replicas |
|---|---|---|
| API servers | `agentrun-api-server.service`, or the Deployment | 2 or more; stateless; a disruption budget |
| Control store | `agentrun-store.service` over PostgreSQL, or the Deployment | 2 or more replicas over one database |
| Store maintenance | `agentrun-store-maintenance.timer` on one host, or `store-maintenance.yaml`, a CronJob: `backup --into`, then `drill --newest-in` | One run a night, never two at once |
| Admin worker | `agentrun-admin.service`, or the Deployment | 2 (one holds the tenure) |
| Collector | `agentrun-collector.service`, or the Deployment | 2 (one holds each origin's tenure) |
| Public ingress | `agentrun-ingress.service` ([below](#the-ingresss-unit)), or the Deployment | 2 or more; a disruption budget |
| Desktop gateway | `agentrun-desktop-gateway.service` ([below](#the-desktop-gateways-unit)), or the Deployment | Any number; the proxy that ends HTTPS is on the same host or in the same pod |
| Operator | The Deployment | 1, `Recreate` |

Each of these processes has an account of its own, from a sysusers file beside its unit, and its secret files under `/etc/<process>` belong to that account alone with mode 0400. Every unit
checks its configuration before each start, starts again 1 s after a failure, takes new secrets on a reload, and has no capability, no writable
system path, no namespace of its own and the system calls of a service.

| Unit | Account | Its settings | Stop |
|---|---|---|---|
| `agentrun-api-server.service` | `agentrun-api-server` | `/etc/agentrun-api-server/api-server.toml`; the boot snapshot is in `/var/lib/agentrun-api-server` | 90 s; `lame_duck_secs`, `stop_drain_secs` and 7 s |
| `agentrun-store.service` | `agentrun-store` | Flags, in `/etc/agentrun-store/store.env` (`store.example.env`) | 45 s; `--lame-duck-secs`, and 30 s for open calls |
| `agentrun-store-maintenance.service` | `agentrun-store` | The database flags of the same file; the last 14 copies are in `/var/lib/agentrun-store-backups` | It ends by itself, within 2 h. A run that fails is tried twice more, and then the unit is `failed`: alert on that |
| `agentrun-admin.service` | `agentrun-admin` | Flags, in `/etc/agentrun-admin/admin.env` (`admin.example.env`); its worker ID is the host's name | 30 s; the passes that run have 10 s |
| `agentrun-collector.service` | `agentrun-collector` | `/etc/agentrun-collector/collector.toml` | 30 s; a round is left where it waits. An origin on a file system must lie under a path of the unit's `ReadWritePaths` (`/srv/agentrun-origin` as shipped), in files that the account may delete |

### The ingress's unit

`agentrun-ingress.service` runs as `agentrun-dp`, an account of its own sysusers file, because a node's host never runs it. It checks its configuration before each start, starts again 1 s after a
failure, and waits 30 s for a stop. It keeps the node table in `/var/lib/agentrun-ingress` and its last metrics in `/run/agentrun-ingress`, may open 1,048,576 descriptors, and has no
capability, no writable system path, no namespace of its own and the system calls of a service. Its secret files under `/etc/agentrun-ingress` belong to
`agentrun-dp` with mode 0400. It listens above port 1023 in cleartext; the proxy in front ends TLS.

### The desktop gateway's unit

`agentrun-desktop-gateway.service` runs under a dynamic account, for the gateway holds no secret and no state; its file is `/etc/agentrun-desktop-gateway/gateway.toml`, the page
is in `/usr/share/agentrun-desktop`. Where it takes the nodes from the [ingress's](#the-ingresss-unit) table it is also a member of the group `agentrun-dp`, which may read that
table and none of the ingress's secrets. The proxy in front ends HTTPS and forwards to the loopback address with HTTP/1.1, the upgrade of `/connect`, the browser's `Origin` as it
came and an `X-Forwarded-For` of its own; it buffers nothing of `/connect`, waits longer than `silence_secs` for its next byte, and closes a kept connection before 75 s. The
manifest holds such a configuration for nginx.

## Kubernetes manifests

`kubernetes/control-plane/`, `kubernetes/data-plane/`, `kubernetes/operator/` ([control-plane/operator.md](../control-plane/operator.md#manifests)). No control-plane pod mounts a
service account token except the operator's.

| Rule | Reason |
|---|---|
| A Secret mounts into an init container alone, which copies it into memory | [security/keys-and-credentials.md](../security/keys-and-credentials.md#secret-files-in-pods) |
| Readiness is asked every 2 s and lost after 2 failures; a process that stops serves on for longer than that | No connection is refused while a Service still names the pod |
| Liveness waits longer than the longest time the listener is closed while the process works | A stop that lets work finish is not a hang |
| `terminationGracePeriodSeconds` is above the longest stop | Nothing is killed that would have ended |
| `maxUnavailable: 0` where replicas serve | A rollout never has fewer replicas than it began with |
| What a start needs while other processes are down is on a volume that outlives the container | The ingress's node table, the API server's boot snapshot |
| Replicas spread over hosts, where they can | Two on one host end together |
| A metrics listener that is not loopback asks for the scraper's token, and stands behind a `NetworkPolicy` that admits the scraper alone | A network plugin may enforce no policy. The desktop gateway holds no secret and says that its own is open ([metrics.md](metrics.md#where-metrics-are-served)) |
| The namespace takes no connection that a `NetworkPolicy` does not name, and every Service has a policy that names its callers | A pod of somebody else cannot try tokens at the store. The network plugin has to enforce policies |
| A manifest names an image, its kustomization the digest | Every pod runs the same build, and the build that ran can be named later |
| A listener in cleartext has a `ClusterIP` Service, never a load balancer | Its requests carry credentials |

Every manifest follows them. The API server's asks `/healthz` for liveness, which answers whatever the store, Redis or a node does, so that no outage of these restarts a replica; a new replica is
ready once it can place a create, and serves 5 s before an old one stops. The probes of the admin worker and the collector are on their metrics listeners, and say whether the store answers them: a rollout with a token that the store refuses
stops at its first pod. The operator's say that it read its resources and that its reconciles end. The ingress ships an `Ingress` object that ends TLS, whose pods' networks `trusted_proxy_cidrs` has to name, and placeholders that the binary refuses by name; so does the API server's, for its two public URLs. A manifest lists beside its Secret every key that a start needs.

`deploy/container/Containerfile` has a stage for each image: static binaries under the account 65532, with no shell and no package; the collector's and the operator's also hold the build
host's CA certificates. The digest of each AgentRun image is shipped as zeros, which no registry has, so a pod waits until the digest of the pushed image replaces it. The API server's policy
opens its one port to everybody, for clients and nodes are no pods; behind a load balancer, name its range and the nodes'. No policy limits what a pod calls: the addresses of the database, Redis, the
object store and the nodes are the cell's own.

## Checks

A check parses every shipped configuration, also those inside a manifest, with its binary's `--check`, copies a Secret of the names that a manifest asks for as its pod does and reads it with
`--check=full`, checks that a manifest mounts every path its configuration names, checks that every image has a digest and a stage in the container file, that every Service has a policy, and that every flag a unit or manifest passes is one its binary accepts; a drill starts the control and
remote processes under exactly their unit's capability lines, so a capability a process uses and its unit drops fails the drill.
The node's doctor reports a data directory that is not a mount point, and refuses a configuration whose node directories the
network unit and the egress workers' units do not hide: the network unit mounts an empty read-only file system over the system
directory, binds its `vms/` read-only, and covers each data directory on another disk the same way.
