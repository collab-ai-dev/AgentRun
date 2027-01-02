# The Linux guest agent

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | `agentrun-agent`, PID 1 of every Linux guest: its start, threads and caps, processes and sessions, identity and confinement, the environment file, the application and its replacement, supervision, the memory guard, diagnostics, hooks, files, watches and forwards, workspaces, lifecycle work, resize, readiness as the node sees it, the SDK daemon, Android mode, invariants and failures |
| Owner area | guest |
| Depends on | [contracts/guest-wire.md](../contracts/guest-wire.md), [guest/boot-contract.md](boot-contract.md), [node/mounts.md](../node/mounts.md), [contracts/e2b-facade.md](../contracts/e2b-facade.md), [sentry/integration.md](../sentry/integration.md), [sentry/memory-and-processes.md](../sentry/memory-and-processes.md#the-memory-watch) |

## Purpose

Every Linux guest runs one platform process, `agentrun-agent`, as PID 1. It runs commands, keeps shell and PTY
sessions, moves files, watches directories, forwards TCP from the host to guest loopback, and does the node's lifecycle
work in the guest: a restore's seed, freeze and thaw, reclaim, mounts. It holds the workload to the guest's memory less a
reserve, records OOM kills, and supervises named executions. **Language runtimes and interpreters belong in template
images, not in the agent**: every dependency of the agent runs in every tenant VM and needs a justification. The agent is
built on one shared agent core (the wire server and its state without I/O); the macOS agent builds on the same core, and
the Windows agent keeps a server of its own that implements the same wire.

## Vsock ports

The agent listens on vsock port 1024 (the wire), 1025 (forwards) and 1026 (the wire again, for what the node itself asks), and serves only peer CID 2
([contracts/guest-wire.md](../contracts/guest-wire.md#transport)). Port 1026 has 6 places of its own and 2 more for recovery work, so a sandbox whose
clients hold every connection of port 1024 is still probed, captured and paused. No client reaches it: the network process dials the other two alone. The agent accepts only when a poll of the listener shows a
connection waiting (a non-blocking accept on an empty vsock listener sleeps until the next timer tick). A failed accept is
retried after a pause from 10 ms to 1 s. A listener task that panics is started again after 1 s. What the agent turns away (a stranger's
connection, one past the bound, a failed accept) is counted, and a line is written at the 1st, 2nd, 4th, 8th and so on, so a flood does not fill the
console.

## Start

The order is fixed, and each step's place has a reason.

1. Read the command line and the mount table once; write the machine ID; inspect the root. As PID 1, empty
`/sys/kernel/uevent_helper`: the guest's kernel names a program there that no root has, and would start a process for each
device, queue and mount it announces, several for one NFS mount (about 7 of the 59 ms that a live mount takes in a guest just
restored, M-383). A root that wants such a program names it itself.

2. Raise its descriptor limit to the sum the caps need when full (9,328 by default) before it binds a listener; refuse to
start where it cannot. An agent whose kernel has no pidfd refuses to start.

3. Build the runtime and the reaper; open `/dev/kmsg` and read it for OOM kills.

4. Bind the listeners (the ready mark: the gate may connect from here on).

5. Where the command line names `agentrun_reclaim_min_age_ms`, start one DAMON context through
`/sys/kernel/mm/damon/admin`: page out file pages untouched for that age, anonymous pages left alone, over every
`System RAM` range of `/proc/iomem`, at any depth of the map (ranges at most 1 GiB apart taken as one), with the node's quotas and watermarks
and the reclaim module's own intervals (sample 5 ms, aggregate 100 ms, update 1 s; 50 ms / 1 s and 200 ms / 4 s stored
4 to 6 % fewer pages and were judged no help). The scheme states every bound of its pattern: a new scheme's bounds are 0,
and one that names no region size matches no region. The quota's weights are 0 for size, 0 for accesses and 1 for age, so
a pass that has more than its quota takes the longest untouched first. A write the kernel refuses leaves no context: half
of one would read as a stopped one, and may lack the filter for anonymous pages. A kernel without DAMON sysfs runs no
reclaim, and the agent starts. Then
start the **reclaim pacer**. It takes whichever reclaim runs: this context where one runs, otherwise the kernel's
reclaim module where it is enabled, or where the pacer or a `stop_reclaim` of this agent stopped it (a capture may stop
the module before the pacer's first look, and the restored guest's pacer has then never seen it run: the stop's mark
travels in the snapshot beside the floor). A module the agent never saw run and never stopped is left as the kernel's
command line set it. It looks every 30 s on the blocking pool, off every request's path. A look is **quiet** where the
reclaim gave back less than 8 MiB since the last one (the context's applied bytes after a stats update, or the module's
reclaimed bytes), or where the guest holds less than 16 MiB of file pages: what goes and comes back then is the agent's
own program. A running reclaim stops after two quiet looks in a row, once it ran for at least twice its minimum age plus
two looks: the first pass over a page only marks it, and the one an age later takes it. A stopped
reclaim keeps its **floor**, the lowest `Active(file) + Inactive(file)` of `/proc/meminfo` seen since the stop, and
starts again when file pages reach 16 MiB above the floor, unless a `stop_reclaim` holds it. **A module never starts a
second time**: the kernel keeps its scheme, and with it the place where its quota ended the last pass; the run after it
waits for a target that is gone, reads as enabled and takes nothing until the guest boots again, and a snapshot carries
that to every restored guest. A context starts in its place, over the module's range (the guest's memory where that is
empty) with the module's age, and the pacer goes on with the context. A stop or start that
fails changes nothing, and the next look tries again; the agent logs the first failure once. A stopped context keeps
its configuration: an age or a range given to it meanwhile is written and takes effect at its start. A restore
seed's age goes to the reclaim the pacer takes: the context's scheme, committed while it runs, or the module's
`min_age`, committed with `commit_inputs` while it runs; a seed's age starts a context only where no reclaim was
taken. A look, a `stop_reclaim` and the ranges of a guest that grows wait for each other: each writes many files of one
context, and a look that saw no hold must not start a reclaim between a capture's stop and its cut. The pacer's
state lives in guest memory, so a snapshot carries it to every restored guest. Measured (M-55): the third idle pause's memory layer 41.0 to 31.0 MiB and 21.7 to
11.7 MiB; a stop costs 0.6 to 1.1 ms, a start 51 to 63 us.

6. Turn on the memory controller of the root, make the workload cgroup `user`, write its `memory.max` (`MemTotal` less an
eighth, at most 128 MiB, rounded down to a page), start the memory guard, run one look of it, and move the agent into
`user`. **Every child is born in its parent's cgroup**, so every process the agent starts runs in `user` and no exec pays
a move. Inside `user` it makes `sdk` for the SDK daemon, with no controller of its own. **The agent is the only writer of memory limits in the
guest.** A guest that cannot make the cgroup does not start. A sentry guest also writes `memory.high`, the soft limit
`limit - limit / 16` of the base limit (a rescue's raise does not move it), at this start and at each resize: the
kernel's OOM killer sees the sentry as one process and would end every tenant process with it, so the soft limit holds an
allocator back while the sentry's memory watch ends one of its processes
([sentry/integration.md](../sentry/integration.md#the-memory-soft-limit)). The guard of a sentry guest ends no process
([Memory guard](#memory-guard)). Between the guard's start and the move into `user`, a sentry guest reads the loaded
segments of the sentry binary ahead (`posix_fadvise(WILLNEED)`): their page cache pages are then charged to the root, so
the workload's reclaim at its limit cannot take the code of the sentry's memory watch, which must act there. A guest whose tools drive holds
the SDK daemon reads that program ahead at the same place: on a boot it is needed soon. The advice is given for each 128 KiB, since the kernel
cuts a longer one to its read-ahead window. A read-ahead that fails is logged, and the start goes on.

7. In a sentry guest, start the sentry after the move into `user`, so the sentry and every tenant page count to the workload
and no tenant code runs before it ([sentry/integration.md](../sentry/integration.md#start)). With
`agentrun_sentry_tenant_root=off` no sentry starts here: it starts with the first execution, as that execution's user
([sentry/integration.md](../sentry/integration.md#the-tenant-with-no-root)). A start that fails is logged, and the next
execution starts a sentry.

8. Accept. One second later the agent compiles the patterns of its wire's checks on the blocking pool, once: 0.6 ms and
228 KiB. Otherwise the first request of each kind compiles its own, and does so again in every guest that a checkpoint is
restored to, where each page of memory touched for the first time is a fault on the host.

An idle agent (512 MiB guest) holds 3,456 KiB of resident memory and 9 threads (M-103).

## Threads and caps

| Thread | Count | Runs |
|---|---|---|
| Original thread | 1 | The orphan collector on `SIGCHLD` (as PID 1), and the two accept loops |
| Runtime workers | One per vCPU, 2 to 8, nice -10 | Every connection, stream, watch and forward, as tasks |
| Blocking pool | Up to 16 | Transfers' file work (one job a transfer at a time), stats, metrics, workspaces |
| Birth threads | 4, for the agent's life | The start of every child up to its `exec`, side by side; 256 starts wait for one, and one more is refused as `resource_exhausted` before anything is begun |
| Dedicated threads | One per lifecycle request | Mounts, reclaim, quiesce, thaw, resize |
| Sentry threads | 2 while a sentry runs, in a sentry guest only | The drain of the sentry's log (64 KiB stack) and the reader of its control connection (256 KiB stack) ([sentry/integration.md](../sentry/integration.md#start)) |

1. A child belongs to the thread that started it, so every child is born on a birth thread that never exits, not even when
a start panics. An orphan belongs to the original thread, whose collector waits for that thread's children alone
(`__WNOTHREAD`): it needs no list of the agent's own children and no lock across a launch, so a program that loads slowly
delays no other launch, and an own child that ended and still drains hides no orphan.

2. Each child's pidfd is registered with the reactor; only when it is readable is the child looked at, with a wait that
does not consume the status. **A leader stays a zombie until its output drains**, so its pid (its group ID) names no other
process.

3. An idle agent runs no timer except the reclaim pacer's look every 30 s (in every Linux guest, even one with no reclaim),
the looks at [what a resting guest gives back](#a-resting-guest), each connection's keepalive and the checks of supervised
executions.

| Cap (design goals, not measured) | Default |
|---|---|
| Connections, plus recovery connections | 64, plus 4 that take only hooks and lifecycle, control and recovery work; the node's own port 6, plus 2 |
| Forwarded TCP connections | 256 |
| Ordinary jobs; requests in flight per connection | 256; 32 |
| Hook, control, lifecycle, recovery, write-back jobs | 2, 16, 2, 2, 4 |
| Live processes; file watches | 1,024; 64 |
| Duplicate waiters; uncertain keys | 256; 256 |
| Bytes queued to one connection; reader control frames | 4 MiB; 64 |
| Input granted to one process and not yet read by it; to all past 16 KiB of each | 1 MiB; 16 MiB |
| Open transfers; an upload's window | 16; 2 MiB, so 32 MiB wait for a disk that stands still |
| Records of exited processes that a client still reads, past the 64 kept | 64 |
| Download bytes queued to one connection | 1 MiB |
| Output over every stream past each stream's 64 KiB floor | 16 MiB |

## Processes

Executions and sessions **belong to the sandbox, not to the connection** that started them.

| Kind | Start | Streams | Process group |
|---|---|---|---|
| Execution | `Execute`: argv, env, cwd, `run_as`, `confinement`, optional name | stdin pipe, stdout, stderr | Its own group |
| Shell session | `CreateSession` kind `shell` | stdin pipe, stdout, stderr | Its own group |
| PTY session | `CreateSession` kind `pty`, rows and columns | One PTY master | A session of its own with the PTY as its terminal |

1. A connection that ends detaches its processes, which run on; any connection attaches again by kind and ID, naming the
offset it holds for each stream.

2. Each output stream keeps its last bytes in a ring addressed by offset, at most 256 KiB, under one budget: a ring keeps a
floor of 64 KiB and grows past it only while there is room; a stream that wants room evicts the output of the process
that exited first. A stream is read whether or not a client is attached, so a detached process never blocks.
Short reads share the 32 KiB blocks they are read into, so a process that writes short lines makes the agent hold little more than
its rings count.

3. A client says how much it takes: an execute, a session or an attach may name an `output_window`, and each stream then comes only as far as the
client granted, the streams in turn. A client with one stream that it does not read still gets the others and every answer. A client that names
none gets what there is as fast as its connection takes it. An attached client that has not read what its ring can hold stops the stream's reader: a slow client slows its process as
a pipe would, and loses no byte. What a ring can hold is its floor, what it holds of the shared budget and what is left of that,
up to 256 KiB: **with the budget empty, a client 64 KiB behind stops its stream, and no unread byte is dropped for room.**

4. Input carries its offset; the agent skips bytes it already accepted and refuses a gap. **Input comes under credit**: the answer of a start or an
attach names the offset that the client may send up to, and the agent raises it as the process reads, so a program that does not read holds up nobody
but who feeds it. Bytes past the credit get `InputRefused` with the offset where it ended. A process that closed its input, or that is gone, answers
once `InputRefused` with `ended`, and everything sent to it later goes nowhere.

4a. One connection has a process's output at a time. Another that attaches takes it over, and the first is told (`Detached`) and stays a
connection. An attach that asks for the exit alone takes nobody's place and holds back no output.

5. `KillExecution` signals the whole process group. `CloseSession` ends every process of a PTY's session, also the background jobs
to which an interactive shell gave groups of their own; a program that began a session of its own runs on, except of an execution that
asked for its whole tree, of a supervised one and of the application ([A cgroup of its own](#a-cgroup-of-its-own)). **Both also end what a
process left running after its own end**, for as long as the agent keeps its record (item 6): the leader is reaped by then and its PID may
be another process's, so the agent signals only the members of a group or session of that number while no process has the number. The kernel gives
a number out again only once no process, group or session has it. A process that left nothing when it was reaped is never looked for. Nothing
is ended only because its parent ended, and inside a sentry a kill after the end reaches nothing. A kill with `grace_ms` sends SIGTERM first and kills
once the leader ends or the grace (at most 60 s) passes; from the later of the leader's end and the kill, its streams get 2 s to end.
**An execution that nobody killed exits once every stream has ended.** In `sh -c "worker & echo started"` the leader ends at once and
`worker` holds the pipe: its later output arrives, it is never cut off by a closed pipe, and the exit comes after it. A client that
wants the exit at once redirects the background program's output; one that gives the execution a timeout has the whole group killed
at it. A session and a supervised execution get the 2 s after their leader without a kill: a terminal ends with its shell, and a
restart waits for no program that the leader left running.

6. An exited process keeps its record, output and status until 64 later exits push it out, or the output budget needs its
bytes. A process that has not exited is never evicted.

7. A start under a name while a process of that name runs starts nothing and answers that process with `started: false`.
Names live in the process registry, which a snapshot carries.

8. A process's environment is the agent's own, the sandbox's defaults over it, the request's over them, and its user's home as `HOME`
where none names one. That holds for executions, sessions, supervised restarts and hooks. A start of the application, a replacement and a
supervised restart take their turn first and read the defaults then, so what waited behind another start does not start with a map
that a delivery replaced meanwhile; the application's state records the epoch and revision it was started with. The
SDK daemon takes no defaults: its initialization carries the whole map, and a later map takes its place. A request that
names an empty name, a name with `=` or a zero byte, or an `AGENTRUN_INTERNAL_*` name is refused before anything starts.

9. A leader the kernel's OOM killer ended carries `oom_killed` on its exit: the agent reads each kill from `/dev/kmsg`, and an
exit by SIGKILL reads the log to its end and asks for its own PID before it is told, while the leader is unreaped. The memory
guard marks a leader before it signals it. In a sentry
guest a leader whose process the sentry ended for memory carries it too ([Memory guard](#memory-guard)). The metrics
count every kill and keep the latest 32, which the sandbox's usage carries.

## Identity and confinement

Every execution and session starts through one launcher; a request becomes one launch specification before anything
starts, and a combination the kernel or bubblewrap would refuse cannot be built.

| `run_as` | Who the process is |
|---|---|
| Absent or `root` | uid 0 |
| A user by name or decimal uid | A user the image's `/etc/passwd` lists: its uid, primary group, the groups `/etc/group` gives it, its home; a user the image does not list is refused |

| `confinement` | What the process holds | Launch |
|---|---|---|
| Absent or `none` | What its user holds | The hook enters the cgroup, begins the session or the group, writes the OOM adjustment and changes the IDs |
| `hardened` | No capability in any set, `no_new_privs`, the filter | The hook drops the bounding set, clears ambient and inheritable, changes the IDs, sets `no_new_privs`, installs the filter |
| `sandbox` | bubblewrap's sandbox, as its user; the filter | The hook changes the IDs and sets `no_new_privs`, then bubblewrap runs |
| `kernel` | What its identity gives it inside the sentry | The sentry's control channel ([sentry/README.md](../sentry/README.md)) |

- **A child shares the agent's memory until its `exec`** (`clone` with `CLONE_VM` and `CLONE_VFORK`), whoever it runs as
and whether it has a terminal: a start copies no page table of the agent and write-protects none of its pages. What the
child reads is made before it exists: the arguments, the environment, and every file that the program may be, by the
child's own `PATH`. The hook runs there, on a stack of its own. It makes a fixed list of system calls, allocates nothing
and takes no lock (test `many_children_start_while_the_process_runs_on`).

- Every signal waits from before the `clone` until the child has given each one that the agent handles its default, so no
handler of the agent runs in a child. Once the child changes its IDs, the kernel lets only a process with
`CAP_SYS_PTRACE` trace or read the shared memory; its user can end it, as any process of theirs.

- The filter allows by default and refuses `AF_VSOCK` sockets, netlink other than routing, `io_uring`, the mount system
calls, `TIOCSTI` and `TIOCLINUX` with `EPERM`, and `clone3` with `ENOSYS`; it kills a call of another architecture or x32.
It is built once and shared.

- A `sandbox` runs as a user other than root and names its network (`private` or `shared`) and its deadline (at most
1 hour). bubblewrap: `--unshare-user --disable-userns --unshare-pid --unshare-ipc --unshare-uts --unshare-cgroup`,
`--unshare-net` for a private network, `--die-with-parent`, `--new-session` without a PTY, `--cap-drop ALL`, a read-only
`/` with `/run` and `/tmp` private and its own `/proc` and `/dev`, `--seccomp`, `--json-status-fd`, `--chdir`. It has the
process's environment and reads its options from a descriptor, since every user of the guest may read a command line. With a
workspace it binds each entry of the guest's root read-only on bubblewrap's own
root, mounts the view at `/workspace` and remounts `/` read-only. At its deadline it is killed (exit 137). A bubblewrap
that ended without reporting that the command ran ends with exit -1 and `setup_error`. A tools drive built without bubblewrap refuses a
`sandbox` as `unsupported`.

- `confinement` in the SDK's requests asks for one, and `--hardened`, or `--user NAME --sandbox` with `--share-network`, `--timeout-ms` and
`--workspace`, of `agentrun sandbox exec` and `pty`.

### A cgroup of its own

An execution that asks for it (`whole_tree`), a supervised one and each run of the application start in a cgroup of their own,
`/sys/fs/cgroup/user/run-N`. A caller asks so that a kill leaves nothing of a build tool or a test server behind, and to read what the command
cost; the other two because their next run needs the ports and the locks of everything that the run before started. That also holds a program that
began a session of its own, which no signal to a group or a session reaches.

- A kill signals the group and ends the cgroup with `cgroup.kill`, and with it what is forked meanwhile. SIGTERM goes to the group alone.
- The child enters before its `exec`, by a file that the agent opened. The cgroup has no controller, so memory is counted and limited in
`user` as before. It is removed once its last process ended and its command is forgotten.
- The exit states `cpu_time_us`, the cgroup's `usage_usec` once the output drained: the CPU time of the command and of everything it started, in processes that ended as well. The kernel counts it without a controller. What runs on after that is not in it.
- Where no cgroup can be made or entered (the guest's root may do that to its own hierarchy), a supervised execution and the application run all the same, and a kill reaches their group. An execution that asked is refused as `unsupported`, before its program runs.
- The SDK's daemon moves itself out of it into `user/sdk`, so a kill of the daemon ends no command of the SDK that left its group.
- Every other command pays nothing for this and has no cgroup: a kill reaches its group or session. In a sentry guest no command has one, and one that asks is refused.

**Every confinement but `kernel` shares the guest
kernel** with the process it confines.

In a sentry guest every execution and session runs in the sentry, with no confinement named or with `kernel`: `hardened`, `sandbox` and a
workspace are refused, and where the start gives the tenant no root, an execution of root or of another user than the first is refused
before the sentry is asked ([sentry/integration.md](../sentry/integration.md#requests)).

## Environment

The sandbox's default environment is a versioned map with an epoch and a revision, delivered to the agent and published as
one guest file; the public API is [contracts/api/sandboxes.md](../contracts/api/sandboxes.md#environment).

| File property | Contract |
|---|---|
| Path | `/run/agentrun/environment.env` |
| Grammar | The line `# agentrun-environment-v1`, then `# epoch=<32 lowercase hex>` and `# revision=<u64>`, then one `NAME="value"` line per entry, sorted by name. A name is 1 to 256 bytes of ASCII letters, digits and `_`, not starting with a digit. A reader refuses a file above 2 × 131,072 + 128 × 4 + 256 bytes before it parses it, and refuses a missing or other header, epoch or revision |
| Characters | UTF-8, no NUL; backslash, double quote, dollar and backtick escaped; multiline values keep literal newlines |
| Bounds | 128 entries; names at most 256 bytes; values at most 32,768 bytes; at most 131,072 bytes in all |
| Publication | Present even when empty; atomic rename in the same directory, no sync. One update at a time, from the map it starts from to the map it leaves, so none undoes another; a request that changes nothing answers the held map and writes no file |
| Permissions | Root-owned directory 0700, file 0600; a configured reader group gets 0750 and 0640. In a sentry guest the directory is also bound read-only into the tenant's tree, and it and the file are the tenant's root's ([boot-contract.md](boot-contract.md)) |
| Restore | Memory keeps the map, its revision and its epoch; a disk-only boot applies the boot record again |

The file holds user defaults only: per-command overrides and host-only credentials are excluded; `AGENTRUN_INTERNAL_*` names
and the SDK daemon's reserved names are refused. The agent publishes its file before it acknowledges its in-memory map; a live
update then initializes a ready SDK daemon with the complete map. **Each consumer sees a complete revision; delivery across
consumers is not atomic.** Incomplete delivery blocks capture and other lifecycle mutations (a kill stays available) until an
identical retry repairs it. Existing processes keep their environment, including processes restored from memory. External
launchers use `agentrun-agent --env-exec [--set NAME=VALUE] -- COMMAND [ARG...]`, which validates the file, clears inherited
variables, supplies `PATH` (`/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin`) and the user's `HOME`, `USER` and `LOGNAME`, applies defaults and overrides, and executes the command
directly; a trusted file also supports `. /run/agentrun/environment.env` with `set -a`.

## The application and its replacement

The node starts a template's application with `StartApplication`. The agent keeps its fixed command, user, directory,
readiness, supervision and optional stop declaration, under the reserved name `template-start` (an ordinary execute cannot take
it); a memory snapshot carries the declaration. No restart accepts a command, user, directory or readiness override.

A replacement (create or resume with `restart_application`, or the explicit restart route) is serialized with automatic launches
of the name. It runs the optional stop command, terminates the managed group (SIGTERM, SIGKILL after 10 s), ends what else the run started, and waits up to 2 s for that to be gone;
then it invalidates the old supervision and starts the fixed command with the selected defaults. Every step works within the
replacement's one deadline. **The old process is the application until it has ended**: a stop command that fails or runs too long, or a process that
outlives SIGKILL, leaves the replacement failed and starts nothing, and the old process keeps its supervision, its generation and
its environment, so the next replacement ends it. A readiness failure attempts the declared stop for at most 3 s and ends the new
execution and its supervision. A readiness command runs as the application's user and in its directory, for the node's check of
a first start too, and one check takes 5 s at most, so a command that hangs is asked again and not waited for. The last
operation is kept: an identical retry within the same environment epoch and revision returns its outcome; an older generation
cannot ask another replacement. Changing the environment alone never replaces the application.

**An application that ends.** A command that ended and is not started again leaves the application `failed`, with its
`exit_code` and `last_output`, the last 1 KiB of its standard error. The node looks at this between two readiness
checks, so a start whose application ended fails within a second, not at the readiness timeout. A command that
ended with 0 and declares a stop only launched what runs: nothing failed, and the readiness check decides. Who asked for
the start is told the code and the text; the host logs the code only, since the text is the tenant's.

## Supervision

An execute with a name may carry a supervision (at most 32 names):

| Part | Behavior |
|---|---|
| Liveness | Every `period_ms` from `initial_delay_ms` after each start: a TCP connect to `127.0.0.1`, then `::1`, or an HTTP `GET` there that answers 2xx, within `timeout_ms` |
| A failed liveness | `failure_threshold` failures in a row end the execution: SIGTERM to its group, SIGKILL after a 10 s grace |
| Restart | `never`, `on_failure` (an exit other than 0, or a liveness end), `always`; a pause of 10 s, doubled after each start, up to 300 s; a run of at least 600 s resets it |
| Freeze, workload hold | No check runs and no restart begins from a quiesce until the thaw, nor while a hold stops the workload |
| Hook hold | No check runs and no restart begins from the start of a `before_checkpoint` hook until the `after_restore` that follows has ended ([Hooks](#hooks)) |
| Counters | An execution that takes over a name goes on with its counts, unless the name ended 600 s ago or more. A report lists 32 names at most |
| Restore | Each check waits out its initial delay again, with no failure counted |
| A hold within a check | A check that failed counts only where no freeze, workload hold, hook or restore began or stood between its begin and its end: each is counted as it begins, since a short one may come and go inside one check |
| What a run leaves | Once a leader that was told to end has exited, everything else that the run started is killed before the leader is reaped, so the next run finds its port free. Of a run that ended by itself, it is killed when the next run is decided, before the pause; where none follows it runs on. A launcher of the application that ended with 0 and declares a stop is the exception: its stop ends what it launched |

A supervision needs a name, and a liveness a process on the guest's network: a sandbox with a private network is refused. The SDK's execute carries one, and
`agentrun sandbox exec --name NAME` with `--restart` and `--liveness tcp:PORT` or `http:PORT/PATH` asks for it; that command answers the first end. A client
stops a supervised name by killing it. `--whole-tree`, `whole_tree` in the SDK, asks for the cgroup of a command that nobody supervises. The application owns `template-start`, supervised only where it declares liveness or a
restart; the SDK daemon is always supervised.

## Memory guard

A thread, `agentrun-agent-guard`, runs at nice -20 and waits on `memory.events` of `user`, so it does not run until a charge reaches
the limit; it then looks at most once per look interval.

| The look finds | The guard |
|---|---|
| The kernel ended a process | Waits for its memory to come back |
| Memory the kernel cannot reclaim, within a margin of the limit | Ends a process |
| File pages that fault back in fast enough, for several looks in a row | Ends a process |
| A killed process that still exits, the kernel's or its own | Waits, at most 10 s from the kill: another end would take a second process. A kill of the kernel's during the guard's walk is one too: the guard reads the count again before it ends a process |
| No process worth ending | Raises the limit by half the reserve, up to a rescue cap, never into the kernel's floor |
| The workload let go during a rescue | Lowers the limit again |
| A resize during a rescue | Keeps the raise within the new memory's cap while the workload holds more than the new base less a margin; else the base again |

The guard chooses as the kernel does (resident pages plus the adjustment as a share of the limit), leaves PID 1 and a process with a
negative adjustment alone, takes one at -1000 last, and passes over one that would free less than the margin. A create may turn early
kills off (`memory_guard.early_kill`; without it they are on), and the node then sends `SetMemoryGuard`
once the guest is ready; off, the guard ends nothing: where a process is worth ending it leaves it to the kernel, with the reserve still
whole, and it rescues where there is none. The guard allocates nothing once it runs, apart from a kill's record.

**Nothing is needed first when memory is short.** Before the agent enters `user`, the guard's thread does once all that a look does: it
reads both files, walks `/proc` and writes the limit. The pages of its stack and buffers and the kernel's own behind the walk are then
charged to the root, not to the workload. The agent waits at most 1 s for that look.

**A kill goes through a descriptor of the process** (`pidfd_open`), and the guard reads the process again under it: a number that another
process took since the walk ends nobody. A second thread, `agentrun-agent-release`, then has the kernel give the memory back at once
(`process_mrelease`), since a victim that is stuck in the kernel keeps its memory until its last thread has ended; the call may wait for
the victim's memory map, so the guard does not make it itself. Where no descriptor can be had the signal goes by the number, and a kernel
without the call gives the memory back at the process's end. The two threads have stacks of 256 KiB and 64 KiB.

**In a sentry guest the guard ends no process.** Every process of the workload but the agent is the sentry or one of its helpers, whose
end would end every tenant process. The sentry's memory watch ends one tenant process instead, at the soft limit
([sentry/memory-and-processes.md](../sentry/memory-and-processes.md#the-memory-watch)). The guard still waits, looks and counts: memory the
kernel cannot reclaim at the limit takes a rescue, as a look that finds no process worth ending does, and churn alone does nothing, because
the sentry watches churn below, at its soft limit. `SetMemoryGuard` reaches the sentry too, as `MemoryGuard`: the agent posts it to the
running sentry at once, and to each sentry it starts later before that sentry's first process. A process the sentry ends for memory marks its
leader `oom_killed` and counts as an OOM kill of the cgroup's scope with its resident bytes
([sentry/integration.md](../sentry/integration.md#the-memory-soft-limit)).

| Threshold | Value |
|---|---|
| Look interval | 1 s |
| Looks of churn in a row before a kill | 3 |
| Gap after a kill | 2 s |
| Longest wait for a killed process to exit before another is ended | 10 s |
| Margin of the limit | A 64th of the limit, at most 16 MiB |
| Churn | At least 1,024 file pages a second and at least a quarter of the file pages |
| Processes walked a look | 4,096 |
| Rescue | Half the reserve a step, at most 64 MiB and at most the reserve less 48 MiB (sized from an observed panic) |

The thresholds are design goals, not compared with others; the behavior was measured: at about 660,000 file pages a second of churn
the guard ended `dd` 4 s after the churn began (M-103).

## A resting guest

A guest is alone with its memory, so what its kernel keeps for speed stays until the guest itself lets it go. The agent gives
two such stocks back, on the blocking pool, as the start's `Hello` told it
([contracts/guest-wire.md](../contracts/guest-wire.md#what-a-resting-guest-gives-back)); an agent that was told nothing
since its guest booted runs neither.

**The CPUs' free lists**, in every Linux guest, every `machine.trim_free_lists_secs` (10; 0 is never). The kernel keeps
what a CPU frees on a list of that CPU, which free page reporting does not see: over 100 MiB in a busy guest of two CPUs,
and the kernel stops shrinking the list of an idle CPU after some seconds. Where the guest used less than half of one CPU
since the last look, its lists hold at least 4 MiB for each CPU and `/proc/sys/vm/percpu_pagelist_high_fraction` reads 0
(any other value is somebody's own floor, and theirs), the agent writes 1,000,000 there, which lowers the floor to the
kernel's least, and writes `/proc/sys/vm/stat_refresh` eight times a round, at most four rounds, each write taking an
eighth of every list (at most 8 MiB of it), until less than 2 MiB is left for each CPU or a round takes nothing. Then it
writes 0 back, whatever happened: a pipe and short-lived memory are up to two fifths slower under the low floor. The
agent logs the first failure once.

**The caches of the workload**, only in the guest of a sandbox that asks for it (`idle_reclaim` of the create,
[contracts/api/sandboxes.md](../contracts/api/sandboxes.md#create)). A command that walks many files leaves their names and
inodes in the kernel, which DAMON never takes, and the pages of what it read. The next such command reads them again,
so nobody is given this unasked. The agent reads the workload's cgroup every 10 s, or every `after_secs` where that is
less:

1. The first look after the guest was told keeps what the caches hold as their **floor**: `slab_reclaimable`, and
`active_file` with `inactive_file`, of `memory.stat`. Most of what a restored guest holds then is shared with every guest of its
template. A later look lowers the floor to what it finds, never raises it.

2. A workload that used more than `max_cpu_millicores` (50) since the last look works, and its rest begins anew.

3. Once it rested for `after_secs` and the caches hold at least `min_growth_mib` (32) above the floor, the agent writes `2` to
`drop_caches`, then `16777216 swappiness=0` to the cgroup's `memory.reclaim`, again and again, until the file pages are within
16 MiB of the floor, the kernel gives no more, the guest is told something else, or others in the guest used more CPU
than 10 ms and half of the time the reclaim took. Names do not go through `memory.reclaim`: the kernel does not count freed slab
as reclaimed from a cgroup, and would go over its lists again and again. The processes' own memory is not touched.

4. What the caches hold then is the new floor, also after a failure: a kernel that refuses is not asked again at every look. The
agent logs the first failure once.

What both looks compare with lies in guest memory, and their clocks stand still in a snapshot, so the first look after a
restore compares like with like. A kernel with no `memory.reclaim` takes no `idle_reclaim` but "never": the hello is refused, and
the start with it.

## Diagnostics

A create may ask the node to record its guest; a guest whose create did not ask runs none of this. The node's `GetDiagnostics` starts
the recording and renews its lease; with no request the guest stops sampling; a restore forgets it. A thread looks every period from a
random point: a guest below the watermark (`diagnostics.watermark_percent` of the node, or the create's) with no new kill ends the look
there, taking no sample. Past the watermark it samples memory, online CPUs, use, load, the workload cgroup, what the guard did and the
largest and busiest processes into a bounded ring; an OOM event samples whatever the watermark says. A kill, the kernel's or the guard's,
wakes the thread at once, since a period later the victim is gone and the memory free; two looks that kills ask for are at least 1 s apart.
The sample of an event carries the 32 largest rows of the table of processes that the kernel logs before it chooses (`kernel_tasks`, each at most
256 bytes), once for each kill that logged one. Each answer holds what no request has
confirmed and names an offer; the next request confirms it, so a guest that answers late loses nothing. A process's command line is
sampled only where the create asks. Bounds: the ring covers 90 s in 8 to 64 slots; a sample scans at most 4,096 processes; a command line is at most
256 bytes; an answer at most 512 KiB. The memory guard's walk of the workload reads at most 4,096 processes within 500 ms and
then decides on what it saw, so a fork bomb cannot hold the guard; the kernel still ends a process at the limit.

## Hooks

A template's start may declare a `before_checkpoint` and an `after_restore` hook; the agent holds and runs them, and the node decides when
([lifecycle/snapshot-fork.md](../lifecycle/snapshot-fork.md)).

| Part | Behavior |
|---|---|
| Hand-over | `SetHooks` replaces the hooks, with the start's user, directory and environment, on a boot before the start; a snapshot carries them |
| Run | `RunHook` names the point, the reason and `wait_ms`; the hook runs for the smaller of what is left of `wait_ms` and its `timeout_ms`, its own start included, as the start's user, with `AGENTRUN_HOOK` and `AGENTRUN_HOOK_REASON`. A guest runs one hook at a time, the first asked for first; one whose turn does not come within its wait answers `timed_out` |
| Exec | Passes on exit 0; past its time its group gets SIGTERM, then SIGKILL once its leader ended or after 2 s, answering `timed_out` with the last 2,048 bytes of its stderr; the agent keeps the last 8 runs of each hook; an `after_restore` waits at most 60 s |
| HTTP | A `POST` with no body to a path on `127.0.0.1`, or on `::1` where nothing listens there, with `AgentRun-Hook` and `AgentRun-Hook-Reason` headers; passes on 2xx. One that did not pass says what became of it: nobody listens, no answer in time, the status |
| Hold | From the start of `before_checkpoint` the application is closed on purpose, so no liveness check runs and nothing supervised starts again until the `after_restore` that follows has ended. A restore keeps the hold until then; a guest with no `after_restore` is let go by the request, or by the restore. Where neither comes, the hold ends 600 s after the hook's time. An older `after_restore` that ends does not end the hold of a newer capture |
| Sync and async | A sync run answers its outcome; an async run answers `started` and its outcome goes to the report |
| Keys | A run is kept by its key with the restore it ran in: a request under the key of a run in the same restore takes its answer; a key from before the restore runs the hook again |

The agent refuses a set that breaks the points' rules (an async hook that aborts, an async `before_checkpoint`, an `after_restore` over
60 s, `on_expiry_abort` on anything but an aborting `before_checkpoint`). A hook takes no lifecycle thread and no ordinary job: it has two places of
its own, on every connection.

## Files, watches and forwards

| Operation | Behavior |
|---|---|
| `OpenTransfer` | An upload into a file or a download of it, as raw frames under credit; regular files and devices only |
| `StatFile` | Metadata of one path |
| `WatchFiles` | What changes in a file, a directory, or with `recursive` a whole tree, over inotify; at most 65,536 entries a watch; a watch ends with its connection |
| Port forward | The line protocol on port 1025 ([contracts/guest-wire.md](../contracts/guest-wire.md#port-forwarding)) |

| Transfer item | Upload | Download |
|---|---|---|
| Belongs to | The sandbox, under the open's idempotency key | Its connection |
| Bytes | `FileInput` never past the agent's credit | `FileOutput` never past the host's credit |
| Credit | Raised by each byte written, in `FileCredit` | The open's window, then the host's `FileCredit` |
| End | `TransferEnded` (bytes, SHA-256 if asked) or `TransferFailed` | The same, behind the last bytes |
| After a lost connection | An open with the same key takes it over from the offset the agent holds; one after its end answers `UploadCompleted` (the last 256 keys) | A new open from the offset the client holds |

The reader applies `FileInput` and `FileCredit` in frame order and never waits for a disk; one blocking job at a time writes an upload's
queue and grants credit as it writes, so a frozen or slow filesystem stalls that upload alone. `in_place` writes as bytes arrive;
`atomic` writes `.<name>.agentrun-upload.<id>` beside the target and renames it over the target after the last byte, keeping the
replaced file's owner, and its mode unless the open names one. The target is what a link names, not the link. An upload that ends in any other way leaves no
file. A client that gives an upload up says so (`EndTransfer`), and its place and its file go at once. At the cap of open transfers, an open reclaims the upload without a connection longest. **No transfer
calls `fsync`.**

**A watch** is of the path that the request names, a link at its end followed, and it stands in the directory that holds it: a file that an
editor replaces, or a directory that is removed and made again, stays watched. It ends with that directory. No link in the tree is followed.

| Watch item | Rule |
|---|---|
| Order | Events of one watch come in the kernel's order; writes that follow each other and are read together are told once |
| A new directory | Watched first and read then; what is in it is told as `created`, once |
| A move | `renamed` names the old path. Where the new one is in the watch, it follows as `created`, with everything in it |
| A directory that leaves | Its own event covers what it holds; `rm -r` removes, and so tells, each entry |
| Lost events (the kernel's queue overflowed, or a filesystem in the tree was unmounted) | The tree is read again and compared with the record: what is new, gone or differs in inode, size or time is told. Something told before may be told again |
| The bound | A larger tree is refused. In one that grows past it, a new entry is still told and not recorded, and a new directory is not looked into; the agent's log says so once |
| A slow peer | Each event waits for its place in the data lane, so the kernel's queue fills, and the comparison finds what it lost |
| Not seen | A write through a shared mapping; a filesystem that is mounted in the tree after the watch began |

**A connection's writer.** One writer task owns a connection's write side and serves four bounded lanes in this order:

| Lane | Carries | Bound and rule |
|---|---|---|
| Control | What the connection's reader answers itself: the handshake, refusals | The reader reads on only with room for its answers; without any for 5 s the peer has stopped reading, and the connection is dropped |
| Credit | Grants of credit, of uploads and of processes' input | At most one mark for each; the writer turns a mark into a frame of the latest credit when it writes it, so many grants cost one frame. None goes before the answer that names its upload or process |
| Data | Answers, process output, watch events | 256 slots and a byte budget; a producer reserves both before it builds a frame and waits for them, so a slow peer slows its producers |
| File | Downloads' bytes | 16 slots and a byte budget of its own, so a download moves only when nothing else waits and never takes the room answers need |

The writer keeps the connection from going silent with a keepalive. A peer that ended its side still gets its answers, its processes' output and its downloads: it
can grant no more, so they come as fast as it reads, each frame within 15 s. Upload frames below 16 KiB are gathered into one
buffer before a write; a download reads one 256 KiB chunk at a time, and only as far as the host's credit allows. The
reader's frame buffer is reused and never zeroed. Evidence (sandbox-lab): a file moves 660 MiB/s up and 929 MiB/s down at about 2.1 vCPU seconds a GiB on a shared host
([provenance.md](../provenance.md#measurements), M-11).

## Workspaces

A workspace is an overlay over a base directory that a sandbox writes into at `/workspace`, whose changes are diffed, committed or
dropped as a whole. Its upper is on the ext4 disk under the root's overlay (an overlay takes no upper on an overlay), under a directory
that is root's alone. The agent opens the base once, without following a link, and keeps the descriptor as the overlay's lower. One
operation at a time holds a workspace; every other answers busy at once, retryable. A commit unmounts the overlay and walks the upper and
the base by descriptor with `O_NOFOLLOW` (an entry swapped for a link fails the commit), keeps each entry's owner, clears setuid and
setgid, copies no extended attribute, and honours both whiteout forms; at most 128 directories deep. A diff is an OCI image layer of the
upper (an uncompressed tar in name order with whiteouts and PAX records), streamed as `ResponseData` of 256 KiB; one of more than 16 MiB, which
a client would have to hold whole, is refused. A commit ends the workspace; one that fails mounts the overlay again, and the workspace
stands with what it has changed. A guest has at most 64 workspaces. A starting agent clears
what an earlier boot left; a restore runs the same agent on. `create_workspace`, `diff_workspace`, `commit_workspace` and
`delete_workspace` of the SDK, and `agentrun workspace`, ask for them.

## Lifecycle work

| Request | What the agent does |
|---|---|
| `QuiesceGuest` | Freezes every writable non-virtual filesystem with `FIFREEZE`, outermost first; for an overlay root it freezes the disk at `/run/agentrun-storage/root` |
| `ThawGuest` | Thaws in reverse order; idempotent; a failed thaw stays tracked. **A freeze outlives the connection that took it** |
| `HoldWorkload` | Stops the workload and writes back the mounts at the given paths (at most 64), all within the request's budget: it lets no process start, waits until those that start are placed, leaves the workload's cgroup itself, freezes that cgroup, waits until it reads frozen, then runs `syncfs` on each path. It answers the paths it wrote back. What fails or overruns undoes it all: the workload runs, and the error says which step it was. A repeat while it holds syncs again and answers the same. **A hold outlives the connection that took it** |
| `ReleaseWorkload` | Lets a held workload run, as the first `MountNfs` after a restore does, or 60 s after a restore that brings no mount: thaws the cgroup, enters it again, lets processes start. Answers whether a hold stood; a release that fails stays owed and may be asked again |
| `ReclaimGuest` | Runs the given steps in order, each bounded: `sync`, `drop_caches`, `compact_memory`, `fstrim` (one range of a writable filesystem at a time, not the scratch disks, stopping at its budget with a cursor), `stop_reclaim` (wire 1.3); one at a time. `stop_reclaim` stops the reclaim (it writes `N` to the reclaim module's `enabled`, or `off` to the context's `kdamonds/0/state`) and answers once its kernel thread has ended (the module's `kdamond_pid` or the context's `kdamonds/0/pid` reads -1); a thread that still runs fails the step. It sets the floor to the file pages at the stop and holds the reclaim stopped until the next reseed, whatever the file pages do; the reseed releases the hold with one relaxed store. It answers `unsupported` where no reclaim runs. A step past its budget answers `timed_out`. Only a startup build sends `stop_reclaim`; the node's configuration refuses it in any step list |
| Filesystem requests | Wait for virtio-fs tags and mount or unmount them |
| `MountBlock`, `UnmountBlock` | A scratch disk ([node/mounts.md](../node/mounts.md#scratch-disks)) |
| `WriteBackBlock` (wire 1.5) | Writes the filesystem of one mounted scratch disk back to its device while every program runs on; nothing is frozen and no other filesystem is written back. The call is counted in the disk's entry and the lock of the disk table goes, so a list, a mount or an unmount of another disk never waits for it. The agent opens the disk's path, resolved inside the tenant's tree, and compares the device of what is there with the disk's: another filesystem mounted over the path answers `conflict` ("has another filesystem mounted over its path"), and nothing is written back. Then `syncfs` on that descriptor, on the request's own thread. For each disk at most one write-back runs: a call that comes meanwhile waits for it and then takes part in one that begins after it came, never in the running one, which began earlier and may miss what the caller wrote since; calls that wait together share that next one. A disk that is not mounted answers `not_found`. An unmount of the disk takes no new write-back and waits for those of the disk, 10 s at most, then answers `conflict` ("is busy: it is being written back") and the disk stays mounted: a write-back that hangs in a slow disk holds no capture. Its class is its own ([contracts/guest-wire.md](../contracts/guest-wire.md#requests)); a disk version is cut after its answer ([node/disks/versions.md](../node/disks/versions.md#the-cut-of-a-running-disk)) |
| `MountNfs`, `UnmountNfs`, `PlaceNfsPlaceholders` | Live mounts and their placeholders ([node/mounts.md](../node/mounts.md#live-mounts)) |
| `MountToolkits`, `MountExport` | Toolkits and exports ([node/toolkits-and-exports.md](../node/toolkits-and-exports.md)) |

### Resize

| Request | What the agent does |
|---|---|
| `SetOnlineVcpus` | Brings online CPUs to `count` (1 to 32): onlines the lowest offline or offlines the highest online, one at a time, never CPU 0, reading the online mask again after each write, at most 10 s a write on a thread of its own |
| `SetOnlineMemory` | Waits (every 5 ms, at most 10 s) until `plugged_mib` of plugged memory is online: `System RAM (virtio_mem)` ranges of `/proc/iomem`, which lie one level down, inside the range of the device that plugs them, each in memory blocks whose `state` under `/sys/devices/system/memory` reads `online` (the kernel names a range when it adds its block, before the block's pages count to `MemTotal`; a guest whose block size does not read is asked its map alone). It then commits every `System RAM` range, the plugged ones included, to the DAMON context it runs (a context the pacer stopped has its regions written and starts again over them), raises `/dev/shm` to a quarter of the memory now (never lowers it; a size the command line named stays), and writes `memory.max` of `user` again, and in a sentry guest its `memory.high`. `/run` keeps its 64 MiB and `/tmp` is a directory of the disk |

The host's cap on a resizable VM's vCPU threads bounds its CPU, so root in the guest gains nothing by onlining CPUs itself; a guest can
use only the memory its VMM plugged ([lifecycle/resize.md](../lifecycle/resize.md)).

## Readiness

A VMM process that runs is not a ready sandbox. The node's gate:

1. Connects to the VMM's vsock socket and sends `CONNECT 1024`; between attempts it waits one eighth of the time already waited,
between 1 ms and 2 ms.

2. Sends `Hello` (with the restore seed on a restore) and reads `HelloAck` and `Ready`; a connection the agent accepted and did not
answer in time is retried on a fresh connection with the same seed, inside the boot budget.

3. Compares the root evidence in `Ready` with the specification: transport, device, writability, DAX, and for an overlay the EROFS
read-only and each layer device in order.

4. Requires a bound VM generation device on Firecracker, and on Cloud Hypervisor for a Linux or Windows guest (macOS has no
driver for one): the directory `/sys/bus/platform/drivers/vmgenid` holds a link to a device, any entry other than `module`.

5. On a restore, requires `Ready` to name the seed's machine ID.

6. With virtio-fs devices, waits for and mounts them.

An Android guest that booted is ready later: once its run's egress is open, the node runs the Android readiness check until it
passes ([Android mode](#android-mode)).

| Timeout | Default |
|---|---|
| The whole wait, after a boot and after a restore | `lifecycle.guest_answer_timeout_secs` (30); a firmware guest's is `vmm.cloud_hv.guest_boot_timeout_secs`; never past its start's deadline |
| One connect and exchange | 5 s |
| Longest gap between attempts | 2 ms; 100 ms for the management port of a firmware guest, whose system boots for tens of seconds |

A caller's deadline and cancellation bound the wait. **An answer the guest gave disqualifies it; a guest that never answered is
inconclusive, never lost**, and the error says its last reason. A refusal the guest marks retryable is no answer yet, and so is one frame that breaks the wire: the
next connection may be answered. Every other refusal is final, and the start ends at once. The node's perf log records the connect and the handshake apart, the connects tried and the agent's own
marks.

## The SDK daemon

A template whose start sets `envd: true` runs the pinned upstream E2B daemon ([contracts/e2b-facade.md](../contracts/e2b-facade.md)),
version 0.8.0, at `/run/agentrun-tools/bin/envd`, port 49983.

**Which daemon.** A node keeps the list of the releases it was tested with, by version and upstream commit, beside the code that speaks to
the daemon. A tools release names both for an image that holds the daemon, and the node checks them before it fetches a byte of the image;
its own SDK drive it checks at its start. The list holds 0.8.0 and 0.5.28, the release before it: 0.5.28 keeps about 5 KiB of memory for each command
a sandbox ever ran, adds the variables of an update to the ones it has instead of replacing them, and needs more of an image, so a new tools release
names 0.8.0. The upstream releases after it wake an idle guest three times as often (0.14.0). A new release goes into the list first, then the nodes with that list are rolled out, then a
tools release names it. An old one stays in the list as long as a checkpoint may name it.

**Admission.** A start that asks for the daemon is refused before any work of its guest:

| What the node finds | Answer |
|---|---|
| The tools image the guest boots (for a checkpoint: the one it was booted from) holds no daemon | `node_infeasible`: another node's drive may hold one, so placement goes on |
| The daemon of that image is not in the list | `unsupported_combination`, naming what was found and what the node runs |
| The node file gives the node no network process (`network.ingress.listen`), which alone serves the SDK's calls | `unsupported_combination`; a network process that is down at the moment refuses nothing |

1. The node gives the agent the metadata document (`ServeMetadata`) on the connection of each start of the daemon. The agent answers
`PUT /latest/api/token` and `GET /` for `169.254.169.254:80` (`instanceID`, `envID`, empty `address`, `accessTokenHash`: the SHA-512
of the credential) from a port of the guest's loopback the kernel picks; two programs on the root of the guest's
hierarchy (`cgroup/connect4` and, for a socket that serves both families and names the address as `::ffff:169.254.169.254`, `cgroup/connect6`) rewrite a
connect to the address into a connect to that port, so the agent holds no socket on port 80 (which would refuse a
tenant's wildcard bind) and the guest needs no NIC to reach it. Any process of the guest may connect there: the agent holds at most 8
connections, ends the oldest for a ninth, and gives each 2 s from its accept to the end of its answer.

2. The node starts the daemon by name as `/run/agentrun-tools/bin/sh -c "{ echo $$ >/sys/fs/cgroup/user/sdk/cgroup.procs; } 2>/dev/null; exec /run/agentrun-tools/bin/envd -port 49983 -cgroup-root /run/agentrun-tools >/dev/null"`. The shell moves itself into the daemon's cgroup before it becomes the daemon, so SDK commands and terminals are born there and count to `user`. The cgroup root names a directory that is no cgroup file system, so the daemon manages none: by its own rules it writes `memory.max` and `memory.high` into `user` from the memory it finds at its start, which a later resize leaves behind, and runs terminals in a group outside `user`. It starts with `PATH` set to the base path (the daemon's fallback for SDK processes), `oom_score_adj` −900, supervised with a liveness (`GET /health` on port 49983, which answers 204 without a credential; every 10 s, timeout 2 s, the first after 10 s, ending it after 3 failures) and no restart;
the name finds a daemon a restored guest already runs.

3. The node posts `/init` through the agent's forward (waiting for the port inside the guest) for up to 10 s, with the credential (32
random bytes per sandbox, kept in the node's row across resumes and rollbacks, never in a wire record), the template user and directory,
and **the sandbox's whole map of variables**: the one this start delivered, else the one the agent holds, which the node reads first. A
daemon whose variables the node does not know gets no open route. The request carries no timestamp. A session that breaks before the
daemon answered is made once more with the same launch key, so the agent answers the daemon it started already.

4. A `204` opens the sandbox's SDK route at its next epoch ([node/network/ingress.md](../node/network/ingress.md#the-sdk-route)).

5. The session that started the daemon goes on as its watch: an agent connection attached to the daemon's execution, in the epoll set that
watches every VMM's exit; no thread is held per daemon. After a restart of the node every running sandbox's daemon is watched again.

**What a checkpoint says of the daemon.** A guest's memory holds the daemon as a running program, with its credential, its variables and its
metadata document. The record of a checkpoint with memory states, from the row at the capture and under the sandbox's lock, the daemon's
phase, its execution and whether the guest held variables that the daemon had not taken. A daemon that was ready and lacked nothing is
*complete*. A published root does not carry this, so a restore from the origin brings the daemon up again.

| Start | What the node does with the daemon |
|---|---|
| Boot, or a resume from a disk pause | All steps above |
| Create or fork child from a checkpoint, with variables of its own | All steps; the start by name finds the daemon that runs. The sandbox has a credential of its own, so `/init` is owed in any case |
| Create from a checkpoint without variables of its own | The same, but where the daemon is complete the node does not read the variables, and `/init` carries none: the daemon keeps what it has |
| Resume or rollback in the same tenancy, daemon complete | Nothing before the answer: the row that commits the run opens the route at its next epoch, and the watch attaches afterwards. A daemon that is gone after all is replaced |
| Resume or rollback where the daemon is not complete | All steps |

**Beside the application.** Where a boot, or a resume from a disk pause, starts both the template's application and the daemon, the two start at the
same time, the daemon on a thread of its own; the start waits for both. The application's failure is told first and does not wait for the daemon's bound.

**Rest.** The daemon looks at the guest's ports every second, for a feature nothing here uses, and its runtime has timers of its own: natively it wakes
18 to 23 times a second while it does nothing. Every call from outside the guest reaches it through the agent's forward, so the agent stops it with
the cgroup freezer of `user/sdk` 5 s after the last forward to its port ended, and lets it go on before the next one dials.

| Rule | Reason |
|---|---|
| At a forward: count it, write `0` to `cgroup.freeze`, then dial | The kernel takes a connection for a stopped listener: a dial that came first would succeed and then wait |
| It rests only as the one process of its cgroup and with no directory watch (`inotify` in its `/proc/<pid>/fdinfo`) | A command, a terminal and what a command left behind run on beside it; a stopped daemon's watch would lose events. Where one keeps it awake it is looked at again after 5 s |
| No liveness check while it rests, and no rest during a check | A stopped daemon answers nothing, and that is no failure |
| `0` again at every end of the daemon, before every start and before a signal a client asks for | It can be killed while it rests, and the cgroup stays stopped: the next daemon would stop in its first shell |
| A capture takes it as it is | The agent's record of it is in the same memory. The first call of a restored guest wakes it |

A program of the guest that connects to port 49983 itself waits until the next call from outside. A process stopped this way looks like a sleeping one
(state `S`); `cgroup.events` of the group says `frozen 1`. A guest whose kernel refuses the freezer runs its daemon through.

**Replacement.** A daemon that ended (its own exit, or its liveness's) is replaced a step at a time, each a due of the sandbox in one table
that 4 workers take from:

| Step | Rule |
|---|---|
| Close the route | In one commit of the row; from then on a request waits or is refused at the owner |
| Wait for the owner's word that nothing is left on it (`SdkClosed`) | A due of its own, not a worker's wait. Without the word no daemon starts: a new one takes any caller until it is initialized. The close is stated again every 5 s |
| Start exactly one daemon, give it the same credential and the whole map, and watch it | Up to 3 starts of a daemon that ends at once; a failure, or a daemon that ends within 10 s, comes back after 1 s to 30 s |
| Open the route at the next epoch | In one commit under the sandbox's lock, which checks that the run, the daemon and the variables are the ones the replacement worked with. Where only the variables moved on, the daemon is given them again |

A sandbox that is busy, or inside an operation that may end in the same run (a snapshot, a pause that a hook aborts, a resize), keeps what is due of
it for a moment later. A due of a later run stands over an earlier run's. At most half of the workers serve sandboxes whose last step took more than
2 s, so a guest that hangs holds up no other daemon.

A create whose daemon does not come up fails; a restore keeps its sandbox and leaves the route closed until a replacement is ready. Meanwhile the
environment's status says `envd_pending`: the daemon takes the whole map before its route opens, so an update need not wait for it.

## Android mode

The Android runtime is a Redroid userspace under the agent, on x86_64 Firecracker nodes of their own, from the Android kernel recipe. The qualified
userspaces are Redroid `15.0.0_64only` and `16.0.0_64only` (Android 15 and 16), which the operator supplies as an OCI layout pinned by digest
(16.0.0: `sha256:7b1e389bd15f37af3bcd06138f5b2ffa7cfba4332bd5ef54c53e99c2f160a15b`).

**The ashmem change** (`CONFIG_MEMFD_ASHMEM_COMPAT`, depending on `MEMFD_CREATE` and `SHMEM`; 64-bit only, no compat translation): `memfd_create`
marks its inode (`SHMEM_F_MEMFD`, `0x40000000`), and shmem's `unlocked_ioctl` answers the ashmem ioctls on a marked file only (`-ENOTTY` otherwise):
`SET_NAME` and `SET_SIZE` answer `-EINVAL`; `GET_NAME` answers the name without its `memfd:` prefix; `GET_SIZE` answers `i_size`; `GET_PROT_MASK` and
`SET_PROT_MASK` map to seals (removing write adds `F_SEAL_FUTURE_WRITE`); `PIN` answers not purged, `UNPIN` does nothing, `GET_PIN_STATUS` answers
pinned; `PURGE_ALL_CACHES` needs `CAP_SYS_ADMIN`; `GET_FILE_ID` answers the inode number.

**The binder change.** Android freezes the binder of an application that it stops, by a process ID of its own PID namespace, and the
driver compares it with IDs of the first namespace: it finds nobody, and Android then turns its freezer off, or it finds another
process. A service that is frozen so is never thawed, and Android's system server dies over and over while `sys.boot_completed` stays
set. With the change, `BINDER_FREEZE` and `BINDER_GET_FROZEN_INFO` look the process up once in the caller's namespace, hold it for the
call and compare tasks; an ID of no process stays `-EINVAL`, and a caller in the first namespace sees no difference.
`CONFIG_ANDROID_BINDER_FREEZE_VPID` has no prompt and is on with the driver, so a node reads from the configuration that the change is
in. Evidence (sandbox-lab): 1 of about 23 startup snapshots had its composer frozen so. The patch has not been built in this
repository yet.

**The recipe's options** (6.18 only, without the address space switcher): `ANDROID_BINDER_IPC`, `ANDROID_BINDERFS`,
`ANDROID_BINDER_DEVICES="binder,hwbinder,vndbinder"`; `DMABUF_HEAPS`, `DMABUF_HEAPS_SYSTEM`, `SW_SYNC`, `BLK_DEV_WRITE_MOUNTED`; `NET_CLS_ACT`,
`NET_CLS_BPF`, `NET_ACT_BPF`, `NET_SCH_INGRESS` and the netfilter matches, targets, sockets, TPROXY, conntrack netlink and the diag options netd needs;
`RTC_CLASS`, `RTC_HCTOSYS`, the RTC interfaces and `RTC_DRV_TEST`; `INPUT_UINPUT`; `QUOTA`, `QUOTACTL`, `QFMT_V2`; `MEMFD_ASHMEM_COMPAT`; and
`PSI_DEFAULT_DISABLED` off. A node refuses an Android kernel whose configuration lacks `ANDROID_BINDERFS`,
`ANDROID_BINDER_FREEZE_VPID`, `MEMFD_ASHMEM_COMPAT` or `BLK_DEV_WRITE_MOUNTED`.

| Part | Behavior |
|---|---|
| Boot | The node adds `agentrun_android=1`. After it enters `user`, the agent starts `agentrun-agent --android-init`, which runs Android's `/init` as PID 1 of new mount, UTS, IPC, cgroup and PID namespaces, with the guest's cgroup2 mount out of its view and `PATH=/system/bin:/system/xbin` as its whole environment. Android's init starts with the fixed arguments `qemu=1 androidboot.hardware=redroid androidboot.use_memfd=1 androidboot.selinux=permissive androidboot.redroid_gpu_mode=guest androidboot.redroid_width=720 androidboot.redroid_height=1280 androidboot.redroid_dpi=240 androidboot.redroid_fps=30`, then, where the guest has IPv4 and an IPv4 resolver, `androidboot.redroid_net_ndns=1` and `androidboot.redroid_net_dns1=<resolver>`: Android's static network takes no IPv6 one. `/run/agentrun-agent/android-init.pid` holds the init's PID and when it started, since a PID alone names another process later. The agent's collector empties the file and logs the exit code or the signal when Android's init ends; nothing starts it again |
| Properties | Before Android's init starts, a copy of the image's `/system/build.prop` in the agent's own directory (mode `0600`) is laid over the file, in Android's mount namespace alone: two lines, then the image's own, so what the image sets itself wins, there or in a later property file. `service.sf.prime_shader_cache=0`: the composer compiles its shaders when a picture needs them, not ahead at each start at a real-time priority. `ro.hardware.egl`: the OpenGL driver that the image's own script takes, `angle` where `libEGL_angle.so` lies in `/vendor/lib64/egl` or `/system/lib64`, else `swiftshader` where `libEGL_swiftshader.so` does, else no line; the script sets it a stage of the boot after the first process that needs it. An image without the file starts no Android. Evidence (sandbox-lab): with one CPU a create took 11.1 s where it had taken 19.9 s |
| Network | Android shares the guest's network namespace; the agent's channel is vsock, which Android's routing does not reach. Android sets its IPv4 up from the link's address. That setup clears the link's addresses and turns IPv6 off and on again, so the readiness check gives back, once, what it took: the gateways' permanent neighbours, the IPv6 address and the IPv6 default route, as a route that a router advertised. A guest without IPv4 starts with `/vendor/bin/ipconfigstore` covered: of no address it would make a static network on which Android's boot fails over and over |
| Readiness | `agentrun-agent --android-ready` passes when Android reports `sys.boot_completed=1`, its services `SurfaceFlinger`, `input` and `activity` are registered and, with a network, its table for the link holds a default route. The property alone says nothing of the services: it stays set when Android's system server is gone. Without IPv4 it waits until Android has turned IPv6 on again, gives the network back, sends one router solicitation from `::`, and passes once Android has the route: the node's advertisement names its resolver. `--android-ready [--for-ms N]` polls every 250 ms for a window of 10 s by default and exits 0 ready, 1 not ready yet, 2 when Android's init has not been running for a 5 s grace (a boot that will never complete), 3 when the check failed. The node runs it over and over, each time for 10 s, until it passes, for 180 s and no longer than the start's own deadline. On 2 and 3 it fails the start at once, and so it does when the VMM ends. A restore, a fork and a resume wait for nothing: Android had booted when it was captured. A startup build looks once more right before its capture, with `--android-serving`, one look at the three services within 15 s: whatever is not a clean yes fails the build, retryable, and nothing is captured |
| Commands | `agentrun-agent --android-exec -- PROGRAM` (`agentrun sandbox exec --android`, and `pty --android`) runs in Android's namespaces with the environment Android's init gives its services: its own, then the exports of `/init.environ.rc` and of `/data/system/environ/classpath`, the last value of a name winning. A command without it runs in the agent's namespaces, where files are read and written too. It answers the program's exit code, or 128 and the signal; one that cannot run answers as `--env-exec` does |

What an operator makes and sets for such guests is in [android.md](android.md).

The profile admits cold create, restore, startup and memory checkpoints, pause, local resume, automatic pause (which stays on its node
with no archive delay, whatever the tenant's archive policy) and fork, commands, files, forwards and PTYs. It refuses disk snapshots, template publication, warm starts, resize,
mounts and data disks, a template start, replicas, archive and moves (the sandbox does not survive the loss of its node), rollback, a named
POSIX user, the public environment APIs, 32-bit images and GPU rendering; a refusal answers `unsupported_combination`, before any
operation is written, from capabilities the node registers.

## Invariants

1. The agent serves only peer CID 2.

2. A process belongs to the sandbox, not to a connection.

3. The reader never waits on work, and lifecycle work has caps of its own: a thaw runs while ordinary work waits for the filesystems it
releases. A hello's seed is the one piece the reader does itself.

4. Every child is born on a thread that lives as long as the agent.

5. A leader stays unreaped until its output drains.

6. Lifecycle answers are never remembered.

7. A restored guest takes its seed (a clock and a machine ID) before it is ready, once for each seed.

8. The agent moves itself into the workload cgroup before any child exists.

9. An OOM kill marks a leader only while the leader is unreaped.

## Failures

| Failure | Behavior |
|---|---|
| Malformed frame or length | `invalid_request`, then the connection closes |
| A cap is full | `resource_exhausted`, retryable; nothing started |
| A workspace is asked for while another operation or a sandbox holds it | `conflict`, retryable; nothing changed |
| A peer stops reading its control frames | The connection is dropped |
| Spawn fails before a child exists | Not remembered: `invalid_request` (program missing or not executable), `resource_exhausted` (short of processes, descriptors or memory), `internal` (any other step) |
| A child may exist but its outcome is unknown | The key stays `indeterminate` for the sandbox's life |
| A connection ends | Its processes and uploads run on; its watches and downloads end |
| Root evidence differs from the specification; no seed taken; no VM generation device | Not ready; the start fails |
| A workload process passes the limit of `user` | The kernel reclaims in `user`, then ends a process; the agent is never ended |
| A sentry guest's workload reaches the soft limit | The sentry's memory watch ends one tenant process; where the kernel's OOM killer acts first, it ends the whole sentry, and the agent ends every execution and session in it with exit code 137 ([sentry/integration.md](../sentry/integration.md#templates-snapshots-and-failures)) |
| The guest cannot make the workload cgroup | The agent exits; the guest does not start |
| The SDK daemon does not initialize on a create | The create fails |

## Limits

| Limit | Note |
|---|---|
| A descendant that calls `setsid` leaves its group and escapes a group kill | Known |
| A workspace's overlay is in the guest's own mount namespace, so a guest user who knows its ID reaches its view as the base allows; no confined process has a Landlock ruleset | Known |
| The agent runs in `user`, so it waits in reclaim while the workload is at the limit | Known |
| A file on the overlay root reaches the disk at writeback, not at its `fsync` (`volatile`) | By design: a host reset ends the guest |
| An exec's median round trip: 666 µs as root, 910 µs as a user, 891 µs hardened, 2,555 µs sandboxed (bubblewrap's namespaces about 1.1 ms, its mounts 0.28 ms) | Evidence (sandbox-lab), shared host bounds ([provenance.md](../provenance.md#measurements), M-15) |
