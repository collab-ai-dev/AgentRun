# macOS guests

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | macOS guests on Cloud Hypervisor: the image and its shape, the node, the agent daemon, bootstrap, readiness, resume, what the profile admits, image preparation and limits |
| Owner area | guest |
| Depends on | [guest/README.md](README.md), [guest/boot-contract.md](boot-contract.md#agent-disk), [vmm/cloud-hypervisor.md](../vmm/cloud-hypervisor.md#macos-devices), [guest/desktop-services.md](desktop-services.md#macos) |

## The guest

| Part | Behavior |
|---|---|
| Image | One whole GPT disk: OpenCore in its EFI partition, macOS in its APFS container. The import validates the GPT and the EFI partition; **the host never mounts APFS** |
| Shape | OpenCore's firmware tables fit one vCPU count and one memory size, which the runtime names in `vm_shape`; a create of another shape is refused before placement and on the node |
| Node | A Cloud Hypervisor node whose runtime names macOS, with its firmware; the launch has the agent disk after the root, no balloon or resize, Hyper-V enlightenments off (so the VMM writes the TSC frequency leaf), 39 guest-physical address bits, and a desktop: a display and two pointer devices |
| Agent | `agentrun-agent-macos`, a launchd daemon on the shared agent core, run from the agent disk once its volume is mounted |
| Bootstrap | `ServiceBootstrap` on the management port: the agent sets the clock with `clock_settime` to the nanosecond, and sets the one Ethernet service manual with `networksetup`, with permanent neighbours for the gateway |
| Readiness | The agent answers and its root is a writable APFS volume at `/System/Volumes/Data` of the whole disk (the system volume is a sealed read-only snapshot); a macOS guest reads no VM generation counter |
| Resume | `ServiceResume` on the management port for each new run: the instance, the sandbox, the tenancy and generation, the restore; the agent ends the captured run's connections, mixes the node's randomness into the kernel's generator, sets the clock and applies the network where it changed |

**XNU keeps time by the TSC alone**, so a node of macOS guests starts only where KVM scales the TSC, and every restore keeps the rate it was captured at.

## What the profile admits

A cold create, a kill, a memory capture that restores **on its node** (pause, local resume, restore, fork, automatic pause), and a template's startup checkpoint, which a create
on any node of its class restores. Everything else that a sandbox can be asked is refused by the profile, before an operation is written: archive and moves, disk snapshots, rollback, replicas, warm stock, a resize, mounts, an application that the template starts, hooks and an environment. Exec, files and TCP
forwards are admitted; a PTY, a named POSIX user and the environment file are not. A restore makes a new framebuffer, which the snapshot does not hold: before the guest runs again the node leaves
one datagram in the mouse's socket, a pixel to the right and back, and the guest draws its whole screen when its driver takes it. A fork's children keep its processes and their output, forget the parent's requests and uploads, and share the template's machine identity; the node's randomness reseeds
the kernel's generator, not what an application drew into its own memory.

Evidence (sandbox-lab): a create from a macOS startup checkpoint took 112 to 153 ms (one of 790 ms), a resume on its node 0.84 to 1.79 s, a fork child 0.68 and 0.70 s, and a cold
create 23 to 30 s, single readings on a shared host ([provenance.md](../provenance.md#measurements), M-18).

## Image preparation

A macOS 26 disk is prepared outside managed requests, on Cloud Hypervisor, from a standalone qcow2 base that boots under OpenCore and answers SSH for an administrator. The run checks
the base (`verify-qcow2`), the OpenCore ISO and the firmware's video driver, and copies its inputs into a private read-only copy. The guest reaches only a network namespace of the run's
own, removed with its loop devices and mounts at the end. The OpenCore EFI is fitted to the VM's shape twice (ACPI and SMBIOS tables): a preparation copy with SIP's file protections off
and serial logging, and the image's copy with SIP on and no logging.

| Input | Pin |
|---|---|
| Base disk | The public macOS 26 qcow2 of github.com/cocoonstack/cocoon-macos (`tahoe:26`, macOS 26.5.2 build 25F84, 80 GiB), digest-checked; the source has no installer tooling |
| OpenCore | The LongQT OpenCore ISO v0.7 (OpenCore REL-105, 2025-07-07) with Lilu, VirtualSMC and WhateverGreen; its release EFI (`EFI_RELEASE/EFI`) is the one fitted |
| Firmware | Cloud Hypervisor's EDK2 `CLOUDHV.fd` from github.com/cloud-hypervisor/edk2, release `ch-97eeb7b09`, 4 MiB, pinned by SHA-256 |
| Display driver | `QemuVideoDxe.efi` taken from Ubuntu's OVMF 2025.11 build, pinned by SHA-256, loaded by OpenCore (no EDK2 build carries it on Cloud Hypervisor) |
| Host | An Intel host (XNU requires a GenuineIntel CPU; the node does not check the vendor) with KVM TSC control |

**Fitting per shape** (1 to 64 vCPUs, 4,096 MiB to 1 TiB): CPUID leaf 1 emulated as Cascade Lake-W (`57060500`); SMBIOS `CustomMemory` with one DIMM
of the shape's memory (type 26, 2666); a generated MADT with a Local APIC per vCPU, the IOAPIC and its overrides, replacing the VMM's; `SSDT-PROC`
(`\_SB.CPnn` processors) and `SSDT-RTC0` (a `PNP0B00` RTC at port 0x70); `ProvideCustomSlide`, no picker, a timeout of 0, `DisableWatchDog`;
`QemuVideoDxe` with `ConnectDrivers` and `ProvideConsoleGop` at 1920x1080 and 32 bits; boot arguments `keepsyms=1` (the image) or
`-v serial=3 debug=0x100` (preparation); `csr-active-config` `00000000` (the image) or `67000000` (preparation). The VM has an 8 MiB framebuffer, 39
physical address bits, and a tablet and a mouse. The shape is written to `runtime.json` as `vm_shape`.

**The network interface is one macOS knows.** The preparation's VM has the MAC address of every guest (`02:53:42:00:00:02`,
[node/network/topology.md](../node/network/topology.md)), so configd's database in the image holds the interface; the second boot leaves its service with no lease. Evidence (sandbox-lab): macOS
names `en0` about 5 s after its kernel starts where it knows the address, and 18.9 s after where it does not, single readings.

**Preparation writes**, in the boot with SIP's file protections off: the automatic login (`/etc/kcpassword`, the password XORed with the login
window's key, and `autoLoginUser`); the privacy grants, rows of `/Library/Application Support/com.apple.TCC/TCC.db` for `kTCCServiceAccessibility` and
`kTCCServicePostEvent` naming the agent's path (client type 1, auth value 2, reason 4, version 1, flags 0) with the compiled designated requirement of
the signed agent (`identifier` and certificate), after which `tccd` is restarted; the launchd daemon (`KeepAlive` on the agent's path, `ProcessType`
Interactive, its standard error to a log file); and `AutomountDisksWithoutUserLogin` so the agent disk mounts before a login. The seal disables SSH.

| Boot | Disks | Steps |
|---|---|---|
| 1 | A loader disk with the preparation EFI, an overlay of the base, the agent disk | Over SSH: check the agent's and helper's digests against the disk's attestation and the image's EFI; install the launchd daemon that runs the agent from the volume; write the agent's privacy grants |
| 2 | The overlay and the agent disk | OpenCore starts from the disk's EFI with SIP on; through the agent, check that the user logs in by itself, that SIP is on, and that the helper reads Finder's tree and posts a key; seal |

The Setup Assistant shows Apple's software license: the recipe presses `Agree` only on a page that shows the license, and **only when the operator passes `--accept-macos-license`**;
otherwise it stops and records the page's texts. Each boot must end in a guest power-off and a clean VMM exit before conversion; `runtime.json` names the runtime with its
VM shape, the agent disk's attestation the agent's wire, and `encode-disk` encodes the raw disk under it. The run publishes nothing.

## The guest network

1. **Find the service.** Run `networksetup -listnetworkserviceorder`. Take each `(<n>) <name>` or `(*) <name>` line followed by a `(Hardware Port: …, Device: enX)` line.

   - Exactly one service on an `en*` device is required.

   - No such service answers retryable "not yet" (code `internal`, `retryable: true`). The node retries on the same connection within the boot deadline.

   - More than one service answers `invalid_request`.

2. **Validate.**

   - MTU 1,280 to 65,535. macOS's floor is 1,280, unlike Linux's 576.

   - At least one family.

   - The gateway MAC is six two-hex-digit octets, lowercased.

   - Prefix 1 to 32 or 1 to 128.

   - The DNS value parses as an address.

3. **Commands, in order:**

   1. `networksetup -setnetworkserviceenabled <svc> on`.

   2. `networksetup -setMTU <dev> <mtu>`.

   3. IPv4:

      - With IPv4: `networksetup -setmanual <svc> <addr> <dotted mask> <gw>`, then `arp -S <gw> <mac>`.

      - Without IPv4: `networksetup -setv4off <svc>`.

   4. IPv6:

      - With IPv6: `networksetup -setv6manual <svc> <addr> <prefix> <gw>`, then `ndp -s <gw>%<dev> <mac>`.

      - Without IPv6: `-setv6off <svc>`.

   5. `networksetup -setdnsservers <svc> <dns | Empty>`. It is `Empty` when the agent's own service carries the resolver.

   6. Only when the IPv4 address is link-local (169.254.0.0/16; the node's fixed guest link is `169.254.0.20/30`): `scutil`, run with stdin:

```
d.init
d.add Addresses * <addr>
d.add SubnetMasks * <mask>
d.add Router <gw>
d.add InterfaceName <dev>
d.add OverridePrimary # 1
set State:/Network/Service/agentrun-native/IPv4
d.init
d.add ServerAddresses * <dns>
set State:/Network/Service/agentrun-native/DNS

```

The `DNS` block is written only with a resolver.

   - **Why the scutil step exists.** configd publishes no state for a manual service with a link-local IPv4 address: the service is never primary and gets no IPv4 default route. On a node without IPv6 the guest would have no resolver at all.

4. **Failure detection.**

   - A command fails on a non-zero status, or on `** Error` in its standard output (networksetup reports some failures that way with status 0).

   - For `scutil`, any standard output at all is a failure.

   - Every such failure answers retryable "not yet".

   - Early in a boot, `-setMTU` is refused until configd has named the interface and `arp -S` until the link's route exists. The agent tries those two again every 20 ms, for 2 s
     in all, and repeats nothing before them; a longer wait is the node's.

5. **Resume onto another network (`ServiceResume` with a changed network).** Before the commands above:

   - `arp -d <old gw>` where the IPv4 gateway changed.

   - `scutil` with `remove State:/Network/Service/agentrun-native/IPv4` and `remove …/DNS` where the old IPv4 address was link-local.

   - `ndp -d <old gw6>%<dev>` always (`ndp -s` does not replace an entry).

   - The failures of these three are logged and ignored.

   - After the commands: `dscacheutil -flushcache` and `killall -HUP mDNSResponder`.

6. **Entropy (macOS).** `ServiceResume.entropy` (64 lowercase hex, 32 bytes) is written to `/dev/random`. XNU reseeds from a write at once; `/dev/urandom` refuses writes.

7. **Root evidence.** `statfs("/System/Volumes/Data")` gives `f_mntfromname`, `f_fstypename` and `MNT_RDONLY`; the transport is `whole_disk`. An unreadable volume is reported read-only with an empty source, so readiness refuses it.

8. **Logging.** The agent logs one line per network apply with its duration.

## Limits

| Limit | Note |
|---|---|
| A cold create waits for macOS to start its third-party daemons and to name `en0` | [decisions/open-questions.md](../decisions/open-questions.md#macos-cold-create) |
| configd keeps the agent's network service in memory only: a configd restart loses the guest's IPv4 route and resolver until a reboot | Known |
| No PTY session; a command runs as root outside the user's session | Excluded, needs approval ([product/capabilities.md](../product/capabilities.md#excluded)) |
| macOS hardware and licensing terms are the operator's | Known |
