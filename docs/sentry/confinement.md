# Sentry start, confinement, control and observability

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | How `agentrun-sentry` starts and confines itself: its command line, the start order, its binds, namespaces, mount copies, empty root, the three forms of its identity, its waiter, its Landlock rules, its own seccomp filter rule by rule, and what its broker mounts; the control channel byte for byte, the server and its descriptor rules; metrics, the log, the watchdog, dumps, symbols and the index the OCI runtime keeps |
| Owner area | sentry |
| Depends on | [sentry/README.md](README.md), [sentry/architecture.md](architecture.md), [sentry/platform.md](platform.md), [sentry/switcher.md](switcher.md), [sentry/files-and-paths.md](files-and-paths.md), [sentry/memory-and-processes.md](memory-and-processes.md), [sentry/network-and-ipc.md](network-and-ipc.md), [sentry/oci.md](oci.md) |

## The command line

A **bind** is a directory or one file that a launcher gives the sentry at a place of the view. The sentry mounts no filesystem of its
launcher: the launcher mounts, and the sentry takes a copy of the mount ([The confinement](#the-confinement)). Each word of an option is
an argument of its own, so a path may hold a colon.

| Option | Meaning |
|---|---|
| `--aspace-fd FD` | The switcher device; without it the sentry opens `/dev/aspace` (`O_RDWR |
| `--control-fd FD` | A listening Unix stream socket the launcher bound; the sentry binds no path. Beside `--exec`, the sentry serves it on a side thread for a caller that observes |
| `--bind-fd FD DEST` | Bind the directory that `FD` names at `DEST` of the view. `DEST` must start with `/` |
| `--bind SRC DEST` | The sentry opens the directory `SRC` itself (`O_PATH |
| `--bind-file-fd FD NAME DEST` | Bind the one file `NAME` of the directory `FD` at `DEST`. `NAME` must be one name: not empty, no `/`, not `.` or `..`. It **requires** `--bind-flags` before it: a file has no mount of its own whose flags the view could show |
| `--bind-flags FLAGS` | The flags that the view shows of the **next** bind: letters of `r` read-only, `s` nosuid, `d` nodev, `x` noexec, or `-` for none. An empty value or another letter is refused. The next argument must be `--bind`, `--bind-fd` or `--bind-file-fd`, else the start is refused. Without it, a bind of a directory shows the flags of the directory's own mount |
| `--bind-point-fd FD` | The launcher's **bind point**: a directory of a shared mount of its own, below which it binds each directory that comes or goes while the sentry runs. Without it the sentry takes no bind after its start |
| `--console-fd FD` | The console terminal; the sentry takes it as its controlling terminal and follows its size |
| `--hostname NAME`, `--domainname NAME` | The first UTS names. Default: the guest kernel's `uname` names read at start (every guest is named `sandbox`). Where `uname` fails, the names are `sandbox` and `(none)` and the two options take no effect |
| `--uid N`, `--gid N`, `--cwd DIR` | The program's identity and directory with `--exec` (defaults 0, 0, `/`) |
| `--confine DIR` | Confine the sentry, with its empty root at `DIR` ([The start](#the-start)). Every launcher passes it |
| `--userns-fd FD` | A user namespace that the launcher made. The sentry joins it as the first step of its change of identity; its capabilities then count only over a file whose owner the namespace maps. **Requires** `--confine` |
| `--no-landlock-file-rules` | Confine with no Landlock rule of a file: the domain keeps its two scopes and its refusal of devices. **Requires** `--confine` |
| `--tenant-user UID:GID[:GROUP,GROUP...]` | The tenant has this one user and no root. The sentry runs as that user with no capability at all, starts no process as another user and gives no set-ID program its identity. **Requires** `--confine`. Refused: a UID of 0, an ID that is not a number below 4,294,967,295, fewer than two or more than three fields |
| `--netns-factory-fd FD` | The launcher's own maker of network namespaces and mounts; without it the sentry starts its broker |
| `--netns-broker FD` | Run as the broker on this channel, and nothing else ([The broker](#the-broker)) |
| `--log-fd FD` | The log, one JSON line a record; made close-on-exec, and non-blocking when it is a FIFO. Without it only errors go to standard error, as text |
| `--watchdog S`, `--watchdog-action log \| abort` |  |
| `--indirect-branch-barrier` | `prctl(PR_SET_SPECULATION_CTRL, PR_SPEC_INDIRECT_BRANCH, PR_SPEC_FORCE_DISABLE)` before the first thread and the first child; a kernel that refuses it (one booted with `mitigations=off` among them) stops the start |
| `--no-guest-record-locks` | Keep the record locks of the tenants in the sentry's table alone: `F_SETLK` takes none on the real descriptor and `F_GETLK` asks the guest kernel for none, so no record lock costs a guest call and no lock is ever "busy outside" ([io-and-pseudo-files.md](io-and-pseudo-files.md#record-locks-and-flock)). For a launcher whose tenant files no process outside its one sentry locks. Without it the guest side is on |
| `--close LIST` | Close to the tenants, of their sockets, what the list names with a comma between two: `multicast`, `urgent_data`, `congestion_control`, `socket_timestamps` ([network-and-ipc.md](network-and-ipc.md#what-a-start-closes)). Another name stops the start |
| `--network-namespaces-max N` | The most network namespaces at once beside the first, 0 to 64 (64); the broker is started with the same number, and with 0 its filter has no `unshare` |
| `--dump PID`, `--dump-control SOCKET`, `--dump-symbols FILE` | Run the dump tool ([Dumps](#dumps)) |
| `--exec PROG ARGS...` | Run one program as the init process instead of serving only control; every later argument is the program's |
| `--help` | Print the usage and end with status 0; nothing else of the process changes |

Rules of the parser:

- A number is a signed 32-bit decimal. An unknown option, a missing word or a bad value ends with status 1 and one line on standard error.
`--uid` and `--gid` take that number's 32 bits as the unsigned ID: 0 to 2,147,483,647 as written, and a negative value `N` as
`4,294,967,296 + N` (so `-1` is the ID 4,294,967,295). `--tenant-user` reads unsigned decimals instead (its row above).

- The arguments are read whole before anything else happens: a refused argument changes nothing of the process.

- `--help` after `--exec` belongs to the program.

- With `--tenant-user`, the program of `--exec` runs as that user with its groups. A `--uid` or `--gid` that is not 0 and names another
ID than the user's is refused.

- The sentry has no option for the memory watch: the watch starts with the control server and a launcher turns its ends off with
`MemoryGuard` ([Control channel](#control-channel), [memory-and-processes.md](memory-and-processes.md#the-memory-watch)).

## The start

### Start order

The launcher (the agent, the OCI runtime, or a start with a program) prepares a private tmpfs and a random directory in it, binds the
control socket there, opens `/dev/aspace`, one `O_PATH` root for each bind and the bind point, makes a log pipe, and
executes the sentry with an empty environment and only the named descriptors. It connects before it drops its listener. The sentry then,
in order:

1. Installs its panic hook (a log record with the message, its file and line, the thread and up to 40 return addresses from the unwinder, then
`_exit(134)`; without `--log-fd`, two lines on standard error), parses its arguments (`--help` prints and ends here), and settles
the clock source before any clock read ([platform.md](platform.md#the-clock-source)). `--dump` branches here.

2. Opens its log; sets its umask to 0; ignores `SIGPIPE`; installs fault handlers on an alternate stack for `SIGSEGV`, `SIGBUS`,
`SIGILL`, `SIGFPE` and `SIGTRAP`; **reads its own process ID once** and keeps it, because its filter refuses `getpid` later; ignores
`SIGXFSZ` (a write past the sentry's own file size limit answers `EFBIG`, and the sentry decides each process's limit itself); blocks
signals 61, 62 and `SIGIO`, and `SIGWINCH` and `SIGHUP` with a console. `--netns-broker` branches here.

3. Refuses `--userns-fd`, `--no-landlock-file-rules` or `--tenant-user` without `--confine`: a sentry that does not confine itself would
take the option and say nothing. Refuses a `--uid` or `--gid` that names another user than `--tenant-user`.

4. Sets the indirect branch barrier when asked, while it has one thread and no child; a refusal stops the start.

5. Closes every descriptor no argument names (0, 1, 2 and each named descriptor stay), with one `close_range` for each gap; a failure
stops the start. In the build with the `lock-order` feature it opens the lock-order log
([architecture.md](architecture.md#the-lock-order-record)) right after this close, which would otherwise close it and give its
number to the next open, and before any lock is taken.

6. Takes its console (`setsid`, `TIOCSCTTY`). Collects the binds: each `--bind-fd` in the order given, then each `--bind`, opened now.
**No bind of a directory and no bind of a file stops the start** ("no bind of the view").

7. Gets its maker: the launcher's, or its own broker, started now while it is the launcher's root and has one thread
([The broker](#the-broker)). A broker that cannot be started stops the start. It confines itself beside the next steps, and the
sentry waits for its word before the first process.

8. Opens its cgroup (the `0::` line of `/proc/self/cgroup`, only when `statfs` names it cgroup2) and the guest's
`/sys/devices/system/cpu` and `/sys/devices/system/node` trees, `O_PATH`, while the guest root is reachable.

9. **Reads** the launcher's 16 rlimits for its tenants ([architecture.md](architecture.md#constants)). Then it raises its own limits,
because it holds the real descriptors, files and timers of every process: `RLIMIT_NOFILE` to `max(fs.nr_open, hard)` for soft and
hard (else soft to hard); `RLIMIT_FSIZE` soft to hard; `RLIMIT_SIGPENDING` soft to hard.

10. Confines itself, steps 1 to 4 of [The confinement](#the-confinement).

11. Opens `/dev/aspace` unless `--aspace-fd` names it; requires revision 30 (`REVISION` answers exactly 30, else the start stops)
([switcher.md](switcher.md#the-device-and-the-handshake)); makes the spare space with `CREATE`
(`EOPNOTSUPP` stops the start with "boot it with `ia32_emulation=off`"). Both requests come after the confinement's fork: a space
belongs to the mm of the process that made it, and the switcher refuses every request from another mm, so a space made before the
fork would be the waiter's. The device fixes no order among `REVISION`, `CREATE` and `PLACEHOLDER` (step 14); the sentry asks
`REVISION` first so that a kernel of another revision stops the start before any other request.

12. Reads its executable ranges (every executable mapping of `/proc/self/maps` but `[vsyscall]`) and its text range (the one that holds
its own code). It keeps them for the page attaches, the filter and the vDSO place; no switcher call is made here.

13. Confines itself, steps 5 to 10 of [The confinement](#the-confinement).

14. Makes its host ([platform.md](platform.md#the-linux-host)): the host reads the identity the thread holds now (filesystem IDs,
groups, capabilities) as the sentry's own, takes the placeholder descriptor from the device, and **reads the process ID before the
filter refuses it**. Builds the view from the binds ([The view's flags](#the-views-flags)).

15. **Probes** a throwaway address space with `IO`, `SET_EXE`, `ATOMIC`, `HANDLE` and `PATH_STATX`: `ENOTTY` from any stops the start.

16. **Takes room for 1,024 descriptor numbers**: it duplicates the device's descriptor to number `room - 1` (`F_DUPFD_CLOEXEC`) and
closes the copy, first with a room of 1,024. `EINVAL` or `EMFILE` (the number is past the limit of open files or `fs.nr_open`)
halves the room and tries again, so it tries 1,024, 512, 256 and 128 at most. At 64 it makes no try: the room is 64, the size of
the table every process starts with, and the start goes on. Another error stops the start. The start record names the room. See
[the descriptor room](#the-descriptor-room).

17. Boots its process 1 and sets the UTS names; logs its start record (version, revision, build ID, image base, mode, descriptor room).

18. Builds its seccomp filter and installs it on every thread at once, while it has one thread ([The sentry's filter](#the-sentrys-filter)).

19. Starts the watchdog thread when `--watchdog` is given. Starts the timer of the sweep of old address spaces
([platform.md](platform.md#an-execs-old-address-space)); the end-wait thread waits on it.

20. Serves the control channel; with `--exec` it serves control on a 256 KiB side thread and runs the program. Neither `--control-fd`
nor `--exec` is a start failure.

A start failure logs "start failed" with its message (or writes it to standard error) and ends with status 1. With `--exec` the sentry
ends with the program's code, or 128 plus its signal.

**A start with `--exec`** gives the program copies of the sentry's standard streams (duplicated at number 3 or above, close-on-exec),
each with the status flags it was opened with, so a pipe's read end reads as read-only; a pipe becomes non-blocking. The program takes
the sentry's own environment, a new session, and the user of `--uid` and `--gid` or of `--tenant-user`. The first thread waits for the
end of that one process: an exit of another process and every start event do not wake it.

#### The descriptor room

The guest kernel doubles the descriptor table of a process that needs a number past its end. Where more than one thread shares the
table, the growth waits an RCU grace period (5.5 to 27.8 ms at each of six growths measured, M-186) in whichever thread opened. The
sentry's threads share one table, which holds
the real descriptors of every process. So the sentry takes the room while it has one thread (a table of one thread grows with no wait),
and after its last fork (a fork sizes the child's table by its open descriptors). A sentry past 1,024 descriptors waits at each later
doubling. The room costs about 8.6 KiB of kernel memory a sentry (one more 8 KiB object of the kernel and the table's maps). Evidence
(sandbox-lab): historical measurement, a sandbox that runs one command takes 4.83 ms in place of 19.6 ms; 20 sandboxes at once take
22 % less time; of 21 cases one, an open and a close, is 0.6 % slower and every other is faster or unchanged
([provenance.md](../provenance.md#measurements), M-162). A `fork` sizes the child's table by its open descriptors, so a reservation
made before the confinement's fork would be lost: the census reads `FDSize` of a started sentry to catch that.

### The confinement

Every launcher passes `--confine`. Without it the sentry takes no namespace, keeps its identity and applies no Landlock; its filter is
still installed, and its maker's mount requests answer `ENODEV`.

1. 

   **Ping.** Without `--userns-fd`: widen `net.ipv4.ping_group_range` to hold the group the sentry runs as (65533, or the GID of
`--tenant-user`). An empty range (low above high) becomes that group alone; a range that holds it stays; another range grows to
include it. A value that is not two numbers stops the start. With `--userns-fd` the launcher sets the range: it knows the tenant's
range of IDs.

2. 

   **Map count.** Set `vm.max_map_count` to 2,147,483,647 unless it holds that value: every tenant mapping is a mapping of the
sentry's process.

3. 

   **Copies.** Copy each mount the launcher gave with `open_tree(OPEN_TREE_CLONE | OPEN_TREE_CLOEXEC | which)` and one
`mount_setattr(copy, "", AT_EMPTY_PATH)`, never changing the launcher's mounts. A copy holds the directory and what is below it in
its mount, with no mount that hangs below it (the bind point's copy excepted). The kernel copies only a mount of the caller's own
namespace, so this step runs before the next one.

| Copy | `open_tree` flag | Attributes set | Propagation |
|---|---|---|---|
| A bind of a directory | `AT_EMPTY_PATH` | `nodev`, `nosuid`; `rdonly` when its `--bind-flags` hold `r`; `noexec` when they hold `x` | Private |
| A read tree (the cgroup, the two sysfs trees) | `AT_EMPTY_PATH` | `nodev`, `nosuid`, `rdonly`, `noexec` | Private |
| The bind point | `AT_EMPTY_PATH \| AT_RECURSIVE` | First the whole tree becomes a **slave** of the launcher's mount (`mount_setattr` with `AT_RECURSIVE`); then the top mount takes `nodev`, `nosuid`, `rdonly`, `noexec` |  |
| A bind of one file | `AT_SYMLINK_NOFOLLOW`, with the name (a name that is a link is copied as the link) | `nodev`, `nosuid`; `rdonly` and `noexec` as its flags say | Private |

   Every other attribute of a source stays, a read-only one above all. The bind point's copy is read-only so that the sentry makes no
name in the directory in which the launcher makes its mounts; a mount below it keeps the flags that the launcher gave. **The guest
kernel so holds a read-only or `noexec` bind on every call that reaches a file of it, however the call names the file.**

4. 

   **Namespaces and the waiter.** Require exactly one thread. Make a close-on-exec pipe; `unshare` mount, PID, IPC and UTS namespaces
(the network namespace stays the guest's); fork. The parent is the **waiter** ([The waiter](#the-waiter)). The child goes on as the
sentry, process 1 of its PID namespace: it closes the pipe's write end, sets `PR_SET_PDEATHSIG(SIGKILL)` and polls the read end
once with no wait. A hangup there means the waiter ended before the signal was set, and stops the start.

5. 

   **Empty root.** Make `/` recursively private; mount a tmpfs at the `--confine` directory (`nodev,nosuid,noexec`, `size=64k,mode=0555`);
make `proc`, `view` and `file` in it (mode 0555) and mount `proc` (`nodev,nosuid,noexec`); move each copy of step 3, in its order
(binds of directories, read trees, the bind point), to `view/<i>` with `move_mount(MOVE_MOUNT_F_EMPTY_PATH)`; for each bind of one
file make the directory `file/<i>`, an empty file `file/<i>/<name>` (mode 0444, exclusive) and move the copy onto it;
`chdir`, `pivot_root(".", ".")` and detach the old root. The copies stay mounted: a detached mount takes the global mount lock at
each reference drop, which turned `..` under `RESOLVE_BENEATH` into `EAGAIN`.

6. 

   **Own descriptors.** Reopen each copy where it hangs now (`O_PATH | O_DIRECTORY | O_CLOEXEC`; for a file, its directory and then
the file with `O_PATH | O_NOFOLLOW`) and close the launcher's descriptors. Record the one-file directories (at most 64; more stops
the start): a lookup from one of them drops `RESOLVE_NO_XDEV`, because the one name below it is a mount.

7. 

   **Scratch and seal.** Make the directory `/scratch` (mode 0700) in the empty root and mount a tmpfs on it (`nodev,nosuid`,
`mode=1777`, no size: the broker mounts each tenant tmpfs and each copy of a mount below it). The root then lists `file`, `proc`,
`scratch` and `view`. Open the mount namespace (`/proc/self/ns/mnt`) for the maker. Make `/proc` and then `/` read-only with
`mount_setattr`: the sentry holds `CAP_DAC_OVERRIDE`, a whole procfs holds files that restart the guest for a write, and the guest
kernel refuses a write through a read-only mount whatever the caller's rights.

8. 

   **Identity**: [The three identities](#the-three-identities).

9. 

   **The launcher's user and the waiter again.** Read the UID that the launcher's control connections carry
([Control channel](#control-channel)). Close the user namespace descriptor. The change of user cleared the parent-death signal, so
the sentry sets it again and polls the pipe again.

10. 

   **Landlock.** ABI 6 or later is required (it scopes signals and abstract sockets). Every domain scopes abstract Unix sockets and
signals, handles no network right, and handles the three device rights (make a character device, make a block device, device
`ioctl`: `0x8840`), which no rule gives. The sentry restricts itself with no flags while it has one thread.

| Form | Rights handled | Rules |
|---|---|---|
| The file rules (default) | All 16 filesystem rights (`0xFFFF`) | The table below |
| `--no-landlock-file-rules` | The three device rights only (`landlock_create_ruleset` with `handled_access_fs` `0x8840`) | None: the guest kernel bounds the files the sentry reaches by its mounts and its user alone |

| Beneath | Rights |
|---|---|
| Each bind copy of a directory, the scratch tmpfs, the bind point copy | Every right but the three device rights (`0x77BF`) |
| `/proc/self` | Read files and directories (`0xC`) |
| Each path of the list below that the guest has, under `/proc` | A directory: read files and directories (`0xC`). A file: read (`0x4`) |
| The cgroup copy, the sysfs copies | Read files and directories (`0xC`) |
| Each one-file copy (the file itself, not its directory) | Execute, write, read and truncate (`0x4007`) |

   The `/proc` list, 21 entries: `cpuinfo`, `cgroups`, `meminfo`, `stat`, `uptime`, `loadavg`, `swaps`, `diskstats`, `partitions`,
`vmstat`, `zoneinfo`, `buddyinfo`, `interrupts`, `softirqs`, `pressure`, `sys/net`, `sys/fs`, `sys/vm/overcommit_ratio`,
`sys/vm/swappiness`, `sys/kernel/random`, `sys/kernel/threads-max`. No rule takes the rest of `/proc`, so a sentry that tenant code
took over opens none of the guest kernel's slab caches, symbols, modules or timers. The sentry opens each entry `O_PATH | O_NOFOLLOW` and **keeps the descriptor open for its life**: a Landlock rule holds an inode, and procfs makes a new inode for a name
whose dentry it dropped. An entry the guest lacks (`ENOENT`) gets no rule.

   Evidence (sandbox-lab): historical measurement, the file rules cost nothing for an interpreter and 3 to 6 % for a copy or an
unpacking of a tree ([provenance.md](../provenance.md#measurements), M-109); an open and a close cost 145 ns more one name deep and
557 ns more 16 names deep, a `stat` nothing; a domain of the device rights alone costs 20 to 40 ns an open (M-164). Landlock walks
from the file up to the rule, so the cost grows with the depth below the rule.

#### The three identities

Step 8 runs in this order. Each step that fails stops the start.

1. 

   Require one thread: the kernel changes the identity of the calling thread alone.

2. 

   Set `RLIMIT_NICE` to 20 for soft and hard: a tenant thread's nice value is its sentry thread's, and this limit lets a thread take
its value back down to 0, never below (raising the limit needs root).

3. 

   With `--userns-fd`: `setns(fd, CLONE_NEWUSER)`. The guest kernel gives a process that joins a user namespace every capability of it
and a full bounding set; the steps below remove them there. Every ID below is the namespace's. The join comes after the mounts and
the sealed root, so the namespace owns no mount namespace: the sentry mounts nothing afterwards.

4. 

   One of the two columns:

| Step | The sentry's own user (default) | The one user (`--tenant-user`) |
|---|---|---|
| Bounding set | Drop every capability but numbers 0, 1, 2, 3, 4, 6, 7 and 10 (`0x4df`); for numbers 0 to 63, `EINVAL` ignored. **Before** the user change: the drop needs `CAP_SETPCAP`, which the change of the effective user from 0 empties | Drop all 64 |
| Groups | None | The user's groups |
| Keep capabilities | `PR_SET_KEEPCAPS` on | Not set |
| `setresgid`, `setresuid` | 65533 for the three IDs of each (an ID that owns no file of the guest) | The user's GID and UID for the three IDs of each |
| `capset` | Effective `CAP_CHOWN`, `CAP_DAC_OVERRIDE`, `CAP_DAC_READ_SEARCH`, `CAP_FOWNER`, `CAP_FSETID`, `CAP_NET_BIND_SERVICE` (`0x41f`); permitted those plus `CAP_SETUID` and `CAP_SETGID` (`0x4df`); inheritable none | All three sets empty; then `capget` must read all three empty, else the start stops |
| Dumpable | With `--userns-fd` only: `RLIMIT_CORE` 0 for soft and hard, then `PR_SET_DUMPABLE` 1 | Always: `RLIMIT_CORE` 0, then `PR_SET_DUMPABLE` 1 |
| Last | `PR_SET_NO_NEW_PRIVS` | `PR_SET_NO_NEW_PRIVS` |

**Why dumpable.** A change of user leaves a process not dumpable, and the guest kernel then gives its `/proc` files to the root of the
namespace it started in. A user namespace does not map that root, and the one user is not that root. The sentry reads its own threads'
`syscall` and `io` files, which only their owner may read, so it makes itself dumpable and its files its own user's. A dumpable process
may leave a core, which would hold tenant memory: its core limit is 0. Sentries of one user namespace (the containers of a pod) share
the user 65533; none reaches another's memory, because the filter refuses `ptrace` and `process_vm_*` and each root's `/proc` is of
its own PID namespace.

**What each identity can do.**

| Identity | A file of the guest outside the binds | A tenant's identity |
|---|---|---|
| The sentry's own user, no user namespace | The five file capabilities count over every file of the guest that a descriptor reaches; the empty root, the copies and Landlock are the bounds | A thread wears it: `CAP_SETUID` and `CAP_SETGID` become effective only for that change ([platform.md](platform.md#wearing-a-file-identity)) |
| The sentry's own user in a user namespace | The capabilities count only over a file whose owner the namespace maps | The same, with the namespace's IDs |
| The one user | The guest kernel checks each file operation as that user's; the sentry holds no capability and `no_new_privs`, so no call gives one back | No thread changes its file identity. A `Spawn` of another user answers `EPERM` |

In the one-user form the sentry runs as the tenant's user of the guest. A process of the guest's own of that user that sees the sentry
may signal it; each sentry has a PID namespace of its own and its filter refuses `ptrace`. Two known differences from Linux follow for
the tenant: a program that the user may run and not read does not start (`EACCES`: the sentry reads the file as the user, and the
kernel's own exec needs no right to read), and a set-ID program runs with its caller's identity, as under `no_new_privs`
([memory-and-processes.md](memory-and-processes.md#credentials)).

#### The view's flags

A bind of a directory becomes a real mount of the first view ([files-and-paths.md](files-and-paths.md#mount-views)) on its copy. The
view mount's flags are computed once, at the start:

1. **Base**: `statfs` of the directory the sentry holds for the bind (the copy when the sentry confines itself, the launcher's own
mount otherwise), its `f_flags` read as mount flags, **less `nosuid`**. Every copy is `nosuid` for the sentry's own sake (the guest
kernel then honors no set-ID bit for the sentry), while the tenant's set-ID rules are the sentry's to apply, so a base never shows
`nosuid`. It shows `nodev`, which every copy holds, and read-only, `noexec` and the access-time flags where the mount holds them.

2. **Without `--bind-flags`** the view mount's flags are the base.

3. **With `--bind-flags`** the four flags read-only, `nosuid`, `nodev` and `noexec` are the named letters, plus read-only and `noexec`
where the base holds them (so the view never says less than the guest kernel enforces); every other flag of the base stays.

The guest kernel enforces read-only and `noexec` on the copy; the sentry enforces `nosuid` and `nodev` of the view for a process. A
bind of one file is a one-file mount of its directory `file/<i>` with its name and its flags by rule 3 (a file bind always names its
letters). Its base is `statfs` of the file's own copy (the descriptor of step 6), never of the directory `file/<i>`: that directory
lies on the sealed empty root, which is read-only and `noexec`, and a base read there would show every one-file bind read-only.

### The waiter

The waiter is the parent of step 4. The launcher stops the sentry by a kill of the waiter. The waiter:

1. Logs "sentry started" with the child's PID: the ID by which a reader outside (a dump) finds the sentry, which is process 1 inside.

2. Closes every descriptor but 0 to 2, the pipe's write end and the log, with one `close_range` for each gap. A failure logs "waiter
cannot close its descriptors", kills the child and exits 1: a root process that keeps a descriptor of the launcher's namespace must
not stay.

3. **Confines itself**: drops all 64 capabilities from its bounding set; sets its effective and permitted sets to `CAP_KILL` alone,
inheritable none; installs its filter ([The waiter's filter](#the-waiters-filter)). A failure logs "waiter cannot confine itself",
kills the child and exits 1. Its UID stays root's.

4. Waits for the child (`wait4`, retried on `EINTR`), logs "sentry ended" with the signal (level error) or the code (level info), and
exits with the child's code, 128 plus its signal, or 1 when the wait itself fails.

**Why `CAP_KILL`.** The kernel sends the parent-death signal with the rights of the parent that ends. The sentry runs as a user of its
own, so without `CAP_KILL` the kernel refuses the signal, and a kill of the waiter leaves the sentry running. The waiter's filter holds
no call that sends a signal, so that one send is the capability's only use. The waiter runs no input of a tenant.

### The broker

The broker is the sentry's own maker: a process outside the sentry's confinement that makes what the sentry may not make. It makes
network namespaces and their helpers ([network-and-ipc.md](network-and-ipc.md#the-broker) owns them, the channel's framing and the
whole filter), each tenant tmpfs, and **each copy of a mount of a tenant's view**.

**Start.** Before the confinement, with one thread, the sentry makes a `SOCK_SEQPACKET` pair, forks and re-executes its own binary
(`/proc/self/exe`) with an empty environment as `agentrun-sentry --netns-broker 3`, the channel at descriptor 3. With `--userns-fd`
it adds `--userns-fd 4`, a copy of the user namespace at descriptor 4. Every higher descriptor is closed (`close_range`), so the
sentry's view, device and control socket stay behind. A child that cannot execute exits 127.

**Identity.** The broker confines itself with one thread:

| Started as | Identity |
|---|---|
| Root | Bounding, effective and permitted sets `CAP_SYS_ADMIN`, `CAP_NET_ADMIN` and `CAP_SYS_CHROOT` (`0x241000`); no group; user and group 65533; no ambient capability |
| Not root | No capability: a sentry that a user started without `--confine` (a test host); its mount requests then fail by the guest kernel's checks |

Then: not dumpable; the parent-death signal; one `statx` of `/` that succeeds (a socket library that probes after a first failed
`statx` would make a call the filter refuses); its filter. The broker **stays in the guest's first user namespace** whatever the
sentry's identity is: its `CAP_SYS_ADMIN` there mounts a tenant's tmpfs and gives it the sentry's mapping. `CAP_SYS_CHROOT` is what
`setns` to a mount namespace needs. A sentry of one user has the same broker.

**The mount part of its filter** (each rule compares one argument's low 32 bits; the form is that of
[The waiter's filter](#the-waiters-filter), from any address):

| Call | Allowed when |
|---|---|
| `setns` | Argument 1 is `CLONE_NEWNS`; with a user namespace also `CLONE_NEWUSER` (a helper joins the sentry's namespace) |
| `fsmount` | Argument 2 is `nosuid |
| `move_mount` | Argument 4 is `MOVE_MOUNT_F_EMPTY_PATH` (`0x4`, a new tmpfs onto its path) or `0x44` with `MOVE_MOUNT_T_EMPTY_PATH` (a copy onto its mount point) |
| `open_tree` | Argument 2 is exactly `OPEN_TREE_CLONE |
| `mount_setattr` | Argument 2 is exactly `AT_EMPTY_PATH`: the attributes of a mount that a descriptor names, never of a path |
| `statx` | Argument 2 is `AT_EMPTY_PATH` or `AT_SYMLINK_NOFOLLOW` |
| `umount2` | Argument 1 is exactly `MNT_DETACH |
| `fsopen`, `fsconfig`, `fspick`, `fstatfs` | Always |

**A mount request** is one message of the maker's channel, 12 bytes, little-endian, with descriptors beside it (`SCM_RIGHTS`):

| Field | Bytes | Rule |
|---|---|---|
| Code | 4 | `"cpmt"` (copy a mount) or `"atmt"` (change a mount's attributes) |
| Set | 4 | A subset of read-only `0x1` and `noexec` `0x8` |
| Clear | 4 | A subset of the same two, with no bit of Set |
| Descriptors | — | The sentry's mount namespace first. For a copy: the source's place, then the mount point. For a change: the mount's root |

A message of another size, another code or other bits is no mount request (`EINVAL` from the broker; the sentry refuses to encode it,
`EINVAL`). A wrong count of descriptors answers `EINVAL`. The answer is a status (`i32`: 0 or an errno); a copy that succeeds carries
the copy's root beside it.

The broker serves a mount request in this order:

1. Join the sentry's mount namespace (`setns`, at every request) and close that descriptor.

2. Read the **floor** of the first descriptor's mount ([The floor](#the-floor)). A Clear bit that the floor holds answers `EPERM`.

3. The attributes to apply: set = Set plus `nosuid` and `nodev`, always; clear = Clear.

4. **A change**: `mount_setattr(root, "", AT_EMPTY_PATH)` with them. The answer is the guest kernel's (`EBUSY` for read-only while a
file of the mount is open for writing).

5. **A copy**: the mount point must lie on the scratch tmpfs's own mount (its unique mount ID equals that of `/scratch`) and must not
be the root of a mount, else `EPERM`: the broker mounts on a name of the scratch tmpfs alone, so no copy covers the scratch tmpfs
or a mount the broker made there. Then `open_tree` (the one mount, nothing below it), `mount_setattr` with the attributes and
**private** propagation, read the copy's unique mount ID, `move_mount` onto the mount point, and record the copy with the source's
floor. The ID is read before the move, so no failure after it leaves a mount the broker does not know.

**A tenant tmpfs** ([network-and-ipc.md](network-and-ipc.md#the-broker) holds its message): the broker mounts it with `nosuid`,
`nodev` and the asked attributes; with a user namespace it gives the detached mount the namespace's ID mapping
(`mount_setattr` with `MOUNT_ATTR_IDMAP` and the namespace descriptor) before it moves it to `/scratch/<name>`; it records the mount
with floor 0. **An unmount by name** works only on a mount the broker made (a tmpfs or a copy) whose root is that name, else `EPERM`.
**A reconfigure** works only on a tmpfs the broker made, else `EPERM`. What a name of the scratch tmpfs holds is the sentry's to
choose, and a copy there may be of a filesystem of the whole guest, so the broker acts by name only on its own mounts.

**When the sentry asks.** At the start the sentry itself copies each bind of the launcher (step 3 above); the broker makes nothing
then. Later, a tenant's bind, each copy of a recursive bind, a `ramfs`, each real mount of a new mount namespace and each tenant tmpfs
is one request, and a remount changes the guest kernel's mount first and takes its answer
([files-and-paths.md](files-and-paths.md#mount)). A bind of one file and a mount that the launcher adds through `AddBind` stay the
view's records and take no request. The costs are one request for each such mount call and one guest kernel mount for each view
mount, which `fs.mount-max` bounds (design goal, not measured: no hot path pays them).

#### The floor

The floor of a mount is the set of read-only and `noexec` attributes that the broker never clears of it.

| Mount | Floor |
|---|---|
| One the broker did not make (a launcher's bind, a copy of the sentry's start) | The attributes it held when the broker first met it in a request: read with `fstatvfs`, kept under the mount's unique ID |
| A copy the broker made | The floor of its source, so a copy of a copy keeps the attributes of the first mount of the chain |
| A tenant tmpfs the broker made | None: the tenant may clear what a tenant set |

So a launcher's read-only bind stays read-only in every copy, where the guest's root may clear it natively: a known difference. The
broker keys its records by the mount's **unique** ID (`statx` with `STATX_MNT_ID_UNIQUE`); a kernel that answers none stops the
request with `EOPNOTSUPP`, because a reused ID could hand one mount's floor to another. The records live in an ordered map, not a
hash map: a hash map's keys come from `getrandom`, which the broker's filter refuses. An unmount by the broker forgets its record.

## The sentry's filter

The sentry installs one classic BPF program with `PR_SET_NO_NEW_PRIVS` and `SECCOMP_FILTER_FLAG_TSYNC`; a nonzero answer (a thread that
could not sync) stops the start. It has no log flag. Every start installs it, confined or not. The guest kernel's entry hook already
returns every application call to the sentry; this filter holds if a path ever misses that hook.

**The verdicts.**

| Verdict | Value | Used for |
|---|---|---|
| Allow | `SECCOMP_RET_ALLOW` | A listed call from the text |
| Refuse | `SECCOMP_RET_KILL_PROCESS`; `SECCOMP_RET_TRAP` in the build that reports refused calls | A call off the list, or a refused argument |
| Kill | `SECCOMP_RET_KILL_PROCESS` | Another architecture, the x32 bit, a call from outside the text |
| Not made | `SECCOMP_RET_ERRNO \| ENOSYS` |  |

**The program's layout** (indices for a text inside one 4 GiB window; the tests pin the three step counts below):

| Index | Block |
|---|---|
| 0-2 | Load the architecture (offset 4); equal to x86_64 (`0xC000003E`) jumps over the kill |
| 3-10 | The source check (8 instructions): load the instruction pointer's high word (offset 12), compare with the text's; load the low word (offset 8), at least the start, at most the last address. Each failure is a jump to the tail |
| 11-13 | Load the number (offset 0); the x32 bit (`0x40000000`) set: kill |
| 14-115 | The frequent argument checks, in this order: `ioctl` (51 instructions), `futex` (10), `sendmsg` (5), `sendto` (5), `mmap` (7), `mprotect` (5), `fcntl` (19) |
| 116-207 | The table: 92 equality tests of the allowed numbers, each jumping to allow (the first jumps 92 ahead) |
| 208 | An unconditional jump over the allow, to the rare checks |
| 209 | Allow |
| 210-685 | The rare argument checks: `clone` 6, `socketpair` 6, `madvise` 7, `socket` 86, `mknodat` 9, `fallocate` 5, `renameat2` 5, `setpriority` 6, `membarrier` 6, `prctl` 6, `sched_rr_get_interval` 6, `dup3` 6, `pipe2` 5, `eventfd2` 5, `memfd_create` 5, `setsockopt` 153, `getsockopt` 154 |
| 686 | Refuse |
| 687 on | The tail: the vDSO clock rule (8 instructions) when the vDSO range is known, then kill. 696 instructions with the rule, 688 without |

So a `read` takes 18 steps (9 to pass the prefix, 7 failed block heads, the table hit, allow), a `READ` request of the switcher 14, a
private futex wake 16. The allow sits right after the table because a conditional jump reaches 255 instructions, fewer than the rare
checks take. **Build features** of the sentry: `report-refused-calls` (a refused call traps, the handler prints its number and exits
77), `report-refusals`, `trace-calls`, `lock-order`, `watchdog-probe` (test calls far past the table), none in a release build.

**The block forms.** An argument check starts with the call number in the accumulator and leaves it there when it does not match. An
argument is read as its low 32-bit word, at offset `16 + 8 * i` of `seccomp_data`.

| Form | Instructions | Size |
|---|---|---|
| One of | `JEQ number` (else skip the body); load the argument; `AND mask`; one `JEQ value` for each value, each jumping to the allow; refuse; allow | 5 + values |
| No bit of | `JEQ number`; load the argument; `JSET forbidden` to refuse, else allow; refuse; allow | 5 |
| `mmap` | `JEQ number`; load argument 2; `JSET PROT_EXEC` to refuse; load argument 3; `JSET` the refused flags to refuse, else allow; refuse; allow | 7 |
| `socket` | `JEQ number`; for each kind: load argument 0, `JEQ family` (else the next kind), load argument 1, `AND` away `SOCK_NONBLOCK \| SOCK_CLOEXEC`, `JEQ type` (else the next kind), then allow, or a one-of on argument 2 over the kind's protocols; a final refuse |  |
| Options | `JEQ number`; for each level in rising order: load argument 1, `JEQ level` (else the next level), a one-of on argument 2 over the level's names; a final refuse | 153, 154 |

In order:

1. 

   The architecture must be x86_64, else kill the process.

2. 

   **The source** (the text-address rule): the instruction pointer, read as two 32-bit words, must lie in the sentry's text
`[start, end)`. A text that crosses a 4 GiB boundary takes the 10-instruction form of the check (the high word equals the first
window's: the low word must be at least the start; it equals the last window's: the low word must be at most the last address;
another high word: outside). Outside the text, go to the tail (step 8). The text is the executable mapping that holds the sentry's
own code, and no application may map that range, so tenant code can never occupy an allowed address.

3. 

   The x32 bit set: kill.

4. 

   **Frequent checks**, each a block that ends in a verdict:

| Call (number) | Argument | Allowed when |
|---|---|---|
| `ioctl` (16) | 1, whole word | One of the 46 requests below, in that order |
| `futex` (202) | 1, whole word | Exactly `WAIT |
| `sendmsg` (46) | 2 | No flag but the six that the socket calls take (`0xC8C1`): neither `MSG_ZEROCOPY` nor `MSG_FASTOPEN`, and no flag that a later kernel adds |
| `sendto` (44) | 3 | The same |
| `mmap` (9) | 2 and 3 | No `PROT_EXEC` (4), **and** none of `MAP_HUGETLB` (`0x40000`), `MAP_GROWSDOWN` (`0x100`), `MAP_LOCKED` (`0x2000`), `MAP_32BIT` (`0x40`), `MAP_SYNC` (`0x80000`): mask `0xC2140` |
| `mprotect` (10) | 2 | No `PROT_EXEC` |
| `fcntl` (72) | 1, whole word | One of 14 commands, in this order: `F_GETFL` 3, `F_SETFL` 4, `F_DUPFD_CLOEXEC` 1030, `F_SETFD` 2, `F_GETLK` 5, `F_SETLK` 6, `F_SETPIPE_SZ` 1031, `F_GETPIPE_SZ` 1032, `F_ADD_SEALS` 1033, `F_GET_SEALS` 1034, `F_GETFD` 1, `F_DUPFD` 0, `F_SETOWN_EX` 15, `F_SETSIG` 10 |

   **The 46 `ioctl` requests**: 22 switcher requests (`READ`, `WRITE`, `MMAP`, `MUNMAP`, `MPROTECT`, `MADVISE`, `MREMAP`, `FPU_GET`,
`FPU_SET`, `KICK`, `CLONE`, `STAT`, `CREATE`, `IO`, `ATOMIC`, `SET_EXE`, `HANDLE`, `PATH_STATX`, `BIND`, `ATTACH`, `FUTEX_TABLE`,
`TASK_STATE`); `FIONREAD` (`0x541B`), `TIOCOUTQ` (`0x5411`), `TIOCGWINSZ` (`0x5413`), `FS_IOC_FIEMAP` (`0xC020660B`),
`FS_IOC_GETFLAGS` (`0x80086601`), `FS_IOC_SETFLAGS` (`0x40086602`), `FS_IOC_FSGETXATTR` (`0x801C581F`), `FS_IOC_FSSETXATTR`
(`0x401C5820`), `SIOCGSTAMP` (`0x8906`); the 12 network device reads (`0x8910`, `0x8913`, `0x8915`, `0x8917`, `0x8919`, `0x891B`,
`0x891D`, `0x8921`, `0x8927`, `0x8933`, `0x8942`, `0x8970`); `SIOCGIFCONF` (`0x8912`); `SIOCATMARK` (`0x8905`); `SIOCOUTQNSD`
(`0x894B`).
**No request makes an enter**: an enter comes through the calling thread's page only
([switcher.md](switcher.md)), and the request number that made one in earlier revisions (`0xC0B8AE07`) is refused.

   **The `mmap` flag rule.** The refused flags reach parts of the guest kernel's memory code that no mapping of the sentry's own uses:
hugetlbfs, a mapping that grows down, locked pages, the low 2 GiB and the synchronous mapping of a DAX file. The sentry's
allocator, its C library and its own code map private and shared memory, at a place or at none, with `MAP_NORESERVE`, `MAP_STACK`,
`MAP_FIXED`, `MAP_FIXED_NOREPLACE` or `MAP_POPULATE` at most. An application's mapping is a request of the switcher, which takes
none of these flags.

5. 

   **The allow table**: 92 numbers, hottest first. Each entry is `name number`.

| Table index | Calls |
|---|---|
| 0-9 | `read` 0, `write` 1, `ppoll` 271, `fstat` 5, `openat2` 437, `close` 3, `munmap` 11, `mremap` 25, `brk` 12, `sched_yield` 24 |
| 10-19 | `rt_sigaction` 13, `rt_sigprocmask` 14, `signalfd4` 289, `rt_sigreturn` 15, `sigaltstack` 131, `restart_syscall` 219, `set_robust_list` 273, `set_tid_address` 218, `gettid` 186, `exit` 60 |
| 20-29 | `exit_group` 231, `clock_gettime` 228, `clock_getres` 229, `adjtimex` 159, `getrusage` 98, `getrandom` 318, `sysinfo` 99, `sched_getaffinity` 204, `sched_setaffinity` 203, `timer_create` 222 |
| 30-39 | `timer_settime` 223, `timer_gettime` 224, `timer_delete` 226, `pread64` 17, `pwrite64` 18, `lseek` 8, `fsync` 74, `syncfs` 306, `fdatasync` 75, `sync_file_range` 277 |
| 40-49 | `ftruncate` 77, `truncate` 76, `fadvise64` 221, `flock` 73, `copy_file_range` 326, `sendfile` 40, `splice` 275, `tee` 276, `getdents64` 217, `newfstatat` 262 |
| 50-59 | `fstatfs` 138, `readlinkat` 267, `mkdirat` 258, `unlinkat` 263, `symlinkat` 266, `linkat` 265, `fchownat` 260, `fchmodat2` 452, `fchown` 93, `fchmod` 91 |
| 60-69 | `utimensat` 280, `fsetxattr` 190, `fgetxattr` 193, `flistxattr` 196, `fremovexattr` 199, `setxattr` 188, `getxattr` 191, `listxattr` 194, `removexattr` 197, `timerfd_create` 283 |
| 70-79 | `timerfd_settime` 286, `timerfd_gettime` 287, `epoll_create1` 291, `epoll_ctl` 233, `epoll_pwait` 281, `inotify_init1` 294, `inotify_add_watch` 254, `inotify_rm_watch` 255, `bind` 49, `listen` 50 |
| 80-91 | `accept4` 288, `connect` 42, `recvmsg` 47, `shutdown` 48, `getsockname` 51, `getpeername` 52, `name_to_handle_at` 303, `faccessat2` 439, `capset` 126, `setgroups` 116, `setfsuid` 122, `setfsgid` 123 |

   Reasons for entries that are not obvious: `restart_syscall` (the kernel restarts an interrupted wait with a relative timeout by
issuing it from the same text; a stop and a continue, a cgroup freeze or a tracer interrupts one); `adjtimex` (a read of the
clock's state: the kernel refuses a change without `CAP_SYS_TIME`); `sendfile` (a tenant's `sendfile` of a real file into a real
output is the guest kernel's own call); `name_to_handle_at` (names an object and opens nothing; **no call opens a file by its
handle**, which would reach any object of a filesystem past the view); `capset`, `setgroups`, `setfsuid`, `setfsgid` and
`faccessat2` (the file identity of a thread and the kernel's check with it).

6. 

   **Rare checks**, in this order:

| Call (number) | Argument | Allowed when |
|---|---|---|
| `clone` (56) | 0, whole word | The flags are exactly `0x7D0F00`: musl's thread creation (`CLONE_VM`, `FS`, `FILES`, `SIGHAND`, `THREAD`, `SYSVSEM`, `SETTLS`, `PARENT_SETTID`, `CHILD_CLEARTID` and `CLONE_DETACHED` `0x400000`). The sentry is a static musl binary; this rule, the vDSO tail and the absence of `rseq` depend on it |
| `socketpair` (53) | 0 | `AF_UNIX` (1). The kernel makes both sockets of a family before it finds that the family makes no pair, so another family would run that family's code |
| `madvise` (28) | 2 | `MADV_DONTNEED` (4) or `MADV_FREE` (8): the allocator's decay |
| `socket` (41) | 0, 1, 2 | One of 9 kinds, with only `SOCK_NONBLOCK` and `SOCK_CLOEXEC` as flags, in this order: Unix stream, datagram, seqpacket (any protocol); IPv4 stream (protocol 0 or 6); IPv4 datagram (0, 17 or 1); IPv6 stream (0 or 6); IPv6 datagram (0, 17 or 58); netlink raw (0); netlink datagram (0) |
| `mknodat` (259) | 2, masked with `S_IFMT` | 0, a regular file, a FIFO or a socket node |
| `fallocate` (285) | 1 | Modes within keep-size `0x1`, punch-hole `0x2` and zero-range `0x10` |
| `renameat2` (316) | 4 | Flags within `RENAME_NOREPLACE` and `RENAME_EXCHANGE` (no whiteout) |
| `setpriority` (141) | 0 | `PRIO_PROCESS` (0): one thread at a time, never a group or a user |
| `membarrier` (324) | 0 | `MEMBARRIER_CMD_GLOBAL` (1), which needs no registration |
| `prctl` (157) | 0 | `PR_SET_TIMERSLACK` (29) |
| `sched_rr_get_interval` (148) | 0 | Of itself (0) |
| `dup3` (292) | 2 | Exactly `O_CLOEXEC`: the step that holds a closed number ([platform.md](platform.md#held-descriptor-numbers)) |
| `pipe2` (293) | 1 | Flags within `O_CLOEXEC`, `O_NONBLOCK` and `O_DIRECT` (a pipe of packets); no notification pipe |
| `eventfd2` (290) | 1 | Flags within `O_CLOEXEC`, `O_NONBLOCK` and `EFD_SEMAPHORE` |
| `memfd_create` (319) | 1 | Flags within `MFD_CLOEXEC` and `MFD_ALLOW_SEALING`; no huge pages |
| `setsockopt` (54) | 1 and 2 | A level and a name of [the socket option table](#the-socket-option-table), or the sentry's own two sets |
| `getsockopt` (55) | 1 and 2 | A level and a name of the table, or the sentry's own read |

7. 

   Anything else: refuse, which kills the process. The build that reports refused calls traps instead and ends with status 77.

8. 

   **The tail**, for a call from outside the text: when the vDSO range is known and lies inside one 4 GiB window, `clock_gettime`
from inside it answers `ENOSYS`, so the C library falls back to the system call from the text; anything else kills the process.

Jumps are 8 bits wide: a jump longer than 255 instructions stops the start, so the layout is checked when it is built. The two page
calls are not system calls the filter sees; the switcher checks the text for them. `OPEN_STATX`, `PATH_ACCESS`, `PATH_READLINK` and
`PATH_LISTXATTR` are not in the `ioctl` list, so they work only through the page. A thread with no page or no bound space uses
`openat2` and `fstat`, or an open of the path, which the filter allows ([platform.md](platform.md#the-linux-address-space)): no `ioctl`
form of the four is missing. `REVISION` and `PLACEHOLDER` run before the install.

**The `getpid` rule.** `getpid` is not allowed. The sentry reads its process ID twice before the install, once for its fault handler
(which must not make the call) and once for its host, and never again.

The filter refuses, among others: `execve`, `execveat`, `ptrace`, `bpf`, `io_uring_setup`, `userfaultfd`, `perf_event_open`, `keyctl`,
`mount`, `umount2`, `pivot_root`, `chroot`, `setns`, `unshare`, `open`, `openat`, `open_by_handle_at`, `process_vm_*`, modules,
`kexec_*`, `seccomp`, `nanosleep` and `clock_nanosleep` (waits use `poll`), every `set*uid` and `set*gid`, `clone3` (its flags are in
memory, which a filter cannot read), `dup`, `dup2`, `getpid`, self-signals (so a panic ends with `_exit(134)`, not `abort`), PI and
requeue futex operations, `F_SETLKW` (the sentry turns a blocking lock into `F_SETLK`), `F_SETOWN`, OFD locks, leases, executable
memory, device nodes, whiteouts and zero-copy sends.

### The socket option table

`setsockopt` and `getsockopt` pass only the options that the sentry's socket calls pass to the guest kernel
([network-and-ipc.md](network-and-ipc.md#socket-options) owns the table, with the size of each value). **One list makes both the
calls' check and the filter**, so the filter cannot lag the calls. An option off the list reaches no code of the guest kernel,
whatever the sentry's own check of the call does: the filter's verdict is the refuse verdict, which kills the sentry (no errno). The
sentry's own check answers a tenant before the call, so no tenant call meets that verdict. The filter compares the level (argument 1,
the levels in rising order) and then the name (argument 2) only: 115 options.

| Level (number) | Names (numbers) |
|---|---|
| `IPPROTO_IP` (0), 28 | 1, 2, 8, 10, 11, 12, 13, 14, 15, 19, 20, 24, 32 to 40, 42 to 47, 49: `IP_TOS`, `IP_TTL`, `IP_PKTINFO`, `IP_MTU_DISCOVER`, `IP_RECVERR`, `IP_RECVTTL`, `IP_RECVTOS`, `IP_MTU`, `IP_FREEBIND`, `IP_TRANSPARENT`, `IP_RECVORIGDSTADDR`, `IP_BIND_ADDRESS_NO_PORT`, `IP_MULTICAST_IF`, `IP_MULTICAST_TTL`, `IP_MULTICAST_LOOP`, `IP_ADD_MEMBERSHIP`, `IP_DROP_MEMBERSHIP`, `IP_UNBLOCK_SOURCE`, `IP_BLOCK_SOURCE`, `IP_ADD_SOURCE_MEMBERSHIP`, `IP_DROP_SOURCE_MEMBERSHIP`, the six `MCAST_*` group requests, `IP_MULTICAST_ALL` |
| `SOL_SOCKET` (1), 35 | 1 to 13, 15, 16, 18 to 21, 25, 27, 29, 30, 35, 36, 38, 39, 40, 44, 48, 55, 62, 63, 64, 68: `SO_DEBUG`, `SO_REUSEADDR`, `SO_TYPE`, `SO_ERROR`, `SO_DONTROUTE`, `SO_BROADCAST`, `SO_SNDBUF`, `SO_RCVBUF`, `SO_KEEPALIVE`, `SO_OOBINLINE`, `SO_NO_CHECK`, `SO_PRIORITY`, `SO_LINGER`, `SO_REUSEPORT`, `SO_PASSCRED`, `SO_RCVLOWAT`, `SO_SNDLOWAT`, `SO_RCVTIMEO`, `SO_SNDTIMEO`, `SO_BINDTODEVICE`, `SO_DETACH_FILTER`, `SO_TIMESTAMP`, `SO_ACCEPTCONN`, `SO_TIMESTAMPNS`, `SO_MARK`, `SO_PROTOCOL`, `SO_DOMAIN`, `SO_RXQ_OVFL`, `SO_LOCK_FILTER`, `SO_BPF_EXTENSIONS`, `SO_MEMINFO`, `SO_BINDTOIFINDEX`, `SO_TIMESTAMP_NEW`, `SO_TIMESTAMPNS_NEW`, `SO_DETACH_REUSEPORT_BPF` |
| `IPPROTO_TCP` (6), 16 | 1 to 13, 18, 25, 36: `TCP_NODELAY`, `TCP_MAXSEG`, `TCP_CORK`, `TCP_KEEPIDLE`, `TCP_KEEPINTVL`, `TCP_KEEPCNT`, `TCP_SYNCNT`, `TCP_LINGER2`, `TCP_DEFER_ACCEPT`, `TCP_WINDOW_CLAMP`, `TCP_INFO`, `TCP_QUICKACK`, `TCP_CONGESTION`, `TCP_USER_TIMEOUT`, `TCP_NOTSENT_LOWAT`, `TCP_INQ`; Fast Open (23 and 30) is not among them |
| `IPPROTO_UDP` (17), 2 | 103 `UDP_SEGMENT`, 104 `UDP_GRO`: the offloads only; the others open the guest kernel's tunnels (`UDP_ENCAP`) or corking |
| `IPPROTO_IPV6` (41), 25 | 11, 16 to 21, 23, 25, 26, 29, 42 to 47, 49, 50, 51, 66, 67, 74, 75, 78: `IPV6_FLOWINFO`, `IPV6_UNICAST_HOPS`, `IPV6_MULTICAST_IF`, `IPV6_MULTICAST_HOPS`, `IPV6_MULTICAST_LOOP`, `IPV6_JOIN_GROUP`, `IPV6_LEAVE_GROUP`, `IPV6_MTU_DISCOVER`, `IPV6_RECVERR`, `IPV6_V6ONLY`, `IPV6_MULTICAST_ALL`, the six `MCAST_*` group requests, `IPV6_RECVPKTINFO`, `IPV6_PKTINFO`, `IPV6_RECVHOPLIMIT`, `IPV6_RECVTCLASS`, `IPV6_TCLASS`, `IPV6_RECVORIGDSTADDR`, `IPV6_TRANSPARENT`, `IPV6_FREEBIND` |
| `SOL_NETLINK` (270), 9 | 1 to 5, 9 to 12: `NETLINK_ADD_MEMBERSHIP`, `NETLINK_DROP_MEMBERSHIP`, `NETLINK_PKTINFO`, `NETLINK_BROADCAST_ERROR`, `NETLINK_NO_ENOBUFS`, `NETLINK_LIST_MEMBERSHIPS`, `NETLINK_CAP_ACK`, `NETLINK_EXT_ACK`, `NETLINK_GET_STRICT_CHK` |

The six `MCAST_*` group requests are 42 `MCAST_JOIN_GROUP`, 43 `MCAST_BLOCK_SOURCE`, 44 `MCAST_UNBLOCK_SOURCE`, 45
`MCAST_LEAVE_GROUP`, 46 `MCAST_JOIN_SOURCE_GROUP` and 47 `MCAST_LEAVE_SOURCE_GROUP`.

| The sentry's own | Call | Option |
|---|---|---|
| The peer's identity of a control connection | `getsockopt` only | `SOL_SOCKET` 17, `SO_PEERCRED` |

So `setsockopt` passes 115 pairs and `getsockopt` 116. `SO_ATTACH_FILTER`, `SO_ATTACH_REUSEPORT_CBPF` and `SO_PEERCRED` as a set are
off the list.

### The waiter's filter

The waiter and the broker use a plain form with no source check, so it holds from any address:

1. The architecture must be x86_64, else kill. The x32 bit set: kill.

2. The argument checks, each a one-of block.

3. A table of the allowed numbers; refuse; allow.

The waiter's filter has no argument check and six numbers: `wait4` (61), `write` (1), `clock_gettime` (228, for a record's time where
the vDSO makes the call), `rt_sigreturn` (15, for a fault handler it inherited), `exit_group` (231) and `exit` (60). An open, a signal,
a trace, a change of capabilities, a socket, a mapping, a read and an exec are refused, which kills the waiter (`SIGSYS`).

## Control channel

The control channel is a Unix stream socket between a launcher and the sentry. Its schema lives in the sentry's control crate: the
channel is the guest's own.

| Item | Rule |
|---|---|
| Transport | The launcher binds the socket in its private tmpfs, where only root reaches it, and passes it listening. At each accept the sentry reads `SO_PEERCRED` and allows **the launcher's UID** only (below). A connection that a tenant makes through the sentry carries the sentry's own user and is refused. The control descriptor never enters a tenant's descriptor table |
| Frame | `u32` length of the rest (at most 8,388,608), `u32` request ID, `u8` kind, payload. The server reads the length field first: above the bound it logs `control frame refused` and ends the connection. A length below 5 leaves no kind: the frame is truncated, and the server logs `control request refused` and ends the connection, as for any frame it cannot decode. A decoder ignores payload bytes after the fields it reads. The agent's own reader ends the sentry at a length below 4 ([integration.md](integration.md#start)) |
| Descriptors | Ride beside the frame's **first byte** with `SCM_RIGHTS` (the client sends the frame with `sendmsg` and the descriptors, then writes the rest of a short send) |
| IDs | A reply carries its request's ID; an event carries 0. Replies and events are told apart by kind |
| Version | 8. The first request must be `Hello` with version 8: before it, any other frame or another version drops the connection with no reply; a second `Hello` answers `Failed{EINVAL}` |

**The launcher's UID**, read once after the change of identity, in the sentry's root:

| The sentry | The UID a launcher's connection carries |
|---|---|
| No user namespace | 0 |
| A user namespace whose map holds the outside ID 0 | The inside ID of that line of `/proc/self/uid_map` (first ID inside, first ID outside, count above 0). **It must differ from the sentry's own ID** (65533, or the one user's), or a tenant would pass for the launcher: the start stops |
| A user namespace whose map holds no outside 0 | The guest's overflow ID, from `/proc/sys/kernel/overflowuid`. That ID is every user the namespace does not map; the socket's place, which only root reaches, is what keeps the others out |

**Primitives**: integers little-endian; `i16` and `i32` two's complement; a boolean is a byte, any nonzero value true; bytes are a `u32`
length and the bytes; a string is bytes decoded as UTF-8 with each invalid byte replaced; a byte list is a `u32` count (refused when above
the bytes left) and that many byte strings; an option is a byte tag (nonzero present) and the value.

| Kind | Request | Payload |
|---|---|---|
| 1 | `Hello` | `u32` version |
| 2 | `Spawn` | Below |
| 3 | `Signal` | `i32` pid, `u32` signal, bool group |
| 4 | `Resize` | `i32` pid, `u16` rows, `u16` columns |
| 5 | `List` | None |
| 6 | `Metrics` | None |
| 7 | `KillSession` | `i32` session |
| 8 | `AddBind` | string path, string below |
| 9 | `RemoveBind` | string path |
| 10 | `Release` | `i32` pid |
| 11 | `Holders` | string path, `u32` limit |
| 12 | `MetricsSet` | `u8`: bit 0 calls, bit 1 latency; answered by `Done` |
| 13 | `Health` | None |
| 14 | `Threads` | None |
| 15 | `MemoryGuard` | bool `early_kill`; answered by `Done` |

`Spawn`, in order: argv (byte list), envp (byte list), cwd (string), uid (`u32`), gid (`u32`), groups (`u32` count, then `u32` each),
targets (`u32` count, then `i32` each: the number each attached descriptor becomes), terminal (option of `u16` rows, `u16` columns),
`new_session`, `held`, `init`, `tied` (booleans), capabilities (option of five `u64`: bounding, effective, permitted, inheritable,
ambient), `no_new_privs` (bool), umask (option `u32`; absent is `022`; masked with `0o777`), rlimits (`u32` count, refused when above
the bytes left, then `u32` resource, `u64` soft, `u64` hard each), `oom_score_adj` (option `i16`, clamped to -1,000..1,000), seccomp (a presence byte; when nonzero, as every option's, the program as bytes (`u32` length, then 8-byte `sock_filter`
entries; a length of 0 or not a multiple of 8 answers `EINVAL`) and then a `u8` "log", inside the option), read-only paths (byte list), masked paths (byte list), `new_pid_ns` (bool), `pid_ns_of` (option `i32`).

| Kind | Reply or event | Payload |
|---|---|---|
| 101 | `Hello` | `u32` version |
| 102 | `Spawned` | `i32` pid |
| 103 | `Done` | None |
| 104 | `Failed` | `i32` errno |
| 105 | `List` | `u32` count; each: `i32` pid, `i32` parent pid, string `comm`, `u64` resident pages, `i16` `oom_score_adj` |
| 106 | `Metrics` | `u32` count; each: string name, `u8` kind (0 counter, 1 gauge), `u32` label count and that many (string key, string value), `u64` value |
| 107 | `Health` | `u64` bound in ms, bool table busy, `u64` asynchronous stuck ms, `u32` count; each: `u8` has-thread, the thread info if set, string request kind (empty for none: one of `hello`, `spawn`, `signal`, `resize`, `kill-session`, `remove-bind`, `add-bind`, `list`, `holders`, `metrics`, `metrics-set`, `health`, `threads`, `release`, `memory-guard`), `u64` stuck ms |
| 108 | `Threads` | bool table busy, `u32` count, that many thread infos |
| 201 | `Started` (event) | `i32` pid |
| 202 | `Exited` (event) | `i32` pid, `u8` tag (0 exited, else signaled), `i32` code or signal, bool core |
| 203 | `EndedForMemory` (event) | `i32` pid, `u8` cause (0 wall: memory the kernel cannot reclaim reached the soft limit; 1 churn: file pages kept faulting back in there; another value is refused), string `comm`, `u64` resident pages when the sentry chose it |

A **thread info** is `i32` pid, `i32` tid, `i32` host thread, string `comm`, a flag byte (bit 0 in its application, bit 1 waiting, bit 2
a call is present), `u64` call (0 when absent), `u32` enter count. Decoders preallocate at most 1,024 entries of a list, 16 labels and
4,096 threads. A reply decoder answers "an event" for kinds 201 to 203 and refuses any other unknown kind.

Worked frames: `Hello{8}` with ID 1 is `09 00 00 00 01 00 00 00 01 08 00 00 00`; its reply is the same with kind `65`; `Done` with ID 4 is
`05 00 00 00 04 00 00 00 67`; `Exited{2, exited 0}` is `0f 00 00 00 00 00 00 00 ca 02 00 00 00 00 00 00 00 00 00`; `MemoryGuard{false}`
with ID 2 is `06 00 00 00 02 00 00 00 0f 00`.

### The server

1. Accept with close-on-exec. `EBADF`, `EINVAL` or `ENOTSOCK` ends the server (and a control-mode sentry ends with status 1); another
error is logged once a run of failures and retried after 100 ms (a design value, not measured).

2. Refuse a peer whose UID is not the launcher's (logged). Start a connection thread (256 KiB stack); it starts a writer thread
(128 KiB) that drains the connection's reply queue with `MSG_NOSIGNAL`.

3. Read in 64 KiB pieces with a 256-byte control buffer and `MSG_CMSG_CLOEXEC`, adding bytes to a buffer and received descriptors to the
connection's list. A refused frame or request is logged and ends the connection.

4. Answer the first `Hello`, **then** join the event broadcast, so no event comes before the `Hello` reply.

5. Serve each later request **in order, one at a time**: the watchdog knows it while it runs ([The watchdog](#the-watchdog)). A reply
above the frame bound is replaced by `Failed{EMSGSIZE}`.

6. At the connection's end: close the descriptors left, leave the broadcast, close the queue, shut the socket down, join the writer, close
the socket; then, for each **tied** process, drop its held gate and send `SIGKILL`. A held process that is not tied stays held until any
connection sends `Release`. The writer ends before the descriptor's number is free again, so no later event goes to another file.

When the server starts it also starts the end-wait thread and **the memory watch**
([memory-and-processes.md](memory-and-processes.md#the-memory-watch)), whose events go to every connection that said hello. A sentry
that serves no control channel (`--exec` alone) has no memory watch.

**A terminal `Spawn`** takes exactly two descriptors, in the order input then output (the agent sends the read end of its input pipe and
the write end of its output pipe); its targets are not read; the terminal's slave becomes descriptors 0, 1 and 2, read-write.

**Descriptors.** A `Spawn` takes **exactly** as many received descriptors as it declares (its target count, or 2 for a terminal) from the
front of the connection's list, in arrival order; a list shorter than that answers `EINVAL` and closes them. `AddBind` and `RemoveBind`
take none. Each taken descriptor becomes its target number and is recorded with **the status its sender opened it with**: the sender's
`F_GETFL` masked to the access mode, `O_APPEND`, `O_DIRECT` and `O_NOATIME`, so a pipe's read end is read-only and its write end
write-only, as the tenant's `fcntl(F_GETFL)` and a `sendfile` to standard output expect. A pipe becomes a pipe file and a socket a socket
file, both non-blocking; anything else a regular file. A message carries at most 60 descriptors. The exact count keeps two `Spawn`s that
several agent threads send at once from taking each other's descriptors.

| Request | Answer |
|---|---|
| `Spawn` | `Spawned{pid}` after the program loaded ([architecture.md](architecture.md#a-spawn)). The checks, in order, each closing the taken descriptors: `init` without `held`, or a second `init`: `EINVAL`. A filter program empty or not a multiple of 8 bytes: `EINVAL`. Fewer descriptors taken than the declared count (two for a terminal; the take takes at most the declared count, so it is never more): `EINVAL`. In a sentry of one user, a UID, GID or set of groups (compared sorted, without repeats) other than that user's: `EPERM`; else capability sets with an effective bit outside the permitted set, or an ambient bit outside permitted and inheritable: `EINVAL`. A limit of a resource above 15, or a soft limit above its hard one: `EINVAL`. A filter program that the sentry's check refuses: its errno. A `pid_ns_of` that names no process: `ESRCH`. No free process ID: `EAGAIN`. A load or exec error: its errno. A process of a sentry of one user holds no capability in any set, an empty bounding set and `no_new_privs`, whatever sets the request names. `Started` comes when the program is about to run (after `Release` for a held one); a dropped gate ends the process as killed by `SIGKILL`; a failed FPU reset ends it with 127 |
| `Release{pid}` | `Done`, or `ESRCH` when the pid has no held gate |
| `Signal` | A signal above 64: `EINVAL`. Signal 0 tests presence (of the process, or of any process of group `pid`). A group signal reaches every process of group `pid`; none answers `ESRCH`. The signal carries `SI_USER` with sender pid 0 and uid 0 |
| `Resize` | No process: `ESRCH`; no controlling terminal: `EINVAL`. A changed size sends `SIGWINCH` to the foreground group |
| `KillSession` | `SIGKILL` to every process of the session; always `Done` |
| `AddBind{path, below}` | No bind point: `EOPNOTSUPP`. `below` must be a plain name: 1 to 64 bytes of `[A-Za-z0-9._-]`, not `.` or `..` (`EINVAL`). The sentry opens it below its own copy of the bind point (`O_PATH |
| `RemoveBind{path}` | The view removes it; always `Done`. The launcher asks before it unmounts what it bound, because the view's descriptor would hold the mount busy |
| `List` | Every process by pid: parent, `comm`, resident pages (0 on error), `oom_score_adj` |
| `Holders{path, limit}` | The `List` entries of processes that hold `path` or a file below it, at most `limit` |
| `Metrics`, `MetricsSet` | [Metrics](#metrics) |
| `Health` | The watchdog's check now ([The watchdog](#the-watchdog)) |
| `Threads` | Every tenant thread's IDs, host thread and state, or "table busy" with none when the table stays locked for 1 s |
| `MemoryGuard{early_kill}` | `Done`. False turns the ends of the memory watch off; true turns them on. A sentry that heard none ends processes |

**Events** go to every connection that said hello. `EndedForMemory` comes **before** the `SIGKILL` of its process, so it comes before
that process's `Exited`, and a launcher marks the end as an OOM kill. When the init process exits, the end-wait thread (64 KiB) logs
"end" and the sentry exits with the code, or 128 plus the signal. A process belongs to the sentry, not to a connection: a client that
reconnects lists its processes again.

**The end-wait thread** waits for that end and for nothing else: a thread of its own beside the control server, or the first thread of
a sentry that runs one program. It serves no request and runs no tenant, so it also waits on the sweep's timer and runs each sweep of
old address spaces ([platform.md](platform.md#an-execs-old-address-space)): a teardown there delays nobody. It sleeps in one `poll` of an event
descriptor (the wake) and the timer; a refused `poll` is retried after 1 ms (a design value, not measured).

**Threads**: no sentry thread is named (`PR_SET_NAME` is refused). The accept loop (the main thread, or a 256 KiB side thread with
`--exec`); the end-wait thread (64 KiB) of a control server, which holds the sweep's timer unless it is the side server's (with
`--exec` the first thread waits for the program's end and holds the timer); the memory watch (128 KiB, with a control server and a cgroup with a memory controller); a console follower
(64 KiB, with a console and the main control server, not the side server of `--exec`: reads `SIGWINCH` and sizes every terminal on the
console);
a reader (256 KiB) and a writer (128 KiB) for each connection; a terminal pump (128 KiB) for each spawn with a terminal; the watchdog
(128 KiB, with `--watchdog` only). Connections and their reply queues have no bound: every peer is the launcher.

**The terminal pump** makes a devpts terminal of the asked size; it moves the input pipe into the terminal, holding the bytes the
terminal has not taken and reading no more until there is room; signals the line discipline makes go to the foreground group; it moves
the master's output to the output pipe, waiting for `POLLOUT`. It ends when the master reads empty or a write fails, and closes both
pipes. A terminal whose input pipe is the console follows the console's size.

**Clients** connect, set read and write timeouts, and send `Hello`, with IDs from 1. A client skips events and other IDs while it waits
for its reply, and reads past an oversized frame until its timeout.

## Metrics

`Metrics` answers a list of samples; the OCI runtime's `metrics` command renders it as Prometheus text with a `container` label
([oci.md](oci.md)). Every family name starts with `agentrun_sentry_`, every counter that is not a histogram ends in `_total`, and every
help text ends with a period. The 17 families are declared once, in this order, and the server answers these names alone. The table
gives each name without the common prefix: the full name of `exits_total` is `agentrun_sentry_exits_total`, and it is the full name
that the wire, the Prometheus text and every probe carry (`# HELP agentrun_sentry_exits_total Exits of tenant threads to the sentry, ...`, `agentrun_sentry_descriptors{container="c1"} 11`).

| Family | Type and labels | Source |
|---|---|---|
| `exits_total` | Counter, `reason` = `syscall`, `fault`, `exception`, `signal`, `kick` | [architecture.md](architecture.md#accounting) |
| `refused_calls_total` | Counter, `nr` (numbers from 1,024 up as `1024`) | Calls not dispatched |
| `refused_requests_total` | Counter, `what` (the ten kinds) | The sentry's own refusals; only nonzero kinds |
| `processes`, `threads` | Gauge | The table now |
| `processes_started_total`, `threads_started_total` | Counter | Spawns, forks and clones |
| `stuck_found_total` | Counter | Watchdog findings |
| `log_suppressed_total` | Counter, `kind` = `refused`, `control`, `watchdog` | Records the rate limit held back since the last record of the kind that passed ([The log](#the-log)) |
| `log_lost_total` | Counter | Lines whose write failed |
| `resident_bytes`, `host_threads`, `descriptors` | Gauge | `VmRSS` and `Threads` of the sentry's own status, and its open descriptors (sent only when read) |
| `call_metrics_on`, `dispatch_metrics_on` | Gauge 0 or 1 | The two switches |
| `calls_total` | Counter, `nr` (numbers from 511 up as `511`) | Counted calls; counts stay after the switch is turned off |
| `dispatch_cycles` | Histogram | TSC cycles of each counted serve: 18 buckets of upper bounds 255, 511, ..., 16,777,215 and `+Inf`, `_sum` and `_count` |

**On the wire** a `Metrics` reply carries only counters and gauges: the histogram is 18 counter records `agentrun_sentry_dispatch_cycles_bucket`
with label `le` = `255`, `511`, ..., `16777215`, `+Inf` (cumulative). Bucket `i` holds the dispatches of fewer than `2^(8+i)` cycles, so
its bound is `2^(8+i) - 1`: a bound is inclusive, as Prometheus's `le` reads it. Then come
`agentrun_sentry_dispatch_cycles_sum` and `agentrun_sentry_dispatch_cycles_count` with no labels; the histogram is always sent, zeros
while timing is off. The eleven `what` values of `refused_requests_total`: `socket-filter`, `reuseport-filter`, `huge-shm`, `huge-map`,
`memfd-flag`, `received-socket`, `route-read`, `route-change`, `route-group`,
`fast-open`, `closed-feature`.

The sentry reads its own usage through calls its filter allows: `openat2` of `/proc/self/status` and of `/proc/self/fd`, and
`getdents64` on that descriptor (a directory library that opens the directory again with `openat` would end the sentry).

**Help texts**, as the Prometheus rendering prints them:

| Family | Help |
|---|---|
| `exits_total` | Exits of tenant threads to the sentry, by reason: syscall, fault, exception, signal, kick. |
| `refused_calls_total` | Calls that the sentry refused because it serves no such number, by number. |
| `refused_requests_total` | Requests that the sentry refused, or answered with no effect, by a rule of its own, where the guest kernel would serve the caller, by kind. |
| `processes`, `threads` | Tenant processes that the sentry holds. / Tenant threads that the sentry holds. |
| `processes_started_total`, `threads_started_total` | Tenant processes that the sentry started. / Tenant threads that the sentry started. |
| `stuck_found_total` | Stops that the watchdog found: a thread, a control request or the dispatch of async events. |
| `log_suppressed_total` | Records of the log that its rate held back, by kind: refused, control, watchdog. |
| `log_lost_total` | Lines of the log that a full pipe dropped. |
| `resident_bytes`, `host_threads`, `descriptors` | The sentry's own resident memory, in bytes. / The sentry's own threads. / The sentry's own descriptors. |
| `call_metrics_on`, `dispatch_metrics_on` | 1 while the sentry counts each call by number. / 1 while the sentry times the dispatch of each call. |
| `calls_total` | Calls of tenant threads, by number, while the call metrics are on. |
| `dispatch_cycles` | The time stamp counter's cycles of each call's dispatch, while the dispatch metrics are on. |

## The log

A record has a time, a level (info, warn, error), an event name and typed fields. With `--log-fd` a record is one JSON line
`{"time":"YYYY-MM-DDTHH:MM:SS.uuuuuuZ","level":...,"event":...,...}`, built in a 1,024-byte buffer on the stack: strings are escaped, a
string stops at the bound, and the first field that does not fit ends the field list. Without `--log-fd` only error records are written,
as `agentrun-sentry: <event>: k=v ...` text cut to 1,024 bytes (a field named `message` shows its value with no name). The sink takes
no lock and allocates nothing, so a signal handler writes
through it. The log's descriptor survives the start's close of unnamed descriptors, and the waiter keeps it.

| Event | Level | Fields | Limit kind |
|---|---|---|---|
| `start` | info | `version`, `revision`, `build_id`, `base`, `mode` (`control` or `exec`), `descriptor_room` | None |
| `start failed` | error | `message` | None |
| `sentry started` | info | `pid` | None |
| `sentry ended` | error with `signal`, info with `code` | `pid` and `signal`, or `pid` and `code` | None |
| `waiter cannot close its descriptors` | error | `errno` | None |
| `waiter cannot confine itself` | error | `error` | None |
| `end` | info | `code` | None |
| `refused request` | warn | `what`, `nr`, `pid`, `errno` | Refused |
| `request with no effect` | warn | `what`, `nr`, `pid` | Refused |
| `refused call` | warn | `nr`, `pid` | Refused |
| `kick still waits` | warn | `tid`, `tries` | Watchdog |
| `thread table held` | error | `waited_ms` | Watchdog |
| `control request stuck` | error | `request`, `id`, `stuck_ms` | Watchdog |
| `async dispatch stuck` | error | `stuck_ms` | Watchdog |
| `thread stuck` | error | `pid`, `tid`, `host_tid`, `comm`, `call`, `args`, `stuck_ms`, `host_state`, `host_call`, `host_arg0` (forms below) | Watchdog |
| `watchdog abort` | error | None | None |
| `control accept failed` | warn | `errno` | Control |
| `control hello refused` | warn | `version` (-1 for a first frame that is no `Hello`), `expected` | Control |
| `control peer refused`, `control thread failed`, `control frame refused`, `control request refused` | warn | None | Control |
| `control channel ended` | error | `error` (the side server of a start with `--exec`) | None |
| `memory watch off` | info when the file is absent (`ENOENT`: no memory controller), else warn | `file`, `errno` | None |
| `memory end` | warn | `pid`, `comm`, `rss_pages`, `cause` (`wall` or `churn`) | None |
| `sweep of old address spaces ended` | error | `errno` (the sweep's timer could not be set; logged once) | None |
| `fault` | error | `signal`, `addr`, `ip`, `offset`, `tid` | None |
| `fault frames` | error | `frames`, `tid` | None |
| `panic` | error | `message`, `file`, `line`, `tid`, `frames` | None |

**Field forms.** A number field is a JSON number; every other field is a JSON string. Fields follow the order of the table, with no
space after a colon or a comma.

| Field | Form |
|---|---|
| `build_id` (`start`) | The GNU build-ID note of the binary, 20 bytes (a SHA-1), as 40 lower-case hexadecimal digits. The build links with a SHA-1 build ID; the tools drive's build refuses a sentry with another one |
| `call` (`thread stuck`) | The tenant call's number, or -1 for none |
| `args` (`thread stuck`) | The call's first three arguments from the thread's page, each `0x` and lower-case hexadecimal with no padding, joined by `,` with no space (`"0x9,0x0,0x7f12a000"`); empty where the page does not read |
| `host_state` (`thread stuck`) | The one-letter state of the sentry thread in the guest kernel's `stat` (`R`, `S`, `D`, ...); empty where it does not read |
| `host_call`, `host_arg0` (`thread stuck`) | The guest kernel's call of the sentry thread, from its `syscall` file, or -1; its first argument as `0x` hexadecimal, or empty |
| `frames` (`fault frames`, `panic`) | Return addresses as offsets of the image, each `0x` and lower-case hexadecimal, joined by `,` with no space (`"0x3f2a1,0x41b07"`), within 512 bytes |
| `addr`, `ip`, `offset` (`fault`) | Numbers |

Each limit kind (refused, control, watchdog) has a bucket of 20, refilled one a second (whole seconds since the last refill); a bucket
takes a lock of its own. A held-back record adds one to its kind's count of held records. The next record of its kind that passes takes
the count (the count goes back to 0) and carries it as a `suppressed` field after its first 7 fields of the caller (time, level and event
come before them and do not count; fields past the seventh are dropped, so a "thread stuck" record with a count keeps `pid` to `stuck_ms`
and drops the host fields). `log_suppressed_total` reports that count, so it holds the records held back since the last record of the
kind that passed, not since the start (a known defect of the source's counter). A record with no limit kind is written at once, with
no lock. A write that fails or writes 0 bytes, other than `EINTR`, drops the rest of the line and counts in `log_lost_total`; a short
write goes on with the rest.

**Last words**: a fault handler on the thread's alternate stack logs the signal, the address, the instruction pointer and its offset in the
image, and the thread ("fault"); then, in a second record ("fault frames"), up to 40 return addresses as image offsets joined by commas
within 512 bytes, scanned within the thread's stack from the stack pointer up, at most 64 KiB: each 8-byte word that points into the
text right after a `call` instruction. The first thread gets no second record: the C library finds its stack bounds by calls that the
filter refuses. The handler is installed with
`SA_SIGINFO | SA_RESETHAND | SA_NODEFER | SA_ONSTACK`: the default action is back when it runs, so the fault runs again and ends the
sentry. A panic or the watchdog's abort ends the sentry with `_exit(134)` (128 plus `SIGABRT`). A call the filter refuses kills the
sentry with no record of its own: the guest kernel's audit line names it.

**A panic ends the process inside its hook, before the stack unwinds.** No destructor runs over state that the panic left half changed,
and no other thread takes a lock over it. The sentry's code relies on that, so three rules hold: the hook is installed first and never
replaced; nothing in the sentry catches a panic (`catch_unwind`), around a call of a library either; and a panic's text names numbers
and kinds, never a byte of a tenant, since the record goes to the node's operator.

## The watchdog

Each thread's progress word holds "in application" and its enter count ([platform.md](platform.md#guarded-enters-and-kicks)). A check:

1. Takes the thread table with a try-lock, retrying every 5 ms (a `poll` with no descriptor) for 1 s. A table held that long is itself a
finding: "thread table held" is logged at each check that meets it (within its kind's rate), the answer says "table busy", no
thread is judged, and `stuck_found_total` does not count it.

2. For each thread: a thread in its application, or marked waiting (every wait, a park or a descriptor wait, marks it), is not
judged. Another thread whose word has not changed since the bound (default 180 s) began is **stuck**. A change resets its time
([architecture.md](architecture.md#waiting-waking-and-interruption)).

3. A control request older than the bound is stuck.

4. An asynchronous dispatch round that stays open (an odd round counter, unchanged) for the bound is stuck.

5. Each stop is logged once ("thread stuck" with the pid, tid, host thread, `comm`, the call it serves (-1 for none) and its first three
arguments from its page, the stuck time, and its guest state and host call (-1 for none) with the call's first argument from the
sentry's own `/proc`; "control request stuck" with the request's kind and ID; "async dispatch stuck") and counts in
`stuck_found_total`. Every check lists every stuck item. A thread that moves or ends leaves the check's records, so its next stop is
logged again.

**The watchdog thread exists only with `--watchdog`.** It then checks every bound/4, sleeping in `poll` (the filter refuses
`nanosleep`); the OCI runtime gives `--watchdog 180`. Without the option the sentry still holds the check's state with the default
bound of 180 s, and a `Health` request runs the check: under the agent, each diagnostics sample asks `Health`, so an idle sentry wakes
for nothing. With `--watchdog-action abort` any finding of the watchdog thread's own check (a held table among them) logs "watchdog
abort" and ends the sentry with status 134; a `Health` check never aborts. No launcher asks for it.

## Dumps

`agentrun-sentry --dump PID` reads a sentry from outside with no ptrace, only `/proc` (`maps`, `mem`, each task's `stat`, `syscall`,
`status`, `stack`), as root. `--dump-control SOCKET` also connects to the sentry's control socket with 5-second read and write timeouts,
sends `Hello` (version 8), then `Threads`, and adds each tenant thread; a refused connection leaves the dump without them (one line on
standard error). PID may be the sentry or its waiter: of the waiter's children (its `children` list, or the processes of `/proc` whose
parent it is where the kernel keeps no list), the one child whose executable is the same file (device and inode) and whose command line
holds no `--netns-broker` is taken; any other count of such children takes PID itself.

1. Read the executable, its build ID, and the mappings: the image is the mappings of the executable's path (or the path with
` (deleted)`), its base the offset-0 mapping, its code the executable ones.

2. Take symbols from `--dump-symbols FILE` (its build ID must equal the sentry's, else the dump fails) or from the executable; the
unwind tables always come from the executable.

3. For each thread, by rising ID: its line `thread <tid> <comm>`, then ` sentry-tid <id>` where the innermost ID of its `NSpid` line
differs (a confined sentry names its threads by that ID in its log, its findings and `Threads`), ` state <s>`, ` cpu <ms> ms` (user and
system ticks of `stat` times 10), and ` host-call <nr>` with ` futex <word>` for a `futex` call and ` pc <frame>`, or ` running`. With
tenants, a line `tenant pid <p> tid <t> <comm>` and where it stands (`in its application`, `waiting for the tenant`, `in the sentry`)
with its call. Up to 16 lines of its kernel stack.

4. A thread in a host call gets its user stack. The dump reads the stack page by page from the stack pointer up to the end of its mapping,
at most 256 KiB, and stops at the first page that does not read. It scans the words that point into the code right after a `call`
instruction (at most 64). It walks by `.eh_frame` from the call's instruction pointer where the tables cover it, else from the first
scanned word (at most 64 frames), and prints each frame `frame <frame>`. The C library's `syscall` has no tables and uses `rbp` for
itself. The caller's `rbp` is then the word right below the first scanned word, where a function pushes it first; it is taken only if
it names a frame higher on this stack whose return address follows a `call`. A chain of fewer than 3 frames also prints each scanned word
`scan <frame>`.

5. **Locks waited for**: a thread in a `futex` call whose chain holds a frame of the standard library's contended lock is listed under
its futex word, with the first frame past it that is not the library's lock code. The list follows the threads, the most waited lock
first: `lock <word> <static>+<offset>: <n> threads`, the static named from the symbol table where the word lies in one. No record
names a lock's holder.

A frame reads `+<offset> <function>+<within>`, or `+<offset>` with no symbols; offsets, addresses and words are `0x` and lower-case
hexadecimal. The header is `sentry <pid> binary <exe> build-id <hex> base <addr>`, with ` (no symbols)` where the binary has no symbol
table. The dump's lines, exactly (a line of a thread starts with two spaces; a blank line comes before each `thread` line):

| Line | Form |
|---|---|
| A thread | `thread <tid> <comm>[ sentry-tid <id>] state <s>[ cpu <ms> ms]` and then, on the same line, ` host-call <nr>[ futex <word>] pc <frame>` or ` running` |
| Its tenant | `  tenant pid <p> tid <t> <comm> <where>[ call <nr>]`, `<where>` one of `in its application`, `waiting for the tenant`, `in the sentry` |
| Its kernel stack | `  kernel <line of its stack file without the [<0>] prefix>`, at most 16 |
| A stack that does not read | `  (the stack cannot be read)` |
| A frame of the walk | `  frame <frame>` |
| A scanned word (a chain of fewer than 3 frames) | `  scan <frame>` |
| The locks | A blank line, `locks waited for`, then for each lock `lock <word>[ <static>+<offset>]: <n> threads` and, for each waiter, `  thread <tid>[ sentry-tid <id>] from <function>` |
| `.eh_frame_hdr` version 1 with a binary search table, CIEs and FDEs of the `zR` augmentations, and the CFA operations that set the CFA |  |
| from `rsp` or `rbp` and the rules of `rbp` and the return address; any expression ends the walk. The symbol names are demangled (legacy |  |
| and v0 Rust mangling). |  |

**Symbols.** The shipped sentry keeps its symbol table and build ID; its line tables are stripped. They would grow it about 5.5 times,
need a DWARF reader in a dump, and show source lines to the tenants, which read the tools drive. Evidence (sandbox-lab): historical
measurement, 4,407,328 bytes with the symbol table alone and 24,347,888 with the line tables, most of it the C library's and the
allocator's debug information ([provenance.md](../provenance.md#measurements), M-163). The build links once with both and strips the
copy for the drive (`objcopy --strip-debug`), so the copy keeps the full file's build ID and loaded bytes. The full binary is kept
beside the tools drive as `<drive>.agentrun-sentry.<build id>.debug`, and a tool expands a dump or a log's frames with it.

## The index

The OCI runtime names every sentry it starts (not a keeper) in `/run/agentrun-sentry-index/<waiter pid>`: `pid=`, `container=`, `socket=`
and `log=` lines, written to `.<pid>.partial` and renamed, so a reader sees a whole entry or none. The first runtime that writes an
entry makes the directory, as root, mode 0755; an entry is a file of mode 0644. An entry names a socket and a log and holds no secret;
the socket's own directory keeps every user but root from it ([oci.md](oci.md#state)). A field that holds a line break is
refused. A failed write is logged only. `delete` removes the entry; a missing one is no error. A reader lists, by rising pid, the
entries whose file name is their `pid=` and whose process's first argument ends in `agentrun-sentry`: an entry that a crashed launcher
left is passed over. The index is a separate directory from the agent's control tmpfs: a tmpfs mounted over it would hide
entries the OCI runtime wrote first, and its 64 KiB bound would bound the index.

The agent's diagnostics drain reads the index and each sentry's log past a cursor, its metrics and its watchdog's check, within 384 KiB and
10 s in all; each wait for one sentry is at most 5 s, and an answer names at most 64 sentries ([oci.md](oci.md)).

## Constants

| Constant | Value |
|---|---|
| Control version; frame bound | 8; 8 MiB of length |
| Switcher revision the start requires | 30 |
| Sentry user and group | 65533 |
| Kept capabilities; set-ID capabilities | 0, 1, 2, 3, 4, 10 (`0x41f`); 6, 7 (permitted `0x4df`) |
| The waiter's capability; the broker's | `CAP_KILL` (5); `CAP_SYS_ADMIN`, `CAP_NET_ADMIN`, `CAP_SYS_CHROOT` (`0x241000`) |
| `RLIMIT_NICE` of the sentry | 20: a tenant thread's nice is its sentry thread's, and this limit lets a thread take its value back down to 0, never below, so no tenant thread runs ahead of the guest's own processes (raising it needs root) |
| `RLIMIT_CORE` of a dumpable sentry | 0 |
| Landlock ABI; rights | 6 or later; all `0x77BF`, read `0xC`, read a file `0x4`, one file `0x4007`, devices `0x8840` |
| `/proc` entries with a rule | `/proc/self` and 21 listed paths |
| Empty root, control tmpfs | 64 KiB tmpfs |
| One-file directories | 64 |
| Descriptor room | 1,024 numbers, halved on a refusal down to 64 |
| Filter | 92 allowed numbers and 24 checked calls; 46 `ioctl` requests; 5 `futex` operations; 14 `fcntl` commands; 9 socket kinds; 115 socket options, 1 own read; 688 instructions, 696 with the vDSO rule |
| The waiter's filter | 6 numbers |
| Mount request | 12 bytes; codes `"cpmt"`, `"atmt"`; changeable attributes `0x9`; always set `0x6` |
| An answer of a maker or a helper that is late | Logged once past 10 s; no time ends the wait |
| Watchdog | 180 s; table wait 1 s, retry 5 ms; check every bound/4 |
| Accept retry; end-wait retry | 100 ms; 1 ms (design values, not measured) |
| Log | 1,024 bytes a line; burst 20, refill 1 a second |
| Abort status | 134 |
| Dump | 64 frames; 256 KiB scan; 16 kernel lines |

## Tests

| Test | Checks |
|---|---|
| Descriptors | Closing unnamed descriptors keeps 0 to 2 and the named ones and ignores -1 |
| Identity | As root, the bounding set after the drop is exactly `0x4df`. The one user: every ID is the user's, the status shows no capability in any set, and an attempt to take one back fails. `--tenant-user` text: `UID:GID`, `UID:GID:G,G`; root, one field, four fields, a word and the "no change" ID are refused; a group 0 is a group |
| User namespace | The sentry joins a real namespace the test made and holds the namespace's 65533 with its capabilities there. The launcher's UID is read from a map: the inside ID of the outside 0, an error when it equals the sentry's own, the overflow ID when the map holds no outside 0 |
| Empty root | The copy reaches only what the view gave: a device answers `EACCES`; a hidden mount and `..` past the root answer `ENOENT`; after step 5, before the scratch tmpfs of step 7, `/` lists only `file`, `proc` and `view`; a one-file directory holds only its file, and `..` from the file answers `ENOTDIR`; a name with `/` is no one-file bind; the launcher's mount keeps its attributes; after the seal `/` and `/proc/sysrq-trigger` answer `EROFS` while a view stays writable |
| Waiter | The watch passes while the waiter lives and fails once it is gone. A confined waiter holds `CAP_KILL` alone, makes its six calls, and a seventh kills it by `SIGSYS`. A kill of the confined waiter ends its child that runs as user 65533 |
| Ping range | An empty range becomes the group; a range that holds it stays; others grow; the group is the one user's where there is one |
| Filter | A BPF interpreter over `seccomp_data`: every listed call passes from the text; every jump lands inside; the hot paths take 14, 18 and 16 steps; calls from outside the text (the edges, +4 GiB, the vsyscall page) are killed; only `clock_gettime` in the vDSO answers `ENOSYS`, and a range that is no range gets no rule; a text across and one that ends on a 4 GiB boundary; another architecture and x32 are killed; each refused call, flag and argument above is refused; the old enter request and request 0 are refused; `mmap` passes each flag set the sentry uses and refuses each of the five flags alone and beside others; `mprotect` ignores its fourth argument; an option off the table, a wrong level and `SO_PEERCRED` as a set are refused while the own sets and the own read pass; a notification pipe, an eventfd flag and a huge-page memory file are refused |
| Broker filters | The broker's program builds under 255 instructions with and without a user namespace, the one with a namespace longer; the helper's is shorter than the broker's. A helper makes IPv4 and IPv6 stream and datagram sockets and netlink route sockets, and no Unix, raw IP, SCTP, other netlink or packet socket |
| Index | An entry reads back as written; a line break in a field is refused; a listing keeps an entry whose process runs the sentry and passes over the rest |
| Metric families | Each family has one valid name, a help that ends with a period, and `_total` on a counter that is not a histogram; a histogram's `_bucket`, `_sum` and `_count` samples find their family |
| Mount request wire | Round trips of both codes; set and clear outside `0x9`, overlapping bits, another size and another code are refused |
| Control | A plain name: 64 characters pass, 65 fail, `.`, `..`, `/`, space, NUL and newline fail; a `Spawn` takes as many descriptors as it names in their order and leaves the next request's; an oversized reply becomes `Failed{EMSGSIZE}` with its ID; a connection that left hears no later event |
| End wait | A wake ends one wait; an expiration of the timer runs the sweep and the wait goes on |
| Wire | Round trips of every request, reply and event, `MemoryGuard` and `EndedForMemory` among them; a short buffer waits; a frame above the bound is too large; a cut frame is truncated; an unknown kind or metric kind is refused |
| Command line | Every option form with its value; `--bind-flags` letters, `-`, an empty value, a flag with no bind after it and a flag before another option; a bind takes two words, so a source may hold a colon; a file bind needs its flags and one plain name; the three confinement options without `--confine` are refused; `--uid` beside another `--tenant-user` is refused; the old option names are unknown; `--watchdog` 0 and -1 refused; actions `log` and `abort` only; `--help` after `--exec` belongs to the program; the first thread hears the end of its command alone |
| Dump | Map and host-call parsing; every `call` form; a parked thread's frames; a thread blocked on a static mutex is grouped under the mutex's name; the GNU build ID of a note segment; a parent read past a name that holds parentheses and spaces; a thread named by its innermost namespace ID; a thread's CPU time from its ticks |
| Unwinder and demangler | LEB128 and pointer encodings; prologue and epilogue rows; an expression ends the rows; legacy and v0 names, closures, generics and trait impls |
