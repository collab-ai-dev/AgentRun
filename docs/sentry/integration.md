# How the agent and the node use the sentry

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The sentry's contracts with the rest of AgentRun: how the agent detects a sentry guest, prepares the tenant tree, the user namespace and the tenant with no root, starts, replaces and drives the sentry, maps executions, signals and mounts onto it, keeps the memory soft limit, and drains diagnostics; and how the control plane and the node register, pair, boot and refuse a sentry guest and its options |
| Owner area | sentry |
| Depends on | [sentry/README.md](README.md), [sentry/confinement.md](confinement.md), [sentry/memory-and-processes.md](memory-and-processes.md), [sentry/files-and-paths.md](files-and-paths.md), [guest/linux-agent.md](../guest/linux-agent.md), [guest/boot-contract.md](../guest/boot-contract.md#kernel-command-line), [control-plane/templates.md](../control-plane/templates.md#registration) |

## The agent

### Detection and the tenant tree

The guest is a sentry guest when `/proc/cmdline` holds the word `aspace=on`. The agent reads six more words of the node's, each as a
whole word of the line ([The node](#the-node)):

| Word | The agent |
|---|---|
| `agentrun_sentry_branch_barrier=on` | Starts each sentry with `--indirect-branch-barrier` |
| `agentrun_sentry_userns=on` | Starts each sentry in a user namespace of the tenant's own range ([The user namespace](#the-user-namespace)) |
| `agentrun_sentry_file_rules=off` | Starts each sentry with `--no-landlock-file-rules` |
| `agentrun_sentry_tenant_root=off` | Gives the tenant one user and no root ([The tenant with no root](#the-tenant-with-no-root)) |
| `agentrun_sentry_closed=<names>` | Starts each sentry with `--close <names>`; a name that it does not know fails the boot |
| `agentrun_sentry_network_namespaces=<0 to 64>` | Starts each sentry with `--network-namespaces-max` |

The sentry binary is `/run/agentrun-tools/bin/agentrun-sentry` when the agent runs from the tools drive, else `/usr/bin/agentrun-sentry`
of the image. A sentry guest's own root is an empty read-only tmpfs; the guest's init mounts the template's root at
`/run/agentrun-tenant` (with a user namespace, the agent mounts it, step 2 below). Before the network init, the init runs
`agentrun-agent --tenant-init`, which prepares that tree ([guest/boot-contract.md](../guest/boot-contract.md)):

1. Read `/proc/cmdline` (a file of the guest, read before the tree is entered).

2. With `agentrun_sentry_userns=on`: mount the template's overlay at the tree over copies of the layers that carry the tenant's range.

3. Name the tree. A sentry guest with no tree at `/run/agentrun-tenant` fails to start.

4. In the tree: make `/proc`, `/sys`, `/dev`, `/run` and `/tmp`; give `/tmp` mode 1777. `/tmp` is a directory of the tree, on the
writable disk under the overlay: the kernel writes back and reclaims what a tenant leaves there.

5. Mount a tmpfs (`nosuid,nodev`) at `/run` with `mode=0755,size=64m`, and one at `/dev/shm` with `mode=1777` and the bound of
`agentrun_dev_shm` (`size=<MiB>m`; absent, `size=25%`; a value that is not a number of MiB above 0 fails the tree's preparation). With a range, both add `uid=` and `gid=` of the range's first ID, the tenant's root.

6. Bind the guest's `/run/agentrun-tools`, `/run/agentrun-agent` and `/run/agentrun` at the same paths of the tree and remount each
`ro,nosuid,nodev`. The last holds the environment file ([guest/linux-agent.md](../guest/linux-agent.md#environment)): mode 0700, and
the tenant's root's.

7. Replace a `resolv.conf` link by an empty file, which the network init writes; make `/etc/machine-id` a link to the guest's machine
ID file. A read-only `/etc` keeps what the image shipped.

Users, programs and mount targets are resolved within the tree; the agent's job within the tree wears the file identity of the tenant's
root (the range's first ID where there is a range).

### The user namespace

With `agentrun_sentry_userns=on`, the tenant's IDs 0 to 65535 are the guest's IDs 100,000 to 165,535, a range that no other user of the
guest has. The guest kernel maps them; no code of the agent or the sentry translates an ID of a file.

| Part | What it does |
|---|---|
| The tenant's namespace | One map line for users and one for groups: `0 100000 65536`. The agent makes one namespace for each sentry start and passes it with `--userns-fd`; the sentry joins it as the first step of its change of user ([confinement.md](confinement.md#the-confinement)). The launcher's root is not mapped, so the sentry takes the guest's overflow ID as the launcher's user of the control channel |
| How the agent makes one | A child unshares `CLONE_NEWUSER` and writes one byte to a pipe (1 when it did), then waits on a second pipe. The parent, still root of the guest's namespace, writes the child's `uid_map` and `gid_map` (one write of every line each, as the kernel takes no second), opens `/proc/<child>/ns/user`, closes the second pipe and reaps the child. One make runs at a time: a child that never executes holds a copy of every descriptor open at its fork, so two concurrent makes would keep each other's children waiting. The agent closes its descriptor of the namespace once the sentry is started |
| The layers | `--tenant-init` mounts the overlay over copies of the image and the disk that carry a second namespace: the tenant's line and `65536 0 1`, so the overlay's mounter, the guest's root, makes its work files and whiteouts as the disk's 65536, which is no ID of the tenant. A copy is `open_tree(OPEN_TREE_CLONE |
| The network | The guest's network namespace belongs to the guest's first user namespace, where the sentry's capabilities do not count. The network init sets `net.ipv4.ip_unprivileged_port_start` to 0 and `net.ipv4.ping_group_range` to `0 2147483647` |
| Limits | A tenant's ID above 65535 is not mapped: a change to it fails, and a file of a template that it owns reads as the overflow ID. An NFS mount takes no map, so its owners read as the overflow ID |

### The tenant with no root

With `agentrun_sentry_tenant_root=off`, the tenant is one user, the user of the first process that the agent starts in the sentry, and
holds no capability.

1. At boot the agent starts no sentry. The first execution names the user; the agent then starts a sentry for that user with
`--tenant-user UID:GID[:GROUP,GROUP...]`. The agent executes it as root, as every sentry: the start's confinement needs root (it
writes two sysctls, makes the mount and PID namespaces with no user namespace, mounts and pivots its root), and the sentry becomes
the one user with no capability at its change of identity, before Landlock and before it serves
([confinement.md](confinement.md#the-three-identities)). The template's start is that first execution, so the startup snapshot holds
the sentry as before.

2. The user stays the user of every later sentry: the agent's record of the sentry keeps the last sentry, dead or alive, until the next takes its place.

3. Before it asks the sentry, the agent refuses an execution of root ("the template's start gives the tenant no root, and the process is
root's") or of another user, compared by UID, GID and the groups sorted without repeats ("the template's start gives the tenant one
user, U:G, and the process is of U2:G2"). The refusal is an unsupported request. The start of a sentry checks again under its own lock.

4. The node's settle commands of a startup build run as root: the agent refuses them, the node logs it, and the build goes on.

So `sudo`, `su` and a package install do not work in such a sandbox. A program that the user may run and not read does not start, and a
set-ID program runs with its caller's identity.

### Start

With a tenant root, the agent starts the sentry at boot, after it has moved itself into the workload cgroup (so the sentry and every
tenant page count to the workload) and before its listeners accept; a failure there is logged, and the first execution tries again. Later,
an execution that finds no live sentry starts a new one. Before it enters the workload cgroup, the agent reads the sentry binary's
loaded segments ahead (`posix_fadvise(WILLNEED)`), so those page cache pages are charged to the agent's cgroup and the workload's reclaim
at its limit cannot take the code of the sentry's memory watch
([memory-and-processes.md](memory-and-processes.md#the-memory-watch)); a read-ahead that fails is logged and the boot goes on.
Starting:

1. Mount a private tmpfs at `/run/agentrun-sentry` (`nodev,nosuid,noexec`, `mode=0700,size=64k`) unless one is mounted there.

2. Make `/run/agentrun-sentry/<n>` (`<n>` is the agent's PID XOR the clock's nanoseconds within the second); bind and listen on
`<n>/control.sock`; make `<n>/root`.

3. Open `/dev/aspace` (`O_RDWR | O_CLOEXEC`) and the tenant tree's root (`O_PATH | O_DIRECTORY | O_CLOEXEC`): the view's `/`, the one
mount that reaches the sentry as a descriptor.

4. Mount `<n>/mounts` as a tmpfs (`nodev,nosuid,noexec`, `mode=0755,size=64k`), make it shared, and open it `O_PATH`: the **bind point**
below which the agent binds every other view mount. Make the control directory's own mount private, so a mount can move out of it.
Make `<n>/stage`.

5. Make a log pipe; a thread (64 KiB stack) reads it in 4 KiB pieces into a ring of 64 KiB of whole lines, which outlives the sentry.

6. With a range, make the user namespace ([The user namespace](#the-user-namespace)).

7. Start the sentry with an empty environment, standard input from `/dev/null`, a process group of its own, only the named descriptors
inheritable, and these arguments in order: `--log-fd`, `--aspace-fd`, `--control-fd`, `--confine <n>/root`, `--bind-point-fd`,
`--no-guest-record-locks` (always: the sentry is the only process that locks a tenant file, so a record lock of the guest kernel would
exclude nobody and cost a guest call, [io-and-pseudo-files.md](io-and-pseudo-files.md#record-locks-and-flock)), then
`--indirect-branch-barrier`, `--close`, `--network-namespaces-max`, `--userns-fd`, `--no-landlock-file-rules` and `--tenant-user` where they apply, then `--bind-fd <root> /`.
No watchdog thread (the owner's choice: an idle sentry under the agent wakes for nothing): the agent asks `Health` at each look of a
diagnostics lease (each period of 1 to 60 s, and at each event, whether or not the look takes a sample) and in each drain's agent
part, so the check runs only while someone records; its bound is the default 180 s.

8. Close the agent's copy of the namespace; connect before dropping the listener (a sentry that dies then resets the connection, and the
`Hello` fails instead of hanging); close the device, the root, the bind point and the log's write end.

9. Start a reader thread (256 KiB stack); send `Hello` and wait for `Hello` with version 8.

10. If the node has set the memory guard, post `MemoryGuard` with its setting ([The memory soft limit](#the-memory-soft-limit)).

11. Synchronize the view ([Mounts](#mounts)), so every mount but `/`, those present at the start included, enters through `AddBind`.

**When the sentry ends** (end of file, a read error, a frame whose length field is below 4, so shorter than its ID, or a length field
above the frame bound of 8 MiB), the agent:

1. Marks it dead and fails every pending request.

2. Sends `SIGKILL` to the sentry's process group: the waiter, the sentry and every process in it end, where only the connection broke.

3. Waits until no process of that group is left, so no process it reports ended still holds a port or a file
([decisions/register.md](../decisions/register.md), D-35).

4. Finishes every process it holds with exit code **137**.

5. Under the view's lock, detaches the bind point with every tenant bind below it and each bind left in the stage, and removes the stage,
the socket, the root and the control directory where each is empty (a directory is never emptied).

Before it starts the next sentry, it detaches the dead sentry's mount area and removes its control directory, so no bind of a tenant mount
outlives the sentry that used it: a bind left there would keep the filesystem of a tenant mount mounted after the agent's own unmount
of it answered success.

### Requests

The agent matches replies to requests by ID; a frame that decodes as no reply and no event (a length field of 4, an unknown kind) is
dropped. A request waits with no bound, a diagnostics request at most 5 s (a late reply is dropped),
a posted request (a signal, a session kill, a resize, `MemoryGuard`) not at all. An `Exited` event finishes its leader; one that arrives
before its leader is registered waits in a table of early exits.

**An execution** in a sentry guest:

| Request | Mapping |
|---|---|
| No confinement, or `kernel` | Runs in the sentry |
| `hardened` or `sandbox` | Refused: `this guest runs every process inside its sentry; no other confinement applies` |
| `kernel` in a guest without the sentry | Refused as unsupported: `this guest was not built with the sentry` |
| A workspace | Refused: `this guest runs every process inside its sentry; no workspace applies` |
| `whole_tree` | Refused: the sentry signals a group or a session, and counts no CPU time of one command's own |
| Identity | The request's user and groups (root: 0, 0, none); in a tenant with no root, refused as above unless it is the one user |
| Program | `argv[0]` with a `/` as it is; else searched within the tree in `PATH` of the environment (its last entry), else the agent's own `PATH`, else `/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin`; the first regular file wins, and none fails the start (`ENOENT`) |
| Environment | The agent's own variables overlaid by the request's |
| `Spawn` | argv (the found program first), envp, cwd (default `/`), the identity, `new_session`, and the execution's `oom_score_adj`; a value outside -1,000 to 1,000 is logged and not sent. Pipes as descriptors 0, 1 and 2 (the read end of the input pipe, the write ends of the output and error pipes), or the sentry's own terminal fed by two pipes (input read end, output write end) with the size. Every pipe is made close-on-exec |

A process in the sentry belongs to the sentry: the agent holds a **leader** with no guest PID, which ends only by its `Exited` event. A
leader's signal is a posted `Signal{group: true}`; a session kill is `KillSession`; a resize is `Resize`. Exit codes: an exit is its code,
a signal `128 + N`.

### Mounts

After a request that changes mounts (a block, NFS or virtio-fs mount or unmount, NFS placeholders, toolkits, an export, filesystems), the
agent **synchronizes the view** before it answers; a failure answers a retryable internal error (`the sentry's view of the mounts did not change`).

1. **The view**: the agent's `/proc/self/mountinfo` at and below the tenant tree, keyed by the tenant path (`\040` read as a space), without
`proc`, `sysfs`, `devtmpfs`, `devpts`, `cgroup`, `cgroup2`, `mqueue`, `debugfs`, `tracefs`, `securityfs`, `bpf`, `pstore`, `configfs` and
`hugetlbfs` mounts; the last line for a path wins (a mount over a mount), with its mount ID.

2. Under the view's lock: a path that is gone leaves through a detached removal; a new path, or one whose mount ID changed, enters.

3. **Entering** `m<N>` (a counter of the sentry's start): make `stage/m<N>`; bind the tenant's place there (`MS_BIND`, not recursive);
remount it `MS_BIND | MS_REMOUNT` with `nodev,nosuid` plus `ro`, `noexec`, `noatime`, `nodiratime`, `relatime` as its line of
`mountinfo` has them (`strictatime` when it has neither `noatime` nor `relatime`: a remount sets every flag anew); make `mounts/m<N>`
and move the bind there (`MS_MOVE`); remove the stage directory; send `AddBind{path, below: "m<N>"}` with no descriptor
([confinement.md](confinement.md#the-server)); detach the bind of a mount it covers and remove its directory. A failure undoes the
steps. The bind gets its flags in the private stage first because the sentry's slave copy takes the flags a mount has when it
appears. **The sentry opens the mount below its own copy of the point, so it never holds a directory of the agent's namespace.**

4. **Removing**: send `RemoveBind` first (the sentry's descriptor would hold its copy busy), then unmount the bind (strict: no flag;
detached: `MNT_DETACH`) and remove its directory. A strict unmount that the guest refuses (`EBUSY` while a tenant holds a file of the
copy) puts the mount back with `AddBind` and answers the error. `Holders{path, limit}` names the processes that hold it
(`<pid> (<comm>)`); a sentry that does not answer names none.

A disk, NFS or virtio-fs unmount releases strictly first and answers busy on `EBUSY`; its detach paths release detached. A tenant's
file is of the sentry's copy, so the agent's own unmount of its mount would succeed while a tenant holds a file: the strict release is
what keeps the meaning of a strict unmount.

### The memory soft limit

The kernel's OOM killer sees the sentry as one process, so the sentry ends tenant processes itself before the cgroup's limit:

1. In a sentry guest the agent writes `memory.high = limit - limit / 16` beside `memory.max` at each resize (the soft limit follows the
base limit, not a rescue's raise).

2. The sentry's memory watch reads the workload cgroup and ends one tenant process at the soft limit
([memory-and-processes.md](memory-and-processes.md#the-memory-watch)). The agent's own memory guard still watches and counts, and
ends no process in a sentry guest: every process of the workload but the agent is the sentry or a helper of it, whose end would end
every tenant process.

3. The node's early-kill setting reaches the sentry as `MemoryGuard{early_kill}`: posted to the running sentry when the node sets it,
and to each sentry the agent starts later, before any process. A sentry that heard none ends processes.

4. On `EndedForMemory`, which comes before the process's `Exited`, the agent marks the leader as ended by an OOM kill, keeps at most 64
characters of the name (the tenant names its process), prints it escaped on its log, and counts the end as an OOM kill of the
cgroup's scope with its resident bytes (pages times 4,096) in the guest's usage record.

Only the agent's own sentry is handled this way; a container's sentry lives in its own cgroup.

### Diagnostics

A guest diagnostics drain that asks for sentries answers, within **384 KiB of answer** and a deadline of 10 s:

1. The agent's sentry (when no container is named): its metrics and its watchdog check (`Health`), 5 s each, and its log lines past the
drain's cursor; with no running sentry, `the sentry ended; its log holds its last lines`.

2. The OCI runtime's sentries from the guest index ([oci.md](oci.md#the-guest-index)), at most 64 reports in all, while 8 KiB of room
remains; each connection and request waits at most `min(time left, 5 s)`; the log is read from its file.

3. Metrics above half the room are dropped with an error; the log gets half of the text room, at most 64 KiB; errors are joined and cut to
1,024 characters.

4. **Cursors**, one for each sentry (`agent:<ring serial>`, `oci:<waiter pid>`): an acknowledgement of an open offer confirms up to its
end; a source shorter than the confirmed end is new and resets; skipped bytes count as lost; whole lines only; at most 8 offers open;
cursors of gone sentries are dropped.

Each look of the agent's sampler also asks `Health`, which paces the agent's sentry's watchdog (bound 180 s); with no lease, no check
runs. **Dumps** answer on
request within 896 KiB: the newest 16 KiB of log, `Threads`, and the dump of each sentry through its waiting parent
([confinement.md](confinement.md#dumps)); a cut is marked and names how to ask for one sentry alone.

### Templates, snapshots and failures

- **The sentry starts during the template's build**, before its startup snapshot (with no tenant root, at the template's start, which is
the first execution). Its code and first heap sit in the template's memory, and every restored clone shares those pages until it writes
them; no garbage collector writes them.

- An application address space is guest kernel state: a capture takes it and a restore brings it back. The sentry keeps no checkpoint
of its own, and a process in it runs on after a restore as every guest process does. Its clocks are the guest kernel's, so nothing
in the sentry adjusts after a restore. A startup snapshot keeps the kernel command line it was booted with (mitigations,
`ia32_emulation`, the sentry's options): a restore cannot change them, and a restore reads no kernel file.

- The sentry and the agent of one guest come from one tools drive, and a snapshot carries both, so they never differ.

| Failure | What happens |
|---|---|
| The sentry ends | Every process inside it ends; the agent ends each execution and session with exit code 137, and starts a new sentry for a later request. Nothing falls back to a run outside the sentry. Each execution's end says how the sentry ended ([below](#how-a-sentry-ended)) |
| The control connection ends while the sentry lives (it closes a connection on a frame it refuses) | The agent kills the sentry's process group and waits until no process of it is left before it reports the processes ended (137) and starts the next ([decisions/register.md](../decisions/register.md), D-35) |
| The switcher faults in the guest kernel | A sentry guest boots `oops=panic` and the node's base line holds `panic=1 reboot=k`: an oops panics the guest, the VMM exits, and the node ends the run with that reason. Without `oops=panic` an oops in process context would kill only the faulting sentry thread and leave a tainted kernel running |
| Memory runs low | [The memory soft limit](#the-memory-soft-limit); the guest kernel's OOM killer, as the last resort, kills the whole sentry, and the first row applies |

### How a sentry ended

Once the control connection ends, the agent gives the sentry 500 ms to end by itself and reads the status of its waiting parent, which
takes the sentry's status as its own. Then it kills what is left. `ExecResult.sentry_end` carries the kind to whoever reads the
execution's end:

| Kind | Status of the parent |
|---|---|
| `panic` | 134. `panicked_at` is the file and the line from the log's `panic` record, at most 256 bytes; the panic's text stays in the log |
| `refused_call` | 128 plus `SIGSYS`: a call that the sentry's own filter refuses |
| `fault` | 128 plus `SIGILL`, `SIGBUS`, `SIGFPE` or `SIGSEGV` |
| `killed` | 128 plus `SIGKILL`: the guest kernel for memory above all |
| `stopped` | None within the 500 ms: the sentry lived on and the agent ended it |
| `exit` | Any other |

The SDK daemon is an execution like every other, and the node watches its end in each sandbox that runs it, with and without
diagnostics. It counts each sentry's end by its kind, logs it, and counts apart a panic at a place where another sandbox's sentry
panicked within the hour ([operations/metrics.md](../operations/metrics.md)). In a sandbox without the daemon the reader of an execution
learns of the end, and the node does not.

## The control plane and the node

### Registration and tools releases

A template's start carries `sentry` (boolean, default false) and `sentry_options`
([control-plane/templates.md](../control-plane/templates.md#registration)). Absent, each option takes its default.

| Option | Default | The guest gets | Cost or limit |
|---|---|---|---|
| `cpu_mitigations` | false | `mitigations=off` when false; the kernel's own default when true | The mitigations guard the sentry and the guest kernel from the tenant's code |
| `indirect_branch_barrier` | false | `agentrun_sentry_branch_barrier=on` | **Requires** `cpu_mitigations`: the kernel gives no barrier with `mitigations=off`, so a start that asks for it without them is refused |
| `user_namespace` | false | `agentrun_sentry_userns=on` | A tenant's ID above 65535 is not mapped; an NFS mount shows each owner as the overflow ID |
| `landlock_file_rules` | true | `agentrun_sentry_file_rules=off` when false | False keeps the sentry's Landlock scopes and its refusal of devices, and saves the rules' check of each open (M-164) |
| `tenant_root` | true | `agentrun_sentry_tenant_root=off` when false | False gives the tenant one user, the start's, which must not be root |
| `randomize_kstack_offset` | false | `randomize_kstack_offset=on` | Each call of the guest kernel runs at one of 64 offsets of its stack; it costs each kernel entry, and a call of the sentry enters twice (M-165) |
| `init_on_alloc` | false | `init_on_alloc=1` | The guest kernel zeroes each page and object it allocates; it costs each allocation, a fork's above all (M-165), and adds no written memory to a restored guest (M-166) |
| `multicast`, `urgent_data`, `congestion_control`, `socket_timestamps` | true | `agentrun_sentry_closed=` with the names of those that are false | False closes the feature to the tenants ([network-and-ipc.md](network-and-ipc.md#what-a-start-closes)). On by default: a template that finds its peers by multicast must go on working, and its owner would not learn why it does not |
| `network_namespaces_max` | 64 | `agentrun_sentry_network_namespaces=`, where the start names it | With 0 no network namespace is made, so a container engine in the guest has the host's network alone |

Registration refuses `sentry_options` without `sentry: true`, and a barrier without mitigations. It does not check the start's user
against `tenant_root`: the agent refuses a root execution in the guest. Every guest kernel zeroes its stack variables whatever the
options say (a build setting of the kernel, which no argument turns off). A tools release holds at most 8 kernels, one for each backend
and architecture; a drive that carries a sentry revision must be a Linux drive, and every kernel's switcher revision must equal the
sentry revision of every drive of the same architecture
([control-plane/templates.md](../control-plane/templates.md#tools-releases)).

### The node

At create (not at a restore, which keeps its snapshot's guest), for a start with `sentry`:

1. The backend must be Firecracker or Cloud Hypervisor, else infeasible (`this backend offers none`).

2. The guest must be x86_64 Linux, else infeasible.

3. **Pairing**: with a pinned tools image, the pin's sentry revision must exist and equal its kernel's switcher revision. With the node's
own configuration, the node must hold a drive that carries a sentry revision, and its kernel for this backend must be attested: at
start the node reads each configured kernel's manifest: a SHA-256 that does not match the kernel or a malformed revision fails the node's
start ([guest/boot-contract.md](../guest/boot-contract.md#kernel)); a switcher revision that differs from the drive's leaves that
backend without the sentry (logged). A drive's attestation with a sentry digest needs a revision above 0.

4. Options default as the table above says; a barrier without mitigations is invalid. A start without the sentry that names options is
invalid.

**The boot line** of a sentry guest: the node drops the 34 arguments the sentry owns from its base line (`aspace=`,
`randomize_kstack_offset=`, `init_on_alloc=`, `agentrun_sentry_branch_barrier=`, `agentrun_sentry_userns=`,
`agentrun_sentry_file_rules=`, `agentrun_sentry_tenant_root=`, `agentrun_sentry_closed=`,
`agentrun_sentry_network_namespaces=`, `ia32_emulation=`, `oops=`, `transparent_hugepage=`,
`transparent_hugepage_shmem=`, `transparent_hugepage_tmpfs=`, `mitigations=`, `nospectre_v1`,
`nospectre_v2`, `spectre_v2=`, `spectre_v2_user=`, `spectre_bhi=`, `nopti`, `pti=`, `mds=`, `tsx_async_abort=`, `mmio_stale_data=`,
`retbleed=`, `spec_store_bypass_disable=`, `nospec_store_bypass_disable`, `l1tf=`, `srbds=`, `gather_data_sampling=`,
`reg_file_data_sampling=`, `spec_rstack_overflow=`, `nosmt`; an entry ending in `=` is a prefix, another matches itself or itself with
`=value`), then adds, in this order, `aspace=on`, `ia32_emulation=off`, `oops=panic`, `transparent_hugepage=never`,
`transparent_hugepage_shmem=never`, `transparent_hugepage_tmpfs=never`, `mitigations=off` unless `cpu_mitigations`,
then `agentrun_sentry_branch_barrier=on`, `agentrun_sentry_userns=on`, `agentrun_sentry_file_rules=off`,
`agentrun_sentry_tenant_root=off`, `randomize_kstack_offset=on` and `init_on_alloc=1` as the options ask
([guest/boot-contract.md](../guest/boot-contract.md#kernel-command-line)). The node's own `kernel_features.cpu_mitigations` does not
decide this for a sentry guest, and a guest outside the sentry gets none of these options.

**Diagnostics**: every drain asks for sentries (an agent below wire 1.2 is not asked). The node stores a drain's sentry report when it is worth keeping: the drain
carried samples (the guest was past its watermark), the log has new lines, a part failed, the health check found a stuck thread, the
thread table was busy, or the asynchronous dispatch was stuck; it keeps the latest 64 a sandbox, and acknowledges the next offer only after its store took the batch.
`GET /v1/sandboxes/{id}/diagnostics` answers them as `sentries`. `POST /v1/sandboxes/{id}/diagnostics/sentry-dumps` (at most 64
containers, each name at most 1,024 bytes) needs a running sandbox (`Conflict` otherwise), asks the agent within 30 s, and refuses an
agent below wire 1.2 ([contracts/api/sandboxes.md](../contracts/api/sandboxes.md#usage-and-diagnostics)).

## Tests

| Test | Checks |
|---|---|
| Agent | The program search (a name with a slash as it is; a bare name in the process's `PATH`); the binary path (the drive's only for an agent on the drive); 137 for a lost sentry and `128 + N` for a signal; the view without and with a tree (a mount over a mount names the top one, escaped spaces, the agent's trees excluded, `/dev/shm` kept); a bind's flags keep the source's `ro`, `noexec` and access-time mode and add `nodev`, `nosuid`; a tenant with no root is the user of its first process, and root and another user are refused; the one user is written `UID:GID[:G,G]` as the sentry reads it |
| Agent drills (root, a guest with the switcher) | An early mount is visible; a later mount only after the view changed; a strict release with a holder answers busy and the mount comes back; after the holder is killed the release succeeds. A sentry that dies leaves no bind point, no bind and no control directory. A sentry that closes its connection on a refused frame while its process runs is ended with every process in it |
| User namespace | A tenant's range maps its IDs and no ID above; a mapped copy of a mount reads and writes the tenant's own IDs; namespaces made on several threads at once each end |
| Log ring | Whole lines within the bound; a line longer than the ring keeps its end; positions since the sentry's first byte; the cursor's confirm and resend; lost bytes and a new source; dumps' newest lines; a small room; a text past its room keeps its whole first lines and says so |
| Node | Switcher arguments only for a sentry start; mitigations, barrier and every option from the start; owned arguments dropped (`nosmt=force` dropped, `nospectre_v2x` kept); a barrier needs mitigations; pin pairing (equal revisions pass; another, none, or no kernel refused); `worth_keeping`; reports kept and trimmed; an older agent gets no sentries; a tenant reads only its own dumps |
| Control plane | Registration rules; kernel and sentry pairing in a release |
