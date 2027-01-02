# The sentry's OCI runtime

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | `agentrun-sentry-oci`: an OCI runtime with runc's command line that runs each container in a sentry of its own: where it runs, packaging, the command line, errors, state, what it reads of a spec, create, the sentry's launch, mounts, the user namespace, namespaces, the keeper, cgroups, the seccomp compiler, the console, start, exec, the other commands, the guest index, and limits |
| Owner area | sentry |
| Depends on | [sentry/README.md](README.md), [sentry/confinement.md](confinement.md), [sentry/integration.md](integration.md), [guest/boot-contract.md](../guest/boot-contract.md#tools-drive) |

## Where it runs

The runtime runs on a kernel with the switcher, booted with the sentry's arguments, so that the switcher's device exists. Its drills run
in a sentry guest: the template's start sets `sentry` and the node puts the sentry's arguments on the kernel command line
([integration.md](integration.md#the-node)). containerd's runc shim (or CRI-O) drives the runtime; **containerd runs outside every sentry**. The runtime needs, in its own mount namespace,
`/dev/aspace`, the guest's cgroup2 hierarchy at `/sys/fs/cgroup`, the guest's `/proc`, and the guest's `/run` (where it writes the index
the agent reads). A sentry guest's own root is an empty read-only tmpfs that only the agent uses, and the tenant tree has none of these.

**Production runs no Kubernetes and no containerd in a sentry guest** (the owner's decision of 2026-11-17). A pod runs in the sentry
only on a plain Kubernetes node: a RuntimeClass names a runtime handler of the node's own containerd, and that containerd starts each
container of the pod through `agentrun-sentry-oci`. What such a node needs (its kernel with the switcher, booted with `aspace=on`,
`ia32_emulation=off` and `oops=panic`; the two binaries; the handler and the RuntimeClass) is settled as sandbox-lab leaves it: no production path runs it
([decisions/open-questions.md](../decisions/open-questions.md#pods-in-the-sentry-on-a-plain-kubernetes-node)). The runtime below is
complete whatever that node's layout; its qualification starts containerd from a test-only init of a sentry guest, in the guest's own
namespaces and outside the agent and every sentry ([The drills](#the-drills)): a drill cannot start it through the agent, whose every
execution runs in its sentry. The agent's own executions run in the agent's sentry, as in every sentry guest.

**What the runtime's process must hold.** The runtime runs as root of the guest's first user namespace, with every capability: it
mounts, makes and enters namespaces, writes the maps of a child's user namespace, writes cgroup files and signals any process. Every
command runs on one thread until the `exec` proxy starts its signal thread, so a change of a namespace is the whole process's, and a
child after a fork is a whole copy. The guest kernel must offer cgroup version 2 and `openat2`, and, for a mount with a mapping of
IDs, `open_tree`, `mount_setattr` with `MOUNT_ATTR_IDMAP` and `move_mount`. The runtime reads one boot argument, the branch
barrier's ([The sentry's launch](#the-sentrys-launch)). The guest's start gives the others (`aspace=on`, `ia32_emulation=off`), and a
sentry does not start without them ([confinement.md](confinement.md#the-confinement)).

## Packaging

A static musl binary built with the sentry's release profile (fat LTO, `opt-level` 3), stripped of debug sections, on the tools drive
beside the sentry as `/agentrun/bin/agentrun-sentry-oci`, its digest in the drive's manifest (`sentry_oci_sha256`). It finds the sentry
beside its own executable (`no agentrun-sentry beside <exe>` otherwise). containerd's runc shim drives it through its `BinaryName` option;
CRI-O through its runtime path.

## The command line

**Global flags** come before the command; a word that starts with `-` before the command is a global flag, its leading dashes trimmed, its
value the next word or after `=`.

| Flag | Effect |
|---|---|
| `--root DIR` | The state directory; default `/run/agentrun-sentry-oci` |
| `--log FILE` | A failed command appends its error line here |
| `--log-format text \| json` |  |
| `--systemd-cgroup` | Parses; `create` refuses it |
| `--debug` | Accepted, no effect |
| `--version`, `-v` | Prints `agentrun-sentry-oci <version>` and `spec: 1.2.0` |
| `--help`, `-h` | Prints the help |
| Any other | `flag provided but not defined: --X` |

| Command | Operands | Flags | Notes |
|---|---|---|---|
| `create` | id | `--bundle`/`-b` (default `.`), `--pid-file`, `--console-socket`, `--preserve-fds N`, `--no-pivot`, `--no-new-keyring`, `--detach` | The last three have no effect; `--preserve-fds` other than 0 is refused after the spec is checked |
| `start`, `state`, `pause`, `resume` | id | — |  |
| `kill` | id [signal] | `--all`/`-a` | Default `SIGTERM` |
| `delete` | id | `--force`/`-f` |  |
| `exec` | id | `--process`/`-p FILE` (required: the runtime takes no command as operands), `--detach`/`-d`, `--pid-file`, `--console-socket` |  |
| `ps` | id | `--format`/`-f table \| json` |  |
| `update` | id | `--resources`/`-r FILE \| -` (required) |  |
| `list` | — | `--format`/`-f` (any value but `json` is the table), `--quiet`/`-q` (no effect) |  |
| `metrics` | id | — | Operator: the sentry's metrics as Prometheus text |
| `debug` | id | Exactly one of `--threads`, `--health`, `--stacks [--symbols FILE]`, `--log [--lines N]` (default 200), `--call-metrics calls \| latency |  |
| `version`, `help [command]` | — | — |  |
| `__exec-proxy`, `__keeper` | — | `--process`, `--console-socket`, `--ready-fd` | Internal, not in the help |

Any other command (`features`, `run`, `spec`, `events`, `checkpoint`, `restore` included) fails with one usage error naming the commands
the runtime takes. Word rules: `--` ends the flags; a lone `-` is an operand; `--x` and `-x` match any name of the flag; a switch takes
`=true` or `=false`; a flag the command does not take is an error; `--help` prints the command's help. **The container ID** is 1 to 1,024
bytes of `[A-Za-z0-9_+.-]`, not `.` or `..`. Every command checks it (`invalid container id "<id>"`, a usage error), so no ID names a
path outside the state directory.

**Errors**: each writes `agentrun-sentry-oci: <message>` to standard error and exits 1; after the command line parses, it also appends a
line to `--log`: JSON `{"level":"error","msg":...,"time":<RFC 3339, 9 fraction digits>}` or text `<time> level=error msg=<quoted>`. A
usage error never reaches `--log`. `debug --health` exits 1 on a finding with no error line.

| Kind | Message | When |
|---|---|---|
| Usage | The message alone | A command line the runtime does not take, a bad ID |
| Refused | The message alone | A property or a request that the sentry cannot honor; each names the property |
| State | The message alone | The container's status does not allow the command |
| Missing | `container <id> does not exist` | No directory, or a directory with no record |
| I/O | `<what the runtime did>: <the system's error text>` | A failed call of the guest kernel |
| JSON | `<what the runtime did>: <the parser's error>` | `config.json`, `process.json`, the resources, the record |
| Sentry | `the sentry: <message>` | A request answered with an error or with another reply, or a closed connection |

## State

**Who reaches it.** The runtime makes `--root` when it is missing, as root with mode 0700, and each `<root>/<id>/` as root with mode
0700, both modes set explicitly so that no umask widens them; an existing `--root` is used as it is (containerd's runc shim names
`/run/containerd/runc/<namespace>`). The control socket lies in `<root>/<id>/`, so only root reaches it: that is what keeps another user
of the guest from it where the sentry admits the guest's overflow ID ([confinement.md](confinement.md#control-channel)).

`<root>/<id>/` holds `state.json` (written to `state.json.tmp` and renamed, no sync), a `lock` file (`flock`, mode 0600), `sentry.sock`,
the sentry's empty root `root/`, the mount area `mnt/`, `sentry.log` (the sentry's standard error) and `seccomp.bpf` (the compiled filter
and one log byte). `state.json` is one JSON object:

| Key | Type | Value |
|---|---|---|
| `id` | String | The container ID |
| `bundle` | String | The bundle's canonical path |
| `rootfs` | String | `root.path`, joined to the bundle when relative |
| `pid` | Integer | The container's PID: the sentry's waiting parent, or the keeper; 0 before `create` starts one |
| `pid_start` | Integer | That PID's start time in clock ticks, field 22 of `/proc/<pid>/stat`; it tells a reused PID apart |
| `init` | Integer | The sentry's ID of the first process; 0 until the sentry answers the `Spawn` |
| `started` | Boolean | `start` ran |
| `created` | String | RFC 3339 in UTC with 9 fraction digits and `Z` |
| `cgroup` | String | The cgroup's directory |
| `annotations` | Object | The spec's annotations |
| `keeper` | Boolean | The PID is a keeper and no sentry runs; a record without the key reads false |
| `own_cgroup` | Boolean | The cgroup directory did not exist before `create`; a record without the key reads false |

`state` prints the OCI state (`ociVersion` `1.2.0`, ID, PID or 0 when stopped, status, bundle, root, created, owner `""`, annotations).

**The record names where a `create` is.** `create` writes it three times, so a command that finds a `create` not finished knows what
exists:

| `pid` | `init` | `keeper` | The `create` |
|---|---|---|---|
| 0 | 0 | Any | Made no sentry and no keeper yet, or was killed before it recorded one: **unfinished** |
| Not 0 | 0 | False | Started its sentry and waits for the sentry's hello or for the first process: **creating** |
| Not 0 | Not 0 | False | Finished |
| Not 0 | 0 | True | Finished (a keeper has no first process) |

**Status**, derived at each read: **stopped** when the recorded PID has no `/proc` stat, is a zombie, or has another start time (PID 0
included); else **paused** when `cgroup.freeze` reads 1; else **running** when started, else **created**.

**The lock.** `create` holds it from the directory's creation to its end, its unwinding included. `start`, `pause`, `resume` and `update`
take it and wait. `exec` holds it only while it reads the record. `state`, `ps`, `list`, `metrics` and `debug` take none. `kill` and
`delete` try it without a wait first. Where a **creating** `create` holds it, they act on the PID that the record names and never wait
for that `create` ([A create that waits for its sentry](#a-create-that-waits-for-its-sentry)). Where another command holds it, they wait.

## What the runtime reads of a spec

A property that the runtime does not know is ignored, as the runtime specification asks. A known property that the sentry cannot honor
fails `create` with an error that names it: nothing degrades silently. `exec` checks its `process.json` by the `process` rows.

| Property | Handling |
|---|---|
| `ociVersion` | Empty, or a text that starts with `1.`; another is refused (`ociVersion X is not 1.x`) |
| `root.path` | Required and not empty; a relative path is joined to the bundle. The view's `/` |
| `root.readonly` | The root's bind is remounted read-only, and the sentry shows `/` read-only |
| `process.args` | Required, not empty. The sentry finds a name with no `/` in the directories of `PATH` of `process.env`, in the view, as `execvp` does |
| `process.env` | The process's environment, as given |
| `process.cwd` | Absolute; empty reads `/`. Resolved and made at `create` ([Places and the working directory](#places-and-the-working-directory)) |
| `process.user` | `uid`, `gid`, `additionalGids`, `umask` (absent: the sentry's 022) |
| `process.capabilities` | The five sets as masks; 41 names (`CAP_` optional, any case), an unknown name refused; an effective one outside permitted, or an ambient one outside permitted and inheritable, refused. Absent: the sets that the user gets |
| `process.rlimits` | The 16 names `RLIMIT_CPU` to `RLIMIT_RTTIME`, as the resource numbers 0 to 15; an unknown name, or soft above hard, refused |
| `process.noNewPrivileges` | Passed |
| `process.oomScoreAdj` | -1,000 to 1,000, else refused. Written to the runtime's own `/proc/self/oom_score_adj` before the sentry starts, which inherits it, and passed for the first process |
| `process.terminal`, `process.consoleSize` | [Console](#console); a height or width above 65,535 reads 65,535 |
| `process.commandLine` | Refused when present |
| `process.apparmorProfile`, `process.selinuxLabel` | Refused when not empty: the guest has neither |
| `process.ioPriority`, `process.scheduler`, `process.execCPUAffinity` | Refused when not null |
| `hostname`, `domainname` | The names of a new UTS namespace and of the sentry's first UTS namespace; empty reads absent |
| `mounts` | [Mounts](#mounts) |
| `hooks` | Refused when any of the six lists holds an entry |
| `annotations` | Kept in the record. `io.kubernetes.cri.container-type` or `io.kubernetes.cri-o.ContainerType` with the value `sandbox` makes the spec a pod's **sandbox container** ([The keeper](#the-keeper)) |
| `linux.namespaces` | [Namespaces](#namespaces) |
| `linux.uidMappings`, `linux.gidMappings` | [The user namespace](#the-user-namespace) |
| `linux.sysctl` | A key must start with `net.` and hold no `..` and no `/`. Any key needs a network namespace that is new or joined: the write would otherwise change the guest's. Each is written to `/proc/sys/<key with / for .>` after the namespaces are entered |
| `linux.cgroupsPath` | Made absolute and clean; empty reads `/<id>`; `/` is refused |
| `linux.resources` | [Cgroups](#cgroups). Refused: `hugepageLimits`, `rdma`, a `network` object, `memory.disableOOMKiller` true, a `memory.swappiness` other than 0, a real-time CPU runtime or period other than 0, any `blockIO` device rule, a `unified` key that holds `/`, starts with `.` or holds no `.`. Accepted and not applied: `devices`, `memory.kernel`, `memory.kernelTCP`, `memory.useHierarchy`, `memory.checkBeforeUpdate`, `blockIO.leafWeight` |
| `linux.devices` | Only `/dev/null`, `zero`, `full`, `random`, `urandom`, `tty`, `ptmx`, which the sentry serves itself; another path is refused |
| `linux.seccomp` | [Seccomp](#seccomp) |
| `linux.maskedPaths`, `linux.readonlyPaths` | Made absolute and clean and passed with the first process ([The control channel](#the-control-channel)) |
| `linux.rootfsPropagation` | Empty, `private`, `rprivate`, `slave`, `rslave`, `unbindable`, `runbindable`; another is refused |
| `linux.personality` | Domain `LINUX` with no flags; another is refused |
| `linux.mountLabel` | Refused when not empty |
| `linux.timeOffsets`, `linux.netDevices`, `linux.intelRdt`, `linux.memoryPolicy` | Refused when not null |

**The order of the checks**; the first failure is the error:

1. `ociVersion`, `root`, `root.path`.

2. `process`: `args`, `commandLine`, the two labels, the three refused objects, `cwd`, the capabilities, the rlimits, `oomScoreAdj`.

3. `hooks`; the four refused `linux` objects; `mountLabel`; `personality`; `rootfsPropagation`; `devices`; the keys of `sysctl`.

4. `--systemd-cgroup` (`--systemd-cgroup: the guest runs no systemd; use cgroupfs`); `cgroupsPath`; `resources`.

5. The namespaces; the user namespace's maps; the network namespace of the sysctls.

6. Each mount in the spec's order; an `idmap` with no maps where the container has no user namespace; the seccomp profile.

## Create

1. Check the ID; canonicalize the bundle; read `config.json` and check it ([What the runtime reads of a spec](#what-the-runtime-reads-of-a-spec)).

2. Refuse `--preserve-fds` other than 0, and `process.terminal` without `--console-socket`.

3. Make `<root>/<id>` (an existing one: `container with id exists: <id>`); take the lock. Read the runtime's own cgroup from the line
`0::` of `/proc/self/cgroup`, for the unwinding.

4. **Write the record first**, with PID 0 and whether the cgroup directory is new. A sandbox container goes to the keeper
([The keeper](#the-keeper)).

5. Make the cgroup and write its resources ([Cgroups](#cgroups)).

6. Make or open the user namespace when the spec has one ([The user namespace](#the-user-namespace)). It comes before the mounts and
the network namespace: the binds that take its mapping and a new network namespace are its own.

7. Prepare the mount area, the mount points and the working directory ([Mounts](#mounts)); write `seccomp.bpf` when the spec has a
filter.

8. Enter the namespaces ([Namespaces](#namespaces)); write the `net.*` sysctls; with a user namespace, let the sentry's group ping
([The user namespace](#the-user-namespace)); write `oom_score_adj`.

9. **Bring the sentry's code into the page cache, then join the cgroup.** The runtime asks the guest kernel to read ahead the loaded
segments of `agentrun-sentry` while it is still in its caller's cgroup, then writes its own PID to the container's `cgroup.procs`.
The sentry inherits the namespaces, the OOM score and the cgroup.

10. Open `/dev/aspace` read-write (`open /dev/aspace: the guest kernel needs the switcher and aspace=on`); make `root/`; bind the
control socket; open the log for appending.

11. With `process.terminal`, open the console and send the master to the console socket before the sentry starts ([Console](#console)).

12. Start the sentry ([The sentry's launch](#the-sentrys-launch)); read its start time; **write the record with its PID** (creating).

13. Connect **before** dropping the listener (a sentry that dies resets the hello instead of hanging); drop the listener, the device,
the view's descriptors and the user namespace's; send `Hello` and require the same version back.

14. Send `Spawn` of the first process ([The control channel](#the-control-channel)); **write the record with its ID** (finished). A
failure answers `start the container's process "<argv0>": <error>`.

15. Write the guest index entry (a failure is logged only).

16. Write the PID file (through `<file>.tmp-<runtime PID>` and a rename).

**Why the read-ahead of step 9.** The guest kernel charges a page of the page cache to the cgroup that first reads it. Without the
step, the first reader of the sentry's code after a drop of caches is the container's cgroup. Its reclaim at its limit then takes the
code of the sentry's memory watch, and the watch stalls where it must act ([Cgroups](#cgroups)). The step reads the first 4,096 bytes
of the binary. For a little-endian ELF64 file whose program headers lie in those bytes, it calls `posix_fadvise(POSIX_FADV_WILLNEED)`
on the file range of each `PT_LOAD` segment: the offset at byte 8 and the file size at byte 32 of a header of at least 40 bytes; a
range of length 0 is passed over. For any other file it advises the whole file. It copies nothing into the runtime, and a page that
is cached already keeps the charge it has. The agent does the same before it starts its sentry.

**Unwinding**: an error inside the process kills the sentry and waits up to 5 s, detaches the mount area, writes the runtime's PID back
to the cgroup it came from, removes the container's cgroup and removes the directory, all under the lock. The step back comes before
the removal because a cgroup that holds a process takes no `rmdir`: without it a failed `create` waits the whole 5 s of the removal
for itself and leaves the cgroup. A `create` that a signal kills unwinds nothing; `delete` clears what its record names.

Evidence (sandbox-lab): historical measurement. Without the step back, a `delete --force` beside a failing `create` answered in
5,003 ms; with it, in 2 ms, one run ([provenance.md](../provenance.md#measurements), M-210). One `create` took 15 ms and one `start`
1 ms in a QEMU guest, 6 ms and 1 ms in a node's Firecracker guest, one run each on a shared host (M-212).

**The waiting parent's PID is the container's PID.** `start` releases the first process; when it ends, the sentry exits with its status
(`code & 0xff`, or `128 + N` for signal N), and the waiting parent with the same.

### The sentry's launch

`agentrun-sentry` beside the runtime, with an empty environment, standard input and output `/dev/null`, standard error the log, and these
arguments in order, the named descriptors made inheritable (`create` has one thread and one child):

`--log-fd 2 --watchdog 180 --aspace-fd <dev> --control-fd <listener> --confine <dir>/root`, then
**`--indirect-branch-barrier` when `/proc/cmdline` holds `agentrun_sentry_branch_barrier=on`**, as the agent does, so a container's
sentry runs with the barrier its template asked for, then `--close` and `--network-namespaces-max` with the values of
`agentrun_sentry_closed` and `agentrun_sentry_network_namespaces` where that line has them, then the binds of the view, then `--console-fd <slave>` with a terminal,
`--hostname`, `--domainname`, and `--userns-fd <fd>` with a user namespace. The barrier's argument counts only as a whole word of the
command line; a command line that cannot be read counts as one without it.

The runtime passes **no** `--no-guest-record-locks`, as the agent does: each container has a sentry of its own, and containers of a pod
share a volume, so only the record locks of the guest kernel make two containers exclude each other
([io-and-pseudo-files.md](io-and-pseudo-files.md#record-locks-and-flock)).

| Argument | Value | Why |
|---|---|---|
| `--log-fd 2` | The sentry writes its whole log, one JSON line for each record, to `sentry.log` | The log outlives the sentry; `debug --log` reads it |
| `--watchdog 180` | A thread of the sentry checks every 45 s for a thread or a control request stuck for 180 s | No process of the runtime stays to ask for a health check. A sentry has that thread **only with this argument** ([confinement.md](confinement.md#the-watchdog)). The value is gVisor's, so a guest under load makes no finding. The runtime names no action, so a finding is logged and ends nothing |
| `--aspace-fd` | The switcher's device, opened by the runtime | The sentry's root has no device node |
| `--control-fd` | The listening socket `sentry.sock` | Each later command connects to it |
| `--confine` | The empty directory `root/` | The sentry makes its own root there and confines itself |
| `--bind-flags LETTERS --bind-fd FD PLACE` | One for each directory of the view: the root first, then each mount in the spec's order with its submounts | [Mounts](#mounts) |
| `--bind-flags LETTERS --bind-file-fd FD NAME PLACE` | One for each bind of one file, after every directory | [Mounts](#mounts) |
| `--console-fd` | The console's slave | [Console](#console) |
| `--hostname`, `--domainname` | The spec's names, when not empty | The names of the sentry's first UTS namespace |
| `--userns-fd` | The container's user namespace | The sentry joins it as the first step of its change of identity, after its mounts and its sealed root and before Landlock ([confinement.md](confinement.md#the-three-identities)) |

`LETTERS` are `r`, `s`, `d`, `x` (read-only, nosuid, nodev, noexec) or `-` for none. Each word is an argument of its own, so a place
may hold a colon. The runtime names the flags of every bind, the root's included, so the view shows the spec's flags and not those of
the area's mounts. No bind point is passed: a container takes no later bind. The runtime never passes the sentry's argument for a
tenant with no root, nor the one that ends Landlock's file rules. A container's sentry starts processes as any user of the spec, and
it keeps the file rules ([confinement.md](confinement.md#the-command-line)).

## Mounts

**Planning** each spec mount: the destination is made absolute and clean (no `.`, `..` or repeated `/`).

| Options | Meaning |
|---|---|
| `ro`, `rro`, `rw`, `rrw`, `nosuid`, `rnosuid`, `suid`, `rsuid`, `nodev`, `rnodev`, `dev`, `rdev`, `noexec`, `rnoexec`, `exec`, `rexec` | Flags; a later option wins |
| `bind`, `rbind` | A bind (`rbind` recursive); a mount of the type `bind` is a bind too |
| `shared`, `rshared` | Refused |
| `private`, `rprivate`, `slave`, `rslave`, `unbindable`, `runbindable` | Ignored: the sentry's walk never crosses into a mount it was not given |
| `relatime`, `norelatime`, `noatime`, `atime`, `strictatime`, `nostrictatime`, `nodiratime`, `diratime`, `async`, `rrelatime`, `rnoatime`, `newinstance`, `nocopyup` | Ignored |
| `idmap`, `ridmap` | The bind carries a mapping of IDs ([The user namespace](#the-user-namespace)) |
| `mode=`, `size=`, `nr_inodes=`, `nr_blocks=`, `uid=`, `gid=`, `ptmxmode=` | tmpfs data (a comma inside refused: the options go to the kernel as one text with commas between) |
| Any other | Refused (`mount <destination>: option X is not supported by the sentry`) |

A bind needs a source. A mount is the sentry's own tree when (type, destination) is `proc /proc`, `sysfs /sys`, `tmpfs /dev`, `devpts /dev/pts`, `mqueue /dev/mqueue`, `cgroup` or `cgroup2 /sys/fs/cgroup`; its options are parsed and dropped. Another `tmpfs` is a tmpfs.
Anything else: `a mount of type "X" there is not supported by the sentry`. A mapping of IDs, by `uidMappings` and `gidMappings` or by
`idmap` or `ridmap`, is taken by a bind alone.

**What each mount becomes.** Each real mount lives in the container's mount area, a private tmpfs in its state directory. The sentry
then changes the flags of a copy and never those of a source's mount, and `delete` takes them all away with the area.

| Spec mount | The runtime makes | The sentry gets |
|---|---|---|
| The root | A bind of `root.path` at `mnt/root`, not recursive, private; with `root.readonly`, remounted `MS_BIND \| MS_RDONLY` after the points and the working directory are made |  |
| One of the sentry's own trees | Nothing | Nothing: the sentry serves it |
| A tmpfs | A tmpfs at `mnt/m<n>` with the spec's flags and data | `--bind-flags LETTERS --bind-fd FD PLACE` |
| A bind of a directory | A bind at `mnt/m<n>` (recursive with `rbind`), made private with its submounts. With any of the four flags, the place and **each submount** (from `/proc/self/mountinfo`, its octal escapes decoded) are remounted `MS_BIND` with them | `--bind-flags LETTERS --bind-fd FD PLACE`, then one for each submount at `PLACE/<its path below the bind>` with the same letters |
| A bind of a directory with a mapping | A detached copy that carries the mapping, placed at `mnt/m<n>` ([The user namespace](#the-user-namespace)), then as the row above | As the row above |
| A bind of one file | No mount. The runtime opens the canonical parent directory of the source | `--bind-flags LETTERS --bind-file-fd FD NAME PLACE`, `NAME` the file's name in that directory |

`n` is the mount's index in the spec, `FD` an `O_PATH | O_DIRECTORY` descriptor, and `PLACE` the destination as the root's links
resolve it. Each submount of a recursive bind is a bind of the view of its own, because the sentry walks with `RESOLVE_NO_XDEV`. The
runtime refuses a file mounted inside a recursive bind, a mapping of the IDs of one file, and a file whose name holds `:`. The
bundle's root is bound without its submounts: a mount below `root.path` is not in the view. A recursive bind is a copy of its tree at
`create`: a mount that appears below its source later is not in the view.

The sentry takes a copy of each bind, a directory's or a file's, as a mount of the guest kernel of its own. The copy holds the
read-only and `noexec` flags that the runtime names; the sentry enforces `nosuid` and `nodev` for a process itself
([confinement.md](confinement.md#the-confinement)).

**Preparing** the area, in this order:

1. Mount a tmpfs at `mnt/` (`nosuid,nodev,noexec`, `mode=0700,size=64k`) and make it private; bind the root at `mnt/root`, private.

2. For each mount in the spec's order, resolve its place and make its mount point in the root
([Places and the working directory](#places-and-the-working-directory)).

3. Resolve the working directory, and make it when the root holds it.

4. With `root.readonly`, remount the root's bind read-only.

5. Make each mount at `mnt/m<n>`, in the spec's order.

6. Make the working directory when a mount holds it.

`readonlyPaths` and `maskedPaths` pass to the sentry, which makes a read-only bind of each read-only path and masks a directory with an
empty mode-0555 `ramfs` and a file with `/dev/null` before the program loads. The sentry walks each path first and follows its links, so
the bind or the mask covers the object that the path names; a path that the view does not hold is left alone. A pod's `/dev/shm` is
containerd's bind of the sandbox's shm directory, an ordinary bind.

### Places and the working directory

A destination may lie below a link of the root: Kubernetes binds a service account at `/var/run/secrets/kubernetes.io/serviceaccount`,
and `/var/run` of an everyday image names `/run`. The view mounts by path, and a process's walk reaches a mount only at the path
that the root's links lead to. So the runtime **resolves each place through the links of the root before it makes or passes
anything**, as runc does.

**Resolution** of a path against the root's descriptor:

1. Split the path at `/`; drop empty parts. Keep a list of resolved parts, empty at the start, and a count of links, 0.

2. Take the next part. `.` is dropped. `..` drops the last resolved part and stops at the root.

3. Otherwise read the link at the resolved parts plus this part (`readlinkat` on the root's descriptor).

   - A link: count it; the 41st fails (`resolve <path>: too many links`). A target that starts with `/` empties the resolved parts.
The target's parts go to the front of the parts still to take.

   - `EINVAL` (no link), `ENOENT` (missing) or `ENOTDIR` (below a file): the part is resolved as named.

   - Any other error fails the `create`.

4. The place is `/` and the resolved parts joined with `/`.

Each resolved part is a directory or missing, never a link, so the read of step 3 follows no link and stays in the root. A place below
one of the sentry's own trees (`/proc`, `/sys`, `/dev`) is not resolved: the root's files do not serve those trees. A link inside
another mount of the container is not followed. The obvious form, a walk with `openat2(RESOLVE_IN_ROOT)` from one directory to the
next, fails here: each step takes its own directory as the root, so the absolute link `/run` at `var/run` names `var/run` again and
the open answers `ELOOP`.

**A mount point** is made at the place, as runc makes it: each missing directory mode 0755, and for a bind of one file an empty file
mode 0644 opened with `O_CREAT | O_NOFOLLOW`. Each step opens the next directory with `openat2(RESOLVE_IN_ROOT | RESOLVE_NO_MAGICLINKS)`. An existing point stays, and so does a link at the place. A root that answers `EROFS` holds what its image
holds: the runtime skips the point, since the view mounts by path and needs none. Nothing is made at `/` or below the sentry's own
trees.

**The working directory** of the first process is `process.cwd` resolved the same way; the `Spawn` carries the resolved path. The
runtime makes each directory of it that is missing, mode 0755, as runc does, before the root turns read-only:

- Its holder is the longest place of a bind or a tmpfs that is the path or a directory above it, or `/`.

- Held by `/` and not below the sentry's own trees: made in the root at step 3.

- Held by a mount: made below that mount's directory at step 6, once the mount exists.

- With a user namespace that maps the container's ID 0 to another ID of the guest, each directory that the runtime makes is given to
that user and group (`chown` with no link followed).

A part that is a file fails the `create` (`enter the working directory <cwd>: Not a directory`), and so does a working directory at
or below a bind of one file (`no directory of the view holds it`). A root that answers `EROFS` to a missing directory fails the
`create`: the image must hold the directory. Known difference from a runtime with no such rule: a process never starts with a
working directory that does not exist.

## The user namespace

A spec may put the container in a user namespace: each ID of the container is then another ID of the guest, and the sentry's
capabilities count only over a file whose owner the namespace maps. **The runtime makes or opens the namespace and writes its maps;
the sentry takes one descriptor and reads no map** ([confinement.md](confinement.md#the-confinement)).

| `user` in `linux.namespaces` | Maps in the spec | Result |
|---|---|---|
| Absent | None | The sentry stays in the runtime's namespace |
| Absent | Any | Refused (`linux.uidMappings and gidMappings need a user namespace`) |
| No path | Both | A new namespace with these maps |
| No path | One or none | Refused (`a new user namespace needs linux.uidMappings and gidMappings`) |
| A path | None | The namespace at the path, as each container of a pod joins the pod's |
| A path | Any | The same; the namespace's own maps must equal the spec's |

**A map** is a list of lines `containerID hostID size`. The runtime refuses a map that the guest kernel would refuse for its form: no
line or more than 340, a line of size 0, or a line whose first ID plus its size passes 4,294,967,295 on either side. **Each map must
hold 65,533**, the ID that the sentry runs as inside the namespace. Without it the sentry cannot take its identity and ends at its
start with no word of why. The check runs on the spec's maps at the plan and on a joined namespace's own maps when it is opened.

**Making a new namespace**, as runc makes the namespace of a mount:

1. Fork a child. The child calls `unshare(CLONE_NEWUSER)`, writes one byte that says whether the call worked to a pipe, and waits on a
second pipe.

2. The runtime, still root of the guest's namespace, reads the byte (`a child could not unshare a user namespace` otherwise). It
writes `/proc/<child>/uid_map` and then `gid_map`, each in one write of its lines as `containerID hostID size` and a newline, and
opens `/proc/<child>/ns/user`.

3. The runtime closes the second pipe and waits for the child. The descriptor alone holds the namespace.

The runtime never writes `setgroups`: it stays allowed.

**Opening a namespace by its path**: open the path; fork a child that joins it (`setns`) and writes back its `/proc/self/uid_map`,
`gid_map` and `setgroups`. The runtime parses and sorts the maps, and refuses:

| Finding | Error |
|---|---|
| The child fails, or a map does not parse | `the maps of a user namespace could not be read` |
| The spec gives maps, and the sorted lists differ | `the user namespace <path> has other maps than linux.uidMappings and gidMappings` |
| `setgroups` reads `deny` | `the user namespace <path> denies setgroups, which the sentry needs`: the sentry drops its supplementary groups as it takes its user |
| A map does not hold 65,533 | `the container's user namespace does not map 65533, the id that the sentry runs as in it` |

**What takes the namespace:**

| Thing | Rule |
|---|---|
| The sentry | `--userns-fd`; the runtime itself never enters the namespace |
| A new network namespace | A child joins the user namespace and calls `unshare(CLONE_NEWNET)`; the runtime opens `/proc/<child>/ns/net`, enters it and sets `lo` up. The user namespace then owns the network namespace, so the sentry holds its capabilities over it and a tenant binds a port below 1,024 there. In a network namespace of another owner the tenant binds none, as runc's container binds none |
| The ping range | After the sysctls, the runtime reads `/proc/sys/net/ipv4/ping_group_range` of the container's network namespace, which must hold two numbers. A range that holds the guest's ID of the sentry's group (the host ID of 65,533 in the group map) stays. An empty one (low above high) becomes that ID alone. Another grows to hold it, so no group loses the right. A sentry in a user namespace makes its tenants' ICMP echo sockets and cannot change the range there; without a user namespace the sentry writes the range itself |
| A bind with `uidMappings` and `gidMappings` | The mount's own maps, both checked for their form |
| A bind with `idmap` or `ridmap` and no maps | The container's maps; refused where the container has no user namespace |
| The keeper | It runs in the namespace ([The keeper](#the-keeper)) |
| A directory that the runtime makes for the working directory | Given to the guest's IDs of the container's ID 0 |

**A bind that carries a mapping** is a copy that the runtime makes in its own namespace, as runc's parent does:

1. Find the namespace of the mapping. The container's serves `idmap` with no maps and any mount whose sorted maps equal the
container's. Each other distinct pair of maps gets one namespace, made as above and used by every mount with that pair, as the
volumes of a pod all take the pod's maps.

2. `open_tree(AT_FDCWD, source, OPEN_TREE_CLONE | OPEN_TREE_CLOEXEC)`, with `AT_RECURSIVE` for `rbind`.

3. `mount_setattr(copy, "", AT_EMPTY_PATH, attr, 32)` with `attr_set = MOUNT_ATTR_IDMAP` (`0x00100000`) and `userns_fd` the
namespace. `ridmap` adds `AT_RECURSIVE`, so each mount of the copy takes the mapping and not its top alone.

4. `move_mount(copy, "", AT_FDCWD, mnt/m<n>, MOVE_MOUNT_F_EMPTY_PATH)`.

The copy is detached until it carries the mapping, so nothing sees it without. An ID that a file holds is read through the bind as the
ID that the maps give it.

## Namespaces

| Namespace | Rule |
|---|---|
| PID | Must be new: no shared process namespace (`pid namespace <path>: a sentry cannot join another container's processes`), no host PID |
| Mount | Must be new: it is the sentry's view |
| User | Absent, new with the spec's maps, or a path ([The user namespace](#the-user-namespace)) |
| Time | Refused |
| Cgroup | A path is refused; new or absent is accepted, and the runtime makes none |
| Network | New (`unshare`, or a namespace that the user namespace owns; then `lo` up), a path (`setns`), or absent (the guest's) |
| IPC | Absent: refused (`the host's ipc namespace is not supported by the sentry`). New: accepted for every container; the runtime `unshare`s one for a keeper alone, and for an application container it makes none, because its sentry makes its own IPC namespace at its start. A path: the runtime joins it (`setns`) before it starts the sentry, so the waiting parent sits where the pod's tools look; the sentry still makes its own inside it. So a pod shares only `/dev/shm` |
| UTS | Absent: refused (`the host's uts namespace is not supported by the sentry`). New: for every container the runtime `unshare`s one and sets the spec's host and domain names in it, so a container that joins it by path, as each container of a pod joins its sandbox's, reads them. A path: `setns` |

A kind named twice, or an unknown kind, is refused. The runtime enters the network namespace first, then IPC, then UTS. **`lo` up** is
one raw route message: 32 bytes, `RTM_NEWLINK`, `NLM_F_REQUEST | NLM_F_ACK`, sequence 1, index 1, flags and change `IFF_UP`; the answer
must be an `NLMSG_ERROR` with errno 0. The sentry itself makes its mount, PID, IPC and UTS namespaces
([confinement.md](confinement.md#the-confinement)).

## The keeper

A pod's sandbox container runs no sentry and no program of its image. `create` makes the cgroup, makes or opens the user namespace of
the spec, enters the namespaces (making its own IPC namespace; a new network namespace is the user namespace's own), writes the sysctls
and `oom_score_adj`, joins the cgroup, and starts `agentrun-sentry-oci __keeper --ready-fd W` with an empty environment and null
standard I/O. With a user namespace the child joins it (`setns`) between its fork and its exec. So **the keeper holds the pod's user
namespace**, and each container of the pod joins it by the keeper's path. `create` writes the record with the keeper's PID and waits
for the line `ok` (`the keeper of the pod's namespaces ended before it was ready`). The keeper blocks `SIGTERM`, `SIGINT` and
`SIGCHLD`, writes `ok`, and loops on `sigwait`: `SIGTERM` or `SIGINT` exits 0, `SIGCHLD` reaps every ended child. Any other signal
takes its default action. It has no mount area and no index entry. `create` does not change the ping range for it: each container's
`create` grows the range of the network namespace that it joins.

Evidence (sandbox-lab): a keeper costs 1,592 KiB of PSS in one process and thread; `/pause` in a sentry 2,810 KiB in 3 processes and 5
threads; an application container in a sentry 3,830 KiB in 3 processes and 7 threads, one run each ([provenance.md](../provenance.md#measurements), M-21).

## Cgroups

Version 2 with the cgroupfs driver only, at `/sys/fs/cgroup/<cgroupsPath>`. Creating: for each level from the root down, enable `cpu`,
`cpuset`, `io`, `memory` and `pids` where the level offers one and has not enabled it (errors ignored: the write of the controller's
file then reports the cause), make the next level, then write, in the order of this table:

| Spec field | File and value |
|---|---|
| `memory.reservation` | `memory.low` (negative: `max`) |
| `memory.limit` | `memory.max` (negative: `max`) |
| `memory.limit`, where `unified` names no `memory.high` | `memory.high`: `max` for a negative limit; `limit - limit / 16` (integer division) for a limit above 0; nothing for 0 |
| `memory.swap` (memory plus swap) | `memory.swap.max`: `max` for limit -1 and swap 0; nothing for swap 0; `max` for swap -1; refused when the limit is 0 or less or the swap below it; else `swap - limit`; a `0` is skipped where the file does not exist |
| `cpu.shares` (nonzero) | `cpu.weight = 1 + (clamp(shares, 2, 262144) - 2) * 9999 / 262142` |
| `cpu.quota`, `cpu.period` | `cpu.max = "<quota or max> <period or 100000>"`; a quota of 0 or less is `max`; nothing when both are 0 or absent |
| `cpu.burst`, `cpu.idle`, `cpu.cpus`, `cpu.mems` | `cpu.max.burst`, `cpu.idle`, `cpuset.cpus`, `cpuset.mems` |
| `pids.limit` | `pids.max`: the value above 0, else `max` |
| `blockIO.weight` (nonzero) | `io.weight = "default " + (1 + (clamp(w, 10, 1000) - 10) * 9999 / 990)` |
| `unified` | Each key in key order, after every row above |

**The soft limit.** The guest kernel's OOM killer scores a process by its own memory, so at a container's limit it ends the sentry, and
every process of the container with it. The sentry's memory watch ends one tenant process before that
([memory-and-processes.md](memory-and-processes.md)), and it needs room to act. So the runtime writes `memory.high` a sixteenth below
the hard limit, and the guest kernel holds an allocator back past it. A spec that names its own `memory.high` in `unified` keeps it.
No limit lifts the soft limit too: an `update` to no limit would otherwise keep the one that the last limit set and hold the container
back at it. A container sees the soft limit: the kernel throttles it there. A container with no memory limit gets none, and the watch
stays idle.

**The runtime as a launcher of the watch.** The runtime sends no `MemoryGuard`, so a container's sentry keeps the watch's ends on, the
default of a sentry that heard none. It keeps no control connection after `create` (an `exec` proxy keeps its own until its process
ends and reads only `Exited`), so no process of the runtime hears `EndedForMemory`. Each end shows in three places: a `memory end`
record in `sentry.log` with the process's `comm` and the cause; the end of that process by `SIGKILL` (for the first process, the
container ends with status 137, which containerd reads from the waiting parent); and no `oom_kill` in the container's `memory.events`,
since the guest kernel ended nothing. Known difference: a container manager that reads its OOM reason from that count reports none.

Evidence (sandbox-lab): historical measurement. Four containers with limits of 128 or 160 MiB, three runs: one allocator, four
allocators, a holder beside file pages that churn, and `tail /dev/zero`. In each run the sentry ended one process, four processes, the
holder and `tail`; each container ran on, and the guest's log held no kernel OOM kill. Before the read-ahead of [Create](#create) and one fix of the watch,
the four-allocator case lost the whole sentry to the kernel in each run ([provenance.md](../provenance.md#measurements), M-211).

Joining writes a PID to `cgroup.procs`. **Freezing** writes `cgroup.freeze` and polls `cgroup.events` every 5 ms for `frozen`, at most
10 s (`Refused` past it). **Removing** retries `rmdir` every 5 ms for 5 s; a missing directory is fine.

## Seccomp

`linux.seccomp` compiles to the sentry's tenant filter (classic BPF, [memory-and-processes.md](memory-and-processes.md#tenant-seccomp-filters)):

1. Refused: `listenerPath`, `listenerMetadata`, an `architectures` list without `SCMP_ARCH_X86_64`, flags other than
`SECCOMP_FILTER_FLAG_LOG` (which sets the log flag), `TSYNC`, `SPEC_ALLOW` and `WAIT_KILLABLE_RECV` (ignored); `SCMP_ACT_NOTIFY` and
unknown actions.

2. Actions: `ALLOW` `0x7fff0000`; `ERRNO` `0x00050000 | (errnoRet or 1)`; `KILL` and `KILL_THREAD` 0; `KILL_PROCESS` `0x80000000`;
`TRAP` `0x00030000`; `TRACE` `0x7ff00000 | (errnoRet or 0)`; `LOG` `0x7ffc0000`; `defaultErrnoRet` serves the default action.

3. Names come from a table of 383 x86_64 calls (Linux 6.18); a name x86_64 lacks is skipped.

4. Rules of one call keep profile order and stop at the first unconditional rule. A single unconditional rule equal to the default adds
nothing; another becomes a direct return; otherwise the call jumps to a block of its rules.

5. The program: `ld [4]`, a mismatch with `0xc000003e` returns `KILL_PROCESS`; `ld [0]`, a number from `0x40000000` up returns
`KILL_PROCESS`; a search tree over the numbers in ascending order (a node of more than 4 entries splits in half with `jge` and `ja`; a
leaf of 4 or fewer is `jeq` and a return or a jump each, then the default); then the blocks, each rule its conditions then its return,
each block ending with the default.

6. Conditions: an index above 5 refused; `EQ`, `NE`, `LT`, `LE`, `GT`, `GE` and `MASKED_EQ` over all 64 bits of the argument (low word at
`16 + 8 * index`, high at `+4`); an unknown operator refused.

7. Instructions are 8 bytes (`u16` code, `u8` true and false offsets, `u32` constant); `ja` takes a 32-bit offset; more than 4,096
instructions is refused. A filter of all 383 calls stays under 1,200 instructions.

## Console

With `process.terminal`: open a pseudo-terminal master (`O_RDWR | O_NOCTTY | O_CLOEXEC`), grant and unlock it, open the slave the same
way, make it raw, set the size when given, and send the master to `--console-socket` with the data `/dev/ptmx`, as runc does. For
`create` the slave is `--console-fd` and the first process's descriptors; each `SIGWINCH` from a resize of the master resizes the sentry's
terminals. For `exec` the proxy makes the slave its controlling terminal, so a resize of the master sends `SIGWINCH` to the proxy.

## The control channel

The runtime's client numbers its requests from 1, sends descriptors with the frame's first byte and the rest with a write, reads in
4,096-byte pieces, passes over replies with another ID, and queues events that arrive before its reply ([confinement.md](confinement.md#control-channel)).

| `Spawn` field | `create` | `exec` |
|---|---|---|
| argv, envp, uid, gid, groups, capabilities, `no_new_privs`, umask, rlimits, `oom_score_adj` | The spec's | `process.json`'s |
| cwd | The spec's, resolved through the links of the root | `process.json`'s, as given |
| seccomp | The compiled filter | Read from `seccomp.bpf` (its last byte the log flag) |
| `held`, `init`, `new_pid_ns` | True | — |
| `new_session` | True | True |
| `tied` | — | True |
| `pid_ns_of` | — | The first process |
| Read-only and masked paths | The spec's | — |
| Descriptors | The runtime's own 0, 1, 2; with a terminal, the slave twice and `terminal` the size | The same |

Each standard descriptor of the process keeps the access mode and the status flags that the runtime's own descriptor had. A
write-only pipe of the shim then reads write-only in the container, and `sendfile` to it works.

## Start, exec and the other commands

**`start`**: the status must be created (`cannot start a container that is <status>`); send `Release` of the first process and require
`Done`; mark the record started. A keeper waits from its start: only the record changes.

**`exec`**: a keeper container answers `the sandbox container runs no process to exec in`; the status must be running or created
(`cannot exec in a <status> container`); `process.json` follows the create rules; the `exec` process joins the container's cgroup.
Without `--detach` the `exec` process is the proxy itself (and ignores `--pid-file`). With `--detach` it starts `agentrun-sentry-oci --root R __exec-proxy --process P --ready-fd W [--console-socket S] ID`, reads one line: `ok` writes the proxy's PID to the PID file,
`err <message>` fails with it, end of file fails with `the exec proxy ended before its process started`.

**The proxy**: block every signal but `SIGKILL` and `SIGSTOP`; connect and send `Spawn`; report ready; put `/dev/null` on 0, 1 and 2
(so the shim sees its pipes end when the process ends); start a signal thread (64 KiB) that numbers its requests from `2^30` and posts
each signal: `SIGWINCH` becomes `Resize` with a terminal (dropped otherwise), `SIGCHLD` is never forwarded, any other is `Signal` to the
process; wait for the process's `Exited` event and exit with its code, `min(128 + N, 255)` for signal N, or **137** when the connection
closes. A kill of the proxy closes the connection, and the sentry kills the tied process. A `Spawn` that fails answers `start "<argv0>": <error>`.

| Command | Rule |
|---|---|
| `kill` | Signal names (31 names, `SIG` optional, any case, `IOT` 6, `POLL` 29, `RTMIN+n` and `RTMAX-n` for n from 0 to 30 with that one sign), or a number 1 to 64; 0 and unknown refused before anything else. A keeper not stopped: the signal to the keeper. Stopped: `container not running`. Created: `SIGKILL` to the waiting parent when the signal's default ends a process, else nothing; both succeed. `SIGKILL` when running or paused: to the waiting parent. Paused, another signal: `cannot signal container X that is paused: resume it first, or send SIGKILL`. Running: `Signal` to the first process. `--all` sends to every process of `List` above PID 1, ignoring errors |
| `delete` | A record that is missing: remove a directory without `state.json` under its lock (success with `--force`). Running or paused without `--force`: refused (`cannot delete container X that is not stopped: <status>`). Otherwise thaw, `SIGKILL` the PID and poll every 2 ms up to 10 s; with PID 0 and its own cgroup, `SIGKILL` every PID of the cgroup; detach the area; remove the cgroup; release the lock; remove the directory and the index entry |
| `ps` | The PIDs of `cgroup.procs`: the guest PIDs of the waiting parent, the sentry, its broker and the proxies, not tenant PIDs; a stopped container `[]` |
| `pause`, `resume` | Freeze (running or created) and thaw (paused), waiting for the change; another status: `cannot pause a container that is <status>` (or `resume`) |
| `update` | Refused when stopped; reads the resources, checks them as `create` does, writes them, the soft limit's rule included |
| `list` | Records by ID; JSON an array of OCI states; the table `ID PID STATUS BUNDLE CREATED` |
| `metrics`, `debug` | Refused for a keeper or a stopped container; a paused container refuses all but `--stacks` and `--log`. `metrics` writes the Prometheus text format ([The metrics text](#the-metrics-text)); `debug --stacks` reads the sentry through its waiting parent ([confinement.md](confinement.md#dumps)); `debug --log` tails `sentry.log` (after the sentry ended too); `debug --threads` prints `PID TID HOST STATE CALL COMM`; `debug --health` prints the bound and the findings |

A signal's default ends a process unless the signal is `SIGCHLD`, `SIGCONT`, `SIGSTOP`, `SIGTSTP`, `SIGTTIN`, `SIGTTOU`, `SIGURG` or
`SIGWINCH`.

### The metrics text

`metrics` sends `Metrics` and writes each sample of the reply in the Prometheus text format, by the families of
[confinement.md](confinement.md#metrics), whose names (`agentrun_sentry_...`) it keeps as the sentry sends them:

1. The families come in the order of their names. Each family starts with `# HELP <name> <help>` and `# TYPE <name> counter|gauge|histogram`,
once; the help is the family's (a name no family declares, from a sentry of another build, gets
`A metric of the container's sentry.`), trimmed, each line break turned into a space and each `\` written `\\`.

2. A sample is `<name>{container="<id>"[,<key>="<value>"]...} <value>`: the label `container` first, then the sample's own labels in
the order the sentry sent them; a label value writes `\` as `\\`, `"` as `\"` and a line break as `\n`. A sample whose name is not
`[a-zA-Z_:][a-zA-Z0-9_:]*` is left out.

3. The dispatch histogram's 18 cumulative `_bucket` counters become one histogram again: the bounds are the `le` values that parse as
integers, which must rise; each bucket's own count is its cumulative count less the one before. It is written as
`agentrun_sentry_dispatch_cycles_bucket{container="<id>",le="<bound>"}` lines with cumulative counts, the `+Inf` bucket, `_sum` and
`_count`. Buckets whose bounds do not rise, or whose count is not one more than the bounds, write no histogram.

So `# HELP agentrun_sentry_exits_total Exits of tenant threads to the sentry, by reason: syscall, fault, exception, signal, kick.` and
`agentrun_sentry_descriptors{container="c1"} 11` are lines of a running container's text.

### A create that waits for its sentry

`create` holds the container's lock while it waits for the sentry's hello and for the first process, and neither wait has a bound of
its own: a sentry that hangs never answers. A `kill` or a `delete` that waited for the lock would then wait as long. So both take the
lock without a wait first (`flock` with `LOCK_NB`):

1. The lock is free: take it and go on as the table says.

2. The lock is held, and the record reads **creating** (not a keeper, a PID, no first process): act on that PID without the lock.

   - `kill`: a signal whose default ends a process sends `SIGKILL` to the PID; any other changes nothing. Both succeed: the container
has run no process, as one that is created.

   - `delete`: send `SIGKILL` to the PID. The `create` then fails at its connection, unwinds under the lock and releases it. `delete`
takes the lock, with a wait now. Where the record is gone, or the directory is gone and the lock cannot be opened, it succeeds.
Otherwise it goes on as the table says with what is left.

3. The lock is held and the record is missing, unfinished or finished: wait for the lock, as every command does.

Evidence (sandbox-lab): historical measurement. With a program that sleeps in the sentry's place, a `kill` beside the waiting `create`
waited for the lock until the drill cut it at 10 s. With this rule it answers in 1 ms and the `create` fails with a reset connection,
one run ([provenance.md](../provenance.md#measurements), M-210).

## The guest index

Each container's sentry (not a keeper) is named in `/run/agentrun-sentry-index/<waiting parent PID>` ([confinement.md](confinement.md#the-index)).
The agent reads it in its own mount namespace, so the runtime must run where the guest's `/run` is the agent's `/run`.

## Limits

- No shared PID namespace between containers; no System V IPC or POSIX message queues shared in a pod.

- No hooks; no time namespace; no systemd cgroup driver; no `--preserve-fds`; no checkpoint or restore.

- `ps` lists guest PIDs; CRI-O is recognized by its annotation only.

- A recursive bind holds the mounts that its source had at `create`, and the root's bind holds none of the root's submounts.

- No mapping of the IDs of a bind of one file. A user namespace that denies `setgroups` is refused.

- The runtime makes a mount point and a working directory as the guest's root. In a root whose own mount carries a mapping that leaves
the guest's root out, the make fails; the image must hold them. containerd's root for such a pod is an overlay over mapped layers,
which takes the runtime's writes.

- A container's tenant always has a root: the runtime never asks the sentry for a tenant with no root.

- A paused container takes `SIGKILL` alone.

## Tests

| Test | Checks |
|---|---|
| Command line | containerd's `create` line; `exec --process` and `--flag=value`; `exec c1 sh` refused; bad IDs refused by every command; the shim's forms of `kill`, `delete`, `ps`, `update`; unknown flags and commands (`--criu`, `checkpoint`, `--rootless`) refused; help before and after a command; one `debug` mode |
| Spec | A CRI pod application spec plans its root, groups, OOM 1,000, `NOFILE`, capabilities, joined network and IPC, 6 sentry trees, a recursive read-only bind, tmpfs data; a `net` sysctl needs its own network namespace; an option that holds a comma; each refusal by name; an unknown property ignored; the sandbox annotation in both forms |
| User namespace | A `user` namespace with a path and the range `0 131072 65536` plans a join with those maps, and a volume with the same maps a bind with them; `idmap` with no maps plans the container's; `ridmap` plans a mapping of each mount; a `user` namespace with no path plans a new one. Refused by name: maps with no user namespace, a mapping on a tmpfs by its maps or by `idmap`, `ridmap` with no maps and no user namespace, a range of 1,000 that leaves out 65,533, a line of size 0, a line `0 4294967295 2`. The lines `0 100000 65536` and `65536 0 1` write as two lines of text, map 65,533 to 165,533 and 65,536 to 0, map 65,537 to nothing, and read back from the kernel's padded text; `0 1` does not parse |
| Places | In a root where `/var/run` names `/run`, `/lib` names `usr/lib`, `/data/up` names `../../../../..`, `a` and `b` name each other and `file` is a file: the service account's path resolves below `/run`; `/lib/x86_64` to `/usr/lib/x86_64`; `/data/up/etc` to `/etc`; `/missing/../var/run` to `/run`; `/new/./work//dir/.` to `/new/work/dir`; `/file/below` and `/` to themselves; `/a/x` fails. A missing working directory `/var/run/app/work` is made at `run/app/work` mode 0755, a second make succeeds, and `/file/below` fails. The holder of `/vol/inner/x` among `/`, `/vol`, `/vol/inner`, `/volume` is `/vol/inner`; of `/volx/a` it is `/` |
| Mounts | The letters of the flags (`-`, `rsdx`, `d`); a `mountinfo` path with octal escapes; `/dev/termination-log` and `/proc` take no mount point, `/devices` and `/etc/hosts` do |
| Seccomp | Through the sentry's own interpreter: named calls found, unlisted calls the default errno, `0x40000000` killed, an all-call profile under 1,200 instructions, 64-bit conditions and rule order (Docker's `clone` mask rule), every comparison at its edges, the refusals |
| Cgroups | Kubernetes conversions (`memory.max` 536,870,912 with `memory.high` 503,316,480, weight 20 for 512 shares, `cpu.max "50000 100000"`, `io.weight "default 4950"`); -1 and 0 become `max`, `memory.high` among them; a spec's own `memory.high` in `unified` leaves the rule's write out; swap below memory refused; each level made |
| State | Round trips; a missing record; a stopped container reports PID 0; RFC 3339 dates; an old record's defaults |
| Processes and the lock | Signal names and numbers, and each offset outside 0 to 30 or with the other sign refused (`RTMIN+-100`, `RTMIN-1`, `RTMIN+31`, `RTMAX--1`, `RTMAX+1`); a process is alive only with its own start time; a paused or stopped container's sentry answers nothing; a record with PID 0 is unfinished and stopped; a held lock is found held without a wait and taken once it is free; a record is creating only between the sentry's PID and the first process, never for a keeper |
| Network | The ping range grows to hold the sentry's group and keeps every other: `1 0` with 165,533 becomes that ID alone; `0 2147483647` stays; `0 0` becomes `0 165533`; `200000 300000` becomes `165533 300000` |
| Launch | A command line with the barrier's argument gives `--indirect-branch-barrier`, and one with the lists of what the start closed gives those; one without gives nothing |
| Drills | [The drills](#the-drills) below |

### The drills

Each drill runs as root in a sentry guest's own namespaces, beside the agent. **Where**: the harness of [gates.md](gates.md#the-harness)
boots a QEMU guest with the switcher, the sentry, the OCI runtime and the drill's tools (containerd 2.2.2's static release, crictl 1.37.0,
the CNI plugins 1.10.0, images `registry.k8s.io/pause:3.10` and `alpine:3.20`, pinned by version: each build records their digests), and
the CRI drill starts containerd itself ([The drill guest](#the-drill-guest)); what a plain Kubernetes node needs stays the
open question of [Where it runs](#where-it-runs). A drill **passes only on its checks**: sandbox-lab judged its first four by reading their
output, which a rebuild replaces with these assertions.

| Drill | Steps | Passes when |
|---|---|---|
| Every command | A bundle with a read-only root, binds, a tmpfs, every namespace, cgroup limits, `oomScoreAdj` 500, masked and read-only paths, and a seccomp profile that answers errno 1 to `mkdir`: `create`, `state`, `start`, `exec` (exit 7), `exec --detach` then `SIGTERM`, `pause` and `resume`, `update`, `list`, `kill KILL`, `delete`; then a `create` with `hooks` | Each command's status; `exec` exits 7; `mkdir` answers `EPERM` inside; `state` follows created, running, paused, running, stopped; nothing is left mounted; the `hooks` create is refused |
| A CRI pod | containerd 2.2.2 (its static release), crictl 1.37.0, CNI plugins 1.10.0 (bridge, host-local, loopback, portmap); the runc v2 shim with `BinaryName` the OCI runtime, `SystemdCgroup=false`, sandbox image `registry.k8s.io/pause:3.10`. Pod `web` (host name `web-pod`, cgroup parent `/kubepods/besteffort/podpod-uid-1`, its own PID namespace); container `alpine:3.20` with 128 MiB, 512 CPU shares, quota 50,000 of 100,000, the runtime's default seccomp, and a command that traps `SIGTERM`. Steps: `runp`, `create`, `start`, `logs`, `exec` (exit 3), `exec --sync`, `exec -i -t`, `stats`, the cgroup files, `stop -t 5`, `rm`, `stopp`, `rmp`; the keeper variant adds a `/pause` container | `exec` exits 3; the container got `SIGTERM` (`got-term`); the cgroup files hold the converted limits; `stats` answers; every removal leaves no sentry, mount or cgroup |
| The console | A terminal container resized 24 by 80, 40 by 120, 50 by 132 | Each size reads back (`RESIZE_OK`) |
| An unfinished create | A signal to a paused container (then `delete --force` beside a pending kill); a create killed at its cgroup, before it starts a sentry; a create killed once its sentry runs; a record of a create killed between its sentry's start and the record of its pid; a state directory with no record; then `delete` of each | Each `delete` leaves no sentry, mount, cgroup or index entry; a kill of the paused container ends once the container is deleted |
| Places and a waiting create | The bundle's root is a bind of a root whose `/var/run` names `/run`. Seven containers: a missing working directory in a read-only root; a bind at `/var/run/secrets/kubernetes.io/serviceaccount`; a missing working directory below a bind of `/vol`; a working directory that is a file; a working directory `/var/run/app`; then, with a program that sleeps in the sentry's place beside a copy of the runtime, `kill KILL` and `delete --force` while the `create` waits | The first, third and fifth start in their directory, which root owns with mode 755 (the fifth at `/run/app`, the third made in the bind's source); the token reads at the `/var/run` path and at the `/run` path; the fourth `create` fails with `Not a directory`; `kill` and `delete` each answer within 1 s, the `create` fails, and nothing of either container is left |
| A memory limit | Four containers, each with its load as children of its first process, which stays: one allocator in steps of 8 MiB to 512 MiB at a limit of 128 MiB; four allocators in steps of 32 MiB to 256 MiB each at 128 MiB; a holder of 100 MiB beside reads of a 96 MiB file on ext4 after a drop of caches at 160 MiB; `tail /dev/zero` at 128 MiB | Each container's `sentry.log` holds exactly as many `"event":"memory end"` records as it should end, each naming the ended process's `comm` and its cause: one allocator (`wall`), four allocators (`wall`), the holder (`churn`), `tail` (`wall`); `state` reads `running` for each container after its ends (the first process runs on); `memory.events` reads `max 0` in the first two; `dmesg` holds no line of the kernel's OOM killer (`Out of memory`, `oom-kill`) |
| A user namespace | A container in a new namespace with its own network namespace; one that joins a namespace by its path; one whose spec gives other maps than the joined namespace's; a keeper in a namespace of its own and a container that joins by the keeper's paths; a bind with `idmap` and no maps; maps that leave out 65,533; a bind of one file | A tenant binds port 80 and pings in the container's own network namespace; the join starts; the other maps and the maps without 65,533 are refused by name; the pod's container starts in the keeper's namespaces; a file of the `idmap` bind shows the container's IDs; the one file reads |
| The census's probes | Two workloads of the census drive the runtime with runc's commands and no containerd ([gates.md](gates.md#the-census)). The first reads a container's sentry from outside: its index entry, `debug --log`, `--stacks`, `--health` and `metrics`, and the entry gone at `delete`. The second runs one program under a real read-only bind and a real mask in a mount namespace, then in a container whose spec names the same directories in `readonlyPaths` and `maskedPaths` | Each line of the first is a verdict `ok`. In the second the container's output equals the native output line for line: the access mode of each standard descriptor, `sendfile` and `pwritev2` to standard output, each call through a relative link into the read-only directory and into the masked one; both trees are unchanged after |
| On a node | Firecracker with the default recipe; the first three drills each under 300 s ([The node drill](#the-node-drill)) | The guest is ready; `=== RESULT <drill> rc=0` for each; process 1 of the container is its init; `mounts left: 0`; `teardown rc=0` |

CRI-O is named only for its sandbox annotation and never drilled. **A qualification of the runtime passes every drill of the table**:
the eight in the harness's guest, and `On a node` once a node of AgentRun can boot a sentry guest (the node's own acceptance runs it).

#### The drill guest

The harness's census guest is the drill guest: the census image, booted as a census run, with the drills as extra workloads of root
that run natively alone, in the guest's own namespaces and outside every sentry. Each drill script mounts a cgroup2 hierarchy at
`/sys/fs/cgroup` for its run where the guest has none, and the CRI drill starts containerd itself, in the background, and waits up
to 10 s for its socket. Nothing reaches a registry: the assets come as one archive beside the workloads.

The drills are one program, `scripts/sentry-census/oci/files/oci_drills.py`, and a workload for each: `oci-commands`, `oci-console`,
`oci-unfinished-create`, `oci-places`, `oci-memory-limit`, `oci-user-namespace` and `oci-cri-pod`. The census's runner takes them with
`--extra scripts/sentry-census/oci --oci <runtime>`, and the archive, which `scripts/guest/build-oci-drill-assets.sh` builds, with
`--oci-assets`; `--workloads` names the ones to run. A check prints `<label>: ok` or `<label>: FAIL (<detail>)`, and any `FAIL` is the
status 1 of its drill, which the census's gate judges as it does every workload. A drill's containers share a root that is an overlay
over the guest's own, its writes in memory, and each drill ends by finding no sentry, mount, cgroup or index entry left.

| Item | Rule |
|---|---|
| The assets | containerd 2.2.2's static release (`containerd`, `ctr`, the runc v2 shim `containerd-shim-runc-v2`), crictl 1.37.0, the CNI plugins `bridge`, `host-local`, `loopback` and `portmap` of 1.10.0 in `/opt/cni/bin`, and an image archive of `registry.k8s.io/pause:3.10` and `docker.io/library/alpine:3.20`, imported with `ctr -n k8s.io images import` before the pod. Each build records the digests |
| containerd's configuration | Version 3; root `/var/lib/containerd`, state `/run/containerd`, socket `/run/containerd/containerd.sock`. The CRI runtime plugin: default runtime `sentry`, of type `io.containerd.runc.v2`, with the options `BinaryName` the runtime's absolute path and `SystemdCgroup = false`; CNI binaries in `/opt/cni/bin` and configuration in `/etc/cni/net.d`; the pinned sandbox image `registry.k8s.io/pause:3.10`. The shim passes `--root /run/containerd/runc/k8s.io` |
| The network | One conflist, CNI version 1.0.0: `bridge` on `cni0` with `isGateway` true and `ipMasq` false, `host-local` addresses of `10.88.0.0/16` with a default route, then `portmap` with the `portMappings` capability |
| crictl | Both endpoints `unix:///run/containerd/containerd.sock`, timeout 30 s |
| The pod | Name `web`, namespace `default`, uid `pod-uid-1`, attempt 0, host name `web-pod`, a log directory of its own, cgroup parent `/kubepods/besteffort/podpod-uid-1`, a PID namespace of its own (namespace option `pid` 1, the container's) |
| The container | Name `app`, image `alpine:3.20`, log path `app.log`; resources: memory 134,217,728 bytes, 512 CPU shares, quota 50,000 of a period of 100,000; the PID namespace option 1; the runtime's default seccomp profile (profile type 0). Its command prints `app-start pid=<its pid>`, `id`, the host name, the IPv4 line of `eth0`, the first two lines of `resolv.conf` and its `Seccomp`, `NoNewPrivs` and `CapBnd` lines, traps `SIGTERM` to print `got-term` and exit 0, and sleeps in a loop |
| The keeper variant | A second container of the same pod, image `registry.k8s.io/pause:3.10`, command `/pause`, the PID namespace option 1 |

Each drill prints its last line (`OCI_BASIC_DONE`, `K8S_POD_DONE` for the pod) whether or not it passed, so a drill that stops early
shows as one with no last line.

#### The node drill

A node's guest runs every execution of the agent in the agent's sentry, so the node's API reaches no root outside a sentry. For this
drill alone the template's tools drive carries a test-only copy of the guest's init, which starts the drill's own script of the
template root as root, in the background and outside every sentry, before it hands process 1 to the agent. The shipped init has no
such hook. The script:

1. Prints `boot <time> <the kernel command line>`; links the runtime and the sentry of the tools drive and the assets where the drills
look for them; mounts a tmpfs of 1 GiB at `/var/lib/containerd`, because containerd's overlay snapshots need an upper directory
outside the guest's own overlay root.

2. Runs the drills `Every command`, `The console` and `A CRI pod` one after another, each with standard input from `/dev/null` and a
limit of 300 s, printing `=== START <drill>` before and `=== RESULT <drill> rc=<status>` and the drill's output after each.

3. Prints `OCI_NODE_DRILL_DONE`. Its output goes to one file of the template root.

The node's acceptance creates the guest with 2,048 MiB, checks that an execution of the agent runs in its sentry, reads that file
through an execution of the agent every 2 s, for at most 150 tries, until it holds `OCI_NODE_DRILL_DONE`, and then holds each line of
the "Passes when" cell: the boot line names `aspace=on ia32_emulation=off`; `=== RESULT <drill> rc=0` for each of the three; the
every-command drill's `create rc=0 pid=<n>`, `init-start pid=1`, the `mkdir` refusal by the seccomp profile, `exec rc=7` and
`mounts left: 0`; `RESIZE_OK`; the pod's `SANDBOX_READY`, a keeper as the sandbox's one process, `web-pod`, an `inet 10.88.` line,
`exited with 3` of the probe's `exec`, `got-term` and `teardown rc=0`.
