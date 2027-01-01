# Guest wire

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | Every contract between a node and the agent in its guest: the kernel arguments a guest reads, the vsock transport and ports, the port-forward line protocol, the agent wire's framing, handshake, restore seed, request classes, idempotency, keepalive, the wire's version rules, the tools image attestation and the operation schemas |
| Owner area | contracts |
| Depends on | [contracts/README.md](README.md#versioning), [guest/boot-contract.md](../guest/boot-contract.md), [guest/linux-agent.md](../guest/linux-agent.md) |

## Purpose

A guest is tenant code under a platform agent the node did not boot yesterday: a checkpoint taken by one
node release is restored by another, and a tools image built by one release boots under nodes of later
releases. This page fixes every byte the two sides exchange. Its executable form is four files of the contracts
directory ([architecture/workspace.md](../architecture/workspace.md#contracts)): the frames' protobuf schema, the
operation payloads' JSON schema, the environment file's grammar ([guest/linux-agent.md](../guest/linux-agent.md),
the environment file's table, is its normative text) and the frame types; the wire's recorded digest covers all four.

## Boot arguments

The node renders these kernel arguments (their joiners, parse rules and order are in
[guest/boot-contract.md](../guest/boot-contract.md#the-init-in-detail): `agentrun_lower_devices` joined by `,`, `agentrun_direct` by
`:`, no quoting anywhere); the init and the agent read them from `/proc/cmdline`; a reader of an
`agentrun_sentry_*` word matches the whole word with its value. A node's configured base command line must not name any of
them but the arguments the sentry owns, nor `init=`, `maxcpus=`, `nr_cpus=`, `possible_cpus=`, `memhp_default_state=`,
`memory_hotplug.*` or `pci=`: the node refuses such a base at start. Of the arguments the sentry owns, the base must not name `aspace=` either; the node drops the others from the base of a
sentry guest instead of refusing them, and any other guest keeps them as written
([guest/boot-contract.md](../guest/boot-contract.md#kernel-command-line)).

| Argument | Value | Read by |
|---|---|---|
| `agentrun_root` | The root's transport and device | The init |
| `agentrun_lower` | The EROFS lower device of the overlay root (required: a command line without it fails the boot) | The init |
| `agentrun_lower_devices` | The layer devices, in order, at most 4 | The init |
| `agentrun_lower_dax` | `1` where the lower images are pmem, mounted `dax=always` | The init |
| `agentrun_direct` | Subtrees bound directly from the disk | The init |
| `agentrun_disk_atime` | `noatime` (default) or `relatime`; any other value fails the boot | The init and the agent |
| `agentrun_dev_shm` | The size of `/dev/shm` in MiB (absent: a quarter of the guest's memory) | The init |
| `agentrun_reclaim_min_age_ms` | The age after which the agent's DAMON context pages out untouched file pages (a guest whose memory grows) | The agent |
| `agentrun_android` | `1` for the Android runtime | The agent |
| `aspace`, `ia32_emulation`, `oops`, `mitigations` | `on`, `off`, `panic`, and `off` unless the start keeps mitigations: a sentry guest | The guest kernel |
| `transparent_hugepage`, `transparent_hugepage_shmem`, `transparent_hugepage_tmpfs` | `never`: a sentry guest makes no huge pages of its own | The guest kernel |
| `randomize_kstack_offset`, `init_on_alloc` | `on` and `1`, each where a sentry guest's start asks for it: each system call at a random offset of the kernel's stack, and each allocation zeroed | The guest kernel |
| `agentrun_sentry_branch_barrier` | `on` where the start asks the indirect branch barrier | The agent and the OCI runtime, which start the sentry with the barrier |
| `agentrun_sentry_userns` | `on` where the start asks the sentry in a user namespace of the tenant's own; the boot fails without `aspace=on` | The init, which leaves the overlay to the tenant init; the tenant init, which mounts it over layers that carry the tenant's range; the network init, which sets the two sysctls of a tenant's range ([guest/boot-contract.md](../guest/boot-contract.md#boot-steps)); the agent, which starts each sentry in such a namespace |
| `agentrun_sentry_file_rules` | `off` where the start turns Landlock's file rules off | The agent, which starts each sentry with `--no-landlock-file-rules` |
| `agentrun_sentry_tenant_root` | `off` where the start gives the tenant no root | The agent: the tenant is the one user of its first execution, and the sentry starts with that execution, as that user |
| `agentrun_sentry_closed` | Names with a comma between two, where the start closes some: `multicast`, `urgent_data`, `congestion_control`, `socket_timestamps`; the boot fails at another name | The agent and the OCI runtime, which start each sentry with `--close` |
| `agentrun_sentry_network_namespaces` | 0 to 64, where the start says; the boot fails at anything else | The agent and the OCI runtime, which start each sentry with `--network-namespaces-max` |
| `agentrun_net_v1_mtu` | The link MTU | Network init |
| `agentrun_net_v1_gateway_mac` | The gateway's MAC, held as a permanent neighbour before the default route | Network init |
| `agentrun_net_v1_ipv4` | `<guest>/<prefix>,<gateway>` | Network init |
| `agentrun_net_v1_ipv6` | `<guest>/<prefix>,<gateway>` | Network init |
| `agentrun_net_v1_dns` | The resolver address of a family the profile carries | Network init |

The network arguments are given **on a fresh boot only**; a restore keeps what the guest configured. Network
init has no DHCP or router-advertisement fallback: an incomplete native profile fails the boot. A version
change of the network arguments takes a new prefix (`agentrun_net_v2_*`); a node renders the version its
adapter profile names.

**Network init** (the agent, before readiness), in order:

1. Set the host name; bring `lo` up.

2. Set `eth0`'s MTU: 576 to 65,535, and at least 1,280 where the profile carries IPv6; anything else fails the boot.

3. With IPv6, set what the kernel reads as `eth0` comes up: `addr_gen_mode=0`, so its link-local address follows the MAC
the node gave the NIC (the jail takes IPv6 from the guest only from the guest's own addresses), and `accept_dad=0` and
`accept_ra=0` (the node's addresses are unique and the route is the node's; with duplicate detection an address would
still be tentative after readiness).

4. Bring `eth0` up.

5. For each family the profile carries: add the address; hold the gateway as a permanent neighbour under the gateway MAC;
add the default route via it.

6. Write `/etc/resolv.conf` as `nameserver <dns>\noptions attempts:2 timeout:2\n`.

## Transport

| Item | Value |
|---|---|
| Guest CID | 3, fixed: every VM has its own VMM and its own vsock space |
| Agent port | 1024 |
| Forward port | 1025. A forward's prelude is one line of at most 64 bytes naming the guest port; bytes after its newline are forwarded. The agent dials `127.0.0.1` first, then `::1`, 2.2 s each, with `TCP_NODELAY` (a listener whose queue is full has the first packet of a connection dropped, and Linux sends it again after 1 s, so a dial of 1 s would always lose it; both dials stay under the 5 s that the network process gives a forward); the refusal code is `guest_port_timeout` if either dial timed out, else `guest_port_unreachable` if either was unreachable, else `guest_port_refused` only if both were refused, else unavailable. At its connection bound the agent waits 1 s for the prelude, then answers `forward_exhausted` |
| Management port | 1026: the node's own way to the agent. A Linux agent serves the whole wire there, with places that no client of port 1024 takes; an agent service (Windows, macOS) takes its binding there. The public relay never selects it |
| Host side | The VMM's Unix socket `vms/<id>/vsock.sock`: a host client writes `CONNECT <port>\n` and reads `OK ...\n` |
| Peer check | The agent closes every connection whose peer CID is not 2 |
| Guest-initiated vsock | The node opens no listener for it |

**The agent authenticates no one, so reachability is its whole trust boundary.** The peer check keeps a guest
process from reaching the agent through the vsock loopback transport; the workload's seccomp filter refuses
`AF_VSOCK` sockets.

### Port forwarding

On port 1025 the host sends `FORWARD <port>\n`; the agent connects to `127.0.0.1` or `::1`, 2.2 s each, and answers
`OK\n` or `ERR <code>\n` (`invalid_prelude`, `forward_exhausted`, `guest_port_refused`, `guest_port_timeout`, `guest_port_unreachable`,
`guest_port_unavailable`), then copies bytes both ways with half-close. `FORWARD <port> <wait_ms>\n` waits up to
`wait_ms` (at most 60,000) for a port that refuses. The agent dials again inside the guest after a sixteenth of the time it waited so far,
from 2 ms to 50 ms: a port that comes up is found late by a few per cent of the time it took, and one that never does costs twenty rounds a
second.

The host may send bytes for the port right behind the prelude, and behind `CONNECT 1025\n` before it: each peer reads its own line and no byte after it,
and the port gets the rest once it took the connection. After `ERR` the port got nothing of them.

## Framing

1. Every frame is a 4-byte big-endian length and one protobuf envelope ([schemas/agent.proto](schemas/agent.proto)).

2. A payload is 1 byte to 1 MiB; a larger or zero length closes the connection.

3. Process input and output use protobuf `bytes` variants (`ExecutionInput`, `SessionInput`, `ExecutionOutput`,
`SessionOutput`); a file's bytes use `FileInput`, `FileOutput` and their credit `FileCredit`, in both
directions. Each carries the byte offset of its data in its stream or file. A streamed answer uses
`ResponseData`, its parts in order, correlated by `request_id`, ended by the request's `Response` or `Error`.

4. Every other frame is canonical JSON in `control_json`, with payloads generated from the operation schemas.
**No frame that carries a stream's bytes has a JSON form.**

5. A writer sends an output frame as header, borrowed data and trailer in one vectored write, so its bytes are
never copied into a frame buffer.

## Handshake

1. The host sends `Hello` with the wire version it speaks.

2. The agent answers `HelloAck` (its wire version and build) and `Ready`. An agent answers a host of another major
with `HelloAck` and an `unsupported` error, takes nothing the hello carries, and closes. The node refuses an
agent of a major it does not speak (`wire_mismatch`).

3. `Ready` carries the boot marks (uptime at agent start and at listener bind), the guest-observed root mount
(transport, device, source, filesystem, read-only and DAX flags, and an overlay's EROFS with its layer devices in
order), whether the kernel binds a VM generation device (`vm_generation_device`), the hook points the agent
holds, and the agent's own clock over the exchange (uptime at accept; microseconds to its read of `Hello` and to
its offer of `Ready`).

4. A request before `Hello` answers `conflict`.

5. After the handshake both ends send `Keepalive` after 15 s of silence, so a relay judges a peer by silence and
never a quiet command.

### The restore seed

On a restore, `Hello` carries a **restore seed**: a fresh machine ID, which also names the restore; the host's wall
clock; and its class's reclaim age, for the guest's memory holds the age of the guest that was captured. The agent takes the seed before it answers: it first
releases a reclaim that the capture's `stop_reclaim` holds stopped, with one store (the reclaim pacer then starts the
reclaim only when the guest's file pages grow, [guest/linux-agent.md](../guest/linux-agent.md#start)); it thaws
what a capture froze, sets the realtime clock unless a hello of the same restore set a later one, writes the machine
ID **once for each seed**, and writes the reclaim age where the kernel runs DAMON reclaim. Last it lets a workload that
the capture held run again, so no process of it sees the old clock or machine ID. The reader takes the seed
itself, with no thread: the steps are system calls that wait on no device. `Ready` must name the seed's machine ID; a
guest that cannot take it answers `Error`. A hello retried on a fresh connection carries the same seed.

### What a resting guest gives back

A start's `Hello` may carry two settings of a guest that rests, **with a seed or without**: a boot and a take of stock
carry none.

| Field | Meaning |
|---|---|
| `trim_free_lists_secs` | How often the guest looks at its CPUs' free lists and gives back what they hold, 0 to 3,600 s; 0 is never |
| `idle_reclaim` | When the guest gives back what its kernel caches for the workload: `after_secs` of rest (0 to 86,400; 0 is never), `min_growth_mib` that the caches grew by (1 to 1,048,576), `max_cpu_millicores` that still counts as rest (1 to 1,000,000) |

**An absent field leaves the guest as it is**: it is neither "never" nor a default, because every later connection (a
request, a probe, an SDK's) says a hello with neither. So "never" is said, not left out. The node says both on every
restore: a restored guest's memory is the captured guest's, which may have been told something else. The agent takes each
field before it answers `Ready`, the same one any number of times. `trim_free_lists_secs` is the node's word to every
guest: one that keeps no such lists has nothing to do, and starts as well. `idle_reclaim` is what a sandbox asked for: a
guest that cannot do it answers `Error` (`unsupported`) in place of `Ready`, as Windows and macOS guests do, except to
never. What the agent does then is [guest/linux-agent.md](../guest/linux-agent.md#a-resting-guest).

An agent service (Windows, macOS) is first bound on the management port with `ServiceBootstrap` (the VM instance,
the sandbox, the native network, the node's wall clock taken again at each send); until it holds a binding, the agent
answers every other connection's handshake with an error in place of `Ready`. A repeat of the binding answers the
same; another binding is a conflict. A new control process adopts such a guest with `adopt` set and no network: only a
service that holds this very binding answers, and one that started again since says so and its run is lost. A restored
service is bound to its new run with `ServiceResume`, before anything else is asked of it, because until then it is the run
of its capture and a fork is its parent. The call names the restore and carries 32 random bytes, drawn once for each restore
and never logged; the agent mixes them into the kernel's generator where the guest has no VM generation device, sets the
clock and applies the destination's network where it changed. **A service takes no restore seed**: a hello that carries one is
refused (`unsupported`), and its `Ready` names the restore of its binding, which the node compares with its own.

**A refusal marked retryable is no answer yet**, on either port: the service has no binding, its network card is not there,
its restore is not seen. The node sends the request again on the same connection, after 1 ms and then twice as long each time
up to 100 ms, with its clock read again. A bootstrap without an answer for 15 s is sent on a new connection; a resume is
waited for as long as its start has, since a copy first takes the desktop access away that it was copied with. Any other
refusal, or an answer for another binding, ends the start.

## Requests

A `Request` frame carries a `request_id`, an idempotency key of 1 to 128 bytes, and one `AgentRequest`. Answers are
`Response` or `Error` frames correlated by `request_id`, **not promised in request order**: a caller awaits a
mutation's answer before it sends a dependent request.

| Class | Requests | Admission |
|---|---|---|
| Applied by the reader in frame order | `ExecutionInput`, `KillExecution`, `SessionInput`, `ResizePty`, `FileInput`, `FileCredit` | None; never waits |
| Ordinary | Execute, sessions, attach, transfer opens, stats, watches, metrics, environment, workspaces | `jobs` and an ordinary connection slot |
| Hook | `RunHook` | `hook_jobs` (2: the one that runs, and one that waits for its turn), on every connection: a guest whose clients hold every ordinary job still closes its application for a capture |
| Control | `CloseSession` | `control_jobs` |
| Lifecycle | Filesystem mounts and device waits, `ReclaimGuest`, `QuiesceGuest`, `HoldWorkload`, `SetOnlineVcpus`, `SetOnlineMemory` | `lifecycle_jobs`, a dedicated thread each |
| Recovery | `ThawGuest`, `ReleaseWorkload` | `recovery_jobs`, a dedicated thread each |
| Write-back | `WriteBackBlock` | `write_back_jobs` (4: for each of the two disks that may keep versions, one that runs and one that waits), a dedicated thread each. It may last as long as the guest's disk is slow, so it takes no lifecycle place from a pause or a mount, and it waits for no ordinary work of a busy guest. Never remembered: each one writes back what is dirty by then |

A request refused at admission is answered at once `resource_exhausted`, retryable; the reader reads on. An admitted
request runs to its end whatever happens to its connection. The answer that starts or attaches a process precedes that
process's output, and its exit frame follows all its output.

### Credit of a process's bytes

Each stream of bytes on a connection has its own window, so one that nobody reads stops only itself. A file's bytes always came under credit; from wire 1.8 a
process's do too.

| Bytes | Who grants | How |
|---|---|---|
| Input of an execution or a session | The agent | `input_credit` in the answer of the start or the attach is the offset that the client may send up to; `ExecutionCredit` and `SessionCredit` raise it as the process reads. A process that took its last input has the greatest offset there is, for what is sent then goes nowhere |
| Output | The client, where it named an `output_window` | The first credit of each stream is the offset it starts at and the window; `OutputCredit` raises it. Without a window the agent sends what there is |

- A credit is an offset, never a count: a frame that is lost with its connection takes nothing with it, and an attach states both anew.
- No credit frame goes before the answer that names its process.
- An attach with `exit_only` gets the exit frame and no output. It takes the place of no other connection.
- A connection that another one took a process from hears `Detached`, and gets no more of it.
- `InputRefused` names the offset up to which the input was taken; with `ended` the process takes none any more, and the agent says so once.
- `EndTransfer` ends an upload or a download that its client gives up. Frames of it that are still on the way are passed over.
- An end of the client's side is no end of its requests: they are answered, and output and downloads come as if everything were granted.

### Control frames

A `request_id` is a u64 the sender picks, unique among its requests in flight on the connection. `Error` is `{request_id?, code, message, retryable}`, `code` one of `invalid_request`, `not_found`, `conflict`, `permission_denied`, `resource_exhausted`, `unsupported`, `indeterminate`,
`internal`. A process's end is `Exit {result: {execution_id (≥ 1), exit_code (-1 to 4,294,967,295), setup_error?, oom_killed?, sentry_end?, cpu_time_us?}}`, after all its
output. Every control frame and every operation's request and answer are [schemas/agent-operations.schema.json](schemas/agent-operations.schema.json)
(JSON Schema 2020-12): `HostFrame` and `GuestFrame` are tagged by `op`, an operation by `operation` with its `payload`; bytes in a JSON frame are
standard base64. This page's rules and [guest/linux-agent.md](../guest/linux-agent.md) give their meaning.

## Idempotency

A request that starts or changes something is remembered under its key **for the sandbox, across connections**:
exec, sessions, workspace changes, hooks. **Lifecycle requests are never remembered**: a restored guest must not
answer a quiesce from before its snapshot. An upload's key names the upload itself, which outlives its open.

1. The request claims its key before it runs and owns the claim until it ends.

2. A second request with the same key and content waits for that outcome; different content is `conflict`.

3. An answer is remembered (4,096 entries or 16 MiB, each at most 4 KiB); a failure that changed nothing is not.

4. An outcome that cannot be known stays `indeterminate` for the life of the sandbox, under a bounded reservation
taken before the request starts.

5. A remembered start is answered by attaching the retrying connection from the first byte. Its key outlives the record of its
process: a retry after the process was forgotten never starts the command again, and is refused `not_found`, since it has no
output and no exit to wait for.

## Versions

The wire has a major and a minor. Its recorded digest covers the four executable files above and every hand-written
source of the wire crate; the crate's test fails when the encoding changes and the recorded digest does not. A change
raises the minor where it only adds a frame, a field or a value, and the major otherwise. A change of an input's text
that changes no frame, field or value records the digest again and keeps the version. The contract is **1.8**: minor 3
adds the reclaim step `stop_reclaim`; minor 4 adds a cached NFS mount's bounds, `cache_secs` and `cache_lookups`;
minor 5 adds the write-back of one disk, `write_back_block`; minor 6 one without a name, which writes the root back;
minor 7 what a hello says of a resting guest, `trim_free_lists_secs` and `idle_reclaim`; minor 8 the credit of a process's input and output,
an attach for the exit alone, the word to a connection that another one took a process from, the end of a transfer that its client gives up, and the
open greeting: the wire has no JSON form of a session's input any more.

| Rule | Holder |
|---|---|
| One major talks at any minor; each end sends only what the lower minor of the two defines | Both ends |
| An operation that needs a minor refuses before it sends where the peer's minor is lower: a startup build needs minor 1.3 for `stop_reclaim` and fails at once against an older agent; a mount of NFS that names a cached mount's bound needs minor 1.4, and one that names none mounts on any minor; the write-back of a disk needs minor 1.5, and one without a name, which writes the root back, minor 1.6; a guest that lacks it is never cut for a disk version: the cut would lack the guest's last seconds, and nobody could tell | The node |
| **The greeting is open, everything behind it is closed.** `Hello`, its restore seed and `HelloAck` may hold a field that the reader does not know, which it passes over: the greeting comes before either end knows what the other speaks. An unknown field anywhere else, `Ready` included, is refused | Both ends |
| An agent below 1.8 refuses a hello with a field that it does not know: the node says the two settings of a resting guest only where the description of the VM it starts names an agent of 1.7 or later, and refuses a start that asks for `idle_reclaim` of an older one (`unsupported`) | The node |
| A node speaks the majors whose host side it carries, and advertises them in its inventory | The node |
| Placement compares majors | The scheduler |
| A checkpoint records its agent's wire; a node refuses a checkpoint of a major it does not speak before anything is fetched (from its descriptor, or right after its closure is laid out for a published checkpoint) | The node |
| `agentrun-agent --wire-version` prints the version line the binary carries, ending with `;` | The agent |

## Tools image attestation

Every tools image carries a manifest; a node refuses an image whose manifest does not check out.

| Field | Rule |
|---|---|
| `format` | `tools-erofs` (a Linux tools drive) or `agent-disk-fat32` (a Windows or macOS agent disk); a node refuses another |
| `schema_version`, `guest_roots`, `guest_init`, `guest_tools` | Exactly `1`, `overlay-layers`, `/agentrun/init` and `/run/agentrun-tools`; any other value is refused |
| `tools_version` | `major.minor.patch`, now `2.7.0`. A node boots major 2 only, refuses a minor below 2.2 (the init mounts the writable root, and the agent its scratch disks, as the access-time argument says), and refuses an image with the SDK daemon below 2.3 (the agent answers the guest's metadata address). The minors: 2.3.1 the init mounts devpts and `/dev/shm` and links `/dev/fd` and the standard streams; 2.4 the drive can carry the sentry; 2.5 its OCI runtime; 2.6 `/tmp` is the root's directory on the writable disk, `/run` a tmpfs of 64 MiB, `/dev/shm` a tmpfs of the stated size or a quarter of the memory, and the agent keeps its workspaces' uppers on the writable disk; 2.7 the init mounts the root's overlay without `volatile` where the boot says so, and the agent writes back the disk under the root's overlay |
| `agent_wire_version` | A major the node speaks |
| `tools_sha256` | The image's own digest, lowercase hex; the bytes must hash to it |
| `busybox_sha256`, `agent_sha256`, `guest_init_sha256` | Required, each 64 lowercase hex digits |
| `envd_sha256`, `envd_version`, `envd_commit`, `guest_envd` | `envd_sha256` is `none`, or a digest; with a digest, `guest_envd` is `/run/agentrun-tools/bin/envd` and (`envd_version`, `envd_commit`) must be a pair the node qualifies, or the image is refused before any byte is fetched |
| `sentry_sha256`, `sentry_oci_sha256` | The user-space kernel and its OCI runtime where carried |
| `sentry_revision` | Required with `sentry_sha256`: the switcher interface revision the sentry requires; a release pairs it with its kernels' `switcher_revision` |
| Input digests, agent features | Recorded; informational |

[guest/boot-contract.md](../guest/boot-contract.md#tools-drive) describes the image's build and layout.

## Vectors

`vectors/guest-wire/` holds single frames with their expected decodes: `Hello`, a `Hello` with a restore seed,
`HelloAck`, a probe request, an alive response, a refusal at admission, a keepalive and a startup build's reclaim stop (wire
1.3), the write-back of a disk and of the root (wire 1.5 and 1.6), a restore's `Hello` with both settings of a resting guest and
a take's with one (wire 1.7), a `Hello` and a `HelloAck` with a field of a later minor; and refusals: a process's input and output as control frames, an unknown op, an idempotency key of 129 bytes, a `Hello` with no wire, an idle reclaim with no growth, a look at the free lists past an hour, an unknown field, a zero length and a length over 1 MiB. Exchanges (the handshake of each minor, an idempotent replay, a conflicting replay, a frame before
`Hello`) are agent conformance tests, not vectors.
The wire scenario list (idempotency and bounded retention, replay by offset, input taken once by offset, transfer
credit and atomic commit) is one crate, `agentrun-wire-scenarios`. The tests of the Linux, Windows and macOS agents run it over real
processes and files of the build host, each past its own agent's bounds; it does not yet run inside a guest.
