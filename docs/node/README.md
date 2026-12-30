# Node

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The node as a whole: its three processes, their units, what each owns, what a restart of each interrupts, standalone and managed mode, files and directories, host capabilities, and how a node boots from an empty data directory |
| Owner area | node |
| Depends on | [architecture/deployables.md](../architecture/deployables.md), [node/control-process.md](control-process.md), [node/remote-process.md](remote-process.md), [node/network/README.md](network/README.md), [vmm/host-qualification.md](../vmm/host-qualification.md) |

## Processes

One binary, `agentrund`, runs as three processes on a node. Each process is a systemd unit of its
own, and no process starts, supervises or ends another. The split keeps three failure domains
apart: lifecycle decisions, guest storage and memory I/O, and sandbox traffic.

| Process | Command | Unit | Account | Owns |
|---|---|---|---|---|
| Control | `agentrund --config <file>` | `agentrund.service` | root | Owner and tenant APIs, the node store, admission and the capacity ledger, launch plans, every lifecycle transition, restart recovery, VMM spawn and stop, jails, mounts, the VMMs' cgroup tree, the native policy table and the node's marks, the control-plane registration, fact and placement streams |
| Remote | `agentrund remote --config <file>` | `agentrund-remote.service` | root | Every memory and root backing, the range broker, the chunk cache, fills, publication steps, the request scheduler of origin reads, the range provider for peers, its backing records |
| Network | `agentrund net --config <file>` | `agentrund-net.service` | `agentrun-net`, with `CAP_NET_BIND_SERVICE` and `CAP_DAC_OVERRIDE` | Owner ingress, the relay to guest agents, desktop routes, ticket verification ([node/network/ingress.md](network/ingress.md)) |
| Egress workers | Started by the control process's supervisor | Transient systemd services | `agentrun-net`, with `CAP_NET_RAW` and `CAP_SYS_ADMIN` | The intercepted TCP and UDP of a bounded group of executions: DNS, HTTP, TLS, opaque TCP, UDP ([node/network/egress-workers.md](network/egress-workers.md)) |
| VMM | Started by the control process | none | an account of its own per VMM | One guest ([vmm/README.md](../vmm/README.md)) |
| Mount export daemons | Started by the mount plane | none | as the provider needs | One export ([node/mounts.md](mounts.md)) |

An R1 node runs no remote process. Its control process then plans no device, fills nothing, orders no publication
step and decodes no flat memory image; a restore maps local images and layers, and the settling loop links the image of
each startup checkpoint the node built. From R2 on the remote unit runs on every node.

The control process talks to each other process over one Unix socket in the run directory:
`<run_dir>/remote.sock` and `<run_dir>/net/net.sock`. Both channels carry the framed messages of
[contracts/node-channels.md](../contracts/node-channels.md) under a `major.minor` version.

Other command forms: `agentrund --dev` (the development profile and the simulated backend; its processes request no CPU, so
it starts on a host of 2 CPUs),
`agentrund --check` (validate the configuration), `agentrund --doctor` (qualify the host and print
a JSON report), `agentrund --setup-host` (raise the host's kernel limits to what the configuration
needs, never lower them, and exit), `agentrund remote-ask --socket <path> serving|close-backings`,
`agentrund claims --config <file> [--delete <table>/<key>]` (the rows whose claim on a checkpoint does not read).

## Units

| Setting | `agentrund.service` | `agentrund-remote.service` | `agentrund-net.service` |
|---|---|---|---|
| `Type` | `notify` | `notify` | `notify` |
| `Restart` | `on-failure`, 1 s | `always`, 100 ms | `always`, 100 ms |
| `TimeoutStartSec` | `infinity`: it watches its own steps | 600 s | default |
| `WatchdogSec` | 60 s | 20 s | 20 s |
| `KillMode` | `process` | default | default |
| Descriptor store, kept across a stop | 1 (control listener) | 1 (channel socket) | 3 (data-plane listener, channel socket, metrics listener) |
| `LimitNOFILE` | 1,048,576 | 1,048,576 | 1,048,576 |
| Memory | `MemoryLow=256M`, `MemoryMax=4G` | `MemoryMin=4G`, **no `MemoryHigh`, no `MemoryMax`** | `MemoryLow=256M`, `MemoryMax=4G` |
| `OOMScoreAdjust` | -500 | -500 | -500 |
| `StartLimitIntervalSec` | 0 | 0 | 0 |
| `TasksMax` | `infinity` | `infinity` | `infinity` |

The remote process gets a `MemoryMin` and neither `MemoryHigh` nor `MemoryMax`: its OOM would stall every guest, and a high mark would throttle the threads that serve reads ([node/remote-process.md](remote-process.md)).
The control process refuses to start when a unit's memory protection differs from its request in
`capacity.components`. Every listener asks for a backlog of 4096. The full units are in
[operations/units-and-manifests.md](../operations/units-and-manifests.md#node-units).

## What a restart interrupts

| Event | Interrupts | Does not interrupt |
|---|---|---|
| Control restart | Owner API (`503` until inventory ends); new admissions; fact and placement streams | Guest VMs, guest I/O, sandbox connections |
| Remote restart | Guests with remote memory or a remote root stall until backings reopen; starts that need a backing are refused, retryable | VMs; locally realized starts; connections |
| Network restart | Connections it carries; user-space egress and owner ingress until restated | Guest I/O; VMs; lifecycle operations |
| VMM exit | That sandbox only | Every other sandbox |
| Host reboot | Everything on the host | — |

[node/restart-and-adoption.md](restart-and-adoption.md) holds each recovery.

## Standalone and managed mode

`node.managed` selects the mode. **One lifecycle implementation serves both**: the engine is the
same; the modes differ in routes, credentials and the authority for IDs and archives.

| Concern | Standalone (`managed = false`) | Managed (`managed = true`) |
|---|---|---|
| Tenant API | Served, for tenants in `[[auth.tenants]]` | Not served; `[[auth.tenants]]` must be empty |
| Admin API | Served | Served |
| Node-control create | Served on the owner API | Not served; a create arrives only on the placement channel |
| Other owner routes | Served | Served |
| Data-plane tickets | The node signs them | The control plane signs them; the node signs none |
| Sandbox and artifact IDs | The node mints them | Derived by the scheduler and the node alike; artifact IDs minted by the API server |
| Idle auto-pause | `lifecycle.idle_pause_ttl` | Only where the sandbox's policy names an idle timeout |
| Fork | Driven by the control process inside the request, children on this node; `201` with the children; the node's journal keeps the operation for replays | Driven by the admin worker's fork coordinator; the operation lives in the control store |
| Archived pause, archive delay | Refused: no control plane to commit to | Published and committed through the archive commit |
| Registration | None | `node.control_plane_url` |
| Control listener | TCP or Unix socket | TCP |
| Fact listener | Optional | Required (`node.fact_listen`) |

A configuration that mixes the two modes is refused.

## Files and directories

| Path (default) | Holder | Contents |
|---|---|---|
| `/etc/agentrun/config.toml` | all three | The node configuration |
| `/etc/agentrun/*.token`, `ticket.seed`, `tls/node.key`, `tenants/`, `mount-credentials/` | control; `node.token` and `tls/node.key` also remote | Credentials. The network unit cannot read them (`InaccessiblePaths=`). |
| `/var/lib/agentrun` (`node.system_dir`) | control, remote | `node.sqlite`, `live/`, `diagnostics.sqlite`, `owner.key`, `range-identity.key`, `vms/` (each VMM's control directory: sockets, logs, owner manifest), `exports/`, `templates/` and `template-heads/` (the templates held whole and at their head), `sparse-chunks/`, `egress-workers/`, the jail stock record, the records the control and remote processes share, the empty memory bases. Any filesystem; its disk fails as the whole node |
| `/var/lib/agentrun/vms` | control, read by network | One directory per VMM, with its vsock sockets |
| `node.data_dirs` (one on each disk; default the system directory) | control, remote, VMMs | A shard each: `deltas/`, `hydrated/`, `decoded/`, `materialized/`, `snapshots/`, `flat-memory/`, `memory-parts/`, `retained-bases/`; the first also `scratch-bases/` ([node/disks/roots.md](disks/roots.md#data-directories)). The system directory may be one of them. ext4 in production |
| `/run/agentrun` (`node.run_dir`) | all three | Channel sockets, the remote process lock, `unrecorded-kills/`, `metrics/`: small files only. A tmpfs: a process restart keeps it and a host reset clears it. Node state never lives here. |
| `/run/agentrun/net` | network | The network channel socket; mode 0700, owned by `agentrun-net` |
| `/run/agentrun-host` | control | The host-wide lock a node holds while it claims its marks |
| `artifact_storage.root` | control | Tools drives, the realization index, toolkits, `published/`, custody, chain documents; on the first data directory's filesystem, and on a managed node under no node directory; the first start after a host reset discards `published/` and reads the toolkit images again |

## Host capabilities

Each capability a process uses of its host is declared once as **required** (one code path; a host
without it is refused) or **optional** (a second code path, chosen `auto`, `on` or `off`). A process
probes each capability once at its start and logs one line for each. Each process exports
`agentrun_capability_enabled{process, capability, choice}`. The list of capabilities and their probes
is in [vmm/host-qualification.md](../vmm/host-qualification.md#feature-matrix).

## Boot from empty directories

On an empty host, in this order:

1. The operator installs the release: the `agentrund` binary, the pinned VMM binaries, the guest
kernels and the tools images, and the units ([operations/units-and-manifests.md](../operations/units-and-manifests.md)).

2. `systemd-sysusers` creates `agentrun-net`, `agentrun-build` and the `agentrun-vmm` group; `systemd-tmpfiles`
creates the shared directories; udev gives `/dev/userfaultfd` to the VMM group; modprobe raises
the `ublk_drv` device limit to 8192; sysctl raises `vm.max_map_count`.

3. The operator runs `agentrund --setup-host --config <file>` once as root.

4. The operator runs `agentrund --doctor`; a host that fails a required capability is not a node.

5. On a managed node, the operator may run a warm-up run ([node/control-process.md](control-process.md#warm-up-run))
to hold the cell's pushed templates and toolkits before the node joins.

6. systemd starts the node's units: the control and network units on an R1 node, and the remote unit too from R2 on.
Each binds its kept or new listeners and sends `READY=1`.

7. The control process checks and creates the system directory and each data directory
([node/disks/roots.md](disks/roots.md#data-directories)), finds no node database: it creates it, draws the node tag, creates
`owner.key`, creates the shards and writes their incarnation file last.

8. Inventory finds nothing. The settling phase ends at once. The control process registers with the
control plane (managed) and enters serving. The node is **ready** when `/readyz` answers `200`, which it does
in the serving phase. The body names the fence reasons, `traffic_degraded` and the remote process's state (`serving`,
`not_serving`, or `absent` on a node that runs none); none of them changes the status: a fenced node still serves
its sandboxes, and a restart of the control process brings back neither of the other processes.

9. A standalone node serves no template until an operator builds and registers one on its own API
([artifacts/template-images.md](../artifacts/template-images.md#builds)); a managed node pulls what
the cell pushes.

## Invariants

1. A restart of the control process never ends a sandbox: VMMs are separate processes and the unit
uses `KillMode=process`.

2. No process starts, supervises or ends another node process.

3. Only the control process writes the node store.

4. Every listener that a client dials survives a restart in the unit's descriptor store.

5. The network process reads no secret and cannot sign a ticket: it parses every guest's egress.

6. No synchronous persistence barrier protects node-local state against host power loss.
