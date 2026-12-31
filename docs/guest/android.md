# Android guests

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. No drill of it has run with an Android image in this repository yet: every statement here is what the code and its unit tests hold. |
| Scope | What an operator makes and sets for Android guests: the kernel, the template, the node, and in a cell the registration; how a caller reaches Android; what an Android sandbox does not do; the drills |
| Owner area | guest |
| Depends on | [guest/linux-agent.md](linux-agent.md#android-mode), [guest/boot-contract.md](boot-contract.md), [node/network/README.md](../node/network/README.md), [control-plane/templates.md](../control-plane/templates.md) |

An Android guest is a Redroid userspace of a 64-bit image under the Linux agent, in a VM of Firecracker on an x86_64 host with
hardware virtualization. A node boots guests of one system, so Android guests have nodes of their own. The agent's side is in
[linux-agent.md](linux-agent.md#android-mode).

## The kernel

```sh
scripts/guest/build-kernel.sh --recipe android-x86_64 --source LINUX --out DIR
```

`LINUX` is a checkout of the guest kernel at the recipe's pin, of the 6.18 line alone. The node reads the kernel's configuration at its start and does not start with one that
lacks `ANDROID_BINDERFS`, `MEMFD_ASHMEM_COMPAT` or `BLK_DEV_WRITE_MOUNTED`. A node of PVM hosts boots no Android.

## The template

The operator brings the image as an OCI layout pinned by digest; no script of this repository pulls one.

```sh
agentrun-oci-template --layout LAYOUT --size 8G --output TEMPLATE
agentrun-remote-image encode-overlay --layer TEMPLATE/LAYER... --upper TEMPLATE/UPPER --out OBJECTS --tenant TENANT \
  --runtime '{"platform":{"os":"android","architecture":"x86_64"},"boot":{"kind":"linux_kernel"}}'
```

`agentrun-oci-template` prints a report that names the layers, the upper and, over two layers or more, their image of metadata, which
the encoder takes as `--metadata`. Android keeps all of `/data` on the upper, so its size is
what a sandbox can hold. The runtime is written into the root's document, which its manifest names by digest: it cannot be changed
at the registration.

On one node, the node file declares the template by its manifest (`template.artifacts.<name>.remote_rootfs.manifest_path`). In a cell
the operator publishes the objects (`agentrun-remote-image publish --backend firecracker`) and registers what that prints with
`PUT /v1/templates/{owner}/{name}`. The version pins the active tools release's `plain` Linux drive and no kernel.

## The node

```toml
[vmm.firecracker]
kernel = "/usr/lib/agentrun/vmlinux-android"

[vmm.firecracker.runtime.platform]
os = "android"
architecture = "x86_64"

[vmm.firecracker.runtime.boot]
kind = "linux_kernel"
```

| `network.native.guest_profile` | The operator also sets |
|---|---|
| `dual-stack`, `ipv4-only` | Nothing |
| `ipv6-only` | `guest_ipv6_cidr`, a `/126` of the operator's own global addresses, and an IPv6 `dns_resolver`; the node file is refused without either |

Placement sends an Android template to such a node only, and no other start.

## Starts

A cold boot answers once Android reports its boot complete and has its network, for which it has 180 s after its agent's answer and
no longer than the create's own wait. A startup snapshot is taken at that point, so a create that restores it waits for no boot. An
operator who offers Android builds the snapshot with the version (`POST /v1/templates/{owner}/{name}/startup`) and lets callers create from it.

## Commands in Android

A command of the exec API runs beside Android, in the agent's own namespaces. To run one in Android:

```sh
/run/agentrun-tools/bin/agentrun-agent --android-exec -- /system/bin/sh -c 'getprop sys.boot_completed'
```

`screencap -p` writes a screenshot to its output, and `input tap X Y` touches the screen, both through the same prefix. The file API reads
and writes the agent's view: what Android itself mounts, it does not see.

## What an Android sandbox does not do

| Asked | Answer |
|---|---|
| A pause with `retention: archived`, a move, a replica | `unsupported_combination`: the sandbox stays on its node and does not survive that node's loss |
| A pause that names no retention, or an expiry's | It rests on its node, whatever the tenant's archive policy ([contracts/api/sandboxes.md](../contracts/api/sandboxes.md)) |
| A filesystem-only pause, a disk snapshot, a template of the running sandbox, a rollback | `unsupported_combination` |
| An application that the template starts, warm stock, mounts, data disks, a resize, an environment | `unsupported_combination` |
| A named POSIX user, a 32-bit image, a GPU | Not there |

## Drills

`scripts/android-acceptance.sh` runs a node of its own over each image it is given: boot, egress, refusals, pause, fork and the startup
snapshot. `scripts/managed-cell-acceptance.sh --android-kernel VMLINUX --android-oci LAYOUT` runs a cell of one Linux and one Android node:
placement by system, Android through the data plane, each refusal, the snapshot, and pauses that rest on the node. Both are items of
`scripts/regression.sh` (`android`, `cell-android`), which reports them as not run where it is given no Android kernel and image.
