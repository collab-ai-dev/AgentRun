# Release phases

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The releases from the first usable one to the final target, what each adds, and what each needs from its hosts |
| Owner area | product |
| Depends on | [product/capabilities.md](capabilities.md), [implementation/milestones.md](../implementation/milestones.md) |

## Releases

| Release | Name | Adds | Host needs |
|---|---|---|---|
| R1 | Standalone Linux node | A node that serves its own tenants: boot, restore, warm stock, pause, resume, snapshot, fork and rollback on one node, resize, local copy-on-write disks, layered memory, native networking with kernel-enforced egress policy, owner ingress with tickets, templates built from OCI images, the public API, the Rust SDK and the command line, on Firecracker | Linux with KVM, ext4, the kernel features of [vmm/host-qualification.md](../vmm/host-qualification.md) |
| R2 | Managed cell | The control plane (API servers, PostgreSQL control store, Redis derived state, admin worker, collector), scheduling and the fact plane, the remote process with ublk devices and fills, portable artifacts and publication, archive and archived resume, fork across nodes, peers, the public ingress, the E2B facade, registered templates and distribution, warm profiles, toolkits and exports, live mounts, rate limits, the Kubernetes operator | Adds `ublk_drv`, a durable origin (S3-compatible), PostgreSQL, Redis |
| R3 | Mobility and protection | Running and paused migration, evacuation, periodic protection and host-loss recovery, the Cloud Hypervisor backend, PVM hosts | Adds the Cloud Hypervisor build; PVM hosts carry the `kvm_pvm` module |
| R4 | Other guests and the sentry | Windows, macOS and Android guests, their desktop services, the desktop gateway, the sentry with the address space switcher, `sentry-oci` | macOS: Cloud Hypervisor with the macOS device changes; the sentry: a guest kernel with the switcher |

The final target is R1 to R4 together ([product/capabilities.md](capabilities.md)). The first usable
release is R1. Each release is complete in itself: it has its acceptance scenarios and its benchmarks
([implementation/milestones.md](../implementation/milestones.md)).

## Compatibility across releases

- A release changes contracts only as [contracts/README.md](../contracts/README.md#versioning) allows.

- A node store and a control store of another layout are refused; an upgrade that changes a layout
drains the node or rebuilds the store ([operations/upgrades.md](../operations/upgrades.md)).

- A checkpoint restores on a node only where the node speaks its agent's wire major, reads its VMM
restore format and qualified its CPU template.
