# Guest boot contract

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | What a node gives a Linux guest to boot and what the guest does with it: the guest kernel and its configuration, the kernel command line, the tools drive and its build checks, tools releases and pins, the boot steps of the init, the filesystems in the guest, entropy after a restore, and the agent disk of a Windows or macOS guest |
| Owner area | guest |
| Depends on | [contracts/guest-wire.md](../contracts/guest-wire.md#boot-arguments), [vmm/README.md](../vmm/README.md), [node/disks/roots.md](../node/disks/roots.md), [control-plane/templates.md](../control-plane/templates.md#tools-releases), [sentry/integration.md](../sentry/integration.md) |

## Kernel

One build script makes the kernel that Firecracker and Cloud Hypervisor guests boot. Its inputs:

1. **Source.** A git clone of the Amazon Linux kernel at the pinned tag and commit
(`kernel6.18-6.18.48-109.150.amzn2023`, the qualified guest kernel; 6.1 stays buildable), with the recipe's patch files
applied; for the PVM recipe, the PVM tree at its pinned commit. It is not a subtree of the repository.

2. **Base configuration.** Firecracker's own CI guest configuration from the pinned Firecracker tree, never the
distribution's: `resources/guest_configs/microvm-kernel-ci-<arch>-<version>.config`, then `ci.config`, then
`nvme.config`, concatenated in that order. Upstream has no 6.12 configuration, so the PVM recipe starts from the 6.18
one. This base already carries virtio vsock, mem, pmem and balloon, DAMON, memory cgroups, `VMGENID`, `CGROUP_BPF` and
`FS_DAX`.

3. **Fragment.** The changes below are appended and `make olddefconfig` resolves them.

4. **Targets.** `vmlinux bzImage` on x86_64, `Image` on aarch64.

The changes, and no others:

| Change | Reason |
|---|---|
| EROFS and overlay built in: `EROFS_FS`, `EROFS_FS_XATTR`, `EROFS_FS_POSIX_ACL`, `EROFS_FS_SECURITY`, `EROFS_FS_ZIP`, `EROFS_FS_ZIP_LZMA`, `EROFS_FS_ZIP_DEFLATE`, `OVERLAY_FS`, `EXPORTFS` | The overlay root stands on EROFS layers |
| Every 6.18 recipe: a patch of overlayfs, whose ACL calls ask the upper filesystem and not the lower one | EROFS cannot change an ACL, so `setfacl` failed on each file of the image that nothing had written yet |
| NFSv3 client and virtio-fs: `NFS_FS`, `NFS_V3`, `FUSE_FS`, `VIRTIO_FS` | Live mounts, toolkits and exports; live filesystems. NFSv3's client keeps no state with its server, so a mount survives a restore against another server |
| Cloud Hypervisor recipe: EFI, ACPI, PCI and ACPI PCI hotplug built in | The guest acknowledges a filesystem device's removal before a capture and finds the replacement at restore |
| Android recipe (6.18 only): the ashmem-compatible memfd patch, binder and binderfs, DMA-BUF heaps, sw_sync, writes to mounted block devices, PSI on, the BPF classifier, the netd netfilter and sock_diag options, an RTC, uinput, quota | An Android userspace needs each ([guest/linux-agent.md](linux-agent.md#android-mode)) |
| Every 6.18 x86_64 recipe but Android: the address space switcher patch and its option | The sentry ([sentry/switcher.md](../sentry/switcher.md)) |
| PVM recipe (6.12 only, x86_64): the PVM guest tree at a pinned commit, `KVM_GUEST`, `PVM_GUEST`, `X86_PIE`, `X86_X2APIC` on, five-level paging off | A guest of a PVM host runs its kernel in user mode under shadow paging ([vmm/README.md](../vmm/pvm.md)) |
| `BPF_JIT` and `BPF_JIT_ALWAYS_ON` in every recipe | Each seccomp filter runs as compiled code; no interpreter |
| `INIT_STACK_ALL_ZERO` on and `INIT_STACK_NONE` off in every recipe | Every stack variable of the kernel starts at zero, so no system call leaks or uses what an earlier call left on the stack. It is upstream's default where the compiler supports it, and the upstream configuration turns it off. It needs GCC 12 or later (with an older compiler the option does not stick, and the configuration check refuses the kernel). No argument turns it off, so no template chooses it. It adds no memory. Evidence (sandbox-lab): 1.028 times the micro calls' time natively and 1.032 in the sentry (M-165) |
| `GPIOLIB` off on x86_64 | A microVM has no GPIO controller |
| Crypto self-tests and FIPS off: `CRYPTO_SELFTESTS`, `CRYPTO_FIPS`, `CRYPTO_FIPS140_EXTMOD` off; on 6.1 and 6.12, `CRYPTO_MANAGER_DISABLE_TESTS` on | The self-tests run after the agent answers, and a startup checkpoint would catch them running; a guest cannot run in FIPS mode. Measured: a cold boot's wait for its agent 114.9 to 100.0 ms on a quiet host |

The build refuses a kernel whose resolved configuration differs from these changes. It also checks, and refuses a kernel
without, options the base configuration turns on and every guest depends on: `VMGENID` (the kernel reseeds its generator as
a restored guest resumes, [Entropy](#entropy-after-a-restore)), `CGROUP_BPF` (the SDK daemon's metadata address),
`DAMON`, `DAMON_PADDR`, `DAMON_SYSFS`, `DAMON_RECLAIM` and `PAGE_REPORTING` (a guest without one runs, and never gives memory
back to its host), and `PTP_1588_CLOCK` with the `NET_PTP_CLASSIFY` it selects. The PTP classifier is the first BPF program every guest compiles,
at boot, so it makes the JIT's 2 MiB pack before any startup snapshot; without it, each restored guest would make its own
2 MiB pack at its first filter. `PTP_1588_CLOCK` also carries the host clock device a tenant's clock daemon may read.
`INIT_STACK_ALL_ZERO` needs GCC 12 or later; an older compiler leaves it off and the check refuses the kernel. Each recipe has a digest of its inputs; a patch changes the digest of each recipe
that applies it.

**Each kernel ships with its attestation** `<kernel>.manifest`: `schema_version=1`, `kernel_sha256`, `kernel_release`,
`recipe_sha256`, `config_sha256`, `switcher_revision` (the switcher patch's interface revision, or `none`) and `virt` (the kind of node it boots on:
`pvm` for the PVM recipe, `hardware` for every other), from which a tools release takes the kernel's kind. At start a
node reads the attestation beside each linked backend's kernel: a `kernel_sha256` that does not match the kernel's bytes, or
a malformed revision, fails the start; a revision that differs from the configured drive's sentry revision is logged, and a
sentry start of a node-configuration template on that backend is refused as infeasible.

## Kernel command line

| Part | Rule |
|---|---|
| Base | `vmm.firecracker.boot_args`, `vmm.cloud_hv.boot_args`; must not name an argument the driver renders ([contracts/guest-wire.md](../contracts/guest-wire.md#boot-arguments)) or `pci=`; checked at node start. Default on both backends: `console=off reboot=k panic=1 i8042.dumbkbd no_timer_check noreplace-smp raid=noautodetect audit=0 quiet`. The root is the driver's: Firecracker appends ` root=/dev/vda ro` for its root drive, and on Cloud Hypervisor the driver appends ` root=/dev/vda ro`, as Firecracker's does, before `init=`, after dropping every `root=`, `rootflags=`, `ro` and `rw` the base names (a base written for an earlier node, which named `root=/dev/vda rw`, still starts; on Firecracker the appended root, last on the line, overrides the base's). `i8042.dumbkbd` is measured: the PS/2 probe stalled the boot 508 ms, and without it an L2 boot's p50 went from 599.4 to 66.1 ms (M-96); `noaux`, `nomux` and `nopnp` were measured as no-ops and are not added. The other words are not measured one by one |
| Resizable | `maxcpus=<vcpus>` for a resizable VM: the guest brings up its size and keeps the other vCPUs it is built with offline |
| Memory grows | `memhp_default_state=online` (`online_movable` where it also shrinks) |
| Tools | `init=/agentrun/init`, `agentrun_root=`, `agentrun_disk_atime=`; for an overlay root `agentrun_lower=`, `agentrun_lower_devices=` (two or more layers), `agentrun_lower_dax=1`, `agentrun_direct=`; Android `agentrun_android=1` |
| Network | `agentrun_net_v1_*` on a fresh boot |
| DAMON reclaim | `damon_reclaim.*` with the class's age, unless the base names it: `enabled=Y`, `min_age`, `quota_ms=20`, `quota_sz=1073741824`, `quota_reset_interval_ms=500`, `wmarks_high=990`, `wmarks_mid=990`, `wmarks_low=200`, `wmarks_interval=1000000`, `skip_anon=Y`, and the monitored range spelled out to skip the PCI hole (x86_64: from 4096 to the memory size up to 3 GiB, to memory + 1 GiB up to 255 GiB, to memory + 257 GiB above; aarch64: from 2 GiB to 2 GiB + memory up to 254 GiB, to memory + 258 GiB above). The quotas and watermarks are inherited, not measured; the age is measured (M-49); a guest whose memory grows gets `agentrun_reclaim_min_age_ms=` instead, and its agent runs the reclaim |
| Page reporting | `page_reporting.page_reporting_order=` unless the base names it: `machine.page_reporting_order` (1 to 10) where the node file sets it, else the finest of 2 to 6 (blocks of 16 to 256 KiB) that fits the guest and the host. Fits: the blocks in the most memory the guest can have are at most half of the host's `vm.max_map_count`, and with the VMM's reserved mappings ([node/memory/README.md](../node/memory/README.md)) at most the whole. At the 1,048,576 of host setup: order 2 up to 8 GiB, 3 up to 16, 4 up to 32, 5 up to 64, 6 above; at the kernel's own 65,530 a guest of 4 GiB takes 6. Where none fits or the count is unknown it is 6. The other half of the count is for the hosts that restore the guest: a snapshot keeps its guest's order, so every node of a cell takes the count of host setup before one of them boots guests. Evidence (sandbox-lab): 268 of the 567 MiB a 4 GiB sandbox held after 44 minutes of heavy work were free pieces below 256 KiB. A malformed order the base names leaves the kernel's own order 9 |
| Kernel features | After the base, in this order: `mitigations=off` (guests outside the sentry only), `nowatchdog`, `selinux=0`, `debugfs=off` and, on an x86_64 node, `nopvspin`. The node adds each unless its feature of `vmm.firecracker.kernel_features` or `vmm.cloud_hv.kernel_features` (`cpu_mitigations`, `lockup_detector`, `selinux`, `debugfs`, `pv_spinlocks`) is `true`, or the base names one of its arguments. An Android guest keeps SELinux and debugfs unless told otherwise, and takes `nopvspin` as any x86_64 guest. A node of another architecture adds nothing for `pv_spinlocks`. A UEFI guest gets none. The node logs once at start what a cold-booted guest keeps of each: off, kept, named by the base, or absent on this architecture. A restored guest keeps the line it booted with |
| Sentry guest | The node drops from the base the 34 arguments the sentry owns, which the template's start decides (an entry that ends with `=` matches each value; any other matches itself and itself with `=` and a value): `aspace=`, `randomize_kstack_offset=`, `init_on_alloc=`, `agentrun_sentry_branch_barrier=`, `agentrun_sentry_userns=`, `agentrun_sentry_file_rules=`, `agentrun_sentry_tenant_root=`, `agentrun_sentry_closed=`, `agentrun_sentry_network_namespaces=`, `ia32_emulation=`, `oops=`, `transparent_hugepage=`, `transparent_hugepage_shmem=`, `transparent_hugepage_tmpfs=`, `mitigations=`, `nospectre_v1`, `nospectre_v2`, `spectre_v2=`, `spectre_v2_user=`, `spectre_bhi=`, `nopti`, `pti=`, `mds=`, `tsx_async_abort=`, `mmio_stale_data=`, `retbleed=`, `spec_store_bypass_disable=`, `nospec_store_bypass_disable`, `l1tf=`, `srbds=`, `gather_data_sampling=`, `reg_file_data_sampling=`, `spec_rstack_overflow=`, `nosmt`. It adds, in this order: `aspace=on`, `ia32_emulation=off`, `oops=panic` (a fault in the switcher must stop the guest, not leave a tainted kernel running tenant code), `transparent_hugepage=never`, `transparent_hugepage_shmem=never` and `transparent_hugepage_tmpfs=never` (the collapse and the split of huge pages are kernel code that a tenant reaches by plain memory use, and the guest's kernel is this guest's second wall; for shared memory `never`, since Linux 6.18 replaces a boot-time `deny`; the host's huge pages behind the guest's memory are not affected), `mitigations=off` unless the start's `sentry_options.cpu_mitigations`, then `agentrun_sentry_branch_barrier=on` with `indirect_branch_barrier`, `agentrun_sentry_userns=on` with `user_namespace`, `agentrun_sentry_file_rules=off` without `landlock_file_rules`, `agentrun_sentry_tenant_root=off` without `tenant_root`, `randomize_kstack_offset=on` with `randomize_kstack_offset`, and `init_on_alloc=1` with `init_on_alloc` ([sentry/README.md](../sentry/README.md#when-a-guest-runs-it), [sentry/integration.md](../sentry/integration.md#registration-and-tools-releases)). A guest outside the sentry takes none of these from its start, and its base line keeps whatever it names of them (no base may name `aspace=`) |
| Clock | No argument selects a PIT-backed clock source: a Firecracker VM has no in-kernel PIT ([vmm/firecracker.md](../vmm/firecracker.md)) |

**Why `nopvspin`.** A paravirtual spinlock waiter that spins out halts, and the holder wakes it with a kick hypercall as
it unlocks. A host KVM from Linux 6.15 clears a pending kick each time it completes an async page fault of the waiter's
vCPU, so a kick that lands between the waiter's last check and its halt is lost, and a waiter halted with its interrupts
off never runs again while its other vCPUs spin on it. A restored guest whose memory is fetched as it faults takes many
async page faults, and so does one whose pages come from a local disk. With `nopvspin` the guest kernel takes native
queued spinlocks: a waiter spins until the lock is free, and the host's pause-loop exits yield its CPU. A guest kernel
built without paravirtual spinlocks passes the word to its init as an argument, which the init does not read. A startup
checkpoint built before the node added the word keeps paravirtual spinlocks in every guest restored from it until its
template is built again. Evidence (sandbox-lab): historical measurement M-293: over 25 cells each of 5 bursts of 1,000
creates, 4 cells hung or never became ready with paravirtual spinlocks and none with `nopvspin`, and the later bursts'
usable p50 was 1,822 against 2,038 ms.

Each argument is one visible ASCII token. Firecracker holds the line in 2,048 bytes with its NUL and appends
` root=/dev/vda ro`; on Cloud Hypervisor the line holds the same root, which its driver writes. The driver bounds each
VM's line before the VM takes a process. Every virtio device is on the guest's PCI bus with MSI-X, which adds nothing to
the line.

## Tools drive

Every Linux guest boots from a **tools drive**: a read-only EROFS image, uncompressed, in 4096-byte blocks, file data
never inlined (so a guest could map its files directly), padded with zeros to whole 2 MiB. Every entry is root's,
every time 0 and the UUID fixed: the same inputs give the same bytes. It holds `/agentrun/init`, a static busybox and
its applets, `agentrun-agent`, a static bubblewrap (0.11.0 from its pinned release, linked with a shim that refuses
every capability named in `--cap-add` or `--cap-drop`; the agent passes only `--cap-drop ALL`), and optionally the SDK
daemon, the sentry and the sentry's OCI runtime. Its manifest is the attestation of
[contracts/guest-wire.md](../contracts/guest-wire.md#tools-image-attestation), written beside the image as
`<image>.manifest` in `key=value` lines.

**Build.** Every binary on the drive is static (an ELF with an `INTERP` header refuses the build); the agent is built for
`<arch>-unknown-linux-musl` with the pinned toolchain and the agent's build profile ([implementation/build.md](../implementation/build.md)).
The tree is `/agentrun/init`; `/agentrun/bin/{busybox, agentrun-agent, bwrap?, envd?, sentry?, sentry-oci?}`; the busybox
applet links `sh mount umount mkdir rmdir pivot_root cat rm ln` (a busybox that lacks one refuses the build); and empty mount
points `/dev /proc /sys /mnt/root /mnt/disk /mnt/lower`. The image is made with
`mkfs.erofs -b 4096 -T0 --all-root -U 00000000-0000-4000-8000-000000000000 -E noinline_data -L <label>`, padded with zeros to
whole 2 MiB, checked with `fsck.erofs`, and made mode 0444. The agent's bytes carry a line
`<prefix>-agent-wire-version=<major>.<minor>;` that the build reads, so the build works for an agent of another
architecture.

### Tools drive build checks

| Check | At |
|---|---|
| The agent's wire version line is read from its bytes (works for an agent of another architecture); an agent with no line is refused | Build |
| `format=tools-erofs`; `tools_version` major 2 and a layout the node boots | Node start (configured drives), every fetch (pinned images) |
| The image's bytes hash to its digest | Every fetch, before the pool takes it |
| The agent's wire major is one the node speaks | The same |
| The filesystem mounts in 4096-byte blocks | Node start |
| A plain drive carries no SDK daemon; an SDK drive carries one, of a release the node was tested with ([guest/linux-agent.md](linux-agent.md#the-sdk-daemon)) | Node start, which fails by the file's name |
| The SDK daemon of a pinned image, by the version and the commit its release names, is one the node was tested with | Before any byte is fetched |
| A start that asks for the SDK daemon has an image that holds one | Each such start, a restore's with the image its guest was booted from |
| A size of `/dev/shm` is refused on a layout whose init would leave it unbounded | Each start that names one |

### Tools releases and pins

A **tools release** is an operator's versioned set of tools images (one per system and architecture) and **guest kernels**
(at most one per backend, architecture and kind of node, at most 8: `{architecture, backend, virt, digest, size_bytes, release, switcher_revision?}`), staged, made active and retired as a row of the control store. Staging refuses an image that no guest of its system can use: a Linux guest
takes a `plain` or an `envd` drive in the `tools-erofs` format, every other guest an `agent` disk in `agent-disk-fat32` with no sentry, and an image names the version and the
commit of its SDK daemon exactly where it holds one. It refuses a kernel for hardware nodes whose switcher
revision differs from the sentry revision of a sentry drive of its architecture, a kernel for PVM nodes of another backend than Firecracker or another architecture than x86_64, and a drive that carries a sentry without its
revision. **A registered template version pins one image of a release for its life, and, for a Linux guest of Firecracker or
Cloud Hypervisor, that release's kernel for its backend and architecture for each kind of node the release serves**; every boot of the version takes them, and a node boots
the kernel of its own kind ([control-plane/templates.md](../control-plane/templates.md#tools-releases)). A release with
no such kernel cannot be pinned by such a version (`409`), and a sentry start pins only a kernel whose switcher revision is the
drive's sentry revision. Windows, macOS and Android versions pin no kernel. An Android version pins the `plain` Linux drive, whose agent has the Android
mode, and its guests boot their node's own kernel: a node refuses an Android version that names one. The node takes the image from its tools pool or fetches it from its
durable origin by digest, in one flight per digest, within a fetch budget. The push owner holds the images of every
staged and active release and those its template targets pin; once a push is taken it evicts any other image older than
an hour, except its configured drives. A guest that has the image open keeps reading it, and a restore or a cold-boot
resume whose recorded drive was evicted fetches it again by digest. So does a boot of a version the node already holds
whole: holding the version does not keep its pins in the pool, so every start checks them (one `stat` each) before its
VMM is given their paths. A node that reads no origin boots only the pins its pool holds.

A node's configuration names two drives that serve only templates of that configuration (which pin nothing): the plain
drive (`vmm.tools_drive`, required where a Firecracker or Cloud Hypervisor driver is linked) and the SDK drive
(`vmm.tools_drive_envd`, optional; a node without it refuses a cold boot whose start runs the SDK daemon). A cold boot
whose start sets `envd: true` takes the SDK drive; every other takes the plain drive. A template the node holds is registered again where the
drive of its start is another one since. At its start the node copies both drives into its tools pool, checked by digest, and its guests open the
pool's file: an operator may write a new drive over the old one while guests run, and the next start of the node takes it. A standalone node
evicts nothing from its pool, so a guest or a snapshot of an older drive still finds it. **A sandbox runs one tools image
for its life**: a checkpoint records the image's digest and its agent's wire, and a restore is given this node's copy
of exactly that image.

**Kernels** share the tools pool: fetched by digest in one flight, hashed at import, evicted as images are. A cold boot of a
version takes its pinned kernel; a restore reads none (the kernel is in the guest's memory) and lays its VM out with no kernel, never from the
kernel link of the run directory its capture recorded; a cold-boot resume takes the pinned
kernel only when its recorded drive is the pin's drive, and the node's own kernel otherwise. The drivers check that the kernel is
an immutable regular file of the recorded size, then link it into the VM's run directory (Firecracker as `vmlinux` for
`PUT /boot-source`, Cloud Hypervisor as `kernel.img`). A node's configuration templates keep the node's kernel.

## Boot steps

1. The kernel mounts the tools drive (`/dev/vda`) read-only as its root and runs `/agentrun/init`.

2. The init mounts `/proc` and `/sys` and reads its arguments.

3. **The root is an overlay root**: the init mounts the lower device as EROFS with one `device=` per layer (at most 4)
and `dax=always` for pmem images; the disk as ext4 read-write with `noinit_itable`; and an overlay with
`index=on,redirect_dir=on,xino=auto,metacopy=on,volatile` over them, with the access times `agentrun_disk_atime` names.
`volatile` sends no sync to the disk: no recovery reads what a guest's syncs would protect (a host reset ends the
guest). The init removes the marker an earlier `volatile` mount left first. The disk is a sparse image, so an inode
table its filesystem never initialized reads as zeros, and background zeroing would write blocks no trim gives back
into every guest's disk and every capture. It binds each direct subtree and refuses one that passes through a
symlink.

4. It mounts a 64 MiB tmpfs on `/run`, makes the root's `/tmp` (a directory of the disk) mode 1777, binds the drive's
`/agentrun` at `/run/agentrun-tools`, and moves the disk and the EROFS to `/run/agentrun-storage/root` and
`/run/agentrun-storage/lower`.

5. It moves `/proc`, `/sys` and `/dev`, and `pivot_root`s into the template's root.

6. It gives `/dev` devpts at `/dev/pts` (`ptmxmode=0666,mode=0620,gid=5`), a tmpfs at `/dev/shm` (a quarter of the
guest's memory, or `agentrun_dev_shm` MiB), and the links `/dev/fd`, `/dev/stdin`, `/dev/stdout`, `/dev/stderr`;
mounts cgroup2 with `favordynmods`; replaces a `/etc/resolv.conf` symlink with a file; links `/etc/machine-id` to
`/run/agentrun-agent/machine-id`. The devices and `/dev/shm` fail the boot; the cgroup2 mount, the resolver file and the
machine-ID link are best effort (a read-only root keeps what its image shipped), and the agent then refuses to start
without the cgroup hierarchy.

7. It runs `agentrun-agent --net-init`, which first sets the kernel's host name to `sandbox` on a cold boot (a restore keeps the
name its snapshot's boot gave; every Linux guest has this one name, and a sentry takes it as its own), then configures the network (rtnetlink requests, no `ip`; for IPv6, EUI-64 address generation before the
link comes up, so the link-local address follows the MAC the node gives; each gateway as a permanent neighbour
before the default route). In a sentry guest with `agentrun_sentry_userns=on` it then sets two sysctls of the guest's
network namespace, with or without a network: `net.ipv4.ip_unprivileged_port_start` to `0` and `net.ipv4.ping_group_range`
to `0 2147483647`. The namespace belongs to the guest's first user namespace, where the capabilities of a sentry in the
tenant's own user namespace do not count, so without them a tenant could bind no port below 1024 and open no ICMP echo
socket ([sentry/integration.md](../sentry/integration.md#the-user-namespace)). The first step that fails stops the rest
and fails the boot. The init then execs `agentrun-agent` as PID 1.

Every checked failure, before or after the switch, exits PID 1 with status 111, which panics the guest; the node sees a failed
start ([The init in detail](#the-init-in-detail)). The agent's own start
(cgroup, guard, DAMON, listeners) is in [guest/linux-agent.md](linux-agent.md#start).

### The init in detail

**Arguments: joiners and parse rules.** The init reads `$(cat /proc/cmdline)` split on whitespace. The init takes the last occurrence of a repeated argument; the node renders none twice. There is no quoting or escaping anywhere: each argument is one visible ASCII token.

| Argument | Rule |
|---|---|
| `agentrun_lower=<dev>` | Image 0 of the stack, the mounted (metadata or single) image: `/dev/vdX`, or `/dev/pmem0` for pmem |
| `agentrun_lower_devices=` | Images 1..n-1 of the stack (the layers beside the metadata image), device paths **joined by `,`**. Rendered only when the stack has two or more images. |
| ↳ in the init | Splits on `,`. Requires each item to be a block device. Appends `,device=<dev>` to the EROFS options in order. Refuses more than 4. |
| ↳ in the agent | Splits the same argument on `,` to fill Ready's `rootfs.lower.devices`. It keeps only devices the kernel holds (an `open(O_RDONLY\|O_EXCL)` that answers `EBUSY`) and strips `/dev/`. EROFS shows no `device=` among its mount options, so this is the only source. |
| `agentrun_direct=` | Paths **joined by `:`**. Safe because a direct path's components are `[A-Za-z0-9._-]` ([artifacts/template-images.md](../artifacts/template-images.md) holds that grammar). |
| ↳ in the init | Splits on `:` and refuses a path not starting with `/`. |
| ↳ in the agent (tenant init with userns) | Refuses an empty, `.` or `..` component |
| `agentrun_lower_dax=1` | Exactly `1`; any other value fails the boot |
| `agentrun_disk_atime=` | `noatime` or `relatime`; any other value fails. **Absent means `relatime`** in the init and the agent, the kernel's default. The node always renders it. |
| `agentrun_dev_shm=<MiB>` | Non-empty decimal digits with no leading `0`, else the boot fails. Mounted as `size=<N>m`; absent is `size=25%`. |
| `agentrun_net_v1_ipv4` and `_ipv6` | `<addr>/<prefix>,<gateway>`: `/` then `,`. IPv6 in compressed text form. Same family on both sides. Prefix at most 32 or 128. |
| `agentrun_net_v1_gateway_mac` | Six octets of exactly two hex digits, joined by `:` |
| `agentrun_net_v1_mtu` | Decimal |
| `agentrun_net_v1_dns` | One address, of a family the profile carries |
| Network rules overall | A duplicate key or an empty value fails the boot. No `agentrun_net_v1_*` argument at all means loopback only. |

The node renders the tools arguments in this order (not semantic):

1. `init=`, `agentrun_root`, `agentrun_disk_atime`, `agentrun_dev_shm`?

2. The sentry group: `aspace=on`, `ia32_emulation=off`, `oops=panic`, the three `transparent_hugepage*=never`, `mitigations=off`?, then `agentrun_sentry_branch_barrier`, `_userns`, `_file_rules` and `_tenant_root`, each where the start asks, then `randomize_kstack_offset=on`?, `init_on_alloc=1`?, `agentrun_sentry_closed`?, `agentrun_sentry_network_namespaces`?

3. `agentrun_lower`, `agentrun_lower_devices`?, `agentrun_lower_dax=1`?, `agentrun_direct`?, `agentrun_android=1`?

**The init's failure path.**

1. `PATH=/agentrun/bin`.

2. If `/dev/console` is not a character device, mount devtmpfs on `/dev`. The result is unchecked.

3. **fd 3** is chosen as follows. The probe uses `true`, because a failed redirection on `exec` ends the shell, and production runs with `console=off`.

   - `/dev/console` if `true >/dev/console` succeeds;

   - else `/dev/kmsg` if `true >/dev/kmsg` succeeds;

   - else `/dev/null`.

4. `fail <msg>` writes `<prefix>-init: <msg>\n` to fd 3 and runs `exit 111`.

   - The init is PID 1, so the kernel panics. The default line carries `panic=1 reboot=k`. The node sees a failed start.

   - This applies to **every** checked step through `--net-init`, including those after `pivot_root`: devpts, `/dev/shm`, the stream links, `mkdir /run/agentrun-agent /sys/fs/cgroup`, `--tenant-init` and `--net-init`.

5. Best effort, never failing the boot:

   - the devtmpfs mount;

   - `umount -l /run/old-root` and `rmdir`;

   - the cgroup2 mount (errors to `/dev/null`);

   - the whole `/etc` block (non-sentry only, only when `mkdir -p /etc` succeeds, all errors discarded).

6. The last line is `exec /run/agentrun-tools/bin/agentrun-agent 3>&-`, which closes fd 3. A failed exec ends PID 1 with status 126 or 127 and no message.

**Validation failures, in order.**

1. `lower_dax`, `disk_atime` and `dev_shm` values are checked as parsed.

2. `agentrun_sentry_userns=on` without `aspace=on`.

3. No `agentrun_root`.

4. The root is not a block device.

5. No `agentrun_lower`.

6. The lower is not a block device.

7. A layer is not a block device.

8. More than 4 layers.

**The steps in detail.**

1. **New root.** It is `/mnt/root`. The tree is `/mnt/root`, or `/mnt/root/run/agentrun-tenant` with the sentry.

2. **EROFS and the disk.**

   - EROFS is mounted with `ro[,dax=always][,device=<dev>…]` at `/mnt/lower`.

   - ext4 is mounted with `rw,<atime>,noinit_itable` at `/mnt/disk`.

   - Both `/mnt/disk/upper` and `/mnt/disk/work` must be directories.

   - The volatile marker is **`/mnt/disk/work/work/incompat/volatile`**, removed with `rm -rf` if present.

3. **The overlay.** `-o <atime>,lowerdir=/mnt/lower,upperdir=/mnt/disk/upper,workdir=/mnt/disk/work,index=on,redirect_dir=on,xino=auto,metacopy=on,volatile`. It is skipped under userns.

4. **Direct subtrees.**

   - The source is `/mnt/disk/direct<path>` and must be a directory.

   - Each prefix `<tree>/<c1>/…/<ck>` must not be a symlink.

   - `<tree><path>` must **already exist** as a directory; the init never creates a direct mount point.

   - The mount is `mount --bind`.

5. **Non-sentry guest.**

   - `mkdir -p` of `proc sys dev run tmp` on the new root. On a read-only root these must already exist.

   - `/run` is a tmpfs with **`mode=0755,nosuid,nodev,size=64m`**. The sentry's `/run` takes the same options; its root tmpfs is `mode=0755,nosuid,nodev,noexec,size=64k`.

   - `chmod 1777 tmp`.

6. **Tools and storage.**

   - `mkdir -p run/agentrun-tools run/old-root`.

   - `mount --bind /agentrun run/agentrun-tools`. It is read-only through the drive's read-only superblock.

   - `mkdir -p run/agentrun-storage/{root,lower}`.

   - `mount --move` of the disk, then the lower, `/proc`, `/sys`, and **`/dev` last**. Nothing may redirect to `/dev` until the switch: once devtmpfs has moved, the drive's own `/dev` is empty and read-only.

7. **Switch.**

   - `cd /mnt/root; pivot_root . run/old-root`.

   - `PATH=/run/agentrun-tools/bin`.

   - `umount -l /run/old-root; rmdir /run/old-root`.

8. **Devices.**

   - devpts at `/dev/pts` with **`nosuid,noexec,ptmxmode=0666,mode=0620,gid=5`**.

   - `/dev/shm` with **`mode=1777,nosuid,nodev,size=<25% | N m>`**.

   - Links: `/dev/fd → /proc/self/fd`, `/dev/stdin → fd/0`, `/dev/stdout → fd/1`, `/dev/stderr → fd/2`.

9. **cgroup.** `mount -t cgroup2 -o favordynmods none /sys/fs/cgroup`.

   - Why `favordynmods`: moving a process into a cgroup write-locks `cgroup_threadgroup_rwsem`. Without the flag that waits for an RCU grace period (`cgroup_attach_lock`, `percpu_down_write`, `rcu_sync_enter`).

   - With the flag, the agent's one move into `user` waits for none, and each fork pays a memory barrier on the read side.

10. **`/etc` fixes.**

   - A `resolv.conf` symlink is replaced with an empty file (`rm -f`, then `:>`).

   - `/etc/machine-id` is **always** replaced by a symlink to `/run/agentrun-agent/machine-id`.

11. **Hand-over.** The sentry guest runs `--tenant-init` first, then `--net-init`. Then `PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin` and the `exec` above.

## Filesystems in the guest

| Path | What it is | Bound |
|---|---|---|
| `/` | The overlay root: EROFS layers under the guest's own ext4 disk | The disk's size |
| `/tmp` | A directory of the disk, 1777 | The disk |
| `/run` | tmpfs | 64 MiB, never raised |
| `/dev/shm` | tmpfs whose pages count to the writer's cgroup | A quarter of memory or the template's size; raised with plugged memory where it has the default share |
| `/run/agentrun-tools` | The tools drive, read-only | — |
| `/run/agentrun-storage/root`, `/lower` | The disk and the EROFS, for the agent's own use (workspaces, toolkit uppers) | — |

**A sentry guest** keeps its own root apart from its tenant's: the guest's root is an empty read-only tmpfs of 64 KiB with a 64 MiB
`/run`; the template's root is mounted at `/run/agentrun-tenant`; the agent's tenant init (`agentrun-agent --tenant-init`) gives the
tenant tree its own `/run`, `/tmp` and `/dev/shm`. **They take the same bounds as above**: `/run` a 64 MiB tmpfs, `/tmp` a directory of
the disk, `/dev/shm` a tmpfs of a quarter of memory or the template's size: the agent reads the guest's command line before it enters the tree and
refuses a size that is not a number of MiB above zero, as the init does. A tmpfs's pages count to the cgroup of the process that writes them and no
process's end gives them back, so an unbounded one could fill the guest.
The agent resolves every path a request names within the tenant tree.

**How the init builds a sentry guest**, when `/proc/cmdline` holds `aspace=on`:

1. Make the new root a tmpfs (`mode=0755,nosuid,nodev,noexec,size=64k`) with the directories `proc`, `sys`, `dev` and `run`; `/run` a
tmpfs (`mode=0755,nosuid,nodev,size=64m`); the tenant tree `/run/agentrun-tenant`; then remount the root read-only.

2. Mount the template's root (the overlay and its direct subtrees) at the tenant tree instead of at the root; skip the `/tmp` and `/run`
steps of an ordinary guest and the `/etc` fix-ups. With `agentrun_sentry_userns=on` the init mounts neither the overlay nor the direct
subtrees: no command of the init gives a mount an ID mapping, so the tenant init mounts both, with the same options and from the same
arguments, over copies of the layers that carry the tenant's range
([sentry/integration.md](../sentry/integration.md#the-user-namespace)). A command line that holds `agentrun_sentry_userns=on` and not
`aspace=on` fails the boot.

3. The shared steps: the tools drive bound at `/run/agentrun-tools`, the disk and the lower layers moved to `/run/agentrun-storage`;
`/proc`, `/sys` and `/dev` moved into the new root; `pivot_root`; `/dev/pts`, `/dev/shm`, the `/dev/fd` and standard-stream links,
the agent's own `/run` directory, and cgroup2 with `favordynmods` at `/sys/fs/cgroup` (the agent refuses to start without it).

4. Run `agentrun-agent --tenant-init`, before the network init: with `agentrun_sentry_userns=on` it first mounts the overlay (step 2); it
resolves every path within the tree, makes the tree's `/proc`, `/sys`, `/dev`, `/run` and `/tmp` (`/tmp` a directory of the disk, mode
1777), mounts `/run` (`mode=0755`, 64 MiB) and `/dev/shm` (mode 1777, the guest's bound), both `nosuid,nodev` and, with a range, owned by
the range's first ID, binds the tools, the agent's own directory and the environment file's read-only (`nosuid,nodev`; the last is
mode 0700 and the tenant's root's), replaces a link `/etc/resolv.conf` with an empty file, and points
`/etc/machine-id` at the agent's file. A failure exits 111, which panics the guest.

5. The agent, once in the workload's cgroup and before its listeners accept, starts the sentry with the tenant tree as its view root
([sentry/integration.md](../sentry/integration.md#start)), so a startup snapshot holds a running sentry. With
`agentrun_sentry_tenant_root=off` it starts none at boot: the sentry starts with the first execution, the template's start, as that
execution's user, which is still before the startup snapshot
([sentry/integration.md](../sentry/integration.md#the-tenant-with-no-root)).

**Access times.** Under the kernel's default `relatime`, each sandbox's first read of each template file writes its
inode, and that block of its copy-on-write disk becomes its own. A cold boot takes the template start's `disk_atime`,
else `template.disk_atime` (`noatime` by default); a restore keeps its checkpoint's. Evidence (sandbox-lab): in restored
guests on a shared host, `relatime` wrote 40 KiB for a first command and 1.4 MiB for a read of 2,000 files; `noatime`
wrote nothing ([provenance.md](../provenance.md#measurements), M-13).

## Entropy after a restore

Firecracker and Cloud Hypervisor attach a VM generation ID device to every VM and signal a change on every restore; a
kernel with `VMGENID` reseeds its generator as the guest resumes, before any frame can reach the agent. **The node sends
no entropy for the kernel.** The agent reports at every handshake whether the kernel binds the device, and the node
refuses a guest that reports none (any Firecracker guest; a Linux or Windows guest on Cloud Hypervisor). The driver emits
no event a process can wait for, so **the machine ID is the host's**: a guest that drew one before its kernel reseeded
would draw what its clones draw. A generator a process keeps in its own memory is not reseeded: what a template's author does about it is in [contracts/api/templates.md](../contracts/api/templates.md#random-numbers-in-a-restored-guest). Each cold boot writes a
machine ID from the kernel's random UUID before the first handshake.

## Agent disk

A Windows or macOS guest boots from its image, which holds no agent: its node's tools image is an **agent disk** and the
guest runs its agent from it, so an agent upgrade needs no new image.

| Item | Value |
|---|---|
| Build | A 64 MiB raw GPT image, one partition of type `0700` with one FAT32 volume `ARAGENT`, a disk and partition GUID fixed per system; it holds the agent and the desktop helper. A macOS agent is signed with a certificate whose key the builder keeps outside the repository, identifier `run.agent.agentrun-agent-macos`; the disk's writer reads the designated requirement back from the signed program and writes no disk of an agent that is unsigned, signed ad hoc or signed under another name |
| Attestation | `format=agent-disk-fat32`, `guest_os`, `volume_label`, `disk_guid`, `partition_guid`, the digests of the disk, the agent and the helper, `agent_wire_version`; for macOS also `agent_requirement`, the requirement's text, which no node reads: an image's grants hold for every agent of the same one, and `build-agent-disk.sh --same-signer-as` refuses a disk of another |
| Import | A node whose Cloud Hypervisor runtime boots UEFI imports its configured tools image as the agent disk of its system; it refuses another system's disk, other GUIDs, an agent of a wire major it does not speak, a Linux tools drive, an SDK drive, and a Firecracker driver beside it |
| Attach | Read-only after the root disk, 512-byte sectors: the firmware boots the root first. A capture records the disk, and a restore is given this node's copy of the same digest |
| Windows | The image mounts the volume at `C:\Program Files\AgentRun\agent` by its GUID; the service runs the agent there, with no drive letter. The service control manager starts such a service at the end of its automatic starts |
| macOS | launchd runs `/Volumes/ARAGENT/agentrun-agent-macos` when the path exists (`KeepAlive` `PathState`); macOS mounts the volume before third-party daemons start. The image's privacy grants name the agent's designated requirement, so every agent the certificate signs holds them |

Evidence (sandbox-lab): the service manager started the agent from the agent volume 28.4 to 30.1 s after boot, against
4.3 to 4.8 s from a copy on `C:` ([provenance.md](../provenance.md#measurements), M-14).

## Invariants

1. A guest boots only a tools image whose attestation its node accepts, and restores only where the node speaks the major
of its recorded agent wire.

2. A guest holds the SDK daemon on its drive only when its template's start runs it: a guest that does not use the daemon
pays nothing for it, and a daemon upgrade changes only the checkpoints of templates that run it.

3. A sandbox runs one tools image, and one kernel, for its life.

4. A restored guest's kernel is reseeded by its VM generation device before any frame reaches the agent; a guest without
one is not ready. macOS has no driver for one: its agent mixes the node's randomness into the kernel's generator at
`ServiceResume`, before it takes work.
