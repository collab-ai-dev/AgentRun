# The sentry

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | `agentrun-sentry`, the user-space kernel every tenant process of a sentry guest runs in, and its address space switcher and OCI runtime: when a guest runs it, its parts, the document map of this area, the order to rebuild it from an empty repository, what it serves and what it passes to the guest kernel, its invariants and its limits |
| Owner area | sentry |
| Depends on | [sentry/switcher.md](switcher.md), [sentry/architecture.md](architecture.md), [sentry/integration.md](integration.md), [sentry/gates.md](gates.md), [guest/boot-contract.md](../guest/boot-contract.md#kernel), [implementation/milestones.md](../implementation/milestones.md) |

The sentry is a user-space kernel: each thread of a tenant process is one of the sentry's threads, which enters an application address
space and comes back at each system call, fault, exception and signal. It runs on the **address space switcher**, a patch of the guest
kernel. Every tenant process of a sentry guest runs in it; the guest kernel still schedules threads, holds pages, runs filesystems and the
network stack, and decides every file right with the tenant's identity. This area is written so that a team can build the sentry, its
switcher and its OCI runtime from an empty repository, with no access to the source it describes.

## When a guest runs it

**Only a template's start puts a guest in the sentry**: its `sentry` field, with `sentry_options` beside it
([control-plane/templates.md](../control-plane/templates.md#registration)). No node setting does. Each option is a switch, off by default but
`landlock_file_rules`, `tenant_root` and the four of the sockets, which are on:

| Option | What it does |
|---|---|
| `cpu_mitigations` | False: the guest boots `mitigations=off` |
| `indirect_branch_barrier` | Requires `cpu_mitigations`. The sentry sets `PR_SET_SPECULATION_CTRL(PR_SPEC_INDIRECT_BRANCH, PR_SPEC_FORCE_DISABLE)` on itself before its first thread and refuses to start if the kernel refuses |
| `user_namespace` | The sentry joins a user namespace the agent makes, in which the tenant's IDs 0 to 65535 map to a range of the guest's IDs |
| `landlock_file_rules` | False: no Landlock rule of a file; the Landlock scopes and the refusal of devices stay |
| `tenant_root` | False: the tenant is one user, the start's, with no capability, and the sentry runs as that user with no capability of its own |
| `randomize_kstack_offset`, `init_on_alloc` | The guest kernel's hardenings of its stack offset and of each allocation |
| `multicast`, `urgent_data`, `congestion_control`, `socket_timestamps` | False: the sentry offers its tenants none of it, and its filter refuses itself the calls ([network-and-ipc.md](network-and-ipc.md#what-a-start-closes)) |
| `network_namespaces_max` | The most network namespaces at once beside the guest's first, 0 to 64 (64); with 0 none is made |

The control plane refuses options without `sentry: true` and a barrier without `cpu_mitigations`. The options reach the sentry through the
guest's kernel words ([integration.md](integration.md#registration-and-tools-releases)). The agent starts the sentry at boot when the
tenant has root, and at the tenant's first execution, as that user, when it has none
([integration.md](integration.md#the-tenant-with-no-root)). The node refuses a sentry start on any backend or guest but an x86_64 Linux
guest of Firecracker or Cloud Hypervisor, where the tools drive carries no sentry, or where the pinned kernel names another switcher
revision than the drive's sentry ([integration.md](integration.md#the-node)). **Nothing falls back to a run outside the sentry.**

| Part | What it does |
|---|---|
| Address space switcher | A guest kernel patch: a device that makes application address spaces and runs a thread in one, entered through the thread's shared page, until its next system call, fault, exception or signal ([switcher.md](switcher.md), [switcher-kernel.md](switcher-kernel.md)) |
| `agentrun-sentry` | The user-space kernel ([architecture.md](architecture.md)). Built with fat LTO and `opt-level` 3, line tables and symbols kept; jemalloc as its allocator |
| Control channel | A Unix socket the launcher binds and passes; a peer of the launcher's own user only ([confinement.md](confinement.md#control-channel)) |
| The agent | Starts the sentry and drives it ([integration.md](integration.md#the-agent)); it runs outside the sentry |
| `agentrun-sentry-oci` | An OCI runtime with runc's command line, one sentry per container ([oci.md](oci.md)) |

## Workloads

The target is an agent's environment, not every Linux program: gVisor's coverage, less what that environment does not use. These
programs must run, as root, as an ordinary user, and as the one user of a tenant with no root, on Firecracker and on Cloud Hypervisor
guests:

| Group | Programs |
|---|---|
| Shell and tools | `bash`, busybox, coreutils, `grep`, `sed`, `find`, `tar`, `gzip`, `rg`, `curl` |
| Version control | `git`, over HTTPS and SSH |
| Languages and packages | `python3` and `pip`, `node` with `npm` and `pnpm`, `gcc` and `make`, `cargo` and `rustc`, `go` |
| System packages | `apt-get` and `dpkg`, as root |
| Agents | The Claude Code and Codex command lines, and their bubblewrap sandboxes |
| Servers | PostgreSQL, MariaDB, Redis, nginx, Mosquitto, Kafka, Gitea, each with a checking client |
| Volumes and trees | Files on NFS and FUSE volumes (virtio-fs among them) through `tar`, `cp`, `sed -i`, SQLite and `git`; an overlay tenant tree |
| Tools that trace | `strace` (with `--seccomp-bpf`), LeakSanitizer, `gdb` attach, `py-spy`: ptrace between the sentry's own processes |
| Also qualified | Chrome's own sandbox (namespaces and a seccomp filter of its renderer), Envoy with HTTP/3, `ping`, Linux AIO users, the five language runtime suites of [gates.md](gates.md) |

systemd as a tenant's init is not qualified.

The call surface was chosen from a trace of these programs: every call, `ioctl` request and pseudo-file a program of the list makes once
must work (the first set, the census's 160 calls); namespaces and mounts for bubblewrap, the other extended attributes, `splice` and
`sendfile` next; then the rest of gVisor's coverage, chosen from the counts of refused calls. The dispatch now names 321 numbers: 298 run a
handler and 22 answer a fixed error ([system-calls.md](system-calls.md)). A call's count says how fast it must be.

**Refused by decision**: single steps, breakpoints in read-only text and hardware watchpoints; `perf`, `bpf`, `perf_event_open`, module
loading and `kexec`; 32-bit and x32 calls; raw IP and packet sockets, `trusted.*` attributes, vsock, MPTCP and `CLONE_NEWTIME`;
`io_uring` (`ENOSYS`); overlayfs, shared mount propagation (`EINVAL`; `MS_SLAVE` is taken and the mount stays private) and
`CAP_NET_ADMIN` over a network namespace a process made, so no docker, podman, buildah, nspawn or slirp4netns inside; real-time and
deadline scheduling (`EPERM`); a tenant's own Landlock rules (`ENOSYS`); `mknod` of a device; `add_key` and `request_key`; zero-copy sends.
Every refusal is an explicit error, never a success that changes nothing.

## Document map

| Page | Holds |
|---|---|
| [switcher.md](switcher.md) | The switcher's interface byte for byte: the device, every request, structure and error, the shared pages, the enter through the page, carried and answered calls, the pages of numbers and sinks, the placeholder, the thread states, the revision rule |
| [switcher-kernel.md](switcher-kernel.md) | How the switcher is built in the guest kernel: hooks, per-task state, the mm switch, the FPU, the enter and exit paths, data movement, the pages of numbers, locks, speculation, the self-tests, the fuzzer's description, the upstream functions the patch repeats |
| [platform.md](platform.md) | The sentry's side of the switcher: address spaces and the spare space, the room of the descriptor table, the enter, copies, results and FPU work that land at the enter, carried calls, held numbers, answers, the pages of numbers and sinks, guarded enters and kicks, the end in a thread's place, an exec's old address space and its sweep, I/O that moves once, thread reuse, the event watcher, file identity |
| [architecture.md](architecture.md) | The core: crates, threads, state objects, a spawn, the run loop, serving a call, tenant seccomp actions, waits and kicks, locks and the lock-order record, bounds of every table, refusals, accounting |
| [system-calls.md](system-calls.md) | How a call reaches a handler, the calls the switcher answers, the argument copies and answers at the thread's return, and the answer of all 321 named numbers and of every other number |
| [memory-and-processes.md](memory-and-processes.md) | Mappings and placement, memory calls, the memory watch, the ELF loader and exec, clone, exit and wait, credentials, namespaces, `prctl`, scheduling, limits, keys, tenant filters |
| [signals-and-time.md](signals-and-time.md) | Signals, frames and restarts, ptrace, clocks, sleeps and timers, CPU time, futexes |
| [files-and-paths.md](files-and-paths.md) | Descriptors, file identity, mount views and their guest mounts, path resolution, opens, path calls |
| [io-and-pseudo-files.md](io-and-pseudo-files.md) | Each file kind's calls, reads and writes, `poll` and `epoll`, `splice` and `sendfile`, AIO, record locks, inotify and `O_ASYNC`, `ioctl` and `fcntl`, `/proc`, `/sys`, `/dev`, terminals |
| [network-and-ipc.md](network-and-ipc.md) | Sockets, peer and sender identity, descriptor passing and files in flight, options, route netlink, network namespaces and the broker, IPC |
| [confinement.md](confinement.md) | The command line, the start, the sentry's own confinement and filter, the control channel, metrics, the log, the watchdog, dumps |
| [integration.md](integration.md) | How the agent drives the sentry, the user namespace and the tenant with no root, and what the control plane and the node check |
| [oci.md](oci.md) | The OCI runtime |
| [gates.md](gates.md) | The regression gate and its parts; the known-failure lists [known-failures/gvisor-syscalls.tsv](known-failures/gvisor-syscalls.tsv) and [known-failures/runtimes.tsv](known-failures/runtimes.tsv) |
| [census-probes.md](census-probes.md) | The census: its harness, notation and the probes of the base set; the workloads list [census/workloads.tsv](census/workloads.tsv) and the known differences [census/known-differences.tsv](census/known-differences.tsv) |
| [census-probes-call-arguments.md](census-probes-call-arguments.md), [census-probes-subsystem-arguments.md](census-probes-subsystem-arguments.md) | The probes that hold each call's argument checks to the guest kernel's answers |
| [census-probes-kernel-rules.md](census-probes-kernel-rules.md), [census-probes-files.md](census-probes-files.md) | The probes of the kernel's rules (credentials, races, faults, CPU time) and of the sentry's own file and descriptor paths |
| [census-probes-mount-rules.md](census-probes-mount-rules.md), [census-probes-remote-files.md](census-probes-remote-files.md) | The matrix of mount rules and its static check; NFS, FUSE and overlay |
| [census-probes-outside.md](census-probes-outside.md) | The probes that start sentries of their own and look at them from outside |
| [costs.md](costs.md) | Cost rules, measured costs, every parameter with the measurement that chose it, what was measured and not taken; the comparison's cases in [bench-cases.toml](bench-cases.toml) |
| [decisions/sentry.md](../decisions/sentry.md) | Each decision and its reason, the switcher's revisions, what was tried and not kept, and the difficulties |

## Rebuild order

The sentry is milestone M10 of [implementation/milestones.md](../implementation/milestones.md). Inside it, build in this order; each step
ends when its exit holds, and nothing later is started on a step that does not.

| Step | Build | Exit |
|---|---|---|
| S1 The interface crate | The switcher's structures, constants and encodings ([switcher.md](switcher.md)) with layout assertions | Every size and offset asserted on every host |
| S2 The switcher, first form | The device with `REVISION` answering 30 from the start (the interface is fixed), `CREATE` with and without a vDSO, `MMAP`, `MPROTECT`, `MUNMAP`, `MADVISE`, `MREMAP`, `READ`, `WRITE`, `STAT`, `CLONE`, `ATOMIC`, `IO`, `SET_EXE`, `HANDLE`, `FPU_GET`/`FPU_SET`, `KICK`, `TASK_STATE`, `PLACEHOLDER`, `OPEN_STATX` and the path requests; `ATTACH`, `BIND`, the thread's shared pages and their `mmap`, and the enter through the thread's page with its text, owner and filter checks, which is the only way into an application; the request call `0x21535002` with the same checks and its 14 requests, which run the handlers above ([switcher.md](switcher.md#requests-through-the-page)): from S4 on, a tenant thread's memory, I/O and path requests go through it; the exits into the page and the FPU swap ([switcher-kernel.md](switcher-kernel.md#entry-and-exit-glue)). The first form answers `EINVAL` to an enter whose page holds a result copy count above 0, an armed call or a nonzero FPU operation, and acts on no other fast-path field. The sentry's start requires `REVISION` 30, a spare space from `CREATE`, `PLACEHOLDER`, and `IO`, `SET_EXE`, `ATOMIC`, `HANDLE` and `PATH_STATX` answering other than `ENOTTY`, so S4 needs all of these | The 12 self-test programs other than `page`, and `page` with the word `first-form` (the groups that need no part of S9: [switcher-kernel.md](switcher-kernel.md#what-each-test-needs)), pass on a default kernel and on a KASAN and lockdep kernel; the runner takes the same 13 results. The word `first-form` is the design's: it lets the first form be judged before the fast path exists |
| S3 The core over a test host | The two interfaces, the state objects, the run loop, waits and wakes, the dispatch with every number answering `ENOSYS`, the lock-order record ([architecture.md](architecture.md)) | Unit tests on the test host: a spawn through its checks to the hand-off of its job (the test host's spawn drops the job, and the spawn answers `EAGAIN`); a call served by the dispatch with its registers set in a thread's context; each exit handed to the exit handler; a kick, a wait and a wake; the wake model of [architecture.md](architecture.md#waiting-waking-and-interruption) passes. No S3 test loads a program: the loader is S4 |
| S4 Processes and memory | The command line's launcher (`--exec` with `--bind`, `--uid`, `--gid`, `--cwd`; `--confine` comes in S8, the sentry runs without it until then) and the sentry's own filter, which every start installs whether confined or not ([confinement.md](confinement.md#the-sentrys-filter)); the ELF loader, exec and the old address space of an exec with its three ends (the new program's first wait, the thread's end, the 10 ms sweep, whose timer the first thread holds with `--exec`: [platform.md](platform.md#an-execs-old-address-space)), the mapping record, clone, exit and wait, credentials, namespaces, `prctl`, scheduling, limits, keys and tenant seccomp filters ([memory-and-processes.md](memory-and-processes.md)) | A static program runs in the sentry on the switcher; fork, exec and wait of a shell: `/bin/sh -c 'echo a \| cat; exit 3'` prints `a` and the sentry exits 3. The `--exec` program is process 2 of the first PID namespace (not an init); orphans go to the sentry's own process 1. A fork's child of a parent that writes its pages after the fork frees the copies within 20 ms of its exec |
| S5 Files and the view | Descriptors, the view and its guest mounts, path walks with the rule that no guest lookup follows a link, opens and path calls, file identity ([files-and-paths.md](files-and-paths.md)) | A shell runs coreutils on a real root: each of `ls -la /`, `cp`, `mv`, `rm -r`, `mkdir -p`, `stat` and `find` on a scratch tree prints what it prints natively; the descriptor and path tests |
| S6 Signals, time, futexes | Delivery, frames, restarts, timers, the futex table, ptrace ([signals-and-time.md](signals-and-time.md)) | gVisor's signal, timer, futex and ptrace binaries, run unconfined with the build that traps refused calls ([gates.md](gates.md#the-gates-acceptance-rules)) |
| S7 I/O, pseudo files, network, IPC | [io-and-pseudo-files.md](io-and-pseudo-files.md), [network-and-ipc.md](network-and-ipc.md) | gVisor's full run unconfined with the trapping build: the harness starts the sentry with the gate's binds and no `--confine` ([gates.md](gates.md#gvisors-syscall-tests)). The pass rule is the gate's, against the known-failure list plus an unconfined list whose every entry fails with `ENODEV` of a tenant `tmpfs` or `ramfs` (or of `fsconfig` create), or with `ENOENT` of an inotify watch of `/proc` or `/sys`, the reason written on its line: an unconfined sentry has no scratch tmpfs and no mount namespace of its own. S8 drops that list |
| S8 Confinement and control | The start's confinement (`--confine`), the user namespace and the tenant with no root, the control channel and the end-wait thread (which takes the sweep's timer in control mode), the memory watch, the agent's driving ([confinement.md](confinement.md), [integration.md](integration.md)) | gVisor's full run confined against the plain known-failure list; the census of every workload but `obs-oci-probe` and `oci-spec-probe` (the two that need the OCI runtime), judged by its comparison; both runs of the dispatch fuzzer, 600 s each, the census's own on a new seed and the fuzz workload alone on the default seed ([gates.md](gates.md#the-fuzzers)); the census of a tenant with no root; the gate's `agent-drills` part; and a drill of the memory watch: the four loads of the drill "A memory limit" of [oci.md](oci.md#the-drills), each in a sentry that the agent's start makes in a cgroup2 with that `memory.max` and `memory.high` a sixteenth below it, passing when the agent hears one `EndedForMemory` before each ended process's `Exited`, the sentry runs on, and the guest's log holds no kernel OOM kill. The memory drill under the agent is the design's: the census guest mounts no cgroup2, so no census workload reaches the watch |
| S9 The fast path | Kernel: argument and result copies, the FPU frame operation, carried calls with their least count, answers, the waiter page and `FUTEX_TABLE`, the pages of numbers with their file answers, sinks and answer counts. Sentry: the argument-copy descriptors and the reads of copies, deferred results and FPU work, carried calls with held numbers and the placeholder, published answers and the futex waiter count, the pages of numbers, the room of the descriptor table, thread reuse ([platform.md](platform.md)) | The self-tests in full and a syzkaller run by the rule of [gates.md](gates.md#the-fuzzers); the gate passes in full but for `obs-oci-probe` and `oci-spec-probe`, which need the OCI runtime of S10; and the [cost exit](#the-cost-exit) holds |
| S10 The OCI runtime | [oci.md](oci.md) | The census's `obs-oci-probe` and `oci-spec-probe`; every drill of [oci.md](oci.md#the-drills) (the eight of the harness guest, and the node drill once a node boots a sentry guest); and the gate in full, its census parts with every workload |

A step builds early, in their final form and with their tests, the calls of later steps that the programs of its exit make (a shell of S4 needs pipes, `dup2`, `rt_sigaction` and a `SIGCHLD` frame; gVisor's binaries of S6 need pipes, `poll`, eventfds and reads of `/proc/self`); the later step then adds the rest of its area.

### The cost exit

sandbox-lab set no numeric bound on its costs: each change was judged by an A/B in one boot against the build before it. A rebuild has
no build before it, so S9 ends when one run of the performance comparison of
[implementation/benchmarks.md](../implementation/benchmarks.md#sentry-performance-comparison), on the guest shape it names and with every
arm measured in that run's one boot (a rebuild has no kept baseline: [costs.md](costs.md#measurement-rules), rule 1), meets the three
rules below. Each bound is sandbox-lab's value at switcher revision 30, in parentheses, plus 10 % (a design goal, not measured). Each case
a rule names must finish in the sentry arm; a case that fails there fails the exit.

1. **Calibration**, each case's sentry time over the same run's native time: a null call at most 7.57 (6.88), `stat` 3.72 (3.38), an
open and close 4.83 (4.39), a fork and exec (`lat_proc exec`) 1.31 (1.19) (M-266). The base is the same boot's native, so no error of
another boot enters.

2. **Group means**, the geometric mean of each group over the case set of
[costs.md](costs.md#the-measured-state-at-revision-30), against the run's native: micro at most 2.00 (1.82), file 1.12 (1.02), server
1.24 (1.13), workload 1.73 (1.57), concurrency 2.38 (2.16), oversubscribe 2.22 (2.02), nas 1.13 (1.03), overlay 1.54 (1.40), start
1.74 (1.58), idle 3.81 (3.46, of memory), gvisor 1.98 (1.80) (M-221, M-267). The group `calls` is not in this rule. The references
are over the kept native of another boot; a group mean moves 0 to 3 % between boots (M-104), inside the 10 %.

3. **The group `calls`**, by each case's time past the run's own native, in ns, against [calls-past-native.tsv](calls-past-native.tsv)
(M-265, M-267):

   1. The median over the 58 cases that the table marks `floor`, taken by name, is at most 604 ns (549).

   2. Each case but the two sleeps is at most its time past native in the table plus the larger of 10 % of that time and 50 ns (the
50 ns: a design goal, not measured; it keeps the bound of the switcher's answers, -18 to 30 ns past native, above the noise and
far below a lost answer, which costs a round trip).

   3. The three sleeps of zero time, `call_nanosleep_0` and `call_clock_nanosleep_0` of `calls` and `gv_sleep_0` of `gvisor`, read
0.90 to 1.10 times native (1.01): a sentry that ends such a sleep at once reads 0.01, which rule 2 cannot catch.

The references are of the lab host of [costs.md](costs.md) (its CPU model and settings); the run's report names its host. After S9 every
change is judged as sandbox-lab judged its own: an A/B of the two builds in one boot, sixteen rounds, eight in each order.

**Bring-up kernels never ship.** A kernel of S2 to S8 answers `REVISION` 30 without the fast path's requests, so nothing tells it apart
from a full one: such kernels serve only the rebuild's own tests, and a tools release carries only a kernel with every request of
revision 30. Every enter, from S2 on, comes through the calling thread's page, and every request a tenant thread makes on the space it
runs goes through the request call, as in the final sentry. The sentry of S4 to S8 leaves each fast-path member of its platform at the
interface's "cannot" default ([platform.md](platform.md#two-interfaces)): it writes no result copy, arms no call, leaves no FPU frame
operation, publishes no answer, maps no page of numbers and no waiter table, and reads no argument copy. A first-form kernel refuses the
first three with `EINVAL`, so a sentry that leaves such work in the page fails at once and loses no result. A thread whose `ATTACH`
fails does not enter: there is no other way in.

The fast path comes last on purpose: every stage of it widened what runs in the guest kernel with tenant arguments, and each landed only
after the plain path was correct ([decisions/sentry.md](../decisions/sentry.md#difficulties)).

## What the sentry serves

**No raw application call reaches the guest kernel's call table**, but `sched_yield`, which takes no argument. The sentry serves each
call on its own state, and reaches the guest kernel only through its own descriptors and the switcher's requests, with arguments it
checked, under its confinement ([system-calls.md](system-calls.md)).

| Area | The sentry's own | What the guest kernel decides |
|---|---|---|
| Identity | Each tenant thread's credentials; user namespaces translate the IDs a process names or reads; root holds sixteen capabilities the sentry honors; a tenant with no root has one user and no capability, and its sentry holds none; a process in a user namespace it made holds every capability over that namespace | Each right of a file operation, with the file identity the serving thread wears (filesystem IDs, groups, effective capabilities within six, which count in the tenant's user namespace only over a file whose owner it maps), ACLs included; a new object's owner and group |
| Files | Opens and path calls from a mount's root or a directory's descriptor with `RESOLVE_BENEATH`, `RESOLVE_NO_XDEV`, `RESOLVE_NO_MAGICLINKS` and `RESOLVE_NO_SYMLINKS`: no lookup of the guest kernel follows a link; a link answers `ELOOP`, the sentry's walk resolves it, and the resolved file's view mount decides; a type check after the open refuses a device; record locks; FIFO waits; `O_ASYNC` events | The file's content and metadata |
| Mounts | Mount namespaces as views; each real view mount of a directory is a guest-kernel mount of its own that the sentry or its broker makes, holding the view's `ro` and `noexec`; a tenant tmpfs is a real tmpfs the broker mounts, so the guest enforces its size | The real mounts' flags and limits |
| Processes | PID namespaces (its own process 1, outside every view, reaps orphans); tenant seccomp filters; ptrace between its own threads; CPU time and usage | Scheduling of the sentry's threads (a tenant thread's nice is never below 0) |
| Memory | Each mapping's record and its placement as the kernel's `mmap_base` puts it; locks as marks; System V shared memory as memfds; the memory watch, which ends a tenant process before the guest's OOM killer would end the sentry ([memory-and-processes.md](memory-and-processes.md#the-memory-watch)) | The pages: application memory lives in switcher address spaces and counts to the sentry's cgroup |
| Signals and time | Queues, actions, stops, restarts; POSIX timers as guest timers that signal the sentry's watcher; CPU-clock timers by the watcher's tick | Clocks |
| Futexes | The queues, sharded by word; the switcher's atomic operation for `FUTEX_WAKE_OP`, robust lists and PI hand-off; no priority inheritance | — |
| IPC | System V IPC and POSIX message queues per IPC namespace | The memfds and eventfds behind them |
| Network | Network namespaces of processes are real ones made by the broker, with a helper that makes their non-Unix sockets; identity of Unix peers and senders; route netlink written anew | Sockets, routing, the deny of the node's own boundary |
| `/proc`, `/sys`, `/dev` | The sentry's own trees and devices, rendered at each read; terminals with the line discipline; the guest's `cpuinfo`, `meminfo`, `stat`, pressure and `/proc/net` texts where they belong | — |
| Keys | A session keyring a thread, held to the keys quota, holding no key | — |

## Invariants

1. No raw application call reaches the guest kernel's call table, but `sched_yield`. A carried call runs the guest's handler on the
sentry's descriptor with arguments the sentry checked. The four file calls the switcher answers and the `write` of a sink run with
the application's own buffer, count and position, which the sentry never sees: the switcher checks the descriptor number (at most
`INT_MAX`) and its number slot (named, unchanged across the take of the file, a regular file not opened `O_PATH`); for a sink it
checks `access_ok` of the buffer and count and clamps the count to `MAX_RW_COUNT`. The guest kernel's own read, seek and stat paths
make every other check, on a file the sentry named.

2. The sentry's own seccomp filter permits calls only from its own text (a `clock_gettime` from its vDSO answers `ENOSYS`), and the
switcher refuses an enter from outside the text that `ATTACH` named.

3. Every tenant process runs in the sentry; nothing falls back outside it.

4. Every right of a file operation on a real object is decided by the guest kernel with the tenant thread's file identity, except
`access()` when the real IDs differ from the filesystem IDs (mode bits, no ACLs) and a hard link by descriptor (the opener rule).

5. A zombie holds no memory, and a parent that reaps a child finds the child's ends of pipes and sockets closed.

6. **Every path call is judged by the view mount of the file it resolves to**: no lookup of the guest kernel follows a link of the view
(a link answers `ELOOP` and the sentry's walk resolves it), and each view mount of a directory is a mount of the guest kernel of its
own, which holds its `ro` and `noexec` however a call names a file; a hard link or a rename across two view mounts answers `EXDEV`; a
rename whose old name has a mount at or below it answers `EBUSY`; a re-open through `/proc/self/fd` never widens to write past a
read-only view mount ([files-and-paths.md](files-and-paths.md#path-resolution), [mount views](files-and-paths.md#mount-views)).

7. A Unix `connect` or send resolves the socket in the view and keys the peer's identity on the resolved socket, so no client is given
another's `SO_PEERCRED`, and the guest kernel follows no tenant link from the sentry's root.

8. Nothing a tenant chooses reaches the guest kernel as a program or a raw message: `SO_ATTACH_FILTER` answers `EPERM` on TCP and
`ENOPROTOOPT` on another socket but a device-event one, which takes it with no effect; `SO_ATTACH_REUSEPORT_CBPF` is taken with no effect; route netlink is written anew
(a change reaches the guest as its header and family, an off-list read retyped); a socket received over `SCM_RIGHTS` must be a kind the
sentry makes; `socketpair` makes Unix pairs only; `MAP_HUGETLB` and `SHM_HUGETLB` are refused; `open_by_handle_at` answers `EPERM`.

9. Each refusal kind of the sentry's own rules (ten kinds) and each call number with no handler is counted (`Metrics`) and logged once: a
number below 1,024 under its own key, every number above under one shared key. The filter allows `restart_syscall` (a stop, a freeze
or a tracer must not kill the sentry in a timed wait) and is installed with `SECCOMP_FILTER_FLAG_TSYNC`.

10. A descriptor number a thread's enter may still name is never free: a closed file's number takes the placeholder until the thread
comes back, so a carried call never reaches another file.

## Limits

| Limit | Note |
|---|---|
| `PTRACE_SINGLESTEP` answers `EIO`; a write into read-only private text fails | The owner's decision |
| A path with a link anywhere but right below `/` or at its end takes the sentry's walk: several requests in place of one | No lookup of the guest kernel follows a link of the view ([files-and-paths.md](files-and-paths.md#path-resolution)) |
| `smaps` counts every mapped page resident and private; `mincore` answers every page resident on a traced thread, or for a call whose kinds of files may signal a file with `O_ASYNC` | The sentry cannot read an application address space's page tables |
| `fspick` and `mount_setattr` answer `ENOSYS` | libmount falls back to `mount` |
| `NETLINK_SOCK_DIAG` answers `EPROTONOSUPPORT`; a process-made network namespace has no `/proc/net` | `ss` reads `/proc/net` |
| `SIGEV_THREAD` notification of message queues answers `EOPNOTSUPP` | Needs a netlink socket of the kernel's queues |
| A PI mutex whose owner dies without a robust entry leaves its waiters asleep | Rare; no priority inheritance |
| Every user of a sandbox shares the sentry's hard `RLIMIT_SIGPENDING` for every POSIX timer, every `ITIMER_REAL`, the tick's timer and the signal of asynchronous I/O: a user that fills it makes another's `timer_create`, first `alarm` or first `setitimer(ITIMER_REAL)` answer `EAGAIN` | The owner's decision: the sentry takes no privilege to raise the hard limit ([signals-and-time.md](signals-and-time.md#the-timer-quota)) |
| What a plain Kubernetes node needs to run pods in the sentry: its kernel with the switcher, `aspace=on`, `ia32_emulation=off` and `oops=panic`; the two binaries; containerd's runtime handler and a RuntimeClass | Open: production runs no Kubernetes in a sentry guest (the owner) ([oci.md](oci.md#where-it-runs)) |
| The known differences of each area page | Stated there |
