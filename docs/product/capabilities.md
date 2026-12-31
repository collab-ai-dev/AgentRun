# Capability matrix

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The capabilities of the AgentRun final target, the release that first carries each, and every capability excluded from the final target with its reason |
| Owner area | product |
| Depends on | [product/releases.md](releases.md), [inventories/capabilities.md](../inventories/capabilities.md) |

## Final target

The final target holds every capability below. [inventories/capabilities.md](../inventories/capabilities.md)
maps each sandbox-lab package, unit, manifest, image, contract and issue to these rows.

| Capability | First release | Page |
|---|---|---|
| Standalone node: create by boot and by restore, warm stock and take, kill, TTL and expiry | R1 | [lifecycle/create.md](../lifecycle/create.md) |
| Local pause, local resume, own pause (expiry, idle), touch, traffic resume | R1 | [lifecycle/pause-resume.md](../lifecycle/pause-resume.md) |
| Snapshot, fork on one node, rollback | R1 | [lifecycle/snapshot-fork.md](../lifecycle/snapshot-fork.md) |
| Resize of vCPUs and memory | R1 | [lifecycle/resize.md](../lifecycle/resize.md) |
| Firecracker backend with its carried changes | R1 | [vmm/firecracker.md](../vmm/firecracker.md) |
| Local copy-on-write disks, holds, folds, rebases, multi-disk delta roots | R1 | [node/disks/README.md](../node/disks/README.md) |
| Layered memory, run tables, piecewise mapping, capture by pagemap and dirty log | R1 | [node/memory/README.md](../node/memory/README.md) |
| Linux guest profile: boot contract, tools drive, guest agent, hooks, environment, application supervision, memory guard, reclaim, diagnostics | R1 | [guest/linux-agent.md](../guest/linux-agent.md) |
| Native networking: hub namespace, slots, kernel-enforced egress policy, egress workers, owner ingress, tickets | R1 | [node/network/README.md](../node/network/README.md) |
| Template builds from OCI images on a node; the standalone template catalog | R1 | [artifacts/template-images.md](../artifacts/template-images.md#builds) |
| Publication of a running sandbox as a template version, with or without its source's memory | R2 | [artifacts/template-images.md](../artifacts/template-images.md#layers-from-a-sandbox) |
| Public API on a standalone node, Rust SDK, command line | R1 | [contracts/api/README.md](../contracts/api/README.md) |
| Managed cell: API servers, control store (PostgreSQL), derived state (Redis), admin worker, scheduler and placement, fact plane | R2 | [control-plane/README.md](../control-plane/README.md) |
| Remote process: served memory and roots, ublk devices, fills, publication, peers; an R1 node runs without it ([node/README.md](../node/README.md#processes)) | R2 | [node/remote-process.md](../node/remote-process.md) |
| Portable artifacts, encode, publication, collection with fenced deletes | R2 | [artifacts/README.md](../artifacts/README.md) |
| Archive and archived resume; kept copies; fork across nodes | R2 | [lifecycle/archive.md](../lifecycle/archive.md) |
| Public ingress, owner resolution after a move | R2 | [control-plane/ingress.md](../control-plane/ingress.md) |
| E2B facade for `e2b==2.26.0` | R2 | [contracts/e2b-facade.md](../contracts/e2b-facade.md) |
| Registered templates, versions, startup checkpoints, distribution, warm profiles, frozen stock | R2 | [control-plane/templates.md](../control-plane/templates.md) |
| Toolkits, exports, the read-only NFSv3 server over EROFS | R2 | [node/toolkits-and-exports.md](../node/toolkits-and-exports.md) |
| Disk versions: versions of a data disk and of the root taken while the guest runs, clones from a version, rules and space, durable versions | R2 | [node/disks/versions.md](../node/disks/versions.md) |
| Live mounts through CSI-backed providers; the node's own S3 mount server for drills | R2 | [node/mounts.md](../node/mounts.md) |
| Tenant usage and diagnostics reads | R2 | [contracts/api/sandboxes.md](../contracts/api/sandboxes.md#usage-and-diagnostics) |
| Per-tenant rate limits | R2 | [control-plane/api-servers.md](../control-plane/api-servers.md#rate-limits) |
| **Kubernetes operator** with its manifests | R2 | [control-plane/operator.md](../control-plane/operator.md) |
| Running and paused migration, evacuation | R3 | [lifecycle/migration.md](../lifecycle/migration.md) |
| Periodic protection and host-loss recovery | R3 | [lifecycle/protection-and-host-loss.md](../lifecycle/protection-and-host-loss.md) |
| Cloud Hypervisor backend with its carried changes | R3 | [vmm/cloud-hypervisor.md](../vmm/cloud-hypervisor.md) |
| Hosts without hardware virtualization (PVM) | R3 | [vmm/host-qualification.md](../vmm/host-qualification.md#hosts-without-hardware-virtualization) |
| Windows guests and their desktop service | R4 | [guest/windows.md](../guest/windows.md) |
| **macOS guests** with their desktop (screen, pointer, wheel, keys, accessibility) | R4 | [guest/macos.md](../guest/macos.md) |
| **Desktop gateway** (browser RDP bridge) | R4 | [control-plane/desktop-gateway.md](../control-plane/desktop-gateway.md) |
| Android guests (a mode of the Linux agent) | R4 | [guest/linux-agent.md](../guest/linux-agent.md#android-mode) |
| **Sentry** (user-space guest kernel) with the address space switcher | R4 | [sentry/README.md](../sentry/README.md) |
| **`sentry-oci`** (OCI runtime for containerd's runc shim) | R4 | [sentry/oci.md](../sentry/oci.md) |

Linux desktop is deferred, as sandbox-lab decided; it is not in the final target and needs no
approval. Apple's licence limit on non-Apple hosts is accepted.

## Excluded

Each row below is excluded from the final target, as sandbox-lab builds none of them; the owner approved the list on
2026-11-30. The design keeps room for each, at the cost its row names.

| Capability | Reason | Cost of including it later |
|---|---|---|
| Attribution of an intercepted flow to the guest process that opened it | Not built; deferred upstream; needs a per-flow lookup in the guest on the egress path | A guest call per intercepted flow |
| A live shared directory for a Firecracker guest | Not built; Firecracker has no virtio-fs; NFS live mounts serve the need | A VMM device and its daemon |
| Mounts of external storage products beyond the CSI and NFS providers | Not built; production providers come through CSI drivers | A provider per product |
| An outbound credential that stays on the host | Not built | A credential broker in the egress worker |
| Growing a running sandbox's writable disk | Not built; the owner ranks disk resize low | A disk resize path through the copy-on-write engine |
| IPv4 destinations from an IPv6-only node | Not built; deferred | NAT64 on the hub |
| A subscription to a sandbox's lifecycle events | Not built; operations and their event streams cover asynchronous work | A per-tenant event feed from node rosters |
| Domain rules that intercept only the domain's TCP; an egress gateway | Not built | A per-destination redirect in the kernel rules |
| Windows images from AgentRun's own base | Deferred; Windows starts from an external preinstalled base | An image pipeline |
| A Windows diagnostics route of the public API, and a console | Deferred: the SDK and the CLI collect them through exec ([guest/desktop-services.md](../guest/desktop-services.md#windows)) | A console service |
| An extension of the macOS desktop: PTY sessions, and commands in the user's session | Not built; the macOS agent runs commands as root | A per-user launch agent |
| An extension of the desktop services: a live, interactive screen beyond still images | Not built; the still screen, pointer, keys and accessibility stay in the final target | A video stream from the framebuffer |

## Scope decisions that are not exclusions

| Item | Statement |
|---|---|
| Built-in S3 mount server | In the final target for drills only; production providers come through CSI |
| SQLite control store | In the final target for development and drills only; production runs PostgreSQL |
| Simulated VMM backend | Development only |
