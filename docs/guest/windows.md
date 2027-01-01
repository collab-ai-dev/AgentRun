# Windows guests

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | Windows guests on Cloud Hypervisor: disk and boot, the agent service and its transport, bootstrap and readiness, operations, memory pause, restore and fork, capability limits, image preparation and qualification |
| Owner area | guest |
| Depends on | [guest/README.md](README.md), [guest/boot-contract.md](boot-contract.md#agent-disk), [contracts/guest-wire.md](../contracts/guest-wire.md), [vmm/cloud-hypervisor.md](../vmm/cloud-hypervisor.md) |

## Disk and boot

A Windows template is one **whole GPT disk**. The importer validates both GPT headers, both partition tables, CRCs, bounds, overlaps and the EFI
partition; the content bypasses Linux filesystem probing; the manifest binds the runtime and the sector geometry (equal logical and physical sectors, 512 or
4096 bytes), and a mismatch or a Linux layer is refused. The planner serves the disk through a device or a local COW delta over the image; the VMM takes a whole
block disk and refuses an overlay lower or pmem.

Cloud Hypervisor boots a firmware payload with Hyper-V enlightenments, attaches the node's agent disk read-only after the root in 512-byte sectors, with no balloon
and no resizable shape. Node qualification checks the firmware's size, read-only permissions and SHA-256 once. **UEFI variable state is volatile**: the image must boot
through the EFI fallback path. A guest reset ends its VMM.

## The agent service

`agentrun-agent-windows` runs as the `AgentRunGuestAgent` LocalSystem service from the agent disk, mounted at `C:\Program Files\AgentRun\agent` by its volume's
fixed GUID. It keeps its own server implementing the same wire ([contracts/guest-wire.md](../contracts/guest-wire.md)) over the VirtIO Winsock provider:

- Its address boundary uses Windows' 12-byte `SOCKADDR_VM`, including the host CID check.

- Listeners and connections keep blocking mode (the provider sets nonblocking mode even for a zero `FIONBIO`, so the agent never uses that ioctl); reads and writes use
socket deadlines, and a pending read observes peer shutdown without a select notification.

- A send with zero peer credit fails with `0xC0000023` (`STATUS_BUFFER_TOO_SMALL`, a kernel status and no Winsock code) and queues no bytes: the writer clears stale notifications
(`WSAEnumNetworkEvents` with no event), retries, then waits in `select` for write readiness within `IO_TIMEOUT` (the retry first
prevents losing a concurrent credit update). The provider keeps an old write notification after its credit is used up, so a wait without the clear ends at once and spins. Other send errors end the stream.

- Startup retries temporary provider and device-binding errors within `LISTEN_TIMEOUT` (among them `STATUS_OBJECT_NAME_NOT_FOUND`, which the provider passes on while its device does not exist
yet), closing partial listeners between attempts; the service control manager gets
rising startup checkpoints, and its stop ends the wait; access denial, occupied ports and invalid arguments fail at once. No automatic crash restart.

- An accept that fails for one connection, or for a moment's want of a resource, is made again. Any other error says that the listener is gone, and ends the service: nobody would reach it.

- Reinstallation updates a stopped service and refuses a running one.

## Bootstrap and readiness

A private management listener (port 1026) accepts `ServiceBootstrap` from the host CID; the public listener accepts work only after it succeeds. Bootstrap refuses a request
without the node's clock, and reads the VM generation counter first: without its value no later resume could tell a restore from the run before it. On the first binding it sets the guest clock with `SetSystemTime` before the network. It applies static addresses, MTU, gateway neighbours, default
routes and DNS through IP Helper. The NIC is the present Ethernet adapter with the MAC of every guest ([node/network/topology.md](../node/network/topology.md)): a tenant's own adapters are left alone, as are filter interfaces and stale entries of removed NICs with the same MAC; a NIC not enumerated yet is a retryable error the node
retries on the same connection within the boot deadline; an ambiguous NIC or invalid settings fail. The prepared image must have the DHCP client's service disabled and stopped, which the agent
verifies there (the adapter's own DHCP flag is on for every NIC that Windows meets for the first time); it removes earlier addresses and default routes before installing the profile, and a network without a resolver clears the one the guest had. Readiness checks a writable NTFS system volume and its volume identity, and the
exact wire handshake. A retry of the bootstrap must carry the same instance identity and network; adoption by a restarted control process requires the identity the live
service holds; an agent restart loses it and fails adoption explicitly.

| Operation | Windows behavior |
|---|---|
| Exec | Absolute executable path and explicit argv; UTF-16 quoting (only arguments that need it, so shell switches keep their meaning); service identity |
| Process ownership | Atomic job assignment at creation; kill-on-close; descendants end when the root exits |
| `whole_tree` | Accepted: every execution is a job object, and its end ends everything in it. Its exit states no CPU time |
| Disconnect | The execution stays the service's; attach replays bounded output by offset |
| Files | Absolute drive paths; credited transfers; atomic replacement from a staging file beside the target, under a name nothing else has; native attributes and a nullable POSIX mode |
| Forwarding | Bounded prelude and a loopback connection; an open forward reads with no deadline, so an idle forward wakes no thread; a side that breaks breaks the other. Before the node bound the service, a forward is refused `guest_port_unavailable` |
| Health | `Probe` and `Alive`; no invented Linux metrics |
| Exit codes | Unsigned 32-bit values in the wire's wider integer, up to 4294967295 |

The service's bounds: 32 connections, and 4 on the management port; 32 running executions; 64 exited executions kept (`MAX_EXITED`); 1,024 upload records
(`MAX_RECORDS`); 32 output chunks and 4 MiB of them queued per connection; an upload window of 1 MiB (4 chunks of 256 KiB); 1 MiB of input that one execution was granted and has not
read; 8 connections that wait for the exit of one execution; 10 s for a hello; `IO_TIMEOUT` 40 s;
`LISTEN_TIMEOUT` 120 s, retried every 1 s. Input, output and files come under the credit of the wire, as on Linux
([contracts/guest-wire.md](../contracts/guest-wire.md#credit-of-a-processs-bytes)). It bounds them as the wire's bounded retention allows: a start forgets the oldest exited executions
past `MAX_EXITED` and keeps their keys, so a late retry is refused `not_found` and runs nothing again; a new upload forgets the oldest ended upload past `MAX_RECORDS`. An output worker whose connection queue is full waits without holding a lock,
applying backpressure to its process's pipe.

## Memory pause, restore and fork

The profile admits memory pause, local resume, archived restore, fork and automatic pause; it refuses disk-only capture and rollback. A capture uses the VMM's memory barrier
and sends no Linux reclaim or trim. On restore the node sends `ServiceResume`: the service reads its VM generation counter (a new run requires a changed counter and an explicit
sandbox, tenancy, generation and restore; a changed sandbox identifies a clone), sets UTC, applies the destination network and retires captured output ownership before it
acknowledges. The counter is read from `\\.\VmGenerationCounter` with the IOCTL `(0x32 << 16) | (3 << 14) | (1 << 2)`, 16 bytes, refused when zero;
Cloud Hypervisor attaches the device on every VM (`_SB_.VGEN`, `_HID "VMGENCTR"`, upstream since release 54) and regenerates it at each restore. The
same counter and the same binding is a repeat that only moves the clock forward; a new binding under an unchanged counter is refused as not yet
observed; a binding that is not newer by sandbox, tenancy or generation is refused as stale. The Windows agent reseeds from the counter and ignores
the request's `entropy`. A same-sandbox restore keeps jobs, request records, stream offsets and transfers; a fork keeps jobs and offsets but starts new request and upload namespaces, and a
clone with a desktop revokes the inherited desktop access ([guest/desktop-services.md](desktop-services.md#windows)) in a job of its own, which ends with the helper or at its deadline. An in-flight TCP connection is not preserved.

## Capability limits

Fixed-shape cold create, memory pause, local resume, archived restore, fork, TTL pause and traffic wake are admitted; idle pause needs `lifecycle.idle_timeout_secs`. Disk-only
snapshots, rollback, replicas, a template application start, mounts, PTYs, POSIX identities, the environment file and the SDK daemon are refused. A template's startup checkpoint
boots the template to its agent and captures it; a create restores it as a clone bound by `ServiceResume`.

Evidence (sandbox-lab): a create from a Windows startup checkpoint took 237 to 305 ms until the API's answer, and a resume on its node 0.61 to 0.68 s, single readings on a shared
host ([provenance.md](../provenance.md#measurements), M-18).

## Image preparation

Images are built outside managed requests and never published by the build. The qualified inputs:

| Input | Pin |
|---|---|
| Guest | Windows 11 Pro 25H2, build 26200, on Cloud Hypervisor release line 55 |
| Base disk | The public Windows 11 25H2 qcow2 of github.com/cocoonstack/windows, `ghcr.io/cocoonstack/windows/win11@sha256:f7bc48c23896a5247da4577025c4b344e04fee672abdcb24ed9467f086d3b4b5`, whose assembled image is `25c68c32dd324737fb706b4dec1520e4e2f6c7603304d1d55fddb65565636be5`; its VirtIO drivers stay installed |
| VirtIO drivers | Signed, version 100.101.104.28500: storage (`viostor`), network (`NetKVM`) and sockets (`viosock`); the recipe requires at least 3 signed VirtIO drivers and exactly one vsock device `VEN_1AF4&DEV_1053` |
| Firmware | Immutable UEFI firmware for the Cloud Hypervisor release, pinned by size and SHA-256 with `firmware_state: volatile`; the qualified file is 140,616 bytes, SHA-256 `8bdec3b6e195f2b11a8d6cd1bd3824467a1ddb2ce574e6ab5219b4843edb2f4b`, whose source build the source records nowhere ([decisions/open-questions.md](../decisions/open-questions.md#windows-firmware-source)) |
| Factory firmware | Secure Boot OVMF with Microsoft keys enrolled, and swtpm TPM 2.0, under QEMU (the operator's files) |

The ISO factory's answer file wipes disk 0, makes an EFI partition (260 MB), an MSR (16 MB) and an NTFS `C:`, loads `viostor` and `NetKVM` in
Windows PE, creates one local administrator with one automatic logon, and runs the bootstrap at first logon; the bootstrap refuses a BitLocker
volume, installs the three drivers with `pnputil`, adds OpenSSH Server and EMS-SAC (EMS on COM1) and sets `RealTimeIsUniversal=1`. **There is no
sysprep**: the seal removes stray answer files instead.

The steps:

1. **Base.** A factory installs Windows 11 from digest-checked media with Secure Boot firmware and TPM 2.0 into a private base (or `import-qcow2` assembles ordered parts into
one base, hashing each part and the whole image; the complete digest detects a wrong order). It refuses a system volume that is not fully decrypted.

2. **Verify.** `verify-qcow2` requires read-only permissions, the pinned digest, a supported standalone header (clean QCOW2 v2 or v3, no backing file, encryption, external data
or non-default compression) and a passing `qemu-img check`.

3. **Prepare** in a private overlay under QEMU/KVM in an acceptance slot, with loopback SSH and a user network that refuses outbound connections; inputs (recipe, probe, agent
disk and attestation, tests, firmware) are frozen into read-only copies first. The recipe mounts the agent disk by its partition GUID with `mountvol <folder> \\?\Volume{<GUID>}\` and removes any drive
letter of it, checks the agent's and helper's digests against its attestation, and stops and disables a base image's own guest
agent service and its NIC auto-heal scheduled task where present (they compete with the agent's network settings). It
installs the service with `agentrun-agent --install-service` twice (the second checks that installing again updates a
stopped service), adds firewall rules that block inbound TCP and UDP 3389, writes the registry marker
`HKLM\SOFTWARE\AgentRun\DesktopImageVersion = 1` (the desktop helper refuses setup without it), runs the native agent
tests, sets `RealTimeIsUniversal`, and checks the guest's UTC against the host within 5 s after binding the agent as a node
does. A start race check disables the vsock device: the service control manager must report `StartPending`, and the
service must reach `Running` within 60 s once the device returns. The agent disk's GUIDs are fixed: disk
`4e5b0495-0000-4000-8000-000000000101` and partition `…0102` for Windows; disk `…0201` and partition `…0202` for macOS.

4. **Seal.** Disable DHCP and remote preparation services, replace and disable the preparation account, remove the base RDP certificate and key, block inbound RDP, refuse an image
with a desktop grant, remove autologon credentials, answer files and staged inputs. Conversion and encoding require a confirmed seal, a clean QEMU exit and exactly one guest
power-off event (`SHUTDOWN`, `guest: true`, `reason: guest-shutdown`).

5. **Encode** the raw disk with `agentrun-remote-image encode-disk` under the runtime.

Managed Cloud Hypervisor acceptance is required before publication: preparation under QEMU does not qualify that backend.

## Qualification

Source checks and unit tests do not qualify a Windows VM. A prepared Windows 11 Pro guest must pass the native agent tests and the managed functional harness on Linux/KVM: two
cold creates, exec, file isolation, ticket isolation, native networking, public ingress, control-process adoption, kill, and every launch and recovery interruption case.
