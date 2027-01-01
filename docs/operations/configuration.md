# Configuration

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | Every configuration file, its sections, how it is checked and reloaded, and the operator's view of the settings of each area, with the page that owns each |
| Owner area | operations |
| Depends on | [inventories/settings.md](../inventories/settings.md), [operations/units-and-manifests.md](units-and-manifests.md) |

## Files

| File | Process | Check | Reload |
|---|---|---|---|
| `/etc/agentrun/config.toml` | The node's control, remote and network processes (one file) | `agentrund --check` | Restart; ticket keys and forwarded metadata keys on `SIGHUP` to the network unit |
| `/etc/agentrun-api-server/api-server.toml` | API servers | `agentrun-api-server --check`; `--check=full` reads its secret files too | `SIGHUP` for tenants, credentials, nodes, rate limits, the ticket key and the number of replicas; anything else refuses the reload, named |
| Flags; for the unit `/etc/agentrun-admin/admin.env` | The admin worker ([control-plane/workers.md](../control-plane/workers.md#settings)) | `agentrun-admin --check`; `--check=full` reads its secret files too | Its secret files on `SIGHUP`, or within 5 s of a change; a flag at a restart |
| `/etc/agentrun-collector/collector.toml` | The collector | `--check`; `--check=full` reads its secret files too | Its token files on `SIGHUP`, or within 5 s of a change; the rest at a restart |
| Flags and environment | The control store | `--check` | Restart; its certificate, key and CA on `SIGHUP` or within 60 s of a change, its role tokens on `SIGHUP` |
| `/etc/agentrun-ingress/ingress.toml` | The public ingress | `--check` (reads no secret) | `SIGHUP` for all but its sockets, its counted bounds and its names ([control-plane/ingress.md](../control-plane/ingress.md#reload)); another key refuses the reload |
| `/etc/agentrun-desktop-gateway/gateway.toml` | The desktop gateway | `--check` (loads the page and the owners' CA too) | Within 10 s of a change, or on `SIGHUP`, for the nodes and their CA ([control-plane/desktop-gateway.md](../control-plane/desktop-gateway.md#owner-endpoints)); another key refuses the reload |

A renewed certificate, key or CA of any process needs none of these: each looks at its files every minute ([security/keys-and-credentials.md](../security/keys-and-credentials.md#transport)).

Every process refuses an unknown key, a value out of range and an incompatible combination at start: **nothing degrades silently**.
The node's combination rules: overcommit factors in [1, 32] for CPU and [1, 16] for memory and disk; a memory factor above 1
needs the balloon's free page reporting; `0 < elevated_used_ratio < high_used_ratio <= 1`; a stall threshold in (0, 100];
`min_available_mib` and `start_reserve_mib` above 0; `0 < evict_to < evict_above <= high_above <= refuse_above <= 1`;
`terminal_retention` and `orphan_age_guard` at least the sweep interval; a sweep of 1 to 3,600 s; an agent probe of 1 to
86,400 s; a heartbeat of 1 to 300 s; `consumer_replicas` 1 to 64; a kept copy's age above 0; a warm fraction in (0, 1]; each
pool's low watermark at most its high; `resizable_percent` at most 100; native slots plus the process pool's and the slot stock's high
watermarks within the transit pools and the kernel's 65,536 conntrack zones; `max_concurrent_restores` at least 1; at most 31 disk queues on Firecracker and 30 on Cloud Hypervisor; `remote.memory_read_ahead_kib` and `image_read_ahead_kib` at most 16,384; `node.system_dir` and every data directory absolute, no data
directory inside another, the system directory equal to a data directory or inside none and holding none, one data directory on each
filesystem, the artifact root on the first data directory's filesystem (a real VMM backend) and on a managed node under no node
directory, every per-VM socket path under the system directory within the `sun_path` limit, `capacity.disk.usage_refresh_secs` 1 to
3,600, and a volume that holds guests holding a data directory ([node/disks/roots.md](../node/disks/roots.md#data-directories));
`snapshot.encode_threads` 1 to 64; Cloud Hypervisor refused on a managed
node unless its runtime profile accepts it, and only with `snapshot.mode` `full` or `anon`;
`lifecycle.guest_answer_timeout_secs` 5 to 600; `lifecycle.max_create_budget_secs`, `lifecycle.create_operation_lifetime_secs` and `lifecycle.publication_deadline_secs` 1 to
86,400, the last two at most `lifecycle.terminal_retention_secs`, since a caller repeats an operation under its key for that long; `reclaim.steps` naming none of `fstrim`, `stop_reclaim` and `compact_memory`, the startup steps not `fstrim`; `reclaim.trim_budget_ms` 1 to
2,000 (1,000); `cpu.templates` at most 32 distinct absolute files, refused on the simulated backend and, on
Firecracker, without `vmm.firecracker.cpu_template_helper`; and the `[machine]` bounds. A check validates every shipped configuration
against its binary ([operations/units-and-manifests.md](units-and-manifests.md)).

## The node file

| Section | Owns | Page |
|---|---|---|
| `node` | ID, the system directory, the data directories, the run directory, `max_sandboxes`, `max_concurrent_restores`, `stop_drain_secs` (10, 1 to 300: how long a stopping control process drains its runtime and serving, and a stopping network process its connections), heartbeat, `progress_stall_secs` (300, 60 to 3,600: how long a start step, an ask of a guest or the backing keeper may stand before the process counts as hung), `slow_start_ms` (1,000, 10 to 3,600,000: a start that takes this long is told in the log with its stages), fact listener and `fact_advertise` (the listener by default) and `fact_transport`, `placement_domain` (`default`) and bounds, consumer replicas, `landlock` (`off`, `auto` or `on`: the rulesets of the network, remote and egress processes, [security/isolation.md](../security/isolation.md#the-rulesets-of-the-node-processes)), `control_request_timeout_secs` (5, 1 to 60: the whole of one exchange with an API server, its bounded body included; data-plane activation fails closed at it) | [node/README.md](../node/README.md), [node/admission-and-capacity.md](../node/admission-and-capacity.md#settings) |
| `api`, `tls`, `auth` | The control listener and its transport; the node's identity; tokens; ticket keys and seed; `auth.ticket_ttl_secs` (300, at most 86,400) and `auth.ticket_clock_skew_secs` (30). A managed node lists `auth.ticket_keys` and no `auth.tenants`; a tenant name is 8 lowercase letters and digits with exactly one token source; an https `control_plane_url` needs `[tls]` | [contracts/node-control.md](../contracts/node-control.md), [security/keys-and-credentials.md](../security/keys-and-credentials.md) |
| `machine` | A sandbox's default and bounds: `default_vcpus` 2, `default_mem_mib` 2,048, `min_vcpus` 1, `max_vcpus` 16, `min_mem_mib` 128, `max_mem_mib` 32,768 (the paged-memory ceiling of one sandbox), `balloon_free_page_reporting` `true` (which memory overcommit above 1 and Cloud Hypervisor's startup reclaim need), `page_reporting_order` unset (each guest's size and the host's `vm.max_map_count` pick the block it reports; 1 to 10 sets one for every guest), `given_back_huge_pages` `false` (a VMM splits the host's huge page before it discards a part of it, and advises what it maps anew against huge pages), `trim_free_lists_secs` 10 (how often every Linux guest gives back what its CPUs' free lists hold, 0 to 3,600; 0 is never). `0 < min ≤ default ≤ max ≤ 1024` vCPUs and `128 ≤ min ≤ default ≤ max ≤` the disk format's largest file in MiB; the maxima must fit the sellable capacity, and `max_vcpus` bounds the shapes of the disk device stock. A standalone node refuses a create, a growth limit or a resize outside the bounds; a managed node runs what its cell admitted | [node/admission-and-capacity.md](../node/admission-and-capacity.md) |
| `diagnostics` | The diagnostics store: `retention_hours` 72 (1 to 8,760), `max_mib` 1,024 (at least 16, held to a quarter of `capacity.disk.node_reserve_mib`), `keep_samples` 60 and `keep_events` 8 (1 to 10,000), `drain_period_secs` 30 (1 to 60), `drain_threads` 4 (1 to 64), `period_secs` 5 (1 to 60), `top_n` 10 (1 to 32), `watermark_percent` 75 (at most 100) | [guest/linux-agent.md](../guest/linux-agent.md#diagnostics) |
| `capacity` | Overcommit, reserves, volumes, watermarks, overhead, components | [node/admission-and-capacity.md](../node/admission-and-capacity.md#settings) |
| `lifecycle`, `classes`, `warm`, `hydration`, `publication`, `snapshot` | Lifecycle timers and retention, classes, warm ceiling and probe, fills, publication turns, encode threads | [lifecycle/README.md](../lifecycle/README.md), [node/warm-stock.md](../node/warm-stock.md#settings), [node/remote-process.md](../node/remote-process.md) |
| `vmm` (`firecracker`, `cloud_hv`, tools images, `virtiofsd`) | Backends, binaries, kernels and their attestations, boot arguments, kernel features (`cpu_mitigations`, applying to guests outside the sentry only, `lockup_detector`, `selinux`, `debugfs`, `pv_spinlocks`; each off unless `true`), capabilities, tools images, each backend's `guest_disk_read_ahead_kib` (1,024; [vmm/firecracker.md](../vmm/firecracker.md#guest-disk-read-ahead)), `cloud_hv.guest_flush` (`false`: a Linux guest's disks offer it no flush; [vmm/cloud-hypervisor.md](../vmm/cloud-hypervisor.md#no-flush-for-the-guest)). No setting puts a guest in the sentry: only a template's start does | [vmm/README.md](../vmm/README.md), [guest/boot-contract.md](../guest/boot-contract.md) |
| `cpu` | `templates`: the CPU template catalog, files in the CPU template helper's format (none: the node derives its one template from its host and applies none). `agentrund --check` and the control process's start read every file; one that cannot be read or parsed refuses, named | [vmm/jail.md](../vmm/jail.md#cpu-templates) |
| `remote`, `remote_block`, `remote_memory`, `remote_read`, `pool.ublk` (with `pool.ublk.disk`, `pool.ublk.memory`; `[pool.device]` is refused) | The remote process, ublk devices, peers, reads | [node/remote-process.md](../node/remote-process.md), [node/ublk-devices.md](../node/ublk-devices.md), [artifacts/remote-reads.md](../artifacts/remote-reads.md#settings) |
| `network` (`native`, `ingress`, `audit`, `probes`), `pool.slot` | Networking | [Network](#network) |
| `mounts` | Credentials directory, live mount providers, the host paths a standalone node lets a sandbox mount, how long a pause waits for the write-back of live mounts | [node/mounts.md](../node/mounts.md#settings) |
| `artifact_storage.origin`, `template` | The node's durable origin; node-configured templates, each with its `start` in the public start's shape (`sentry`, `sentry_options` included); the startup build's settle, reclaim steps and fill bound (`template.startup_settle`, `template.startup_reclaim.steps`, `step_budget_ms` 5,000, `hinting_bound_ms` 10,000, `template.build_fill_stall_secs` 600) | [artifacts/publication.md](../artifacts/publication.md), [control-plane/templates.md](../control-plane/templates.md) |
| `migration`, `replica` | Moves and protection rounds | [Migration](#migration) |
| `metrics` | The files the control process writes its metrics to: `exit_snapshot` (`true`) and `exit_file` (`<node.run_dir>/metrics/exit.prom`), written once at its stop; `periodic.{file, interval_secs}` (none; 60, at least 10). Each path absolute, the two different. The remote and network processes write none: they are scraped | [operations/metrics.md](metrics.md#the-metrics-library) |

### Keys of the node file

Keys whose owning page gives the behavior but not the key, with their defaults:

| Key | Default | Meaning | Page |
|---|---|---|---|
| `node.node_id` | `node1` | The node's ID; required distinct per host | [node/README.md](../node/README.md) |
| `admission.max_network_slots` | 4,096 (≤ 1,048,576) | Concurrent native slots; with the pooled jails and the uplink, must fit the transit pool; native networking requires > 0 | [node/admission-and-capacity.md](../node/admission-and-capacity.md) |
| `api.advertise` | unset = listen address | The host:port the control plane dials and the certificate names; required on a managed node with a wildcard listen | [contracts/node-control.md](../contracts/node-control.md) |
| `vmm.backend` | — (`firecracker`, `cloud-hv`, `simulated`, `auto`) | The VMM backend | [vmm/README.md](../vmm/README.md) |
| `vmm.cloud_hv.binary`, `kernel`; `vmm.firecracker.binary`, `kernel` | — | VMM binary (content-addressed path) and guest kernel; a restart applies a new kernel to new cold boots only | [vmm/README.md](../vmm/README.md) |
| `vmm.firecracker.cpu_template_helper` | unset | `cpu-template-helper` of the same release; a node with a `[cpu]` catalog and no helper is refused at start | [vmm/jail.md](../vmm/jail.md) |
| `cpu.templates` | `[]` | The catalog's files, absolute, at most 32 (as many as a registration states qualified); order means nothing. A Cloud Hypervisor node writes each qualified template's profile in `<node.run_dir>/cpu-profiles/` | [vmm/jail.md](../vmm/jail.md#cpu-templates) |
| `vmm.firecracker.runtime.platform.{os,architecture}`, `runtime.boot.kind` | Linux | The one guest runtime a node boots (an Android node sets `os = "android"` and an Android kernel; placement sends it Android templates only): `os` `linux` or `android`, `boot.kind` `linux` or `linux_kernel`, the host's architecture | [guest/linux-agent.md](../guest/linux-agent.md) |
| `vmm.cloud_hv.runtime.platform.{os,architecture}`, `runtime.boot.kind` | Linux (`linux`) | The one guest runtime a Cloud Hypervisor node boots, spelled as a root's runtime: a Linux guest on the node's kernel (`boot.kind` `linux` or `linux_kernel`, the host's architecture), or with `boot.kind = "uefi"` a Windows or macOS guest on x86_64, on `vmm.backend = "cloud-hv"` alone, with no `vmm.cloud_hv.boot_args` and no `vmm.tools_drive_envd`. A UEFI node takes `vmm.tools_drive` as its system's agent disk ([guest/boot-contract.md](../guest/boot-contract.md#agent-disk)) and needs no `vmm.cloud_hv.kernel`; a macOS runtime starts only where KVM scales the guest's TSC. A registered whole disk boots only under exactly the node's runtime | [guest/README.md](../guest/README.md#the-guest-runtime) |
| `vmm.cloud_hv.runtime.boot.firmware.{sha256,size_bytes}`, `boot.firmware_state`, `boot.disk.{logical_sector_bytes,physical_sector_bytes}`, `boot.vm_shape.{vcpus,memory_mib}` | unset | A UEFI runtime's firmware by content (required), its firmware state (`volatile`, the only one, where unset), its disk's sectors (required: equal, of 512 or 4,096 bytes) and macOS's one shape (required by macOS: 1 to 64 vCPUs and 4,096 MiB to 1 TiB, equal to `machine.default_vcpus` and `machine.default_mem_mib`; Windows names none); each named only by a `uefi` boot | [guest/README.md](../guest/README.md#the-guest-runtime) |
| `vmm.cloud_hv.firmware` | unset | The UEFI firmware file a `uefi` runtime boots: absolute, required with a `uefi` runtime and refused without one. The node checks it once at start, off every create's path: read only to everyone, of the runtime's size and SHA-256; its directory joins the VMM's read-only paths | [guest/README.md](../guest/README.md#the-guest-runtime) |
| `vmm.cloud_hv.guest_boot_timeout_secs` | 300 for Windows, 600 for macOS | How long the boot or the restore of a `uefi` runtime's guest may take until its agent answers, 120 to 3,600; refused without a `uefi` runtime, whose guests have `lifecycle.guest_answer_timeout_secs`. A boot ends at this or at its start's own deadline, whichever is first, and the error names this setting where it was this. On a node's own API it is also added to the minute a create waits by default. A cell whose nodes run such guests also needs `placement.create_wait_timeout_secs` of 360 for Windows and 600 for macOS: it bounds their creates and the boot of a startup build | [guest/linux-agent.md](../guest/linux-agent.md) |
| `snapshot.disk_object_compression` | `lz4` (`lz4`, `none`) | Disk-layer encoding when an operation names none; resolved at admission and recorded | [artifacts/formats.md](../artifacts/formats.md), [artifacts/encode.md](../artifacts/encode.md) |
| `template.artifacts.<name>` | — | Node-configured template: `backend` (concrete), `remote_rootfs.manifest_path` (absolute; content read once at registration), `mounts`, `scratch_disks` (up to four `{size_bytes, fs}`, whose bases the node builds at its start), `start` (public start shape, `readiness {period_ms 200, timeout_secs 60, probe}`) | [control-plane/templates.md](../control-plane/templates.md) |
| `template.startup_settle.commands`, `command_budget_ms`, `wait_ms` | `[["ls","-al","/"]]`, 5,000, 3,000 | The startup settle's commands and bounds | [control-plane/templates.md](../control-plane/templates.md) |
| `network.native.policy_directory` | `<system_dir>/network-policies` | Directory of the compiled policy objects and bindings the node keeps | [node/network/enforcement.md](../node/network/enforcement.md) |
| `network.native.mtu` | 1,500 | Guest link and TAP MTU | [node/network/README.md](../node/network/README.md) |
| `network.default_policy` | unset | The inline policy document of the network a standalone create that names none runs under (native egress, adapter profile 1, `http_tls_sni`); the startup build boots under it too. Absent: an empty selection. A table that is no policy document refuses the start | [contracts/api/sandboxes.md](../contracts/api/sandboxes.md) |
| `network.probes.{ipv4_endpoint,ipv6_endpoint}` | unset | A TCP endpoint per address family: the family is reached while a connection to it opens. Unset, it is reached while the host has a route out over it | [node/network/README.md](../node/network/README.md) |
| `classes.<class>.limits.{disk_mib_per_sec,disk_iops,egress_mbit_per_sec,egress_packets_per_sec,burst_secs}` | rates unset (unlimited), `burst_secs` 30 | Standalone per-vCPU ceilings (n vCPUs get n×), each at least 1 and with a bucket (rate × 1,024 vCPUs × burst) that fits 64 bits; buckets start full; a managed node refuses rates here; Cloud Hypervisor applies none and refuses them | [vmm/jail.md](../vmm/jail.md) |
| `classes.<class>.limits.{new_flows_per_sec,open_flows}` | unset: 512, and 4,096 or what one sandbox can get of an egress worker where that is less | The most a standalone create may ask for in `limits.flows`, whatever its vCPUs: 1 to 512, and 1 to one worker's part of a sandbox and its common half (6,528 at the defaults). A managed node refuses them here: the API server's classes hold them, and the node refuses only what its workers cannot give | [node/network/enforcement.md](../node/network/enforcement.md#the-hubs-packet-path) |
| `remote_block.sparse_cache_dir` | `<system_dir>/sparse-chunks` | Sparse chunk cache; `remote_memory.sparse_cache_dir` shares it | [artifacts/remote-reads.md](../artifacts/remote-reads.md) |
| `remote_block.sparse_cache_max_bytes` | 0 = min(fs/10, 32 GiB) | Bytes the sparse chunk cache may hold beside the hot entries, which `hydration.hot_budget_bytes` bounds | [node/disks/roots.md](../node/disks/roots.md) |
| `remote_block.playback`, `playback_budget_mib` | `on`, 0 = 1,024 | Whether a start plays back the first reads recorded of the disk and images whose devices it founds, and the most of each | [node/disks/README.md](../node/disks/README.md) |
| `remote_block.realizations` | `["served","assembled"]` | Standalone default realization set; served where both are allowed and the node serves; never empty | [node/disks/roots.md](../node/disks/roots.md) |
| `remote_block.serve_overlay_startup_builds`, `serve_held_images` | false | A startup build over a DAX-mapped lower boots a flat copy of its writable disk, and a start whose template the node holds lays its delta over a file. A served root for a boot is not built: the node refuses `true` | [node/disks/roots.md](../node/disks/roots.md) |
| `remote.startup_floor`, `memory_fill_floor`, `disk_fill_floor`, `publish_floor` | 0 = 8, 0 = 64 or what the budget leaves, 0 = 1, 0 = 1 | The scheduler's class floors; together at most `remote.background_budget` | [artifacts/remote-reads.md](../artifacts/remote-reads.md) |
| `remote.startup_floor_follows`, `floor_window_ms`, `floor_hold_ms`, `floor_raise_percent`, `floor_queue_percent`, `floor_cut_percent` | true, 5,000, 2,000, 125, 300, 50 | The floors' adaptation (raise, hold and cut) | same |
| `hydration.dirs` | `hydrated/` in each data directory | Store directories, one per filesystem | [node/remote-process.md](../node/remote-process.md) |
| `hydration.max_bytes` | 0 = min(fs/4, 1 TiB) | Bytes the hydration store may hold, beyond objects a running guest reads | same |
| `hydration.automatic` | true | Fill each running guest's chains; off, they are left to their origins | same |
| `hydration.max_fills` | 8 | Fills of memory chains at once, and as many of disks and images | same |
| `hydration.disk_delay_secs` | 30 | How long the disk of a running guest waits before its fill | same |
| `hydration.hot_memory_cap_bytes`, `hot_disk_cap_bytes` | 128 MiB, 128 MiB | The most bytes one hot fill warms of a memory chain's plan, and of a disk chain's read record | same |
| `hydration.hot_image_cap_bytes` | 256 MiB | The most bytes one hot fill warms of an overlay image's recorded first reads | [node/remote-process.md](../node/remote-process.md#hot-data) |
| `hydration.hot_budget_bytes` | 10 GiB | The bytes the hot entries may hold in the sparse cache | same |
| `hydration.hot_idle_days` | 10 | Days a hot entry stays while its template does not start | same |

### Storage

| Key | Default | Page |
|---|---|---|
| `node.system_dir` | `/var/lib/agentrun` | [node/README.md](../node/README.md#files-and-directories) |
| `node.data_dirs` | `[node.system_dir]` | [node/disks/roots.md](../node/disks/roots.md#data-directories) |
| `capacity.disk.usage_refresh_secs` | 5 | [node/disks/roots.md](../node/disks/roots.md#the-disk-measurement) |
| `capacity.disk.volumes` | One `mixed` volume, the filesystem of the first data directory | [node/admission-and-capacity.md](../node/admission-and-capacity.md#what-a-node-sells) |
| `capacity.disk.evict_above`, `evict_to`, `high_above`, `refuse_above` | 0.85, 0.75, 0.90, 0.95 | [node/disks/roots.md](../node/disks/roots.md#accounting-by-filesystem) |
| `capacity.disk.node_reserve_mib` | 0 (a twentieth, at most 16 GiB) | The same |
| `--call-threads`, `--call-queue` (the control store's flags, not the node's); built in: a call's deadline, a transaction's reruns and the first pause | 16, 4,096; 10 s, 4, 5 ms | [control-plane/store.md](../control-plane/store.md) |
| `remote_block.max_pending_cuts`, `remote_block.max_pending_cut_bytes` | 4, 8 GiB | [node/disks/chains.md](../node/disks/chains.md#the-persistent-root-disk-checkpoint) |
| `artifact_storage.origin.part_bytes`, `max_concurrent_parts`, `request_timeout_secs` (an `s3` origin) | 0 = 16 MiB, 0 = 4, 0 = 60 | [artifacts/publication.md](../artifacts/publication.md#uploads) |

### Network

| Key | Default | Page |
|---|---|---|
| `network.native.enabled`, `guest_profile` | `false`, `dual-stack` | [node/network/README.md](../node/network/README.md#settings) |
| `network.native.ipv4_cidr`, `ipv6_cidr`, `guest_ipv4_cidr`, `guest_ipv6_cidr` | `10.240.0.0/16`, `fd42:7362:6e61::/48`, `169.254.0.20/30`, `fd42:7362:6e62:ffff::/126` | The same |
| `network.native.net_uid`, `control_uid`, `marks`, `claim_directory` | — (required with native networking) | [node/network/enforcement.md](../node/network/enforcement.md#claim-and-ledger) |
| `network.native.hub.flows_per_second`, `flow_burst` | 500, 2,000 | [node/network/enforcement.md](../node/network/enforcement.md#the-hubs-packet-path) |
| `network.native.workers.*` | 50 executions a group, 256 processes, 12,800 flows, 1,024 a sandbox, 2,560 MiB | [node/network/egress-workers.md](../node/network/egress-workers.md#resource-limits) |
| `network.native.trusted_direct` | Empty. TCP that the kernel forwards past the egress workers, each a network with its ports (`10.20.0.0/16:443,9000-9003`), for sandboxes whose policy permits all of it | [node/network/enforcement.md](../node/network/enforcement.md#trusted-direct-routes) |
| `network.deny_always_file`, `internal_allow_file` | — | [node/network/enforcement.md](../node/network/enforcement.md#the-deny-set) |
| `network.nat64` | Empty: `64:ff9b::/96` alone | [node/network/enforcement.md](../node/network/enforcement.md#the-deny-set) |
| `network.ingress.*` | `127.0.0.1:8443`, `loopback-cleartext` | [node/network/ingress.md](../node/network/ingress.md#settings) |
| `network.audit.file`, `rotate_mib`, `queue_records`, `keep_mib`, `keep_days` | absent, 64, 8,192, 4,096, 7 | [node/network/egress-workers.md](../node/network/egress-workers.md#egress-audit) |
| `pool.slot.low_watermark`, `high_watermark`, `refill_workers`, `inline_builds` | 1,024, 2,048, 8, 8 | [node/network/topology.md](../node/network/topology.md#the-slot-stock) |

### Retention and the create wait

| Key | File | Default | Page |
|---|---|---|---|
| `lifecycle.terminal_retention_secs` | Node | 86,400: an ended row, a finished node operation and its key | [node/store.md](../node/store.md) |
| `lifecycle.max_create_budget_secs` | Node | 3,600: the longest budget a create may ask for | [lifecycle/create.md](../lifecycle/create.md) |
| `lifecycle.create_operation_lifetime_secs` | Node | 3,600: bounds a create's `not_after` and how long a cancel record is kept | [lifecycle/create.md](../lifecycle/create.md) |
| `placement.create_wait_timeout_secs` | API server | 60, 1 to 1,800: how long a create may wait for a node and a guest. What its start is known to need comes on top, and both are the default and ceiling of `timeout_secs` | [contracts/api/sandboxes.md](../contracts/api/sandboxes.md) |
| `api_server.default_network` | API server | Absent: `native` egress, adapter profile 1, inspection `http_tls_sni`, an empty policy. A table with a create's `network` fields, checked at start; it names no policy version, since one belongs to one tenant. **Every API server of a cell must hold the same value**: the log states it at the start, and `agentrun_create_defaults_fingerprint` differs between replicas that do not. Its egress mode and adapter profile are part of every warm key: a change makes the stock of each profile stale, and the warm controller replaces it | [contracts/api/sandboxes.md](../contracts/api/sandboxes.md#create) |
| `placement.create_return_margin_ms`, `placement.create_return_margin_from_ms` | API server | 1,000, 3,000 | [lifecycle/create.md](../lifecycle/create.md) |

A finished cluster operation and its key are kept for 7 days, which is no setting ([control-plane/store.md](../control-plane/store.md#retention)).

### Migration

Migration settings have **no code defaults**: a node or an API server that enables moves names each, and these start values are design goals, not measured.

| Key | Start value | Meaning |
|---|---|---|
| `migration.deadline_secs` | 600 | How long a migration is observed before the admin worker looks at it |
| `migration.stop_timeout_secs` | 120 | The source's stop |
| `migration.restore_lease_secs` | 120 | The target's restore lease |
| `migration.retry_attempts`, `retry_window_secs` | 3, 600 | Retries of a failed move |
| `migration.rounds`, `round_residual_mib`, `round_residual_ms`, `rounds_secs` | 8, 32, 200, 30 | Memory rounds of a running move: at most 32 rounds; with one or more, 1 to 65,536 MiB, 1 to 60,000 ms and 1 to 600 s |
| `migration.hold_margin_secs` | 180 | The target's hold of room beyond the deadline; the two together at most 86,400 |
| `replica.rounds_at_once`, `busy_cpu_permille`, `start_deferral_secs` | 2, 10, 30 | Protection rounds, of the guest's CPU use and not the node's. A node names all three or none; with none its rounds run by these values |

[lifecycle/migration.md](../lifecycle/migration.md) owns their semantics.

## Tuning a setting

The defaults are where a team starts: [inventories/settings.md](../inventories/settings.md) labels each as a sandbox-lab
measurement or a design goal, and states what happens at its saturation. A setting changes by this procedure:

1. Name the claim the change serves and the benchmark of [implementation/benchmarks.md](../implementation/benchmarks.md#catalog)
that measures it. A setting no benchmark measures changes only for a correctness reason, recorded with the change.

2. Change one setting, on one node class, in the configuration file, and run `--check` against the binary that will read it: a
value out of range or a combination the rules above refuse never reaches a node.

3. Run the benchmark as A/B in turns against the current value on an `exclusive` host
([implementation/benchmarks.md](../implementation/benchmarks.md#ab-in-turns)), with the sample count its row names.

4. Keep the change only where the difference exceeds the population's noise floor on that host, and no other row of the same run
got worse by more than its floor. Record the result as a measurement with its revision, host and workload.

5. Roll it out as a configuration change ([operations/upgrades.md](upgrades.md)): a node reads its file at start, so a node takes
the value at its next restart.

## A host with 1,000 sandboxes and more

At the defaults a host of 499 GiB sells 779 sandboxes of 2 vCPUs and 4 GiB. What a node sells of memory is what the host has, less 2,048 MiB
held back and 4,608 MiB of its own components, times `capacity.memory.overcommit`; such a sandbox is charged 4,096 MiB and 135 MiB of overhead
times the same factor, since its overhead is resident whatever the guest touches ([node/admission-and-capacity.md](../node/admission-and-capacity.md#what-a-node-sells)).
Computed for that host: 779 at a factor of 8, 1,289 at 16, the most, and 15.26 for exactly 1,250. Its 240 CPUs at a factor of 20 carry
2,350 and never bind here. Evidence (sandbox-lab): with the first three settings below, 1,250 such sandboxes ran on this host at once.

| Setting | Value | Why |
|---|---|---|
| `capacity.memory.overcommit` | 16.0 | 8, the default, stops at 779. A factor above 1 needs `machine.balloon_free_page_reporting`, which is on |
| `capacity.disk.overcommit` | 4.0 | 1,250 writable roots of 8 GiB need a volume of 2,960 GiB at 4 and of 5,901 GiB at 2 |
| `network.native.workers.spare_groups` | 30 | A burst of 1,250 needs 25 groups of 50 at once, and the sandboxes being replaced a few more. 0 keeps 21 at the default restores |
| `node.max_concurrent_restores` | 1280 | More restores than this at once are refused, for their callers to try again |
| `node.lanes.starts` | 256 | How many starts run at once; 0 takes it from the host's CPUs, 32 to 256 |
| `admission.max_network_slots` | 4096 | The default: at least the sandboxes of the host |
| `node.placement.worker_queue_capacity` | 1024 | Only where one scheduler sends more than 496 creates at once |
| `capacity.components.remote.memory_mib` | 6144 | Only where many distinct checkpoints restore at once ([architecture/budgets.md](../architecture/budgets.md#remote-process)). The unit's `MemoryMin` becomes `6G` in the same change, or the node does not start. It costs 5 sandboxes of the 1,289 |

- **The addresses.** Each slot, each VMM process in stock and the uplink take a pair of `network.native.ipv4_cidr`. 4,096 slots beside a stock
  of 2,048 processes are 6,145 pairs, which a `/18` holds and a `/19` does not; the node checks it at its start.
- **Room for what ends.** A sandbox stays charged until its VMM exited, since the process still holds its memory. Creates that replace
  sandboxes at the ceiling are refused meanwhile. Leave 3 % of the ceiling free, 39 places of 1,289, and 5 % where many are replaced
  within a second. `agentrun_exit_release_seconds` is the time from an end's commit to its room.
- **What the stocks hold.** At their low marks, before the first create: 1,024 VMM processes 2.5 GiB (Firecracker) or 2.9 GiB (Cloud Hypervisor), the
  cgroup leaves they stand in up to 0.9 GiB, 1,024 network slots 0.12 GiB, 256 ublk devices started ahead 0.4 GiB
  ([architecture/budgets.md](../architecture/budgets.md#per-sandbox)). A node that stocks both VMMs holds 5 to 7 GiB, and its ledger does not know
  of it: the admission by measured memory does. A burst fills the processes and slots to their high marks, twice the low ones, for 300 s.
  A node that never sees bursts can halve the marks of both.
- **The factor 16 sells memory that the host does not have.** It holds while the sandboxes rest or wait, as agents' sandboxes mostly do. Commands that keep
  every sandbox at work fill the host's memory, and the node then refuses creates by the host's pressure
  ([node/admission-and-capacity.md](../node/admission-and-capacity.md)).

## The control plane files

| File | Sections | Page |
|---|---|---|
| API server | `api`, `tls`, `classes`, `api_server`, `placement`, `store`, `redis`, `ticket`, service tokens, `metrics` (`exit_snapshot`, `exit_file`, `periodic`), `e2b`, `tenants`, `nodes` | [control-plane/api-servers.md](../control-plane/api-servers.md#configuration), [control-plane/scheduling.md](../control-plane/scheduling.md#settings) |
| Admin worker | `lease_ttl_secs`, `interval_secs`, `warm_interval_secs`, `call_timeout_secs`, `start_timeout_secs`, fork child concurrency and deadline, tombstone pruning, API server URLs, where the nodes may be, token files | [control-plane/workers.md](../control-plane/workers.md) |
| Collector | `store_url`, `store_token_file` and `node_control_token_file` (required), `store_transport` (by the URL's scheme; `trusted-proxy` for cleartext off the host), `mode` (`dry_run`), `interval_secs` (600), `lease_ttl_secs` (60; 3 to 300 and above the call timeout), `min_object_age_secs` (86,400), `max_candidates` (10,000; at most 50,000), `call_timeout_secs` (20), `delete_concurrency` (16), `node_concurrency` (16), `[node_addresses]` (`require_tls`, by the transport of the store; `allowed_cidrs`, none; `require_name`, `false`), `[origin]`, `[metrics]`, `[tls]` (needed for an https store); flags `--config`, `--check`, `--worker-id` (required to run), `--once`, `--metrics-listen` (`127.0.0.1:2673`; `[metrics]` has `listen`, `token_file` and `open`), `--install-secrets` with `--into` | [artifacts/collection.md](../artifacts/collection.md) |
| Operator (flags) | `--api-url` and `--token-file` (required), `--api-transport` (by the URL's scheme; `trusted-proxy` for cleartext off the host), `--api-ca-file` (none: the host's roots), `--namespace` (`POD_NAMESPACE`, else `default`), `--call-timeout-secs` (120; 1 to 3,600: the longest create), `--metrics-listen` (`127.0.0.1:2675`), `--metrics-token-file` or `--metrics-open` (needed off the loopback), `--print-crds`, `--check` (`--check=full` reads the files too), `--install-secrets` with `--into` | [control-plane/operator.md](../control-plane/operator.md#the-process) |
| Control store (flags) | `--listen` (`127.0.0.1:2671`), `--transport` (`loopback-cleartext`), `--tls-cert`, `--tls-key`, `--tls-ca`, `--health-listen` (none), `--lame-duck-secs` (5), `--install-secrets` with `--into`; the database (`--backend`, `--sqlite-path`, `--postgres-url-file`, `--postgres-transport`, `--postgres-ca-file`, `--postgres-schema` (`agentrun`), `--reserve-connections` (0: what others need of the server); a flag of the other backend is refused), `--replicas` (required with PostgreSQL), `--call-threads` (16), `--call-queue` (4,096), `--max-connections` (4,096; the next one waits to be accepted), `--max-open-operations` (256 for each tenant, 1 to 1,024), the toolkits that every node holds (`--max-pushed-toolkits-per-tenant` 8, `--max-pushed-toolkits` 64, `--max-pushed-toolkits-mib` 16,384), the role token files `--api-server-token-file`, `--admin-worker-token-file`, `--collector-token-file` and `--scraper-token-file` (the last two only where the role has a caller; one token to a line), `--metrics-exit-file` (none), `--metrics-file` (none) every `--metrics-file-interval-secs` (60, at least 10), `--log-json`, `--check` | [control-plane/store.md](../control-plane/store.md) |
| Desktop gateway | Listeners, the page and its origin, owner endpoints or the cell's node table, the owners' CA, trusted proxies, bounds, times. It holds no secret | [control-plane/desktop-gateway.md](../control-plane/desktop-gateway.md#settings) |
| Public ingress | Listener, ticket keys, metadata key, bounds, SDK domain, API server endpoints, node table, `metrics` (`exit_snapshot`, `exit_file`, `periodic`) | [control-plane/ingress.md](../control-plane/ingress.md#settings) |
