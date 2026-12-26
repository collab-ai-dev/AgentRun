# Guests

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | What runs inside a sandbox's VM: the guest runtime as a platform and a boot, the guest profiles and how behavior is dispatched from them, the agents, the capability of each guest system, and the pages of this area |
| Owner area | guest |
| Depends on | [contracts/guest-wire.md](../contracts/guest-wire.md), [vmm/README.md](../vmm/README.md), [product/capabilities.md](../product/capabilities.md) |

## Pages

| Page | Holds |
|---|---|
| [boot-contract.md](boot-contract.md) | The guest kernel, its command line, the tools drive and releases, the init's boot steps, the guest's filesystems, entropy after a restore, the agent disk |
| [linux-agent.md](linux-agent.md) | The Linux agent: processes, confinement, environment, application, supervision, memory guard, hooks, files, workspaces, lifecycle work, readiness, the SDK daemon, Android mode |
| [windows.md](windows.md) | Windows guests: image, UEFI boot, the agent service, desktop |
| [macos.md](macos.md) | macOS guests: image, boot, the agent daemon, desktop |
| [desktop-services.md](desktop-services.md) | Screen, pointer and accessibility services shared by desktop guests |
| [sentry/](../sentry/README.md) | The sentry, its switcher, `sentry-oci` and its gates: an area of its own |

## The guest runtime

A **guest runtime** binds a guest platform to a tagged boot: Linux and Android boot a kernel over the tools drive; Windows and
macOS boot UEFI with an exact firmware digest, size, volatile firmware state and disk geometry, from an image that holds no
agent (their agent comes on the node's agent disk). A UEFI runtime may name a **VM shape** (the vCPU count and memory its
image's firmware tables fit); a profile states whether its tables fit one shape, and then a runtime must name it. The API server
refuses a create of another shape before placement, and the node refuses it before it starts a VM.

The runtime capability is a hash of the complete validated combination, excluding node-local paths. A node reports it with its
capabilities; placement requires the registered template's capability, and the node checks the runtime again before it fetches
or launches anything. No store lookup, persistence barrier or coordinator is added for it.

## Profiles and dispatch

One function selects one static **guest profile** from the platform and boot; it is the only mapping from an OS value to
behavior. An unimplemented combination selects a profile that admits no operation.

| Interface | Owns | Consumers |
|---|---|---|
| Launch | The tools image, root backing, Hyper-V enlightenments, device and resize requirements, a fixed VM shape, the guest-physical address bits, a desktop | Template admission, disk planning, VMM configuration |
| Lifecycle | Create, template, expiry, snapshot, restore, mount and warm-start admission | API server, store, node lifecycle |
| Agent | Exec, files, forwarding, native network, POSIX, PTY and environment-file capabilities | Capability reporting, environment API admission |
| Bootstrap | Network arguments, preparation, adoption, readiness evidence, retry pacing | Node readiness, native-network admission |

Profiles hold no node I/O and no wire field. **Capabilities come from profiles; no caller infers support from an OS name.**
Cold-boot support implies neither native networking nor POSIX or PTY support. A node registers the refusals its profile makes
(for example `guest-refuses/archive`), so the API server refuses such a request before it writes an operation.

| Capability | Linux | Android | Windows | macOS |
|---|---|---|---|---|
| Backend | Firecracker, Cloud Hypervisor | Firecracker | Cloud Hypervisor (UEFI) | Cloud Hypervisor (UEFI) on an x86_64 Linux KVM host |
| Agent | `agentrun-agent`, PID 1 | The same, with Android mode | `agentrun-agent-windows`, a service | `agentrun-agent-macos`, a launchd daemon |
| Commands, files, forwards | Yes | Yes (in Android's namespaces) | Yes | Yes |
| PTY, POSIX users, environment file | Yes | PTY yes; no POSIX users; no environment file | No POSIX; command defaults only | Yes |
| Memory checkpoints, pause, resume, fork | Yes | Yes (local only) | Yes | [macos.md](macos.md) |
| Archive, moves, replicas, rollback | Yes | No | [windows.md](windows.md) | [macos.md](macos.md) |
| Disk snapshots, template publication, warm stock, resize, mounts | Yes (per backend) | No | [windows.md](windows.md) | [macos.md](macos.md) |
| Desktop (screen, pointer) | Optional | No | Yes | Yes |

The pages of each system own its exact admission table; this table is a summary. Apple's licence permits macOS virtual machines
only on Apple-branded hardware; the node does not check it, and the operator decides where to run the macOS profile. On aarch64
only the Linux profile resolves.

## Agents

All agents speak one wire ([contracts/guest-wire.md](../contracts/guest-wire.md)); a list of wire scenarios (idempotency and its
bounded retention, replay by offset, input taken once, transfer credit and atomic commit) runs against each. The Linux and macOS
agents share one agent core and one state crate; the Windows agent keeps a server of its own. **Every dependency added to an agent
or its shared crates runs in every tenant VM and needs a justification**; language runtimes and interpreters belong in template
images.
