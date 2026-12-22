# Units and manifests

| Field | Value |
|---|---|
| Status | Normative. Proposed target design; no implementation exists. |
| Scope | How each process is run: the node's systemd units, host setup and the host files it installs, the control plane's units, the Kubernetes manifests, and the checks that keep them in step with the binaries |
| Owner area | operations |
| Depends on | [node/README.md](../node/README.md), [security/isolation.md](../security/isolation.md#node-processes), [control-plane/operator.md](../control-plane/operator.md#manifests) |

## Node units

**Nodes are systemd services, not Kubernetes workloads.** Three units share one binary and one configuration file; none starts, supervises or ends another.

| Unit | Command | Account | Key settings |
|---|---|---|---|
| `agentrund.service` | `agentrund --config /etc/agentrun/config.toml` | root | `Type=notify`; `Restart=on-failure` after 1 s with no start limit (a clean exit is an operator's stop); stop timeout 60 s; watchdog 60 s; `LimitNOFILE=1048576`; `MemoryLow=256M`, `MemoryMax=4G`; OOM score -500; `TasksMax=infinity`; `NoNewPrivileges=yes`; a `CapabilityBoundingSet` of what the control process uses (inherited by every VMM); `KillMode=process` so VMMs outlive a restart; no mount namespace and no seccomp option (a VMM outlives a restart in the namespace it was spawned in; a filter would add a check to every VMM system call) |
| `agentrund-remote.service` | `agentrund remote --config ...` | root | [node/remote-process.md](../node/remote-process.md#unit): notify, restart in 100 ms, descriptor store, watchdog 20 s, `MemoryMin=4G` and no high or max, OOM score -500, no core, `TasksMax=infinity` |
| `agentrund-net.service` | `agentrund net --config ...` | `agentrun-net` | Restart always after 100 ms (a restart cuts connections and stalls no guest, so a leak ends as a restart); stop timeout 60 s; watchdog 20 s; `MemoryLow=256M` (its component request, which admission takes out of what the node sells); `MemoryMax=4G`, room for `network.ingress.max_node_connections` sessions' buffers (two 32 KiB + 64 B buffers a session; lower that limit rather than this one on a smaller host; a design goal); OOM score -500 (sandboxes die before it does); OOM score -500; `CAP_NET_BIND_SERVICE`, `CAP_DAC_OVERRIDE`; `SystemCallFilter=@system-service` with `landlock_create_ruleset`, `landlock_add_rule` and `landlock_restrict_self` named beside it (the calls of the process's own ruleset: the set of an older systemd, 255 among them, names none, and a call the filter refuses kills the process at its Landlock probe); `RestrictNamespaces=yes`; the node's secrets inaccessible at their paths; only the VM directories of the data directory visible; `LogsDirectory` for the audit; its listeners kept in the descriptor store across a stop (`FileDescriptorStoreMax=3`, `FileDescriptorStorePreserve=yes`, [node/network/ingress.md](../node/network/ingress.md)), so a node stopped for good ends with `systemctl clean --what=fdstore`; `SIGUSR2` hot upgrade; `TasksMax=infinity` |
| Egress worker units | Transient, started by the control process's supervisor | `agentrun-net` | `CAP_NET_RAW`, `CAP_SYS_ADMIN`, `CAP_NET_BIND_SERVICE`; `RestrictNamespaces=net`; `MemoryMax` from `network.native.workers.memory_max_mib` |

The account `agentrun-net` comes from a sysusers file; the network process refuses to start where the host has no entry for it.

## Host setup

`agentrund --setup-host`, run once as root, makes the host fit the configuration and never lowers a limit:

| Change | Why |
|---|---|
| Raise `vm.max_map_count` (1,048,576) and the neighbour table limits to at least the profile's need: `gc_thresh1..3` 4,096, 16,384 and 32,768 for IPv4, 4,096, 65,536 and 131,072 for IPv6 ([node/network/topology.md](../node/network/topology.md)) | Memory layers map many runs; the hub keeps one neighbour entry per guest address |
| Install the sysctl file for the next boot | The same values after a reboot |
| Install the modprobe file `options ublk_drv ublks_max=8192` | The ublk device limit ([node/README.md](../node/README.md)); takes effect the next time the module loads |
| Install a networkd file that leaves the uplink's root end alone (where networkd is installed) | networkd would configure it |
| Install the udev rule, reload udev, apply it to `/dev/userfaultfd` (the VMMs' group) | For the uplink's root end and each ublk disk, make udev's program list final (no device unit, no NetworkManager, no storage probe or watch) |
| Set KVM's `nx_huge_pages=never` as a module option, **only where the CPU reports that iTLB multihit cannot occur** | Stops KVM building a recovery thread for each VM; on a CPU the erratum reaches it would let a guest take the host down, so it is never shipped as a file |

A node that needs more threads or descriptors than the host allows refuses to start and names the limit; host setup does not raise them.

## Host files

| Path | Holds |
|---|---|
| `/etc/agentrun/config.toml` | The node's configuration |
| `/etc/agentrun/*.token`, `ticket.seed`, `ingress-forwarding.key`, TLS files | Secrets (regular files, 0600, at most 16 KiB) |
| `/etc/sysctl.d/90-agentrun.conf`, `/etc/udev/rules.d/59-agentrun.rules`, the networkd file, the sysusers file | Installed by host setup |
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
| Store maintenance | A timer or a CronJob | Backups and the restore drill |
| Admin worker | `agentrun-admin.service`, or the Deployment | 2 (one holds the tenure) |
| Collector | `agentrun-collector.service`, or the Deployment | 2 (one holds each origin's tenure) |
| Public ingress | `agentrun-ingress.service`, or the Deployment | 2 or more; a disruption budget |
| Desktop gateway | `agentrun-desktop-gateway.service` | Any number |
| Operator | The Deployment | 1, `Recreate` |

## Kubernetes manifests

`kubernetes/control-plane/`, `kubernetes/data-plane/`, `kubernetes/operator/` ([control-plane/operator.md](../control-plane/operator.md#manifests)). No control-plane pod mounts a
service account token except the operator's. Secrets mount as files.

## Checks

A check parses every shipped configuration with its binary's `--check`, and checks that every flag a unit or manifest passes is one its binary accepts; a drill starts the control and
remote processes under exactly their unit's capability lines, so a capability a process uses and its unit drops fails the drill.
The node's doctor reports a data directory that is not a mount point, and refuses a configuration whose node directories the
network unit and the egress workers' units do not hide: the network unit mounts an empty read-only file system over the system
directory, binds its `vms/` read-only, and covers each data directory on another disk the same way.
