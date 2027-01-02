# Sentry architecture

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The internal structure of `agentrun-sentry`: its crates and the platform boundary, the test host, the thread model, the state objects and their ownership, the bounds of its tables, a spawn, the run loop, serving a system call, the tenant's seccomp actions, waits, wakes, interrupts and kicks, the end in a thread's place, the locks and the lock-order record, the refusal model, accounting, call metrics, CPU time and change notification |
| Owner area | sentry |
| Depends on | [sentry/README.md](README.md), [sentry/platform.md](platform.md), [sentry/signals-and-time.md](signals-and-time.md), [sentry/memory-and-processes.md](memory-and-processes.md), [sentry/confinement.md](confinement.md), [decisions/sentry.md](../decisions/sentry.md), [provenance.md](../provenance.md) |

[README.md](README.md) states what the sentry serves and its contracts with the agent; this page states how its core is built.
[platform.md](platform.md) holds the switcher side, [confinement.md](confinement.md) the start, the sentry's own confinement, its
log and its watchdog. The decisions behind each choice are in [decisions/sentry.md](../decisions/sentry.md).

## Crates and the platform boundary

| Crate | Holds | Reaches | Unsafe code | Rust lines without tests |
|---|---|---|---|---|
| `agentrun-sentry-kernel` | Every Linux semantic the sentry serves: tasks, signals, memory records, the view, descriptors, IPC, `/proc`, terminals, futexes, ptrace; the run loop and the dispatch; the lock-order record, the call metrics, the refusal counts, the log and the watchdog's check | `agentrun-aspace-sys`; `ahash` (the maps that a call looks up: the table, the futex and record-lock shards, epoll sets, the FIFOs, the PID namespaces' IDs), `crossbeam-utils` (the cache lines of the futex and record-lock shards and of the move counters), `memchr` (the scan of a path) | None: the crate denies unsafe code. It reaches the guest kernel only through two interfaces, so its unit tests run on any host, macOS included | About 61,800 |
| `agentrun-sentry` | The binary: start, confinement, the filter, the control server, the worker pool, the wait for the first process's end, the memory watch, and the Linux implementations of the two interfaces | `agentrun-sentry-kernel`, `agentrun-sentry-control`, `agentrun-sentry-memory` and `agentrun-aspace-sys`; `libc`, `rustix`, the allocator | Only in the modules that call the kernel directly (the copy routines, the mount attribute call, the network namespace broker, the platform, the confinement), each opted in visibly | About 11,400 |
| `agentrun-sentry-control` | The control channel's schema, its client, the dump tool, an `.eh_frame` unwinder, a symbol demangler, the metric families, the index of running sentries, the broker's protocol | Nothing | None | About 3,500 |
| `agentrun-sentry-memory` | The rules that end a process before the guest kernel's OOM killer does: one look at a memory cgroup, the judgment from one look to the next, the choice of a process, the soft limit below a hard limit. The rules make no call and allocate nothing. Beside them, the charge of a program's loadable segments to the caller's cgroup, which a launcher makes for the sentry's binary before it enters the workload's cgroup | `rustix` on Linux, for `posix_fadvise(WILLNEED)` of each loadable segment | None | About 400 |
| `agentrun-sentry-oci` | The OCI runtime ([oci.md](oci.md)) | The control and memory crates; the error stack, the metrics encoder, the allocator; `serde`, `serde_json`, `snafu`, `rustix`, `nix` | Two Linux modules, opted in visibly | About 6,400 |
| `agentrun-sentry-fuzz` | The dispatch fuzzer, a program that runs as a process inside the sentry ([gates.md](gates.md)) | The allocator; `libc` | One module | About 700 |
| `agentrun-aspace-sys` | The switcher's raw interface: request numbers, structures, the shared page, exit reasons, with layout assertions that run on every host | Nothing | None: definitions only | About 700 |

**The sentry stands apart.** The seven crates live in the workspace's `sentry` domain and name each other by relative path. They
reach no other AgentRun crate but five: the allocator, the error stack and its derive macro, and the metrics encoder and its derive
macro. The rule covers every kind of dependency, direct or through another crate, test dependencies included. A dependency check
fails the build on any other name, and that list only shrinks: a new need moves into the sentry's directory. Only the OCI runtime
uses the error stack and the metrics encoder; the three binaries use the allocator. The rest of AgentRun reaches the sentry through
two crates: `agentrun-sentry-control`, whose frames the agent speaks, and `agentrun-sentry-memory`, whose rules the Linux agent's own
memory guard shares. So a team can build, test and release the sentry on its own.

**Every dependency needs a reason.** The kernel crate and the binary run in every guest that has the sentry, so each crate they
reach enters every guest's memory. The kernel crate keeps the standard library's mutex and hash map except where a table is sharded
or looked up at every call ([Cache lines](#cache-lines)).

**Build features** exist for test guests only; a release build compiles none of them.

| Feature | Effect |
|---|---|
| `lock-order` | The lock-order record ([The lock-order record](#the-lock-order-record)) |
| `trace-calls` | One line on standard error at the start and at the end of every call: `agentrun-sentry-trace: <pid> <tid> > <nr> <rdi> <rsi> <rdx> <r10>` and `agentrun-sentry-trace: <pid> <tid> < <nr> <result> <microseconds>`. The result is hexadecimal, or `-<errno>`. The arguments are hexadecimal too. `futex` and `clock_gettime` print only their end, and only when one takes 100 ms or longer. No call is answered inside the guest kernel, so every one has its lines |
| `report-refusals` | One line on standard error for each call that answers `EPERM` or `EACCES`: `agentrun-sentry-refusal: <pid> <nr> <rdi> <rsi> <errno>` |
| `watchdog-probe` | Three call numbers far past the table (`0x5e0001` to `0x5e0003`): the first keeps its thread in the sentry for the seconds its first argument names (at most 600), in sleeps of 100 ms that mark no wait; the second overflows the thread's stack in the sentry's code; the third panics |
| `report-refused-calls` (binary only) | A call the sentry's own filter refuses is reported instead of ending the sentry at once |

### What the core uses of the two interfaces

The two interfaces are `Space` (one application address space) and `Host` (the guest kernel as the sentry sees it). Their full
method list and their Linux implementation are in [platform.md](platform.md#two-interfaces). The core (the state objects, the run
loop, waits, kicks and accounting) uses only the methods below, so the core can be built and tested over a test host before the
Linux platform exists.

Shared types: `Errno(i32)`; `SysResult<T = u64> = Result<T, Errno>`; `Regs`, 20 `u64` fields in the order `r15`, `r14`, `r13`,
`r12`, `rbp`, `rbx`, `r11`, `r10`, `r9`, `r8`, `rax`, `rcx`, `rdx`, `rsi`, `rdi`, `rip`, `rflags`, `rsp`, `fsbase`, `gsbase`;
`PollEntry {fd: i32, events: i16, revents: i16}`; `FileIdentity {fsuid: u32, fsgid: u32, groups: Vec<u32>, caps: u64}` (the
effective capabilities, within the sentry's own); `Usage {user_ns, sys_ns, maxrss_kb, voluntary_switches, involuntary_switches}`,
all `u64`.

| `Space` method | Signature | Contract |
|---|---|---|
| Enter | `enter(&self, regs: &mut Regs) -> SysResult<Exit>` | Runs the calling thread in the space until it exits. An error is a refused enter |
| Kick | `kick(&self, tid: i32) -> SysResult<()>` | Makes host thread `tid` return from its enter. `EAGAIN` while the thread is not inside; `ESRCH` for a thread that ended |
| Answers | `answers(&self, on: bool) -> bool` | Turns the calling thread's published answers on or off. False while the thread has nothing to turn yet: the caller asks again. Default: true, since a space that publishes nothing has nothing to turn and the caller must not ask again at each enter |
| Publish | `publish(&self, nr: u64, answer: Option<Answer>) -> bool` | Publishes how the switcher answers call `nr` with no exit; `None` takes the answer back. Default: false |
| Carried call | `call_done(&self) -> Option<SysResult<u64>>`, `cancel_call(&self)` | The answer of the call the last enter ran, once; take back a call no enter ran. Defaults: `None`, nothing |
| Deferred work | `flush_writes(&self) -> SysResult<()>`, `drop_copied(&self)`, `defer_fpu(&self, op: FrameFpu) -> bool`, `take_fpu(&self) -> Option<FrameFpu>` | Write now what waited for the enter; forget the argument copies; leave the FPU part of a signal frame for the next enter (false: the caller makes it with the host's FPU calls); take back the FPU part of a frame that no enter made. Defaults: success, nothing, false, `None` |
| Memory | `read(&self, addr: u64, buf: &mut [u8]) -> SysResult<()>`, `write(&self, addr: u64, buf: &[u8]) -> SysResult<()>`, `copied_bytes(&self, addr: u64, buf: &mut [u8]) -> bool`, `copied_string(&self, addr: u64, out: &mut Vec<u8>) -> bool`, `defer_write(&self, addr: u64, bytes: &[u8]) -> bool` | All bytes or an error. The two copy methods answer false where the switcher copied nothing: the caller reads the memory. A deferred write lands at the thread's next enter; false means the caller writes now |
| Counts | `stat(&self) -> SysResult<(u64, u64)>` | Resident and swapped pages |
| Identity | `id(&self) -> usize` | The key of the space's private futexes. No two live spaces share one |

`Exit` is `Syscall {nr: u64}`, `Fault {signo: u32, code: i32, trap: u32, addr: u64, error: u64}`, `Signal`, `Kick`,
`CallFailed {errno: i32}`, `CallShort {count: u64}`, `CallNotRun` or `FrameFailed`. `Answer` is `Value(i64)`, `Yield`, `Futex` or
`File`. `TaskSleep` is `Running`, `Interruptible`, `Killable`, `Uninterruptible` or `Other`. A space with no memory, which each
request answers `ESRCH`, stands for the space of a process that ended.

| `Host` method | Signature | Contract |
|---|---|---|
| Space | `create_space(&self) -> SysResult<Arc<dyn Space>>` | A new, empty address space |
| Threads | `spawn(&self, f: Box<dyn FnOnce() + Send>) -> SysResult<()>`, `spawn_tenant(&self, f: Box<dyn FnOnce(bool) + Send>) -> SysResult<()>`, `gettid(&self) -> i32` | A plain sentry thread; a tenant thread, whose job learns whether its host thread is new (true) or served another tenant thread before (false). The default of `spawn_tenant` is `spawn` with true |
| Park | `park(&self, word: &AtomicU32, expected: u32, timeout_ns: Option<u64>)`, `unpark(&self, word: &AtomicU32)` | Sleep while the word holds `expected`: the guest kernel compares the word under its own lock before the thread sleeps. The call ends at an unpark, at the timeout or at a signal, and tells the caller none of them: the caller looks again |
| Poll | `poll(&self, fds: &mut [PollEntry], timeout_ns: Option<u64>) -> SysResult<usize>` | An empty set is a sleep; the sentry's filter refuses `nanosleep`, so every sleep of the sentry's own is this call |
| Descriptors | `eventfd(&self, initial: u32, semaphore: bool) -> SysResult<i32>`, `pipe2(&self, packet: bool) -> SysResult<(i32, i32)>`, `read`, `write` (`(fd, buf) -> SysResult<usize>`), `close(&self, fd: i32)` | The wake eventfd, the exit pipes of pidfds |
| Timers | `timerfd_create(&self, clock: u32) -> SysResult<i32>`, `timerfd_settime(&self, fd: i32, flags: u32, new: [i64; 4]) -> SysResult<[i64; 4]>` | The sweep of old address spaces. Each array is a `struct itimerspec`: interval seconds, interval nanoseconds, value seconds, value nanoseconds; the answer is the old setting |
| Time | `clock_gettime(&self, clock: u32) -> SysResult<(i64, i64)>`, `set_timer_slack(&self, ns: u64) -> SysResult<()>`, `cycles(&self) -> u64` | Seconds and nanoseconds; the time stamp counter, default 0 |
| Identity | `wear(&self, id: Option<&FileIdentity>) -> SysResult<()>`, `one_user(&self) -> Option<&FileIdentity>` | `None` wears the sentry's own identity. After an error the thread's identity is unknown. `one_user` names the tenant's one user where the sentry holds no capability, default `None` |
| FPU | `fpu_size(&self) -> SysResult<usize>`, `fpu_get(&self, buf: &mut [u8]) -> SysResult<()>`, `fpu_set(&self, buf: Option<&[u8]>) -> SysResult<()>`, `xfeatures(&self) -> u64` | The calling thread's application FPU image: its size, a read, a write (`None` resets the state); the feature mask that a signal frame's software area names |
| Usage | `thread_cpu(&self, tid: i32) -> SysResult<(u64, u64)>`, `own_usage(&self) -> SysResult<Usage>`, `answered_io(&self, tid: i32) -> [u64; 4]` | User and system nanoseconds of a sentry thread, 0 for the caller; the caller's usage since it took its tenant thread; the reads, read bytes, writes and write bytes the switcher answered, default zeros |
| Sleep state | `task_sleep(&self, tid: i32) -> TaskSleep` | How a sentry thread sleeps in the guest kernel. Default: `Other` |
| Start values | `launcher_rlimits(&self) -> [(u64, u64); 16]`, `reserved_ranges(&self) -> Vec<(u64, u64)>` | The first limits as (soft, hard); the sentry's own executable ranges as (start, end), the end the first address past the range |

### The test host

A **test host** implements both interfaces in memory, in the kernel crate's test build only. It lets a test drive dispatch, signals
and waits directly:

- **Enter** always answers a kick. **Kick** answers success, and `EINVAL` for a host thread ID of 0 or less.

- **Park** waits on one condition variable of the host for at most 1 ms (or the timeout when it is shorter), after it compared the
word under the condition variable's lock; **unpark** notifies every waiter. Both count their calls, so a test proves that a wake of
a thread that is not asleep makes no host call.

- **Spawn** has three modes: a panic (the default, so a test that starts a thread without saying so fails), a scripted answer (0
or an errno), and real threads that the test joins. A hook that a test sets runs once, at the next spawn, before it answers: the
test looks at the kernel while a clone's new thread is in the table and has not started.

- **Descriptors** come from fixed ranges, one for each kind (an opened file 42, an eventfd 100, an epoll 101, sockets from 500,
POSIX timers from 900, a timerfd 950, memfds from 1,000, pipes from 5,000), so a test names a descriptor without a lookup.

- **Logs** record what the kernel crate asked: opens, closes, flushes, retired numbers, renames, identity changes, nice values,
timer slacks, socket calls, timers. A close hook lets a test look at a lock while a close runs.

- **Scripts** give answers and refusals: the next I/O answers, path answers, bind and connect answers, a failing identity change, a
host of one user, the launcher's limits.

- **Anything else** panics as unimplemented, so a test that reaches an unscripted call fails at once.

- The **test space** keeps application memory as a map of bytes, logs every read and write, faults at a scripted address, keeps the
published answers, the carried calls and the deferred results, and offers the pages of numbers only when a test gives them. It
takes a carried call or the FPU part of a frame only after the test asks it to (else it answers "cannot", as a space with no page
does), and records each carried call with its pass and its least count.

**How a test drives the core.** The test space's enter never runs code, so no test passes the run loop past a kick. A unit test
builds one thread's context over the test host and drives each piece directly:

| Piece | How the test reaches it |
|---|---|
| A call | Set the six argument registers of the context and call the dispatch with the call number ([Serving a system call](#serving-a-system-call), step 4). The test reads the answer and the logs |
| An exit | Hand the exit (a system call, a fault, "call failed" with an errno, "call short" with a count, "call not run", a kick) to the context's exit handler, the code of step 5 of [The run loop](#the-run-loop) |
| A kick, a wait, a wake | Call them on the thread objects from test threads |
| A spawn | Call the spawn with a test host whose spawn answers 0 and runs no job ([Tests](#tests)) |

## Threads

**One tenant thread runs on one sentry thread**, a guest kernel thread of the sentry process. There is no scheduler, no run queue and no
pool that serves calls: a blocking call blocks that thread in the guest kernel, which schedules it with every other thread. A sentry
thread comes from the worker pool, which reuses threads ([platform.md](platform.md#thread-reuse)).

The context of a tenant thread lives on its sentry thread's stack and is never shared ([The thread's context](#the-threads-context)).

The sentry's other threads serve no tenant call. No thread has a name: a named thread calls `prctl(PR_SET_NAME)`, which the
sentry's filter refuses.

| Thread | How many | Stack | What it does |
|---|---|---|---|
| Tenant thread | One for each tenant thread; at most 32 idle ones wait 2 s for reuse | 512 KiB | The run loop |
| First thread | 1 | The process's | With the control channel only: the accept loop. With a command of its own: the wait for the end of that command's process, and the sweep of old address spaces ([platform.md](platform.md#an-execs-old-address-space)) |
| End wait | 1 for the control channel | 64 KiB | Waits for the end of the first process that the channel started. Where the channel is the sentry's only work, it also waits on the sweep's timer and runs each sweep; beside a command the first thread runs the sweep |
| Control connection | 1 reader and 1 writer for each connection; 1 more thread serves the channel beside a command | 256 KiB, 128 KiB, 256 KiB | [confinement.md](confinement.md#control-channel) |
| Console and terminals | 1 that follows the console's size; 1 pump for each terminal the control channel makes | 64 KiB, 128 KiB | [io-and-pseudo-files.md](io-and-pseudo-files.md#terminals) |
| Watcher | 0 or 1, from the first `O_ASYNC` file or timer that needs it | 512 KiB | [platform.md](platform.md#the-asynchronous-event-watcher) |
| Memory watch | 0 or 1, with the control channel, where the cgroup's files open | 128 KiB | Ends a tenant process before the guest's OOM killer does ([memory-and-processes.md](memory-and-processes.md#the-memory-watch)). It hooks into the core at two places: it copies the process list under the table's lock, and it ends its choice through the kill of a process ([The end in a thread's place](#the-end-in-a-threads-place)) |
| Watchdog | 0 or 1, only when the start asks for it | 128 KiB | Runs its check every quarter of its timeout ([confinement.md](confinement.md#the-watchdog)) |
| Later-look thread | At most 1 for each ending process | 512 KiB | Goes on looking for a thread of the process in a killable sleep ([platform.md](platform.md#the-end-in-a-threads-place)) |
| End in a thread's place | 1 for each thread ended in its place | 512 KiB | Makes that thread's end (the same section) |

## State objects

Every object below is shared by reference count. A **sharing slot** is a lock around a reference to a shared, locked value: a thread
takes the sharing slot's lock only to copy the reference, so two threads that share the value (by a `clone` flag) share the inner lock, and an
`unshare` or an exec replaces the reference.

| Object | Holds | Sharing |
|---|---|---|
| Kernel | The host; the first view; the table; the futex queues; the record-lock table; statistics; the sentry's process 1; the boot time; the first namespaces; every sentry-wide registry ([The kernel object](#the-kernel-object)) | One for the sentry |
| Table | Processes and threads in two hash maps; the ID counters ([The table](#the-table)) | Under one lock, held briefly |
| Process | Its state lock; the credentials other processes see; the sharing slots of its address map and signal actions; its pending set; atomics the hot paths read ([The process](#the-process)) | Parent held weakly; children and threads strongly |
| Process state | Everything of a process that changes under its lock ([The process](#the-process)) | Under the process's state lock |
| Thread | Its IDs, its wait and kick words, its masks and pending set, its sharing slots, its credentials, its namespaces, its work word ([The thread](#the-thread)) | Each thread holds its own credentials, as the kernel does |
| Pending | A signal queue under a lock and the same set mirrored in an atomic | The guard stores the atomic (sequentially consistent) when it drops, so the check at each return reads atomics only |
| Filesystem context | The working directory path, its real descriptor and the ID of the view mount the descriptor lies on, the pin of a detached tree it lies in, the count of removed directories last seen by `getcwd`, the umask, the view, the chroot root | Behind a thread's sharing slot; shared by `CLONE_FS` |

### The kernel object

| Field | Form | Meaning |
|---|---|---|
| Host, first view | References | The first view is the mount namespace the launcher's mounts change |
| Table | Lock | [The table](#the-table) |
| Process 1 | Reference | The parent of every spawned process: ID 1, group 1, session 1, root credentials, `comm` `init` |
| Boot time | `u64` | Monotonic nanoseconds at the start |
| Statistics | Atomics and one locked map | Exits by kind, the refused-call map, the refusal counts, processes and threads started, the watchdog's findings ([Accounting](#accounting)) |
| Event listeners | Locked list | Each receives `Started {pid}` and `Exited {pid, status}`; the control channel and the first thread register one |
| Futex queues, record-lock table | Sharded tables | [signals-and-time.md](signals-and-time.md#futexes), [io-and-pseudo-files.md](io-and-pseudo-files.md#record-locks-and-flock) |
| First namespaces | UTS (`sandbox`, domain `(none)`, until the start replaces them with the guest's `uname` names or the command line's), network, IPC, cgroup | Every spawned process shares them |
| Scratch directory, trash list, mount-change lock | Locked descriptor; locked list of paths; a lock with no data | The tenant's `tmpfs` mounts. The mount-change lock is held across a remount's change of the guest kernel's mount and of the view, so two remounts at once leave the two alike. No hot path takes it |
| Unix socket names and paths | Two locked maps to weak references | Listening sockets by name; bound sockets by the path the kernel holds |
| Credential tokens, file tokens | Two locked tables | [network-and-ipc.md](network-and-ipc.md) |
| Watcher | A set-once reference, a start lock, a round counter (odd while a dispatch runs), an "any `O_ASYNC` file" flag, the kinds of the files that have the flag (one byte) | A call reads the reference and the flags with no lock |
| Hangup queue | Locked list of group IDs and a "hangups waiting" flag | [Waiting, waking and interruption](#waiting-waking-and-interruption) |
| devpts, FIFOs, keys, key limits, inotify mirrors, moves | Registries | The moves count renames and mount changes in 16 padded shards by thread ID; a scoped walk compares their sum |
| Removed directories | Atomic count | While it stays, `getcwd` asks the guest kernel nothing |
| AIO events, message queue charges, timer users | Counters | Sentry-wide bounds ([Bounds of the tables](#bounds-of-the-tables)) |
| Change sources | Three | Host name, domain name, every other sysctl ([Change notification](#change-notification)) |
| Sysctl values | Three atomics | `fs.nr_open` 2^20, `vm.max_map_count` 65,530, `fs.mount-max` 100,000 |
| Old address spaces | The sweep | [The old address space of an exec](#the-old-address-space-of-an-exec) |

### The table

The table holds the next ID (2 at the start), a "wrapped" flag, the last ID given (alive or not, which `/proc/loadavg` shows), the
map of processes, the map of threads, and a count of the IDs that a process holds and no thread (a zombie, or a process whose first
thread ended before the others). Process and thread IDs share one space; a spawn uses its process ID as its first thread's ID. Both
maps use a fast non-cryptographic hash, because every signal, wait and futex owner lookup reads them.

**The IDs in use** are the threads, plus the process-only IDs, plus the ended traced threads that a trace keeps for its tracer. The
four methods that insert and remove a process or a thread keep the process-only count.

**A new ID**:

1. If the IDs in use are 65,536 or more, answer none ([Bounds of the tables](#bounds-of-the-tables)).

2. Take the next ID and advance; at 4,000,000 the next ID becomes 2 and the "wrapped" flag is set.

3. Skip an ID a live process or thread holds. Once wrapped, also skip an ID a live process uses as its group or its session; before
the wrap no such ID can come again.

4. Give up after one round of 4,000,000 tries.

Removing a process also tells its controlling terminal when the last member of the terminal's foreground group left.

### The process

| Field | Form | Meaning |
|---|---|---|
| ID | `i32` | Fixed |
| State | Lock | The process state below |
| Credentials | Lock | The first thread's credentials, as other processes' checks see them |
| Address map | Sharing slot | Shared by `CLONE_VM` |
| Signal actions | Sharing slot of 65 actions (index 1 to 64) | Shared by `CLONE_SIGHAND` |
| Pending | Pending | Signals for the process |
| Parent ID | Atomic | `getppid` reads it with no lock; written under the state lock with the parent reference |
| Attention | Atomic flag | True exactly while the process state says "exiting", or names a thread that execs, or holds a stop that is stopping or stopped (not running, not continued). Each change of the end, the exec or the stop computes the flag again from those three fields and stores it (sequentially consistent) under the state lock, before the change interrupts the threads: so the flag clears when the stop ends (at `SIGCONT`), and when the exec's wait for its other threads' end is over (they ended, or the wait failed), before the exec goes on. A thread's look at its signals takes the state lock only when it is set |
| Later-look flag | Atomic flag | Set while a later-look thread goes on looking for a thread of the ending process in a killable sleep ([The end in a thread's place](#the-end-in-a-threads-place)) |
| Timers | Lock, made at the first timer | [signals-and-time.md](signals-and-time.md#posix-timers) |
| Exec count | Atomic | A registration keeps the count it saw; an exec invalidates it |
| `RLIMIT_FSIZE`, soft `RLIMIT_DATA`, soft `RLIMIT_NOFILE` | Three atomics | Every write, every map and every open reads one with no lock |
| Child waiters, tracees, signalfds | Three locked lists | Threads in `wait`; threads this process traces; weak references to its signalfds |
| PID namespace | Reference | The namespace the process is in |
| Credential guard | A lock with no data | [Decisions that take one step](#decisions-that-take-one-step) |

**Process state**, under the state lock:

| Group | Fields |
|---|---|
| Family | Parent (weak), children, threads, the creating thread's ID, the parent's exec count at creation, subreaper |
| Job control | Process group, session, controlling terminal, the stop state (running; stopping with the signal and a count of threads still to stop; stopped; continued), the continue sequence (counts each `SIGCONT` and `SIGKILL`) |
| End | The zombie status, "exiting" with its status, the ID of the thread that execs, "claimed" (one wait took the zombie), "reaped", "held for a tracer", the traced leader, "leader ended", the exit signal (`SIGCHLD`), the parent-death signal, the exit pipe made with the first pidfd |
| Image | `comm`, the executable path and whether its links are resolved, personality, dumpable, the user namespace of the memory, `coredump_filter` (`0x33`) |
| Limits | The 16 rlimits, `oom_score_adj` and its floor |
| Usage | The usage of ended threads (with the largest resident size seen), their four I/O counts, the usage of waited children |
| IPC | The System V undo record |

### The thread

| Field | Form | Meaning |
|---|---|---|
| ID | Atomic | Changed only by an exec from a thread that is not the first, which takes the process's ID |
| Start time | `u64` | `CLOCK_BOOTTIME` nanoseconds at creation |
| Process | Lock around a weak reference |  |
| Park word | Atomic `u32` | Empty 0, notified 1, parked 2, polling 3 |
| Wake eventfd | Set once | Made at the first wait on descriptors |
| Interrupted | Atomic flag | A signal is deliverable or the thread must end |
| Progress word | Atomic `u64` | Bit 0: in its application. Bits 32 to 63: the count of its enters. Only the thread writes it |
| End word | Atomic `u8` | Free 0, held 1 (the thread makes its own end), elsewhere 2 (another thread made it), claiming 3 |
| Last CPU times | Lock around `(user, system)` nanoseconds | [Accounting](#accounting) |
| Waiting | Atomic flag | The thread waits for an event of the tenant |
| Old-space slot | Set once | [The old address space of an exec](#the-old-address-space-of-an-exec) |
| Stop pending | Atomic flag | The process's stop waits for this thread. Written under the state lock |
| `vfork` completion | Locked option | What this thread owes the thread that made it with `CLONE_VFORK`: a flag and the waiter |
| Host thread ID | Atomic | 0 before the thread runs and after it ends |
| Scheduling | Atomic `u64` | Policy (bits 0 to 7), real-time priority (8 to 15), nice (16 to 23), reset-on-fork (24), I/O priority (32 to 47) |
| Timer slack | Three atomics | The slack (50 us at first), the default a slack of 0 restores, the slack the guest kernel holds for the sentry thread |
| Masks | Two atomics | Blocked signals; the signals of an `rt_sigtimedwait` in progress |
| Pending | Pending | Signals for the thread |
| `clear_child_tid`, robust list | Two atomics | Addresses |
| Alternate stack | Lock around `(base, flags, size)` |  |
| Descriptor table, filesystem context | Two sharing slots | Shared by `CLONE_FILES`, `CLONE_FS` |
| Address space | Locked option | The space a kick names |
| PID namespace for children | Locked option | Set by `unshare(CLONE_NEWPID)` or `setns` |
| Session keyring, `comm`, NUMA policy | Locks |  |
| UTS, network, IPC, cgroup namespaces | Locked references | The thread's own, as the kernel keeps them. "In a made network namespace" is an atomic flag, so a socket of the first namespace takes neither the lock nor a reference |
| Alive | Atomic flag | False from the thread's end, or from a clone that failed |
| Exit pipe | Locked option | What the pidfds of `PIDFD_THREAD` of this thread poll, made at the first such open |
| Traces released, exit begun, `RLIMIT_NPROC` exceeded | Three atomic flags | Set under the tracee list's lock; set under the state lock; the next exec checks the limit again |
| I/O counters | Four atomics and a page owner | [Accounting](#accounting) |
| Credentials | Lock, an ID, a generation, an "in a child user namespace" flag | Below |
| Work word | Atomic `u32` | Below |
| Filter allows | Three atomic flags | The thread's filters allow, whatever the arguments: every answered call; every file call; `write` |
| Trace, tenant filter | Two locked options |  |

**The work word** of a thread: the low byte is its seccomp mode (0, 1 strict, 2 filter); bit 8 traced, bit 9 syscall stops, bit 10
`PTRACE_SYSEMU`, bit 11 a ptrace interrupt. Bits 8 to 11 are the trace mask. The three "filter allows" flags are written (release)
**before** the work word, and read after it.

**Credentials**: a change through the credential path gives the thread a new ID from a global counter when anything changed, and
always raises its generation; the leader's change also sets the process's copy. The core compares the generation, not the content,
at each call ([platform.md](platform.md#wearing-a-file-identity)). A change of an effective or file ID, or a capability the old
credentials did not hold, first clears "dumpable" and the parent-death signal under the state lock, then stores the new
credentials: a check that reads the credentials and then the flag never finds new credentials with the old flag. The state lock
comes before a thread's credentials in the lock order, so the change releases the credentials, takes the state lock, and takes the
credentials again. Another thread changes only `no_new_privs` of a thread's credentials and never clears it, so the change keeps
that bit.

**A pending set** coalesces a standard signal (below 32) that is already set; a standard signal always becomes pending, whatever
the queue holds. A real-time signal is refused when the queue holds `min(RLIMIT_SIGPENDING, 16,384)` entries. A take returns the
lowest ready number and clears its bit only when no entry of it is left. A timer's signal always queues.

### The thread's context

| Field | Meaning |
|---|---|
| References | Kernel, thread, process, address space, registers, the view of the thread's filesystem context (only the thread changes it) |
| Call | The number being served, the original `rax` (`u64::MAX` outside a call), a reusable buffer |
| Counts | Calls not yet added to the totals; the call-metrics table and the switches as the thread last read them |
| Result | "`rax` is final"; "the thread ends after this call"; the restart code (512 to 516) of the last call |
| Carried call | Armed; two held descriptor numbers; "serve it yourself"; the standing error; the standing byte count of a call that moved fewer bytes than the application takes whole; the real descriptor of the last call carried with a least count ([platform.md](platform.md#carried-calls)) |
| File kinds | The kinds of the files of the call being served, while a file of the sentry has `O_ASYNC`: 0 for a call that moves no I/O, and every kind when the flag came during the call |
| Answers | Answers enabled; the answers published, as bits: process ID 1, thread ID 2, yield 4, futex 8, file calls 16, a sink's `write` 32 |
| Signals | A saved mask from `rt_sigsuspend` or `pselect`; the tracer's siginfo; the thread's exit code |
| Restart block | None; a sleep (deadline, remaining-time address); a poll (descriptors, count, deadline); a futex wait (address, value, bitset, private, deadline) |
| Identity | Worn: own, a tenant identity, or unknown; the generation worn (`u64::MAX` means "compare at the next call") |
| Paths | Path-walk anchors, and the thread's copy of the visible mount roots with the number of the mount table's state |
| Descriptor cache | 4 slots of recent descriptors, each a weak file reference, valid while its descriptor's **stripe** counts no change. A table has 16 stripes (`fd & 15`). Only a change that takes a file out of a number (a close, a `dup2` onto it) counts: a file that enters a free number changes no cache. A miss takes the slot that holds that number, else the next slot round-robin. A lookup of many descriptors at once (a `poll` set) reads the table in runs of 256 under one hold of the lock each, and uses no slot |
| Host handle | The thread's own counted reference to the host, which the real descriptors this thread opens keep: opens and closes of different threads write no shared count |
| Lock owner | The owner of the POSIX locks of the thread's descriptor table, valid until the thread takes another table |
| Scratch | The epoll event buffer, kept between waits (16 KiB for a wait of 1,024 events) |

### The old address space of an exec

A thread that execs keeps its old address space off the exec's path until the first of three events: its first sleep in a wait of
its new program, its end, or a sweep 10 ms after the exec. [platform.md](platform.md#an-execs-old-address-space) holds the mechanism,
the sweep, its timer and the measurement that chose 10 ms. The core holds the state and two of the three hooks:

| Item | Rule |
|---|---|
| The old-space slot | The thread's field, set once at its first exec that keeps a space: a lock around an optional address space, and the exec's monotonic time in an atomic word (0 for none; an exec at time 0 records 1). The kernel object holds the sweep |
| Every wait | Reads the slot's time word before it sleeps, and lets the space go when the word is not 0 ([Waiting, waking and interruption](#waiting-waking-and-interruption)): one load for a thread that keeps none |
| Every job of a tenant thread | Lets the space go after its body ([A spawn](#a-spawn)) |

The lock makes one of the thread and the sweep the last holder; the teardown runs there with no lock held.

### Decisions that take one step

Three places decide under one lock or in one atomic step what two looks decided wrongly before.

**An exec's credentials.** A process has a credential guard, a lock with no data. An exec takes it after the process's other
threads ended, and holds it over the decision of the new credentials, the dump flag, the commit and the swap of the address map.
An attach (`PTRACE_ATTACH`, `PTRACE_SEIZE`) holds it over its check and the record of the tracer. `process_vm_readv` and
`process_vm_writev` hold it over their check and their copy of the address-map reference. So a check sees the old image's state
or the new one's, never a mix. No holder waits for anything while it holds the guard.

**A failed clone.** A clone that fails after its thread entered the table (a pidfd address that faults, a host thread that does
not start) clears the thread's "alive" flag before it takes the thread out. A caller that found the new ID in that window and
waits for its host thread ID (`sched_getaffinity` and `sched_setaffinity` of that thread, `timer_create` on that thread's CPU
clock) then answers `ESRCH` (the two affinity calls) or `EINVAL` (the timer). Without the flag it yields in a loop for good, where no kill reaches it. The wait for a host thread ID is: return the
ID when it is not 0; return none when "alive" is false; else yield and look again.

**The last close of a real descriptor.** This is the `close` of a descriptor of a regular file. Where the counts already show
another holder, the close makes the flush that the file system makes at each close (where it makes one; the answer of
`flushes_at_close` is kept in the open file after its first read) and answers its error. A close that seems to be the last (one
reference to the open file, one to the real descriptor, no hold of the number) does not decide by those counts: a thread whose
cache holds the number can take the open file until the file drops. The closer copies the reference to the real descriptor, drops
the file, and then tries to take the real descriptor out of its reference count:

1. It is the only owner and no thread holds the number: it discards any close answer an earlier close of that number left,
closes the descriptor, and answers what the guest kernel's close answered (the error of the file system's flush).

2. Otherwise (another thread took the file, a mapping came, or a number hold exists): the guest kernel's close answers this call
nothing, so the closer makes the flush itself where the file system flushes at a close, as the end of every descriptor but the
last does.

A file of a detached tree drops the tree's pin only after the file's answer is read. Evidence (sandbox-lab): historical
measurement. With the two-look form, 3 to 26 of 20,000 closes of a two-thread test left their flush to the other thread and
answered 0 for it ([provenance.md](../provenance.md#measurements), M-152).

### Bounds of the tables

Every table of the sentry that a tenant can grow has a bound, so a tenant fills its own limit and not the sentry's heap. The
values that copy a Linux default keep Linux's error.

| Table | Bound | At the bound |
|---|---|---|
| Tasks: threads, process-only IDs (zombies among them) and ended traced threads held for a tracer | 65,536 | A `clone`, a `fork` and a spawn answer `EAGAIN` |
| IDs | 2 to 3,999,999 | No free ID after one round answers `EAGAIN` |
| IDs of a PID namespace | 1 to 3,999,999; past the top they restart at 300 and skip each in use | A namespace whose process 1 ended takes no new process: `ENOMEM`. A failed clone gives its IDs back |
| Depth of PID namespaces, of user namespaces | 32 levels below the first | `ENOSPC` |
| PID, IPC, UTS and cgroup namespaces that processes made | 1,024 live of each kind | `ENOSPC`. A network namespace is a real one of the guest kernel, which bounds it |
| User namespaces | 1,024 live; and the count a user may make below each ancestor | `ENOSPC` |
| Lines of one ID map | 340 | `EINVAL` |
| Copies of a mount namespace | 1,024 live | `ENOSPC` |
| Mounts of one mount namespace | `fs.mount-max` (100,000) attached; the same number again for its detached trees | `ENOSPC`, and nothing is added |
| Kept options of one filesystem context | One page | `EINVAL` |
| Mapping records of one address map | `vm.max_map_count` (65,530); a change that splits records counts the splits | `ENOMEM` |
| Queued real-time signals of one queue | `min(RLIMIT_SIGPENDING of the target, 16,384)` entries | The sender's call answers `EAGAIN` |
| POSIX timers | 4,096 a process; `RLIMIT_SIGPENDING` a user | `EAGAIN` |
| AIO events of all contexts | 65,536 | `EAGAIN` |
| Record-lock ranges | 16,384 in each of 32 shards; one owner holds at most a quarter of a shard, 4,096 | `ENOLCK` |
| Semaphores of all IPC namespaces together | 1,024,000,000 (`SEMMNS`); one namespace keeps the same bound | `ENOSPC` |
| Bytes of the System V messages of all IPC namespaces together | 524,288,000 (32,000 queues of 16,384 bytes); each message costs its text and 48 bytes | `ENOMEM` |
| POSIX message queues of one IPC namespace | 256 | `ENOSPC`, unless the caller holds `CAP_SYS_RESOURCE` |
| Identities that keep a credential token | 256 in the sender table; 1,024 more that left it and still name their sender to a receive | No error: the oldest leaves; a message still in flight with a token that left both arrives with no identity |
| Files in flight of one user | The sender's `RLIMIT_NOFILE` | A collection of the files no process can receive runs first; then `ETOOMANYREFS` |
| Entries of a `poll` | `min(RLIMIT_NOFILE, 2^20)` | `EINVAL` |
| Strings of an exec | A quarter of the stack limit, at least 128 KiB and at most 2 MiB; each string costs its bytes, its NUL and its 8-byte pointer | `E2BIG` |
| Records of `inotify` watches of `/proc` and `/sys` nodes | One for each watch the guest kernel holds: a record is made only after the guest kernel took the watch, and the records of an instance's `IN_ONESHOT` watches that the guest kernel ended leave at that instance's next watch | The guest kernel's own error at its watch limit |
| Terminal queues | 64 KiB of output; 4,095 bytes of input | A write has no room until a reader takes bytes; an echo with no room is dropped |
| Keys of the refused-call map | 1,025: numbers below 1,024 each, one key for the rest | — |
| Idle worker threads | 32 | A thread that finds 32 waiting ends |

The semaphore and message bounds are counted over all namespaces because each new IPC namespace otherwise brings new room in
the sentry's memory. The lock-owner share exists because the bound is of a shard, not of a user: without it one process fills a
shard and refuses every other process's locks there. The task bound also ends the search for an ID, which runs under the table's
lock.

## A spawn

The control channel's `Spawn` ([confinement.md](confinement.md#control-channel)) makes a process:

1. Credentials: from the user, group and groups; root gets the root capabilities in its effective and permitted sets, and every
bounding set is the root set. Given capability sets are masked by the root set; an effective set outside the permitted, or an
ambient set outside permitted and inheritable, answers `EINVAL`. `no_new_privs` is copied. **Where the sentry runs as the
tenant's one user** (it holds no capability), the user, the group and the sorted set of groups must be that user's, or the
spawn answers `EPERM`; the process then holds no capability in any set, the bounding set included, and has `no_new_privs`.

2. Rlimits: from the first limits ([Constants](#constants)), with each given resource; an index out of range or a soft limit above
the hard answers `EINVAL`.

3. A given classic BPF filter is checked and compiled ([memory-and-processes.md](memory-and-processes.md)).

4. PID namespace: a new child of the first (`ENOSPC` at its bound), the namespace of a named process (`ESRCH`), or the first.

5. Allocate the ID under the table lock (`EAGAIN` at the bound) and enter it in the namespace (`ENOMEM` where the namespace's
process 1 ended).

6. Make an address space, an address map with the sentry's reserved ranges, a descriptor table from the attached descriptors, the
working directory (opened with the sentry's own identity, as a launcher enters it as root; a path that does not open leaves no
descriptor), and a filesystem context with umask `022` unless given (masked with `0777`).

7. Process group and session: its own with `new_session`, else the sentry's process 1's, read under **one** guard (a second lock in
one expression deadlocked).

8. Make the process with process 1 as parent; clamp `oom_score_adj` to -1,000..1,000; with a terminal, make its node, set it as the
controlling terminal, and make the process its session and foreground group.

9. Make the thread with the first namespaces; install the filter (mode 2); enter both in the table and count them as started.

10. Give the job to a sentry thread, with a channel of one answer. The job, in order: marks the identity unknown on a reused thread;
records its host thread ID; prepares the view's read-only and masked paths; resolves a working directory that has no
descriptor yet through the view's own walk; wears the identity; loads the program (the program search below, then the exec).
**Then it answers**: the result of the first of these steps that failed, or success. A job that failed returns after its
answer. A held process then waits for `Release`; a closed gate ends it by `SIGKILL`. Then the job resets the FPU (a failure
ends the process with status 127), emits `Started`, and runs the loop.

11. The caller waits for that answer, with no timeout. A thread that could not start, or a job dropped before it ran (its channel
closes unanswered), answers `EAGAIN`. Any error, the job's or the start's, ends the process with status 127 (no call of it ran),
takes the thread out of the table, and is the spawn's answer: `Spawn` answers the load's errno for a program that does not
load. Success answers the process ID.

**The program search**: an `argv[0]` that is empty or holds `/` loads directly. Otherwise each directory of the **last** `PATH=` of the
environment is tried, an empty element meaning `.`, default `/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin`. `ENOENT`
and `ENOTDIR` go on; `EACCES` is remembered; another error answers. The answer is `EACCES` if one was seen, else `ENOENT`.

A thread made by `clone` inherits the parent's worn identity (unknown on a reused thread), sets its nice when it differs from the
inherited value, and loads the parent's FPU state; a failure ends that thread only. Every job of a tenant thread ends the same way:
after its body, the sentry thread lets the old address space go and stores 0 as the thread's host thread ID, because the sentry thread
can serve another tenant thread next and a reader of the ended thread's time must not read the next one's.

## The run loop

Each tenant thread runs this loop until its thread ends:

1. Store the address space where a kick can find it. Start the count of enters at 0; it is a local of the loop.

2. **Deliver signals** ([signals-and-time.md](signals-and-time.md#delivery)). Delivery first takes the interrupted flag; a thread
whose flag was set reads its end word, and a thread whose end another thread made is ended. If the thread ended, go to step 7.

3. **Guarded enter** ([platform.md](platform.md#guarded-enters-and-kicks)):

   1. Add 1 to the count of enters (32 bits, wrapping). Store the progress word `(count << 32) | 1`, sequentially consistent.

   2. Load the interrupted flag, sequentially consistent. If it is set, store the progress word `count << 32` (sequentially
consistent) and take a kick as the exit, without entering.

   3. Settle the published answers: they are wanted when the work word is 0, or when it is exactly 2 (a filter and nothing else)
and the filter allows every answered call. When that differs from their state, turn them on or off; a `false` from the
space leaves the state for the next enter.

   4. Settle the file answers: a thread that published them and may no longer have them takes them back (work word not 0, unless
it is exactly 2 and the filter allows the four file calls; or the thread is in a child user namespace; or a file with
`O_ASYNC` exists that the I/O of a regular file can make signal). The same for the answer of a sink's `write`, by the work
word and the filter's `write` flag alone.

   5. Enter.

   6. Store the progress word `count << 32` with release order. No load of this thread depends on that store's order: a sender
that still reads "in application" kicks a thread that already left, and the kick answers that.

4. If the interrupted flag is set and another thread made this thread's end, the thread is ended: it serves no exit, whatever
the exit is ([The end in a thread's place](#the-end-in-a-threads-place)). Go to step 7.

5. Handle the exit (the table below), or the refused enter. A refusal of `EINVAL` with `rip` below the user address limit
(2^47 - 4,096) and an `rsp` that is not canonical in 48 bits forces `SIGBUS` with `si_code` 128, address 0 and trap 12, as the
kernel's own return to such a stack faults. Any other refusal ends the process by `SIGSEGV`
([platform.md](platform.md#the-enter)).

6. If the thread ended, go to step 7; else go to step 2.

7. After the loop: unless another thread made its end, a traced thread takes the ptrace exit event. Then the thread's end: add
the uncounted calls to the total and flush the call metrics; take the end word from free to held. A thread whose end word says
"elsewhere" drops its descriptor cache and does nothing more. Otherwise it runs its end
([memory-and-processes.md](memory-and-processes.md)).

| Exit | What the sentry does |
|---|---|
| Any exit but "call failed", "call short" or "call not run", with a carried call done | Take its result and account its I/O |
| Call failed | The errno stands for the answer of the first request; serve the call again with no carry ([platform.md](platform.md#carried-calls)) |
| Call short | The byte count stands for the answer of the first request: the carried call moved fewer bytes than the application takes whole. Serve the call again with no carry |
| Call not run | Serve the call again with no carry. Where the call met a number whose file closed after the dispatch, the sentry's own call takes the file the number holds now or answers `EBADF`, as Linux answers a call that races a `dup2` or a `close` |
| System call | Count it (a thread-local count added to the totals every 256 calls, when the metrics switches are read again); drop the held descriptor numbers unless the call may name one (`read`, `write`, `pread64`, `pwrite64`, `readv`, `writev`, `recvfrom`, `sendto`, `lseek`, `fstat`, `newfstatat`, `getdents64`); then serve it |
| Fault | Trap 14 counts as a fault, others as exceptions; force the signal with `si_code`, address (and `cr2` for trap 14) and error code ([signals-and-time.md](signals-and-time.md)) |
| Frame failed | The process exits by `SIGSEGV` with a core |
| Signal, kick | Count only; the next delivery handles it |

Every exit but a system call and a carried call's three failures sets the original `rax` to `u64::MAX`.

## Serving a system call

1. Record the call number and the original `rax`; store the number in `rax` (kept for a restart until the result lands); clear
"`rax` is final".

2. Settle the identity: one compare of the credentials' generation; a change wears the new file identity first. A failure ends the
process by `SIGKILL`.

3. If the work word is not zero: drop copied arguments if any trace bit is set (a filter alone reads only registers, so the copies
stay); take the ptrace syscall-entry stop if traced; run the tenant's seccomp filter if a mode is set. Each may finish the call.

4. Dispatch. First record the call's file kinds: every kind while no file has `O_ASYNC`; else the kinds of the call's files for a
call that moves I/O, and 0 for any other call. Then one `match` over 320 call numbers
([system-calls.md](system-calls.md)). A number not dispatched answers `ENOSYS`.

5. If the call was carried, return: the next enter runs it.

6. Finish: account I/O; take asynchronous events after a call that moves I/O while an `O_ASYNC` file exists, for the call's file
kinds only; deliver queued terminal hangups; set `rax` to the value or `-errno` unless it is final; record a restart code (512
to 516); take the ptrace syscall-exit stop when the thread was traced at entry, asks syscall stops now, and did not end.

**I/O accounting**: `EBADF` and `EINVAL` count nothing; another error counts a call of 0 bytes. `read`, `pread64`, `readv`, `preadv`
and `preadv2` count as reads; `write`, `pwrite64`, `writev`, `pwritev` and `pwritev2` as writes; `sendfile` and `copy_file_range` as
both. A thread's counters have one writer and use relaxed loads and stores.

**A redo** serves the call again with "serve it yourself" set, then finishes it with the work word read after the dispatch.

**Reading arguments.** A read of application memory first asks the space for the bytes the switcher copied at the exit, then reads
the space; a failure answers `EFAULT`. A string read takes the switcher's copy whole when there is one. Otherwise it reads page by
page into the string's own buffer; the first read is at most 256 bytes, because most strings are short paths. A string longer than
its limit answers `ENAMETOOLONG`; an empty path answers `ENOENT`. A call whose last step writes its result, with nothing to undo
after it, leaves the write to the thread's return to the application when the space can defer it and the thread is not traced: a
range that the application may not write then makes the call answer `EFAULT`, as a write in the sentry does. A traced thread
writes at once, because its tracer reads the result at the exit stop.

### The tenant's seccomp actions

Strict mode (1) allows `read`, `write`, `exit` and `rt_sigreturn`; any other call ends the process by `SIGKILL`. Filter mode (2) runs
the filters on `{nr, arch, rip, args}` ([memory-and-processes.md](memory-and-processes.md)):

| Action | Result |
|---|---|
| `ALLOW`, `LOG` | The call runs |
| `ERRNO` | `rax = -min(data, 4095)` |
| `TRACE` with a tracer that asked `PTRACE_O_TRACESECCOMP` | `rax = -ENOSYS`, then the seccomp event stop; the call ends if the thread is killed or exited or the tracer set the call number below 0; otherwise the filters run again, and a second `TRACE` runs the call |
| `TRACE` with no such tracer, `USER_NOTIF` | `-ENOSYS` |
| `TRAP` | `rax` keeps the call number; force `SIGSYS` with `si_errno` the data, `si_code` `SYS_SECCOMP`, the address `rip`, the call and the architecture |
| `KILL_THREAD` with more than one thread | The thread ends |
| Anything else | The process exits by `SIGSYS` with a core |

## Waiting, waking and interruption

A thread waits with one primitive, **block until a condition holds, a deadline passes or the thread is interrupted**. Its park word has four
states: empty 0, notified 1, parked 2, polling 3. **Every operation on the park word, the interrupted flag and the progress word's
"in application" bit is sequentially consistent** (but the last store of an enter's end, below); a weaker order loses a kick.

| Wait | How |
|---|---|
| No descriptor to watch | Compare-and-set the word from empty to parked (a failure means a wake is pending: go round), then a futex wait on the word for the value parked with the time left; then store empty |
| Descriptors to watch | Make the wake eventfd at the first such wait (a failure answers `ENOMEM`); compare-and-set empty to polling; mark the thread **waiting**; poll the descriptors and the eventfd; clear the mark; read the eventfd when it is readable. A poll error other than `EINTR` ends the wait with that error |
| After any wait | The waiter stores the word empty after a futex wait, after a poll, and after a failed compare-and-set (whose wake it then takes as its own) before it goes round |
| Each round | Check the condition, then the interrupted flag, then the deadline. **Every wait marks the thread waiting** (a relaxed store before it parks or polls, cleared after), so the watchdog never counts a waiting thread as stuck |
| Before each sleep | Let the old address space go ([The old address space of an exec](#the-old-address-space-of-an-exec)): one word read for a thread that keeps none |
| Timed waits | Give the sentry thread the tenant's timer slack first, only when it differs from the slack it has |

The wait answers the condition's value, or one of three ends: interrupted, timeout, or an error.

**Two forms of a deadline.** The primitive takes a flag, **slack**, beside its deadline. A local "timed" mark starts true without
the flag and false with it. At each round's look at the deadline:

1. Before the end: set "timed"; sleep for the time left.

2. At or past the end, "timed" not set, and before the end plus the thread's timer slack: set "timed"; sleep once for 1 ns. The
guest kernel stretches that timeout by the slack that the sentry thread holds, the tenant thread's own, as it stretches every
timer.

3. Otherwise: the timeout.

A wake or a signal in the sleep of step 2 ends it as it ends the kernel's own: the next round finds the condition or the interrupt.
A wait that slept with time left has been timed by that sleep, so a later look past the end ends it with no second slack. Linux arms
these waits' timers with the slack, so a wait whose end passed before it slept still sleeps until the end plus the slack and gives
its CPU up; a program that sleeps zero time to let another thread run counts on that ([costs.md](costs.md#the-timed-waits)).

| Form | Callers |
|---|---|
| With the slack | `nanosleep`, and `clock_nanosleep` on a clock of time (relative and absolute); a futex wait (`FUTEX_WAIT`, `FUTEX_WAIT_BITSET`); `semtimedop`, a zero timeout included; `poll`, `ppoll`, `select` and `pselect6` with a timeout that is not zero (a zero timeout answers after the first look, before any wait); `rt_sigtimedwait` and `io_getevents` with a timeout that is not zero |
| Without | Every wait with no deadline; the epoll waits; the message queue waits; the PI futex locks; a zero timeout of `rt_sigtimedwait` and `io_getevents`; the send and receive timeouts of a socket; the sentry's own pauses before it tries again (a FIFO's open, a blocking `flock`, a full terminal, a record lock that another holder outside the sentry holds) and an exec's wait for its other threads |

**Wake**: make the condition true, then swap the word to notified; a parked waiter gets a futex wake, a polling one an eventfd write, any
other state no call. No order of a wake and a wait leaves the waiter asleep: the waiter's compare-and-set fails after a wake, and a wake
after the compare-and-set finds the state it must end. A model test walks every order, and a 20,000-pass ping-pong runs it.

**The wake model** is a search of every state that one waiter and one waker of one park word reach, each step of either one atomic:

| Actor | Steps, in order |
|---|---|
| Waiter | Look at the condition (true: done). Say: compare-and-set empty to parked (a failure goes to Clear). Sleep: the kernel's compare under its lock, asleep only while the word holds parked. Asleep: only the waker's last step moves it. Clear: store empty, then Look again |
| Waker | Make the condition true. Swap the word to notified, keeping the old value. End the sleep: when the old value was parked and the waiter is asleep, move it to Clear |

The model holds no deadline, no spurious wake and no interrupt. It passes when every state with no next step is "waiter done, waker
ended". The second property, no host call for a wake of a thread that is not asleep, is a test of its own that counts the test host's
park and unpark calls. The pair of the interrupted flag and "in application" is not in the model: the two sequentially consistent
store-then-load pairs of [Interrupt](#waiting-waking-and-interruption) make it safe.

**Clear**: the thread loads the interrupted flag and stores false only when it was set, at the start of signal delivery and in the stop
loop, before it loads any signal state; senders store their state before they interrupt. The clear of a set flag is a sequentially
consistent store, a full barrier: a thread reads its end word only after it.

**Interrupt**: set the interrupted flag (sequentially consistent), wake, then leave the address space: while the thread is in its
application, kick it ([platform.md](platform.md#guarded-enters-and-kicks)). The entering thread stores "in application" then reads the
flag; the interrupter stores the flag then reads "in application": both sequentially consistent, so one of them sees the other.
**A kick never gives up.** Each interrupted wait answers its call's restart code ([signals-and-time.md](signals-and-time.md#restarts)).
A thread can also leave the space with no interrupt: the kick alone brings a thread out so that it reads what another thread
changed for it (its work word), and ends no wait.

**The kick loop**, at each try:

1. If "in application" is clear, return.

2. Read the host thread ID; 0 or less means the thread ended after step 1: return.

3. Read the thread's address space again (an exec can change it between two tries); none means no application runs: return.

4. Kick. Success and `ESRCH` return. `EAGAIN` tries again: the thread is between the start of its enter and the switch, or
between the exit and the clear of "in application", a stretch no input of the application lengthens.

5. Any other error tries again when "in application" is now clear or the host thread ID changed (step 1 or 2 then returns): no
kick is owed, and ending the sentry for it would end every process. Otherwise the error **stops the sentry**: a panic, which the
panic hook turns into the `panic` record of the log and `_exit(134)` ([confinement.md](confinement.md#the-log)). Every "stops
the sentry" of these pages is such a panic; a "stops the start" is a start failure (status 1).

6. Yield the CPU every 64 tries. At 100,000 tries, write "kick still waits" to the log once, with the thread and the count, and
go on.

Senders store their state before they interrupt: the pending set, the attention flag and "stop pending" are sequentially consistent.
A terminal hangup is pushed under its lock, then a "hangups waiting" flag is set (release); the next finish of any call takes the queue
and sends `SIGHUP` then `SIGCONT` to each group. Every call reads the flag and nearly none writes it: the taker loads it first and
swaps it only when it is set, so the common call writes no shared line.

**Every wait marks the thread waiting**, a descriptor wait and a park alike (a futex wait, a sleep, `wait4` and `waitid`, a job-control
stop, a ptrace stop, the `vfork` wait, System V and message queue waits, record-lock waits), so the watchdog never reports a thread
parked longer than its bound (a long `sleep`, an idle futex) as stuck.

### The end in a thread's place

A `SIGKILL`, an `exit_group` and an exec reach a thread as a kick, which ends no killable sleep of the guest kernel (a read of a
network filesystem whose server does not answer). So another thread makes such a thread's end in its place.
[platform.md](platform.md#the-end-in-a-threads-place) holds the mechanism: the callers, the looks, the claim, the end on a sentry
thread of its own, and its evidence. The core holds the end word (free 0, held 1, elsewhere 2, claiming 3; every operation
sequentially consistent), the later-look flag, and three hooks:

1. **The callers.** A `SIGKILL` that the sentry itself sends to a process (the control channel's and the memory watch's), a
`SIGKILL` that a call sends to a process or to a thread, a group exit with other threads, and an exec that ends its other threads
run the looks after their kicks.

2. **The sleeping thread**, when it wakes, reads the end word only where a kick came: after the clear of a set interrupted flag in
signal delivery, and after an enter when the interrupted flag is set. A claim kicks first, so a thread that no one kicked pays
one load of its own flag and nothing more. A reader that finds "claiming" spins until the claim settles (two reads).

3. **The thread's end.** At its end a thread compare-and-sets free to held (it spins through "claiming"); a thread that finds
"elsewhere" lets go of what it holds alone (its descriptor cache) and makes no end.

## Locks

Locks are the standard library's mutex (the sentry runs in every guest and takes no dependency it can do without: the host side's
`parking_lot` rule does not apply to it), through one helper that recovers a poisoned lock only to avoid an `unwrap` (a panic ends the
whole sentry, so no survivor sees a poisoned lock). The crates use Rust edition 2024 (toolchain 1.97.1); rule 3 below is written for that edition's temporary scopes, in which a guard in an
`if let` or `match` head lives through the body. Exceptions: a view's mount table is a read-write lock
(recorded as one class); the inotify state is a read-write lock the record does not see; the platform's cache of filesystem types
by device is a read-write lock; the worker pool uses a condition variable. On
Linux an uncontended mutex is a futex, and no measurement showed a gain from another kind. A panic ends the sentry. Futex queue shards
and record-lock shards are cache-padded ([Cache lines](#cache-lines)).

Two helpers go with the lock helper. **Swap** puts a new value in a lock's place and hands the old one back; the caller drops it
with the lock released (rule 2). **Keep** takes a lock that is no mutex and names its class for the record.

The rules, each from a defect that a stress or a fuzz run found:

1. No signal and no group wake is sent while a lock is held: a sender clones what it needs, unlocks, then interrupts.

2. A value in a lock's place is replaced by a swap, and the old value is dropped after the lock is released.

3. No lock guard lives in the head of an `if let`, a `match`, a `while let` or a `for` whose body takes a lock, calls another module
or waits (a loop that only wakes threads may).

4. Ask for the asynchronous watcher before taking a process lock. The watcher's reference is set once and read with no lock; the
first ask holds the watcher's start lock while the watcher's thread starts and answers.

5. A thread's own sharing slots (files, filesystem) come before the process state; a descriptor table or an address map is never taken under the
process state.

6. The end of an open file never takes the process table: a terminal hangup is queued and delivered by a thread that holds no lock.

7. Two process states held together are taken ancestor (or reaper) first. This rule is not checked mechanically.

| Order | Example |
|---|---|
| Table, then a process state | Listing a group's members; a new ID after the wrap; removing a process |
| Table, then a thread's process and `comm` | The watchdog's view |
| Reaper or parent state, then a child state | Reparenting orphans |
| A signal-action sharing slot, then the shared table; an address-map sharing slot, then the map | Every sharing slot |
| A record-lock shard, then the wait list | File locks |
| The credential guard, then the process state, then a thread's credentials | An exec's commit; an attach |
| The process state, then a thread's credentials | Never the reverse: a credential change releases the credentials before it takes the state |
| The PI futex queues, then the ordinary queues | A thread that takes both |
| The mount-change lock, then a view's mount table | A remount |

The tracee list's lock also guards a flag: a thread's end sets "traces released" under it, and a trace joins the list under it,
so no trace takes an ended thread as its tracer.

**No lock crosses a `fork`.** A child of `fork` holds only the calling thread, so a lock that another thread held stays held in
the child for good. The sentry forks only while it has one thread: the fork of its confinement into the new PID namespace and the
start of its broker each check first that the process has one thread (a count of its threads in `/proc`), and the broker forks
its helpers from its own one thread. So each child is a whole copy of its parent, with no lock held.

### Cache lines

An array whose elements different cores lock or write at once puts each element on cache lines of its own. Three arrays do: the
shards of the two futex queue tables (64 each), the shards of the record-lock table (32), and the 16 counters of renames and mount
changes. A single field is padded only where a measurement shows a gain, because each pad costs memory in each instance.

A pad is 128 bytes, two cache lines, because the adjacent-line prefetcher moves lines in pairs. The futex shards take theirs from
`CachePadded`, 128 bytes on x86_64: `messaging_threads` about 6 % faster, `perf bench futex hash` about 1 % slower, 16 KiB more
a sentry (issue 0214). Three small objects of the Linux half that every served call touches are aligned to 128 bytes, so no other
allocation lies on their lines: the thread's page state (`ThreadPage`), which every served call writes, and the space's record
(`Record`) and handle (`LinuxSpace`), which every enter reads. Unpadded, the allocator's 48- and 80-byte slots put them on lines that
another thread's objects share. The pads cost about 50 bytes a sentry thread and 200 a space's record and handle. Measured (issue
0216): at four processes the user code's L1D refills, 0.69 a call against sandbox-lab's 0.04, fell below what the count resolves,
and `null_call` and `null_call_4proc` went from up to 1.016 and 1.019 of sandbox-lab's time to 0.997 and 1.005.

Two paddings of single fields were tried for `rg` with four threads and are **not** kept, because their A/Bs measured no gain:
the lock of a view's mount table apart from the fields beside it, and the words that name the links below a view's root. What is
kept instead writes no shared line at all:

| Shared line | Rule that avoids the write |
|---|---|
| The host's reference count | A real descriptor that a thread's open makes keeps the host through that thread's own handle; any other real descriptor keeps the host itself. The last close borrows the kernel's host, which outlives the call, and takes no count |
| The descriptor table's change counts | 16 stripes, not padded (a pad would cost 2 KiB a table); a file that enters a free number counts no change |
| The process state lock and the filesystem context's count | An open reads `RLIMIT_NOFILE` from an atomic; an open whose mode has no bits reads no umask, since the mask changes nothing there |
| The address space's reference count | The run loop borrows the space for an enter and clones nothing |
| The total of system calls | Added once in 256 calls |
| The hangup flag | Loaded, and swapped only when set |

The gain of the first three rules is measured with the host handle ([platform.md](platform.md#two-interfaces)). Evidence
(sandbox-lab): historical measurement. Two A/Bs of the mount-table lock's padding, on two sets of host CPUs, gave 1.008 and 1.002
of the time of `rg` with four threads without it, and 10 of 24 rounds faster in each
([provenance.md](../provenance.md#measurements), M-151).

### The lock-order record

In tests and in the lock-order build of a test guest, each lock taken while another is held adds the edge "held, then taken" to a global
graph, with both call sites, keyed by the guarded type (or an explicit class):

1. Two locks of one class make no edge; the first such pair is kept in the **in-process report** only: the record's four
collections (edges, cycles, same-class pairs, re-takes), each with the two sites where it was first seen, which a unit test
reads. No line of the log names a same-class pair.

2. A re-take of a held lock (same address) is recorded once a class. The record writes its line and then takes the lock, so a
re-take of a mutex in a unit test waits for good (the standard mutex of one thread), and the test harness's timeout fails the
test; the record itself never panics at a re-take.

3. A new edge whose reverse path exists is a **cycle**: in a unit test it panics naming each order and its sites. A test guest only
logs it and goes on to find the next.

4. A build with the `lock-order` feature (test guests) appends lines to the file the environment variable `AGENTRUN_SENTRY_LOCK_ORDER_LOG` names, opened
create and append at start before the confinement (the harnesses use `/res/lock-order.log`): `edge <held> <taken> <held at> <taken at>`, `cycle <classes>` and
`retaken <class> <held at> <at>`. The gate's reader fails on a cycle or a re-take, and fails apart when it read no order at all
([gates.md](gates.md)).

**Names in the log.** A class is the full type name of the guarded value, as the language's type-name intrinsic gives it (a module
path and the type, for example `agentrun_sentry_kernel::task::ProcessState`), or the explicit class a keep helper names. A site is
the caller's source location as `file:line:column`. A **class of the record's own tests** is a type defined in the record's test
module: its name holds the path `lockorder::tests::`.

Not recorded: the worker pool's locks, the platform's statics, the control server's locks, the memory watch's lock of the table, the
watchdog's try-lock of the table, and the inotify lock.

**The record's structure.** Each thread keeps a list of the locks it holds: class, address, call site. One global graph, under a
plain mutex of its own, holds four collections: the edges `(held class, taken class)` with the two sites where each was first
seen, the same-class pairs, the re-takes, and the cycles.

**Taking a lock** through the lock helper or the keep helper:

1. The class is the type name of the guarded value, or the explicit class. The call site comes from the caller's location, which
every helper passes through.

2. If the thread holds no lock, record nothing: a lock taken alone costs one thread-local read.

3. For each held lock: the same address is a re-take (rule 2). The same class is a same-class pair (rule 1). An edge the graph
has is nothing new.

4. Otherwise search the graph for a path from the taken class back to the held class. A path is a cycle: rotate it to start at its
least class name (so one cycle has one form), log it, add the edge, and in a unit test panic. A cycle that holds a class of the
record's own tests never panics.

5. With no path, add the edge and log it.

6. Take the lock, then push it on the thread's list. The guard's drop removes the last entry with its address: guards drop in any
order.

**The log** has one line for each write, its fields separated by tabs. The file opens after the sentry closed the descriptors its
launcher left and before it takes its console: between steps 5 and 6 of the [start order](confinement.md#start-order), before any lock
is taken. A later open is refused by the confinement, and an earlier one closes with the launcher's descriptors. A write that finds the
file not yet opened opens it first.

**The reader** takes any number of logs or report directories (it reads `res/lock-order.log` of a directory), joins the `edge` and
`retaken` lines of every sentry process into one graph, and finds the cycles itself: for each class, a shortest path back to it,
in one form by rotation. It prints `orders <n> between <m> classes of locks, from <l> lines`, each cycle as `CYCLE of <n> locks:`
with the sites of each order, each re-take as `RETAKEN:`, and last `LOCK ORDER FAILS` or `LOCK ORDER PASSES`. It exits 1 for a
cycle or a re-take, 2 when it read no line at all, and 0 otherwise. A cycle made only of the record's own test classes is skipped.
With `--edges` it also prints every order and its two sites.

**Limits**: the record sees only a path a run takes, and two locks that guard the same type are one class. A value that needs a
class of its own gets a type of its own, as the old-space slot's content does.

## Refusals

| Case | Answer | Record |
|---|---|---|
| A call number not dispatched | `ENOSYS` | Counted by number, numbers from 1,024 up sharing one count; the first of each count logged ("refused call", the number and the process), rate-limited |
| A call that needs a capability no tenant holds: `vhangup`, `acct`, `settimeofday`, `swapon`, `swapoff`, `reboot`, `iopl`, `ioperm`, `init_module`, `delete_module`, `quotactl`, `clock_settime`, `kexec_load`, `finit_module`, `kexec_file_load` | `EPERM` | — |
| `open_by_handle_at` | `EBADF` for a directory descriptor that names no file (an `O_PATH` one too), else `EPERM` | — |
| Explicit non-support | `rseq` and `io_uring_*` answer `ENOSYS`; `pkey_alloc` answers `ENOSPC`; `pkey_free` answers `EINVAL` | — |
| A refusal by a rule of the sentry's own | The rule's errno (the table below) | Counted per kind (relaxed); the first of each kind logged ("refused request", the kind's name, the call, the process, the errno) |
| Accepted with no effect | A reuseport classic BPF program on a socket that is no device-event socket, answered 0 | Logged "request with no effect" (the first) and counted in the reuseport kind |

**One path.** Every refusal by a rule of the sentry's own goes through one function of the thread's context: it adds 1 to the
kind's count, logs the first of the kind at warning level, and returns the errno the caller answers. A second function counts a
request that is answered 0 with no effect. A refusal is the error path of one call, so the counts share their cache lines and a
served call pays nothing. There are **10 kinds**; their order is the order of their counts in the metrics.

| Index | Name | Request | Errno |
|---|---|---|---|
| 0 | `socket-filter` | `SO_ATTACH_FILTER` on a socket that is no device-event socket | `EPERM` on a TCP socket, else `ENOPROTOOPT` |
| 1 | `reuseport-filter` | `SO_ATTACH_REUSEPORT_CBPF` | `ENOPROTOOPT` on a device-event socket; else 0 with no effect |
| 2 | `huge-shm` | `shmget` with `SHM_HUGETLB` | `ENOMEM` for a caller with `CAP_IPC_LOCK` or in group 0, else `EPERM` |
| 3 | `huge-map` | `mmap` with `MAP_HUGETLB` | `ENOMEM` for an anonymous mapping of a length above 0 whose flags name the default huge page size or a size of 2^21 or 2^30; else `EINVAL`, after `EBADF` for a file mapping whose descriptor names no file |
| 4 | `memfd-flag` | `memfd_create` with a flag other than `MFD_CLOEXEC` and `MFD_ALLOW_SEALING` | `EINVAL` |
| 5 | `received-socket` | A socket that a message carries in, of a kind `socket` does not make | `EPERM` |
| 6 | `route-read` | A route netlink read of a shape off the list | `EOPNOTSUPP`, in the acknowledgement |
| 7 | `route-change` | A route netlink request that changes | `EPERM`, in the acknowledgement |
| 8 | `route-group` | A group of route events off the list, at `bind` or `setsockopt` | `EPERM` |
| 9 | `fast-open` | `TCP_FASTOPEN` of a TCP socket | 0 with no effect |
| 10 | `closed-feature` | A use of what the start closed of the sockets | As [network-and-ipc.md](network-and-ipc.md#what-a-start-closes) lists |

`SO_ATTACH_FILTER` on a device-event socket is taken with no count: no event reaches that socket, so a filter has nothing to drop.
The sentry checks the program's shape (`EINVAL` for a wrong structure size, 0 or more than 4,096 instructions) and reads it, and
keeps the fact for a detach ([network-and-ipc.md](network-and-ipc.md)).

**The rule**: a call the sentry cannot serve answers an explicit error; it never answers success for something it did not do. The
one exception is the reuseport program, because a server ends where that option fails; the count and the log say that no program
picks the listener.

## Accounting

| Counter | Cost |
|---|---|
| System call exits | A thread-local count, added every 256 calls and at the thread's end |
| Faults, exceptions, signals, kicks | One relaxed atomic add an exit |
| I/O of a thread | Read and write characters and calls; one writer, load and store; a carried call is accounted at the next exit |
| Progress word | Written at each enter and exit; the enter count costs 4 of the 14 user instructions the observability added ([costs.md](costs.md)) |
| Processes and threads started; the watchdog's findings | One relaxed add each |

**I/O the switcher answers.** A read or a write the switcher answers with no exit never reaches the thread's own counters. The
switcher counts it in the page of the sentry thread that runs the tenant thread; the sentry clears that page before the sentry
thread runs another tenant thread. A thread records which sentry thread's page counts for it when it records its host thread ID.
A read of a thread's I/O is its own four counters plus the page's four counts (reads, read bytes, writes, write bytes), read
through the host. At the thread's end, under the process's state lock, the sum becomes the thread's final counts, the page owner
becomes 0 so no later read adds the page again, and the process adds the four counts to its ended-thread sums.

**Call metrics** (off at start; `MetricsSet` turns them on): a global byte holds "calls" (1) and "latency" (2). A thread makes its
table at its first counted call: 512 saturating `u32` counts (numbers from 511 up share the last slot) and 18 latency buckets of TSC
cycles (bucket 0 below 2^8, bucket i below 2^(8+i), bucket 17 unbounded), timed around the whole serve. A flush at every 256th call
and at the thread's end adds the non-zero entries to the totals and zeroes them; a flush with both switches off drops the table. A
thread sees a switch change only at its next 256th call. Calls the switcher answers and redo dispatches are not counted. While
both switches are off a call tests one byte of its own context and nothing else.

**CPU time**: a thread's CPU clock is `(!host_tid << 3) | 4 | kind` (profiling 0, virtual 1, scheduling 2). A process's usage is the
usage of its ended threads, plus the caller's own usage (time and switches), plus each other live thread's time. Its maximum resident
size is updated from the space's resident pages at each read. A tick is 10 ms. `getrusage` fills 144 bytes: user time at 0, system time
at 16, maximum RSS at 32, voluntary switches at 128, involuntary at 136.

**No read gives less user or system time than the read before.** A read divides the run time as the ticks of user and system
time divide it, so a tick of one can take a part of the other back; and a thread's own `getrusage` and another thread's read of
its clocks divide it differently. Each thread keeps the `(user, system)` pair its last read gave, under a lock. A read `(user, system)` becomes:

1. `run = user + system`. If the kept pair's sum is `run` or more, answer the kept pair.

2. `system = max(system, kept system)`; `user = run - system`.

3. If `user` is below the kept user: `user = kept user`; `system = run - user`.

4. Keep and answer `(user, system)`.

The rule runs for every read of a live thread, for the thread's own usage, and for the time added to the process at the thread's
end. The end adds the thread's time under the state lock that a reader of the process's time holds, so a thread that ends during a
read counts once. A thread ended in its place adds the time read at its claim and no context switches: only a thread reads its own.

## Change notification

A **change source** (sysctls, the host name, the domain name, a view's mounts) is a counter and a list of weak watches. A change adds 1
and signals each live watch. A watch keeps the count it saw and an eventfd made at its first wait; a poll swaps in the current count and
answers its "changed" events (`POLLIN | POLLPRI | POLLERR | 0x40`) once a change, else its base events. `/proc/sys` files and
`/proc/self/mounts` poll this way ([io-and-pseudo-files.md](io-and-pseudo-files.md)).

## Constants

| Constant | Value |
|---|---|
| Capabilities of a root tenant process | `CAP_CHOWN`, `CAP_DAC_OVERRIDE`, `CAP_DAC_READ_SEARCH`, `CAP_FOWNER`, `CAP_FSETID`, `CAP_KILL`, `CAP_SETGID`, `CAP_SETUID`, `CAP_SETPCAP`, `CAP_NET_BIND_SERVICE`, `CAP_SYS_CHROOT`, `CAP_SYS_PTRACE`, `CAP_SYS_ADMIN`, `CAP_SYS_RESOURCE`, `CAP_IPC_OWNER`, `CAP_IPC_LOCK` (sentry-side meaning only, but the six of the file identity) |
| Capability range | 41 capabilities (0 to 40); securebits `NOROOT` 1, `NO_SETUID_FIXUP` 4, `KEEP_CAPS` 16, `NO_CAP_AMBIENT_RAISE` 64 and their lock bits; every securebit `0x555`, every lock `0xaaa` |
| Queued real-time signals | `min(RLIMIT_SIGPENDING of the target, 16,384)` a queue |
| Default timer slack | 50 us |
| First rlimits | The launcher's limits for all 16 resources, read once at start, except `RLIMIT_NICE` and `RLIMIT_RTPRIO`, which are 0 for every tenant (a tenant thread is a thread of the sentry and must not run ahead of the guest's own processes). A spawn's rlimits override them |
| Table IDs | From 2; the next ID wraps to 2 at 4,000,000 and skips an ID any process, thread, process group or session still uses, so a new process never takes the ID of a live group or session, which `kill(-pgid)`, `setpgid` and `getsid` would then confuse |
| Tasks | 65,536 ([Bounds of the tables](#bounds-of-the-tables)) |
| Calls a batch | 256 |
| Descriptor cache | 4 slots; 16 change stripes a table; 256 descriptors a run of a many-descriptor lookup |
| Kick | A yield every 64 tries; one log record at 100,000 tries |
| Futex wait spin | 5 us, only with more than one CPU (issue 0213) |
| CPU clock tick of the watcher | 4 ms |
| Pages of numbers | A number slot names the real descriptor of a regular file whose filesystem the switcher may serve, or the sentry's `/dev/null` as a sink; nothing else has a slot. When a table takes the pages and names a slot (at an open, or at the file's 8th call) is in [platform.md](platform.md#when-a-table-takes-the-pages-and-names-a-file) |
| Calls answered by the switcher | `getpid`, `gettid`, `sched_yield`, an uncontended private `FUTEX_WAKE`; `read`, `pread64`, `lseek`, `fstat` of a number the pages of numbers name; `write` of a number whose slot names a sink |
| Broker answer that is late | Logged once past 10 s; no time ends the wait |
| Sentry thread stacks | 512 KiB for a tenant thread and a plain thread of the kernel crate; 64 to 256 KiB for the binary's own threads ([Threads](#threads)) |

## Tests

| Test | Checks |
|---|---|
| Spawn | A spawn that keeps the sentry's session reads the session's IDs under one guard and returns: on a test host whose spawn answers 0 and drops the job, over an empty view (the working directory opens no descriptor), the spawn runs steps 1 to 9, its job's channel closes unanswered, and it answers `EAGAIN`; the test waits for that answer at most 10 s, its own guard against the deadlock of a second lock. The program search uses the last `PATH=` and maps an empty element to `.`; a sentry of one user starts no process of another user (`EPERM`), and its process holds no capability; a sentry that wears identities starts each user |
| Table | After the wrap a new ID skips a live group and a live session; the table counts its IDs and gives none past its limit; a failed clone gives its ID back, and a failed first process ends its PID namespace |
| Waking | A wake makes no host call when the thread is not asleep, and the next wait finds the mark and does not sleep; 20,000-pass ping-pong of two threads, each with a wait on its word and a wake of the other, within 120 s; the wake model above; a kick of a thread that ended meanwhile ends nothing; a parked thread shows that it waits; a timed wait whose end has passed sleeps once on the test host for a `nanosleep` of 0, an absolute `clock_nanosleep` to now and a futex wait of 0, and not at all for a `ppoll`, an `rt_sigtimedwait` and an `epoll_wait` of 0 |
| Identity | Worn once; worn again after a change; a failed wear ends the process by `SIGKILL` before the call |
| Last close | The last owner of a real descriptor answers what its close answers; a closer that is not the last owner makes its own flush; the last owner of a held number makes its own flush; two threads race 20,000 closes and no flush answer is lost |
| CPU time | A thread's and a process's user and system time never go back over reads that divide the run time differently |
| Lock order | Two orders of two locks are a cycle naming both sites; a released lock makes no edge; one class makes no edge |
| Refusals | Each kind keeps its index and name; a refusal is first once and counts; `ENOSYS` is counted by number |
| Call metrics | Bucket edges (0 and 255 in bucket 0, 256 in 1, 512 in 2, the maximum in 17); a flush adds and a second adds nothing; numbers above the table go to the last slot |
| Change sources | A change is reported once, then the base; an eventfd only for a waiter; a stale eventfd cleared; no wake for a closed file |

The tests of the end in a thread's place, of the old address space and its sweep, of the end-wait thread and of the worker pool are in
[platform.md](platform.md#tests).
