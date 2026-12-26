# The sentry's system calls

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | How a tenant system call reaches a handler of the sentry, which calls never reach one, the argument copies and the answers written at the thread's return, the rules that every handler keeps, and the answer of every x86_64 call number: served by the sentry, by the guest kernel on the sentry's descriptor, by both, or refused |
| Owner area | sentry |
| Depends on | [sentry/switcher.md](switcher.md), [sentry/platform.md](platform.md), [sentry/architecture.md](architecture.md) |

This page is the index of the sentry's call surface. Each row names who does the work and the rule that differs from a plain
reading of the Linux manual; the full rules of an area live in its page, which the row links. Where a row says "Linux X", Linux
answers X and the sentry answers otherwise: each such difference is a stated limit, listed with its reason in its area page's known
differences. **A difference marked "kept as the source has it" is allowed, not required**: a rebuild may answer as Linux there, since the
gate counts only a case that passes natively and fails in the sentry; a difference with a reason of its own is required.

| Served by | Meaning |
|---|---|
| Sentry | The sentry serves the call on its own state; the guest kernel does no work for it |
| Guest | The guest kernel does the work, on a descriptor of the sentry, after the sentry's checks |
| Both | The sentry checks, translates and records; the guest kernel does part of the work |
| Refused | The call answers a fixed error |
| Stub | The call answers a fixed value |
| No handler | The number reaches the default arm: `ENOSYS`, counted and logged ([Numbers with no handler](#numbers-with-no-handler)) |

**Counts.** The sentry names 321 call numbers, 0 to 452 with gaps. 320 of them have an arm of the dispatch; `lookup_dcookie` (212)
has a name and no arm. 298 arms run a handler. 22 arms answer with no handler of their own: 15 answer `EPERM`, 4 answer `ENOSYS`,
`pkey_alloc` answers `ENOSPC`, `pkey_free` answers `EINVAL`, and `open_by_handle_at` answers `EBADF` or `EPERM`. Every other
number, named by Linux or not, answers `ENOSYS` from the default arm.

## How a call reaches a handler

1. A sentry thread runs its application by an enter through the thread's shared page
([switcher.md](switcher.md#the-enter-through-the-page)). This is the only enter: no `ioctl` request enters an application.

2. The switcher's hook is the first statement of the guest kernel's system call entry. A tenant call therefore meets no guest
seccomp, ptrace or audit; the sentry's own filter only backs this up. The call number is the low 32 bits of `rax`, as in Linux.

3. The switcher answers some calls with no exit ([Calls that never reach the dispatch](#calls-that-never-reach-the-dispatch)).

4. Otherwise the switcher copies the arguments that the call's descriptor names ([Argument copies](#argument-copies)) and exits to
the sentry with the call number.

5. The sentry serves the exit in a fixed order ([The order of trace, filter and dispatch](#the-order-of-trace-filter-and-dispatch)).

6. The dispatch is one `match` over the call number. An arm runs a handler, answers a fixed error, or is the default arm
([Numbers with no handler](#numbers-with-no-handler)).

7. A handler serves the call, or leaves it to the thread's next enter, which runs it in the application's address space
([platform.md](platform.md#carried-calls)). A carried call that fails, moves fewer bytes than the application takes, or did
not run comes back, and the sentry serves it again with "serve it yourself" set.

8. The sentry writes the result to `rax`. An answer in the application's memory is written by a request of the handler, or waits
for the thread's return ([Answers written at the thread's return](#answers-written-at-the-threads-return)).

**What reaches the guest kernel's call table.** No raw application call does, but `sched_yield`, whose only argument is none. An
answered file call runs the guest kernel's file operation on a file that the sentry named. The carried calls run the guest's
handlers with the sentry's descriptor and arguments the sentry checked. The switcher's map, protect, remap and advise requests
run the guest's handlers on the application's mm with arguments the sentry checked.

**x32.** A call with the x32 bit (`0x40000000`) exits as an ordinary call and is never answered, copied or carried: its number is
past the 512 descriptors of the page. Tenant filters see the bit with the x86_64 architecture, as Linux gives it them. The dispatch
answers `ENOSYS`, as a kernel built without the x32 ABI does, and counts it with the numbers from 1,024 up.

**ia32.** The guest kernel offers no 32-bit entry (`ia32_emulation=off`): `int $0x80` and `sysenter` fault with `SIGSEGV`. There is no
vsyscall and no UMIP emulation. A 32-bit entry would pass the switcher's hook and run as a call of the sentry, so the switcher
makes no address space (`EOPNOTSUPP`) while the guest kernel has one, and the sentry stops at its start with the reason.

## Calls that never reach the dispatch

The switcher answers these calls itself while the thread's answers are on ([switcher.md](switcher.md#answered-calls),
[platform.md](platform.md#published-answers)). No handler, filter, tracer or count of the sentry sees an answered call. The
switcher counts the answered calls of a thread, and the answered reads and writes with their bytes, in the thread's page; the
sentry adds them to the I/O accounting of the process.

| Call | Answered when | Published |
|---|---|---|
| `getpid`, `gettid` | Every call after the thread's first one | By the handler of the first call: the value. An exec takes it back |
| `sched_yield` | Every call after the thread's first one; the switcher runs the guest kernel's `sched_yield` | By the handler of the first call, after the sentry thread's own yield |
| `futex` | `FUTEX_WAKE` or `FUTEX_WAKE_BITSET` (mask not 0) with `FUTEX_PRIVATE_FLAG`, a 4-aligned user address, and no waiter counted for the word: 0 | At the thread's first futex call once the address space has its table of waiters |
| `read`, `pread64`, `lseek`, `fstat` | The descriptor's slot in the address space's pages of numbers names a regular file open for more than its path. A result that is a restart code or `EINTR` exits to the sentry | When the thread meets a descriptor table that has its pages; all four or none |
| `write` | The descriptor's slot names a sink (the sentry's `/dev/null`): the count, at most `MAX_RW_COUNT`, and no byte read. A buffer outside the user half exits | When the thread writes a sink through the sentry |

When the answers are off:

- **A tracer.** A thread with any trace bit in its work word has every answer off: its tracer must see each call.

- **A tenant filter.** A thread in filter mode keeps an answer only where its filters allow the call whatever its arguments. The
sentry computes this at the install of a filter, three times: for `getpid`, `gettid`, `sched_yield` and `futex` together; for
the four file calls together; for `write`. A thread in strict mode has every answer off.

- **A child user namespace.** The four file answers are off: the sentry writes the ids of an `fstat` in the caller's namespace.
The sink answer stays: it writes no id.

- **Asynchronous I/O signals.** The four file answers are off while a file with `O_ASYNC` can signal on the I/O of a regular
file (an `inotify` instance among them).

- **A number of 512 or more** is never answered.

**What a handler must keep.** The handler of each of these calls still exists and answers the same value: the switcher answers
only where the sentry published, and every case that the switcher does not take exits. A change of a thread's id or address space
(exec) withdraws every published answer before the thread enters again.

## The order of trace, filter and dispatch

The sentry serves a call exit in this order ([architecture.md](architecture.md#serving-a-system-call) holds each step whole).

1. **Batch work.** Each 256th call exit of a thread adds its exit count to the shared counter, flushes the thread's call metrics,
and reads the metric flags again.

2. **Held numbers.** Unless the call is `read`, `write`, `pread64`, `pwrite64`, `readv`, `writev`, `recvfrom`, `sendto`, `lseek`,
`fstat`, `newfstatat` or `getdents64`, the thread lets go of the descriptor numbers it held for a carried call
([platform.md](platform.md#held-descriptor-numbers)).

3. **Metrics**, only while a call metric is on: count the number (numbers from 511 up share one counter), and time the rest of
this list in cycles of the time stamp counter.

4. **Identity.** One compare of the credentials' generation; a change wears the new file identity. A failure ends the process
with `SIGKILL`: no call runs with an identity the process does not hold.

5. **Trace**, when the work word has a trace bit. The sentry drops the argument copies first: the tracer may write the memory at
the stop. The syscall-entry stop shows `-ENOSYS` in `rax` and the number in `orig_rax`. The tracer may change the number and
the arguments, or take the call away (`orig_rax` of -1, or emulation): the result is then what the tracer left in `rax`.

6. **Filter**, when the low byte of the work word holds a seccomp mode. The filters run **after** the entry stop, on the number
and registers that the tracer left ([architecture.md](architecture.md#the-tenants-seccomp-actions)). A filter reads registers
only, so the argument copies stay. An action other than allow and log finishes the call with no dispatch.

7. **Dispatch.**

8. **Finish**, unless the handler left the call to the enter: I/O accounting, asynchronous I/O events, terminal hangups, the result
in `rax`, the restart code (512 to 516) kept for signal delivery, and the syscall-exit stop of a tracee that asked for it.

A call that a filter refuses, that a tracer takes away or that the switcher answers reaches no handler and no count of the default
arm. A carried call is dispatched once; the enter runs it; its I/O is accounted when the enter reports it done.

## Argument copies

The switcher copies these arguments into the thread's data page at the exit, in the application's memory and protection
([switcher.md](switcher.md#argument-and-result-copies)). A copy is a string (a path or an attribute name) or a fixed number of
bytes; "sized" copies as many bytes as the next argument says, at most 256. The sentry writes the table into the thread's page
once ([platform.md](platform.md#argument-copies)). The table is the sentry's own: a new row changes no switcher.

| Calls | Copied arguments (index: kind) |
|---|---|
| `open`, `stat`, `lstat`, `access`, `execve`, `chdir`, `mkdir`, `rmdir`, `unlink`, `readlink`, `chmod`, `chown`, `lchown`, `creat`, `truncate`, `statfs`, `chroot`, `listxattr`, `llistxattr` | 0: path |
| `rename`, `link`, `symlink` | 0: path; 1: path |
| `openat`, `mkdirat`, `newfstatat`, `unlinkat`, `readlinkat`, `faccessat`, `faccessat2`, `statx`, `openat2`, `fchmodat`, `fchmodat2`, `fchownat`, `utimensat` | 1: path |
| `renameat`, `renameat2`, `linkat` | 1: path; 3: path |
| `symlinkat` | 0: path; 2: path |
| `getxattr`, `lgetxattr`, `setxattr`, `lsetxattr`, `removexattr`, `lremovexattr` | 0: path; 1: the attribute name, as a string |
| `fgetxattr`, `fsetxattr`, `fremovexattr` | 1: the attribute name, as a string |
| `poll` | 0: 64 bytes (the first eight entries) |
| `ppoll` | 0: 64 bytes; 2: 16 bytes (the timeout) |
| `select`, `pselect6` | 1: 128 bytes (the read set, `FD_SETSIZE` bits); 4: 16 bytes (the timeout) |
| `sendmsg`, `recvmsg`, `sendmmsg` | 1: 64 bytes (the message header of 56 bytes; of a vector, the first header) |
| `recvmmsg` | 1: 64 bytes (the first header); 4: 16 bytes (the timeout) |
| `getsockopt` | 4: 8 bytes (the caller's length, 4 bytes) |
| `getsockname`, `getpeername` | 2: 8 bytes (the caller's length, 4 bytes) |
| `rt_sigtimedwait` | 0: 8 bytes (the set); 2: 16 bytes (the timeout) |
| `capget` | 0: 8 bytes (the header: version and pid) |
| `sigaltstack` | 0: 32 bytes (the 24 of the structure) |
| `prlimit64` | 2: 16 bytes |
| `setrlimit` | 1: 16 bytes |
| `setitimer` | 1: 32 bytes |
| `timer_settime`, `timerfd_settime` | 2: 32 bytes |
| `nanosleep` | 0: 16 bytes |
| `clock_nanosleep` | 2: 16 bytes |
| `rt_sigaction` | 1: 32 bytes |
| `rt_sigprocmask` | 1: 8 bytes |
| `epoll_ctl` | 3: 16 bytes |
| `connect`, `bind` | 1: sized by the next argument |
| `setsockopt` | 3: sized by the next argument |
| `readv`, `writev`, `preadv`, `pwritev` | 1: 64 bytes (the first four buffers) |
| `fcntl` | 2: 32 bytes (the lock of the lock commands) |
| `rt_sigreturn` | The 512 bytes at the stack pointer (the frame's context) |

A fixed copy is one of the sizes 8, 16, 32, 64, 128, 256, 512 and 1,024 bytes: the switcher copies the smallest size that holds
what the row needs (4 bytes copy as 8, 24 as 32, 56 as 64). A long listing asks two xattr calls of each file, which is why the
attribute name is copied too.

**Bounds of the switcher's copy.** A call has at most two copied arguments. All copies of one call share 2,048 bytes; each takes
its length plus one, rounded up to 8. The switcher copies nothing from an address below 4,096. A string with no NUL in the room
left is not copied. A fixed or sized copy that faults at any byte is not copied at all. A sized copy whose size is 0 or more than
256 is not copied. A number of 512 or more has no descriptor.

**What a handler must not assume.**

1. **A copy may be absent.** A handler asks for bytes at an address; the lookup answers from a copy only where a copy of the same
kind (string or bytes) starts at that address and holds at least the bytes asked. Otherwise the handler reads the application's
memory by a request. Both paths give the same answer and the same `EFAULT`. Examples: a `poll` of nine entries, a `select`
whose set is longer than 128 bytes or that passes a second and third set, the array of buffers behind a message header, the
second and later headers of a `sendmmsg`.

2. **A copy is longer than the argument.** The switcher copies a whole size class. A handler reads only the bytes that the call
reads; a structure that ends a mapping fails the switcher's copy whole, and the handler's read by request then succeeds.

3. **A copy is a snapshot of the exit.** A row exists only for an argument that the call always reads, once, before it waits.
`accept` and `recvfrom` have **no** row for the length of their address: Linux reads that length after the wait, and a
program could tell an early copy from it. `rt_sigtimedwait` and `recvmmsg` read their arguments before they wait. A call that
restarts exits again and is copied again.

4. **A number is not a pointer.** The third argument of `fcntl` is a structure for the lock commands and a number for the others.
A number that happens to be a readable address costs a copy that the sentry never reads: a handler asks for a copy only at
the address that its command reads. `ioctl` has no row for this reason: most requests write through the argument or take a
number.

5. **A copy does not outlive the call's start.** The sentry drops the copies at the exit of a traced thread, on the slow path of
signal delivery (a frame or a tracer may write the memory) and at exec. The next exit replaces them.

6. **The switcher's read must have no effect.** The switcher reads with the application's own protection, and a failed read
copies nothing. A tenant therefore has no `userfaultfd` and no mapping of a device: a read of the application's memory by the
switcher never blocks on another process and never acts on a device.

7. **Strings.** The switcher copies a string only with its NUL inside the room left (2,047 bytes at most), so a copied string
is whole. The handler checks it against its own bound, as it checks a string it reads: a path longer than 4,095 bytes answers
`ENAMETOOLONG`, an attribute name longer than 255 bytes `ERANGE`, an empty path `ENOENT`. Without a copy the sentry reads
256 bytes first, then page by page, to the same bound. A byte of a path that is not UTF-8 becomes an escape in the sentry's
path and is given back unchanged to the guest kernel.

Evidence (sandbox-lab): historical measurement. One request that reads the application's memory costs about 300 ns, and a call
that the sentry answers itself costs about 500 ns more than natively (M-261). The rows of `select`, `pselect6` and the message
header take 40 % off a `select` that does not wait and 12 % off a `sendmsg` with its `recvmsg` (M-262). The rows of `capget`,
`getsockopt`, `getsockname`, `getpeername`, `rt_sigtimedwait` and the first header of a vector take `capget` from 2,481 to 691 ns
and a socket's option or name 36 to 40 % down (M-263).

## Answers written at the thread's return

A handler may leave an answer in the thread's data page; the switcher writes it into the application at the thread's next enter,
with no request ([platform.md](platform.md#results-that-land-at-the-enter)). These calls do so:

| Area | Calls | The answer |
|---|---|---|
| Files | `stat`, `lstat`, `newfstatat`, `fstat`, `statx` | The stat structure |
| Files | `readlink`, `readlinkat`, `getcwd` | The text |
| Files | `getdents`, `getdents64` | The entries, where the sentry reads them itself and the application may write the whole buffer |
| Files | `ioctl` | The value of `FIONREAD`, of `TIOCOUTQ` of a socket, of `FS_IOC_GETFLAGS` and `FS_IOC_FSGETXATTR`, and of the terminal requests that answer a value or a structure |
| Files | `fcntl` | The lock of `F_GETLK` and `F_OFD_GETLK`; the owner of `F_GETOWN_EX` |
| Waits | `poll`, `ppoll` | The array of entries |
| Waits | `select`, `pselect6` | The sets |
| Waits | `epoll_wait`, `epoll_pwait`, `epoll_pwait2` | The events |
| Sockets | `getsockopt` | The value, then its length |
| Sockets | `getsockname`, `getpeername` | The address, then its length |
| Signals | `rt_sigaction`, `rt_sigprocmask`, `sigaltstack` | The old action, mask or stack |
| Signals | `rt_sigpending` | The set |
| Processes | `capget` | The sets, as one answer |
| Processes | `getrusage` | The usage |
| Processes | `prlimit64` | The old limit |
| Processes | `uname`, `getrandom`, `sched_getaffinity`, `clock_gettime` | The structure, the bytes, the mask, the time |

The rules:

1. **Last step.** A handler defers an answer only as its last step, and only where the call has nothing to undo. `getsockopt` of
`SO_ERROR` takes the socket's pending error before the answer lands; Linux does the same before its copy of the value fails.

2. **A failed write answers `EFAULT`.** Where the application may not write a range, the enter fails, the sentry sets the call's
result to `EFAULT` and enters again. A write at once answers the same.

3. **A traced thread writes at once.** Its tracer reads the answer at the stop of the call's exit.

4. **Room.** At most 4 answers and 2,048 bytes wait for one enter, each rounded up to 8 bytes. An answer that does not fit is
written at once by a request (a directory read of 32 KiB, for example).

5. **Order.** Two answers of one call land in the order written: the value, then its length.

6. **Any other request first writes what waits.** A handler that makes a memory, I/O, map or fork request after it deferred an
answer has the answer written before the request acts.

7. **The time left.** `select`, `pselect6` and `ppoll` write the time left after their answer. The sentry writes the waiting
answer first, then the time left at once. An answer that its range cannot take answers `EFAULT` after the time left is
written, as Linux does. A timeout that cannot take the time left cannot restart: the call answers `EINTR`.

8. A thread never defers an answer and leaves a carried call for the same enter.

## Rules for every handler

A review read every handler against Linux 6.18 (the guest kernel) and against gVisor's handler of the same call. Its rule holds
for every handler, present and later:

| Rule | Statement |
|---|---|
| The order of checks | A handler makes its checks in the order of Linux's handler, so the error that Linux answers first is the error the sentry answers. Where two Linux versions differ, the guest kernel's version decides |
| The width of an argument | A handler reads each argument at the width Linux declares: an `int` or `unsigned int` is the low 32 bits of its register, a `long`, a `size_t` or a pointer all 64. A high half that Linux drops is dropped, not refused |
| Linux is the whole specification | Where no page of this area names a difference, Linux 6.18's answer and its order of checks are complete: a rebuild needs no gVisor source. A review read each handler against gVisor's handler of the same call. Where gVisor refuses more than Linux, the sentry keeps that refusal, with Linux's errno, only in the rows of "Kept stricter than Linux" below that name gVisor, and answers as Linux in the rows of "Kept as Linux answers". Every other difference from Linux is the sentry's own and is listed in its area page's known differences |
| Bounds | Every string read has a constant bound. Every allocation that a tenant's number sizes has a bound. Arithmetic on a tenant's number is checked: no argument reaches a panic or a wrapped size |
| User addresses | The buffer of a read or a write, and each entry of an array of buffers, that ends past the user half (`2^47 - 4096`) answers `EFAULT`, also with no bytes, as the x86-64 `access_ok` answers. A count whose sign is set therefore answers `EFAULT`, not `EINVAL` |
| Vectors | An array of buffers is read as Linux's `import_iovec` reads it: more than 1,024 entries `EINVAL`; a length below 0 `EINVAL`; the total stops at `MAX_RW_COUNT` (`0x7ffff000`), which cuts the entry that crosses it and leaves the later ones empty. The message calls use the same reader |
| `O_PATH` | A call that Linux gives no `O_PATH` file answers `EBADF` for such a descriptor, at the step where Linux looks the descriptor up: after the checks that Linux makes first (a flag, an offset below 0, an attribute name), before any check of the file's kind |
| Descriptors of a failed call | A call that installed descriptors and then fails takes each number back, but only while the number still holds the file the call put there: another thread may have reused it |
| Explicit answers | A call the sentry cannot serve answers an explicit error. It never answers success for something it did not do, with the one counted exception of [architecture.md](architecture.md#refusals): a classic BPF program that picks a listener of a shared port is answered 0 and has no effect |
| Tests | Each check has a unit test that fails without it, and the census holds one probe for each family of calls that compares every line with the native answer ([gates.md](gates.md)) |

**Kept as Linux answers, weaker than gVisor.** For these ten rows gVisor refuses what Linux takes. The sentry answers as Linux:
none loses a byte or guards a state, and gVisor's answer fails a program that Linux serves. An implementer must not "correct"
them into a refusal.

| Call | The sentry, as Linux | gVisor | Why it is safe |
|---|---|---|---|
| `umount2(MNT_FORCE)` | Needs `CAP_SYS_ADMIN` over the user namespace of the mount's superblock, else `EPERM` | Refuses the flag | The flag does nothing past a plain unmount here |
| `personality` | Keeps the bits that it does not act on | Refuses a bit outside its list | The bits reach no behavior of the sentry |
| `newfstatat` | Takes `AT_NO_AUTOMOUNT` and the `AT_STATX_*_SYNC` flags | `EINVAL` | The flags change nothing of a stat of the view |
| `preadv2`, `pwritev2` | An array of no bytes answers 0 before the flags are looked at | `EOPNOTSUPP` first | No byte moves |
| `lseek` of a signalfd | 0 | `ESPIPE` | Nothing moves |
| `get_mempolicy` | A `maxnode` whose rounding wraps writes no word | `EINVAL` | No byte is written |
| `SHM_STAT`, `SEM_STAT`, `MSG_STAT` | Only the bits of an index count | `EINVAL` past them | The stat of the same object checks its access |
| `select`, `pselect6` | A count past the descriptor table reads to the table's end | `EINVAL` past `RLIMIT_NOFILE` | No byte of the sets past the table is read or written; past 2^20 numbers the sentry answers `EINVAL` |
| `seccomp` | The operation is the low half of its register | `EINVAL` for a high half | The low half's operation makes its own checks |
| `unshare` of `CLONE_THREAD`, `CLONE_SIGHAND` or `CLONE_VM` | A no-op for a task that shares none of them | `EINVAL` | Nothing changes |

**Kept stricter than Linux.** These rows refuse or bound what Linux takes, on purpose. The column "From" says whether gVisor makes
the same check; the rows that name gVisor are every check kept from gVisor. Each row is a known difference of its area page.

| Call | The sentry | Linux | From | Why |
|---|---|---|---|---|
| `sendfile` | The input must be a regular file, else `EINVAL` | Takes any input that seeks, and any input with a splice read into a pipe | gVisor | The sentry copies such an input itself and cannot give back the bytes of a socket or a terminal that a short or full pipe did not take. A program falls back to its own copy on `EINVAL` |
| `send*` with `MSG_OOB` on a Unix socket | `EOPNOTSUPP` | Sends urgent data | gVisor | As a kernel built without out-of-band data for Unix sockets; TCP keeps the flag |
| `clone`, `clone3` | An exit signal above 64 answers `EINVAL` | Keeps the number | gVisor | No end of a process could send such a signal |
| A new user namespace | A parent at level 32 below the first makes no child: `ENOSPC` | Allows one level more | gVisor | gVisor's depth, with Linux's errno |
| A route netlink group other than 1, 5, 7, 9 and 11 (link, IPv4 and IPv6 address, IPv4 and IPv6 route) | `EPERM`, counted; a number that names no group (0, or above 39) `EINVAL` | Joins the group | gVisor (its five groups) | No other subsystem's events reach a tenant's socket; a group that a later guest kernel adds is refused, not joined |
| `personality` with a flag that changes the layout or the protection of mappings | `EINVAL` | Takes the flag | gVisor | The sentry places every mapping by its own rules |
| `poll`, `ppoll`, `select`, `pselect6` | More than 2^20 descriptors answers `EINVAL`, whatever `RLIMIT_NOFILE` is | Bounded by the limit and the table alone | gVisor | The vectors of the call take the sentry's memory |
| `preadv2`, `pwritev2`, an AIO request's `aio_rw_flags` | A flag other than `RWF_HIPRI`, `RWF_DSYNC`, `RWF_SYNC` answers `EOPNOTSUPP`, after every other check | Serves `RWF_NOWAIT`, `RWF_APPEND`, `RWF_NOAPPEND`, `RWF_ATOMIC`, `RWF_DONTCACHE` | gVisor | The switcher's I/O takes no flag |
| `io_submit` of `IOCB_CMD_POLL` | `EINVAL` | Serves it since 4.18 | gVisor | Every request completes inside `io_submit`; the sentry has no worker to complete one later |
| `clone`, `fork`, a spawn | At 65,536 tasks of the sentry (threads, zombies, ended threads a trace keeps) `EAGAIN` | Bounded by `pid_max` and `threads-max` | gVisor (its limit of tasks) | A process that forks and never waits fills no more of the sentry's memory ([architecture.md](architecture.md#bounds-of-the-tables)) |
| `execve`, `execveat` | The strings and their pointers take at most 2 MiB (`E2BIG`); the stack is mapped whole at the exec, at most 128 MiB | Up to 6 MiB of strings; a stack that grows at a fault | gVisor (its exec and stack bounds) | The strings live in the sentry's heap; the sentry grows no stack ([memory-and-processes.md](memory-and-processes.md#known-differences)) |
| `mount` with `MS_NOSYMFOLLOW` | A new mount or a remount answers `EINVAL`; a bind, a move and a change of propagation take no mount flag | Takes the flag | The sentry | The sentry's walk does not keep the rule, so the sentry does not accept it; `fsmount` refuses the attribute too |
| A `proc` mount with `hidepid` other than `off` or 0, `gid` or `subset`; any option of `sysfs` or `mqueue` but the defaults | `EINVAL` | Takes them | The sentry | The sentry's trees apply no option, and a call must not answer 0 for a change it did not make ([files-and-paths.md](files-and-paths.md#known-differences)) |
| A socket option off the sentry's list; `SO_ATTACH_FILTER` on a TCP socket | `ENOPROTOOPT`; `EPERM` | Takes them (with `CAP_NET_ADMIN` where Linux asks it) | The sentry (gVisor's host network takes an option off its list and does nothing) | Only the common paths of the guest's socket code are reached, and no tenant program reaches the guest's BPF checker ([network-and-ipc.md](network-and-ipc.md#known-differences)) |
| A `SIOCS*` request that changes an interface; `SIOCDEVPRIVATE` | `ENOTTY` | `EPERM` without `CAP_NET_ADMIN`, else the change | gVisor (its host network) | Only the reads that change nothing pass ([io-and-pseudo-files.md](io-and-pseudo-files.md#known-differences)) |
| `TCXONC` on a terminal | `ENOTTY` | Stops and starts the output | gVisor | The sentry's terminal keeps no flow control ([io-and-pseudo-files.md](io-and-pseudo-files.md#known-differences)) |

The area pages list every other difference: the socket kinds, the scheduling policies, the device nodes, the attribute names and
the mount kinds that the sentry refuses by design.

## Counts of unknown and refused calls

| Case | Answer | Count and log |
|---|---|---|
| A number with no arm | `ENOSYS` | One count for each number below 1,024; every number from 1,024 up, which the tenant chooses, shares one count. The first call of each count logs "refused call" with the number and the process |
| A fixed-error arm ([Numbers with no handler](#numbers-with-no-handler)) | The arm's error | Not counted |
| A refusal by a rule of the sentry's own | The rule's error | One count for each kind; the first of each kind logs "refused request" with the kind, the call number, the process and the error. The kinds are in [architecture.md](architecture.md#refusals). A refusal is an error path, so the count costs no served call |
| A request answered 0 with no effect | 0 | Counted by kind; the first logs "request with no effect" |
| A filter's verdict, a tracer's skip | The verdict | Not counted by the sentry |

The counts choose the next calls to build: a call that programs meet shows in the counts by number. The metrics of the control
channel export them ([integration.md](integration.md)).

**Call metrics** are off at the start, and a control request turns each on. While both are off, a call exit reads one field of
the thread. Counts by number use 512 counters; a number from 511 up shares the last. The histogram of dispatch time has 18
buckets: bucket `i` holds the dispatches of fewer than `2^(8+i)` cycles, and the last one all longer ones. A thread counts in a
table of its own and adds it to the shared counters at each 256th call exit and at its end.

## The call table

All 321 numbers the sentry names. A number not in this table answers `ENOSYS` ([Numbers with no handler](#numbers-with-no-handler)).

| Nr | Call | Served by | Rule |
|---|---|---|---|
| 0 | `read` | Both | Real regular/memfd/pipe/FIFO/socket: guest I/O by switcher request or at the enter (1 MiB, 64 segments each); regular file in pages of numbers: switcher alone; terminal, /proc, /sys, /dev, signalfd served by sentry; not readable EBADF, then epoll/pidfd/nsfs EINVAL, then range past user half EFAULT |
| 1 | `write` | Both | As read; blocking pipe/socket writes loop to completion; SIGPIPE and RLIMIT_FSIZE (EFBIG+SIGXFSZ) by sentry; netlink writes rewritten; /dev/full ENOSPC; signalfd EINVAL; inotify EBADF (it opens read-only, and the access mode is checked before the kind); /dev/null and /dev/zero read no byte of the buffer; the switcher alone may answer a /dev/null write with its count |
| 2 | `open` | Both | Sentry walks the view, guest opens from mount-root/dir fd with RESOLVE_BENEATH\|NO_XDEV\|NO_MAGICLINKS\|NO_SYMLINKS, always O_NONBLOCK, asking type and inode alone; real devices EACCES; unknown flag bits dropped; O_CREAT\|O_DIRECTORY EINVAL before the path; flags in [paths](files-and-paths.md#opens) |
| 3 | `close` | Sentry | Number freed whatever the answer; flush error answered; a number an enter still names gets the switcher placeholder |
| 4 | `stat` | Both | Real: guest stat by one switcher request with no descriptor, under RESOLVE_NO_XDEV\|NO_SYMLINKS: a link (ELOOP) takes the sentry's walk, so the resolved file's view mount decides ([path calls](files-and-paths.md#path-calls)); sentry trees synthesized; ids mapped to the caller's user namespace |
| 5 | `fstat` | Both | Real non-O_PATH fd, first userns: guest fstat at the enter; switcher may answer with no exit for a regular file that the address space's pages of numbers name; else the sentry's stat: a real fd by the guest's fstat with ids mapped to the caller's user namespace, others synthesized |
| 6 | `lstat` | Both | As stat, no follow |
| 7 | `poll` | Both | nfds (32 bits) >RLIMIT_NOFILE or >2^20 EINVAL (Linux has no 2^20 bound); sentry objects through eventfd mirrors, a pidfd through a guest pipe (POLLIN from the process's end, POLLHUP beside it from the reap; POLLOUT dropped from the asked events); sentry files without poll report DEFAULT_POLLMASK (POLLIN\|POLLOUT\|POLLRDNORM\|POLLWRNORM), /dev/random POLLIN\|POLLRDNORM; a timeout other than 0 whose end passed before a sleep sleeps the thread's slack once ([time](signals-and-time.md#time)); events land at the thread's return |
| 8 | `lseek` | Both | O_PATH EBADF, then whence>4 EINVAL for every file; real file: guest lseek at the enter, a regular file in the pages of numbers by the switcher alone; pipe/FIFO/socket/terminal ESPIPE; /proc seq file SEEK_END EINVAL; /dev devices, epoll and signalfd answer 0 (gVisor ESPIPE for a signalfd) |
| 9 | `mmap` | Both | Sentry places and records, switcher maps (fixed vm_mmap); MAP_HUGETLB ENOMEM/EINVAL (counted); PROT beyond RWX EINVAL; non-regular/memfd file ENODEV; MAP_GROWSDOWN: private anonymous only (else EINVAL), never grows; RLIMIT_DATA ENOMEM; see [memory calls](memory-and-processes.md#memory-calls) |
| 10 | `mprotect` | Both | PROT_SEM ignored; PROT_GROWSDOWN reaches down to the stack mapping's start, EINVAL on any other, a MAP_GROWSDOWN map too (Linux takes it); PROT_GROWSUP EINVAL; len 0 answers 0 before the prot bits; EACCES for write on RO shared or exec on noexec map; RLIMIT_DATA ENOMEM; guest mprotect via switcher |
| 11 | `munmap` | Both | Unaligned, len 0, past TASK_SIZE EINVAL; switcher unmaps, record cut |
| 12 | `brk` | Both | Linux rules incl. RLIMIT_DATA (the heap with the program's data, and a growth with every private writable mapping), vm.max_map_count and, after mlockall(MCL_FUTURE), RLIMIT_MEMLOCK; grows by fixed-noreplace map; failure answers old end |
| 13 | `rt_sigaction` | Sentry | sig 1..64, sigsetsize 8, KILL/STOP with a non-NULL act EINVAL; act read before the number is checked; unknown SA_ bits cleared and read back clear; a handler without SA_RESTORER is taken, and its delivery ends the process by SIGSEGV; an action that ignores the signal drops it from every queue |
| 14 | `rt_sigprocmask` | Sentry | how checked only when set!=NULL; sigsetsize!=8 EINVAL; KILL/STOP stripped |
| 15 | `rt_sigreturn` | Sentry | ucontext read at sp (switcher copies 512 B); bad frame SIGSEGV; user rflags only; the frame's uc_stack becomes the alternate stack, and a refused one is no error; FPU restored at the enter |
| 16 | `ioctl` | Both | Per-kind allow-list ([ioctl](io-and-pseudo-files.md#ioctl)), else ENOTTY; FICLONE/FICLONERANGE/FIDEDUPERANGE EOPNOTSUPP after the kernel's checks of the files (EBADF, EXDEV, EISDIR, EINVAL); SIOCETHTOOL EOPNOTSUPP; TIOCSTI EPERM; hung-up slave EIO (TIOCSPGRP ENOTTY); O_PATH EBADF |
| 17 | `pread64` | Both | off<0 EINVAL before the descriptor; O_PATH EBADF; pipe/FIFO/socket/eventfd/timerfd/inotify/terminal ESPIPE, before the access mode; off+count overflow EINVAL; real file by switcher/enter, a regular file in the pages of numbers by the switcher alone; sentry file at most 1 MiB a call |
| 18 | `pwrite64` | Both | off<0 EINVAL; ESPIPE as pread64; RLIMIT_FSIZE by sentry, at the file's end for O_APPEND; /dev and /proc writes ignore offset, but an id map or setgroups at off!=0 answers EINVAL and /proc/<pid>/mem writes at it |
| 19 | `readv` | Both | Not open for reading EBADF and epoll/pidfd/nsfs EINVAL before the array is read; iovcnt>1024 or negative len EINVAL; a segment past the user half EFAULT even with len 0; total capped MAX_RW_COUNT; an array of no bytes answers 0 and reaches no file; socket read past one request copied through sentry |
| 20 | `writev` | Both | As readv: an array of no bytes answers 0 and sends no empty datagram; datagram past one request copied, past 8 MiB EMSGSIZE; pipe write <=4096 B atomic |
| 21 | `access` | Both | mode&~7 EINVAL; guest decides when worn ids equal real ids, else sentry mode-bit check without ACLs; RO view EROFS. View-mount checks by the path-call rule ([files-and-paths.md](files-and-paths.md#metadata-calls)) |
| 22 | `pipe` | Guest | Real guest pipe kept non-blocking; sentry does the blocking; a failed copy-out (EFAULT) or a full table (EMFILE) takes back each number that the call installed |
| 23 | `select` | Both | nfds<0 EINVAL; no FD_SETSIZE cap: nfds is cut to the size of the descriptor table, as Linux (gVisor EINVAL past RLIMIT_NOFILE), and still >2^20 EINVAL (Linux takes); unopened fd EBADF; sets land at the thread's return; time left written back unless STICKY_TIMEOUTS; a timeout other than 0 sleeps the slack as poll |
| 24 | `sched_yield` | Guest | First call: sentry thread yields and publishes; then switcher runs guest sched_yield with no exit |
| 25 | `mremap` | Both | MREMAP_DONTUNMAP and unknown flags EINVAL; FIXED needs MAYMOVE; over several mappings: no FIXED, as one where Linux would merge them; FIXED with the length kept, each moves in turn; else EFAULT; old_len 0: private EINVAL, shared maps again ([memory calls](memory-and-processes.md#memory-calls)) |
| 26 | `msync` | Both | Bad flags EINVAL; MS_INVALIDATE on mlocked EBUSY; only MS_SYNC writes out: a data sync of the whole file behind each shared mapping in the range that may write; MS_ASYNC and no flag sync nothing; a hole ENOMEM, with MS_SYNC after the rest is synced |
| 27 | `mincore` | Both | Sentry range checks (EINVAL/ENOMEM/EFAULT); guest mincore at the enter; all-resident for a traced thread, and for any thread while an armed O_ASYNC file of every kind exists in the sentry (an inotify instance or a socket outside AF_UNIX/AF_INET/AF_INET6; a terminal is never armed) |
| 28 | `madvise` | Both | Guest do_madvise via switcher allow-list; advice outside 0..4, 8..25, 102, 103 EINVAL for any length (HWPOISON, SOFT_OFFLINE too); len 0 then answers 0; REMOVE/MERGEABLE/UNMERGEABLE/DONTNEED_LOCKED/COLLAPSE/GUARD_* EINVAL; DONTNEED/FREE/COLD/PAGEOUT on an mlocked range EINVAL |
| 29 | `shmget` | Both | Sentry segment per IPC ns backed by guest memfd; an existing key: EEXIST, then a size above the segment's EINVAL, then EACCES; a segment it makes: size 0 or above ULONG_MAX-2^24 EINVAL; SHM_HUGETLB EPERM/ENOMEM (counted); SHMMNI 4096 ENOSPC |
| 30 | `shmat` | Both | SHM_RDONLY/RND/REMAP/EXEC; unaligned without SHM_RND EINVAL; SHM_REMAP with address 0, given or rounded, EINVAL; a given address stays fixed where SHM_RND rounds it to 0; over a mapping without SHM_REMAP EINVAL; memfd mapped shared by switcher |
| 31 | `shmctl` | Sentry | IPC_STAT/SET/RMID/INFO, SHM_INFO/STAT/STAT_ANY, SHM_LOCK/UNLOCK (mode bit only); other EINVAL; the index of SHM_STAT(_ANY) counts by its low 15 bits, as Linux (gVisor EINVAL) |
| 32 | `dup` | Sentry | EMFILE past RLIMIT_NOFILE |
| 33 | `dup2` | Sentry | newfd<0 or >=RLIMIT_NOFILE EBADF |
| 34 | `pause` | Sentry | ERESTARTNOHAND |
| 35 | `nanosleep` | Sentry | Guest monotonic wait; an end that passed before a sleep (a sleep of 0 among them) still sleeps the thread's slack once, as Linux ([time](signals-and-time.md#time)); rem written; restart block |
| 36 | `getitimer` | Both | REAL from guest timer; VIRTUAL/PROF from sentry tick; other which EINVAL |
| 37 | `alarm` | Both | ITIMER_REAL guest CLOCK_MONOTONIC timer through watcher thread; secs taken as the whole unsigned int, with no cap; answers the seconds left rounded to the nearest, at least 1 while an alarm is pending |
| 38 | `setitimer` | Both | REAL guest timer; VIRTUAL/PROF by 4 ms sentry tick; NULL new_value disarms; both times are read and checked before which: tv_sec<0 or tv_usec outside 0..999999 EINVAL; bad which EINVAL |
| 39 | `getpid` | Sentry | PID-ns id (sentry's init reads 0); published, switcher answers later calls |
| 40 | `sendfile` | Both | Input a regular file, a memfd or a /proc, /sys file with splice_read, else EINVAL (Linux takes any input that seeks, and any with splice_read into a pipe); O_APPEND or no splice_write on a non-pipe output EINVAL; real file to real output by guest sendfile, else copied through sentry, 1 MiB pieces |
| 41 | `socket` | Both | INET/INET6 TCP, UDP, ICMP echo; UNIX; NETLINK ROUTE and KOBJECT_UEVENT only; flag bits beyond NONBLOCK\|CLOEXEC EINVAL, then family >=46 EAFNOSUPPORT, type >=11 EINVAL, INET protocol >=263 EINVAL; INET SOCK_RAW EPERM; others [sockets](network-and-ipc.md#sockets); real socket always NONBLOCK\|CLOEXEC |
| 42 | `connect` | Both | Unix path resolved in view, guest connects /proc/self/fd/N; trailing slash on a path that is no directory ENOTDIR; blocking connect loops on EINPROGRESS; with SO_SNDTIMEO ends EINPROGRESS |
| 43 | `accept` | Both | Guest accept4(NONBLOCK\|CLOEXEC), sentry waits POLLIN (SO_RCVTIMEO); Unix peer identity from sentry; address length read after the connection is taken: a negative one EINVAL, and the accepted connection is closed |
| 44 | `sendto` | Both | MSG_* beyond DONTWAIT\|NOSIGNAL\|MORE\|CONFIRM\|OOB\|EOR EOPNOTSUPP; MSG_OOB on a Unix socket EOPNOTSUPP (Linux with CONFIG_AF_UNIX_OOB takes it); length cut at MAX_RW_COUNT; netlink rewritten, past SO_SNDBUF less 32 bytes EMSGSIZE; uevent sends dropped; non-blocking no-address send carried by enter |
| 45 | `recvfrom` | Both | Flags beyond [sockets](network-and-ipc.md#sockets) receive set EOPNOTSUPP (Linux ignores); MSG_OOB on a Unix socket EOPNOTSUPP; address untagged/translated, its length read after the receive (negative EINVAL); carried by enter even when blocking |
| 46 | `sendmsg` | Both | As sendto; MSG_CMSG_COMPAT EINVAL before fd check; negative msg_namelen EINVAL; controllen>4096 ENOBUFS; cmsgs beyond SCM_RIGHTS, SCM_CREDENTIALS and listed IP/IPv6/UDP ones EINVAL; more than 253 descriptors EINVAL; a user's files in flight past RLIMIT_NOFILE ETOOMANYREFS; msg_name always resolved |
| 47 | `recvmsg` | Both | Control room <=4096; flags as recvfrom; MSG_CMSG_COMPAT EINVAL before fd check; negative msg_namelen EINVAL; SCM_RIGHTS into a full table installs what fits, sets MSG_CTRUNC and answers the data; received sockets restricted (EPERM, counted); SCM_CREDENTIALS rewritten |
| 48 | `shutdown` | Both | how to guest; datagram SHUT_RD/RDWR also sets sentry flag waking blocked receive |
| 49 | `bind` | Both | Unix path via dir fd (too long: random name then renameat2 NOREPLACE); no link followed at the last name; trailing slash EADDRINUSE if the name exists, else ENOENT; last name . or .. EADDRINUSE; umask by fchmod; netlink address <12 bytes or other family EINVAL, then groups not 1,5,7,9,11 EPERM |
| 50 | `listen` | Guest | Backlog unchanged; sentry records listener identity for SO_PEERCRED |
| 51 | `getsockname` | Both | /proc/self/fd path to tenant path; namespace tag removed; negative length EINVAL after the guest's answer; the length comes from the switcher's copy of the argument; name then length written at the thread's return |
| 52 | `getpeername` | Both | As getsockname |
| 53 | `socketpair` | Both | AF_UNIX only; flag bits beyond NONBLOCK\|CLOEXEC EINVAL; other family, in order: >=46 EAFNOSUPPORT, type >=11 EINVAL, not INET/INET6/NETLINK EAFNOSUPPORT, INET protocol >=263 EINVAL, then EOPNOTSUPP (stream, datagram, raw) or ESOCKTNOSUPPORT; UNIX type >=11 EINVAL, protocol not 0/1 EPROTONOSUPPORT |
| 54 | `setsockopt` | Both | Allow-list by level ([options](network-and-ipc.md#socket-options)); unlisted ENOPROTOOPT; optlen <0 EINVAL before fd check; SO_*BUFFORCE, TCP_REPAIR and other CAP_NET_ADMIN options EPERM; TCP_ULP ENOENT; SO_ATTACH_FILTER EPERM on TCP, taken with no effect on a device-event socket, else ENOPROTOOPT |
| 55 | `getsockopt` | Both | Same allow-list; SO_PEERCRED from sentry (no peer: 0,-1,-1); negative optlen EINVAL; optlen comes from the switcher's copy of the argument; the guest's value then its length written at the thread's return |
| 56 | `clone` | Sentry | Low 32 bits, none unknown; CLONE_PTRACE gives the child to the caller's tracer; exit signal >64 EINVAL (Linux keeps it); CLONE_NEWUSER past 32 nested levels ENOSPC (Linux 33); RLIMIT_NPROC EAGAIN and EPERM of a namespace without CAP_SYS_ADMIN come before tls>=TASK_SIZE EPERM |
| 57 | `fork` | Sentry | Child gets forked switcher address space |
| 58 | `vfork` | Sentry | Parent waits for exec/exit; only SIGKILL, process end or another thread's exec end the wait |
| 59 | `execve` | Both | Sentry loader maps ELF into new switcher space; guest opens file and checks exec right; ETXTBSY via the switcher's SET_EXE; <=5 script levels (ELOOP); EAGAIN while a set*uid left the real user over RLIMIT_NPROC; strings and pointers over RLIMIT_STACK/4, within 128 KiB..2 MiB, E2BIG (Linux to 6 MiB) |
| 60 | `exit` | Sentry | code&0xff; where every thread ends by exit, the last one to call it gives the process's status |
| 61 | `wait4` | Sentry | Options in [wait](memory-and-processes.md#exit-and-wait), else EINVAL; pid INT_MIN ESRCH; tracee rusage zero; a zombie that the wait took is reaped even where the write of its status or usage faults (EFAULT) |
| 62 | `kill` | Sentry | pid -1 skips self, ns init, zombies; a target that answers EPERM counts as found, the answer is the last other target's, ESRCH when none is found (only zombies: ESRCH, Linux 0); a missing target ESRCH before a bad signal number EINVAL; ns init ignores SIG_DFL signals, but queues one that it blocks |
| 63 | `uname` | Sentry | UTS-ns names; release 6.18.0-sentry (2.6.78-sentry under UNAME26); version #1 SMP; i686 under PER_LINUX32 |
| 64 | `semget` | Sentry | nsems 0..32000 else EINVAL; an existing key: EEXIST, then nsems above the set's EINVAL, then EACCES; a set it makes of 0 semaphores EINVAL; SEMMNS 1024000000 for a namespace and for all namespaces together ENOSPC; SEMMNI 32000 ENOSPC |
| 65 | `semop` | Sentry | As semtimedop, no timeout |
| 66 | `semctl` | Sentry | IPC_INFO/SEM_INFO/IPC_STAT/SEM_STAT(_ANY)/GETALL/GETVAL/GETPID/GETNCNT/GETZCNT/SETVAL/SETALL/IPC_SET/IPC_RMID; else EINVAL; >32767 ERANGE; the index of SEM_STAT(_ANY) counts by its low 15 bits, as Linux (gVisor EINVAL) |
| 67 | `shmdt` | Both | Unaligned or no attach EINVAL; unmaps every part |
| 68 | `msgget` | Sentry | MSGMNI 32000 |
| 69 | `msgsnd` | Sentry | len>8192 or mtype<1 EINVAL; IPC_NOWAIT EAGAIN; ENOMEM where the messages of all IPC namespaces, each with 48 bytes of record, pass 524288000 bytes |
| 70 | `msgrcv` | Sentry | MSG_COPY (needs IPC_NOWAIT, not MSG_EXCEPT), MSG_EXCEPT, MSG_NOERROR; E2BIG; ENOMSG, also for a negative index of MSG_COPY; MSG_COPY of a message longer than the buffer EINVAL under MSG_NOERROR |
| 71 | `msgctl` | Sentry | IPC_INFO/MSG_INFO/IPC_STAT/MSG_STAT(_ANY)/IPC_SET/IPC_RMID; else EINVAL; the index of MSG_STAT(_ANY) counts by its low 15 bits, as Linux (gVisor EINVAL) |
| 72 | `fcntl` | Both | Leases, F_NOTIFY, F_CANCELLK, F_DUPFD_QUERY, RW hints, unknown EINVAL (uncounted); O_PATH takes only F_DUPFD, F_DUPFD_CLOEXEC, F_GETFD, F_SETFD, F_GETFL, else EBADF; record locks in sentry table plus guest range, none through access mode 3 (EBADF); [fcntl](io-and-pseudo-files.md#fcntl) |
| 73 | `flock` | Both | LOCK_MAND answers 0, then bad op EINVAL, both before the descriptor is looked up; O_PATH EBADF; access mode 3 takes no lock (EBADF, unlock passes); real file: guest flock, blocking retried each 10 ms; sentry file: sentry lock |
| 74 | `fsync` | Guest | O_PATH EBADF; sentry file EINVAL, but a /sys attribute and a directory of /dev, devpts or an mqueue mount answer 0, as the kernel's files do |
| 75 | `fdatasync` | Guest | As fsync |
| 76 | `truncate` | Guest | len<0 EINVAL, before the path is read; dir EISDIR, any other non-regular file EINVAL, with nothing opened; RO view EROFS; a regular file of the sentry's trees takes the write check (EACCES), answers 0 and changes nothing; RLIMIT_FSIZE by sentry (EFBIG, SIGXFSZ), after the right to write (EACCES) |
| 77 | `ftruncate` | Guest | len<0 EINVAL; O_PATH EBADF; a file that is no regular file or memfd (sentry file, pipe, socket, directory) or a fd not open for writing EINVAL, before the limit; RLIMIT_FSIZE by sentry |
| 78 | `getdents` | Both | Converted from getdents64 by the sentry, never at the enter; checks and partly writable buffer as getdents64; count capped 64 KiB; sentry dirs synthesized |
| 79 | `getcwd` | Sentry | Sentry's cwd; a path that with its NUL passes PATH_MAX ENAMETOOLONG whatever the buffer, then ERANGE; ENOENT if unlinked; "(unreachable)" outside root |
| 80 | `chdir` | Both | Sentry resolves; guest checks search on dir fd; sentry trees checked by sentry |
| 81 | `fchdir` | Both | fd without a path ENOTDIR |
| 82 | `rename` | Guest | View mount at or below a name EBUSY; RO view EROFS; parents on two view mounts EXDEV; order: the parents' lookups, EXDEV, EROFS, EBUSY |
| 83 | `mkdir` | Guest | mode&~umask by sentry; an existing name EEXIST before a RO view's EROFS; sentry trees EROFS/EEXIST/ENOENT |
| 84 | `rmdir` | Guest | "." EINVAL, ".." ENOTEMPTY, mount point EBUSY |
| 85 | `creat` | Both | openat(AT_FDCWD, O_CREAT\|O_WRONLY\|O_TRUNC) |
| 86 | `link` | Guest | Across view mounts EXDEV, or EEXIST when the link's name exists; sentry-tree source EXDEV; the link's name by mkdir's order, but a source that does not resolve answers its own error first. View-mount checks by the path-call rule ([files-and-paths.md](files-and-paths.md#metadata-calls)) |
| 87 | `unlink` | Both | Name in an mqueue mount: sentry mq_unlink; mount point EBUSY |
| 88 | `symlink` | Guest | Empty target ENOENT; the link's name by mkdir's order (EEXIST before EROFS), with a trailing slash on a missing name ENOENT |
| 89 | `readlink` | Both | size is the kernel's int (the register's high half ignored): <=0 EINVAL; a real link by one guest request with no descriptor, into 256 bytes first and into 4,096 when they fill; a mount's root EINVAL with no guest call; /proc links rendered from caller's root; empty path ENOENT |
| 90 | `chmod` | Both | pts nodes by sentry; other sentry nodes EPERM, except a /proc fd link (that descriptor's file); real: guest fchmodat on an O_PATH descriptor, whose lookup error comes before EROFS. View-mount checks by the path-call rule ([files-and-paths.md](files-and-paths.md#metadata-calls)) |
| 91 | `fchmod` | Both | pty slave by sentry; RO view EROFS; no real file EPERM; an O_PATH descriptor EBADF before each of them. View-mount checks by the path-call rule ([files-and-paths.md](files-and-paths.md#metadata-calls)) |
| 92 | `chown` | Both | Ids from caller's userns (unmapped EINVAL); pts by sentry: without CAP_CHOWN only its owner names its uid, its gid or a group of the caller; sentry trees EPERM, except a /proc fd link (that descriptor's file). View-mount checks by the path-call rule ([files-and-paths.md](files-and-paths.md#metadata-calls)) |
| 93 | `fchown` | Both | As chown on fd; an O_PATH descriptor EBADF, before the ids are checked. View-mount checks by the path-call rule ([files-and-paths.md](files-and-paths.md#metadata-calls)) |
| 94 | `lchown` | Both | As chown, no follow; a link of /proc itself answers 0 with CAP_CHOWN and EPERM without, and keeps no owner. View-mount checks by the path-call rule ([files-and-paths.md](files-and-paths.md#metadata-calls)) |
| 95 | `umask` | Sentry | Sentry applies it to every create, also under a default ACL (Linux skips it there) |
| 96 | `gettimeofday` | Guest | Guest CLOCK_REALTIME; tz zeros |
| 97 | `getrlimit` | Sentry | resource>=16 EINVAL |
| 98 | `getrusage` | Sentry | SELF/CHILDREN/THREAD else EINVAL; CPU from guest clocks of sentry threads; only the two times, maxrss (the process's, for THREAD too) and the context switches are filled, the rest is 0; SELF counts the switches of ended threads and of the caller only |
| 99 | `sysinfo` | Both | Guest's 112-byte record; procs (u16 at 80) = the processes of the sentry's table, every PID ns, zombies until reaped; written at once ([sysinfo](memory-and-processes.md#prctl-and-arch_prctl)) |
| 100 | `times` | Sentry | Return value CLOCK_MONOTONIC in 1/100 s |
| 101 | `ptrace` | Sentry | Sentry's own trace state; SINGLESTEP/SYSEMU_SINGLESTEP/unknown EIO; PTRACE_O_SUSPEND_SECCOMP EINVAL, by SEIZE EIO (Linux EPERM); POKEUSR past the registers EIO but 0 into DR0-3, DR6, DR7; a partial FPU SETREGSET: NT_PRFPREG EINVAL, NT_X86_XSTATE EFAULT; [ptrace](signals-and-time.md#ptrace) |
| 102 | `getuid` | Sentry | Mapped through user ns |
| 103 | `syslog` | Stub | SIZE_BUFFER 131072; READ_ALL 0 bytes, with a null buffer or len<0 EINVAL; other actions 0..10 EPERM; any action outside 0..10 EPERM, or EINVAL for a caller with CAP_SYS_ADMIN in the first user ns |
| 104 | `getgid` | Sentry | Mapped through user ns |
| 105 | `setuid` | Sentry | -1/unmapped EINVAL; CAP_SETUID or uid/suid else EPERM; kernel capability fix-up; a change of the real uid to a user, not root, that holds more tasks than RLIMIT_NPROC succeeds, and the thread's next exec answers EAGAIN |
| 106 | `setgid` | Sentry | -1/unmapped EINVAL; CAP_SETGID or gid/sgid else EPERM; no capability fix-up |
| 107 | `geteuid` | Sentry | Mapped through user ns |
| 108 | `getegid` | Sentry | Mapped through user ns |
| 109 | `setpgid` | Sentry | [groups](memory-and-processes.md#process-groups-and-sessions); pgid<0 EINVAL; a thread's id that leads no process EINVAL; neither the caller nor its child ESRCH; another session EPERM, then a child that ran an exec EACCES, then a session leader EPERM, then a group with no member of the caller's session EPERM |
| 110 | `getppid` | Sentry | 0 for parent outside ns |
| 111 | `getpgrp` | Sentry | The caller's group ID in its PID ns ([groups](memory-and-processes.md#process-groups-and-sessions)) |
| 112 | `setsid` | Sentry | EPERM when any process of the table has the caller's process ID as its group ID (the caller too); else session and group IDs become the caller's ID and the controlling terminal is dropped ([groups](memory-and-processes.md#process-groups-and-sessions)) |
| 113 | `setreuid` | Sentry | Kernel rules |
| 114 | `setregid` | Sentry | Kernel rules |
| 115 | `getgroups` | Sentry | n<0 or below count EINVAL |
| 116 | `setgroups` | Sentry | Checked first: CAP_SETGID, setgroups allowed in ns and the ns maps the caller's egid, else EPERM; then n outside 0..65536 EINVAL; an unmapped gid EINVAL; the list is kept sorted ascending, so getgroups answers it sorted |
| 117 | `setresuid` | Sentry | Kernel rules |
| 118 | `getresuid` | Sentry |  |
| 119 | `setresgid` | Sentry | Kernel rules |
| 120 | `getresgid` | Sentry |  |
| 121 | `getpgid` | Sentry | Process outside ns ESRCH; a thread's id names its process |
| 122 | `setfsuid` | Sentry | Answers old id; unpermitted change does nothing |
| 123 | `setfsgid` | Sentry | As setfsuid |
| 124 | `getsid` | Sentry | As getpgid: a thread's id names its process; outside ns ESRCH |
| 125 | `capget` | Sentry | v1/v2/v3; unknown version: v3 written back, then EINVAL, or 0 with null data; null data 0; header pid<0 EINVAL, 0 or own thread id the caller, else a thread of the caller's PID ns, ESRCH if none; root holds 16 caps, a process in a user ns it made or joined all 41, a tenant with no root none |
| 126 | `capset` | Sentry | Unknown version EINVAL, v3 written back; header pid other than 0 or the caller's thread id EPERM; bits past capability 40 dropped, not refused; subset rules EPERM |
| 127 | `rt_sigpending` | Sentry | sigsetsize>8 EINVAL; a smaller size writes that many bytes of the set |
| 128 | `rt_sigtimedwait` | Sentry | sigsetsize 8; a timeout of 0 looks once, another sleeps the thread's slack when its end passed before a sleep; timeout EAGAIN; ERESTARTNOHAND |
| 129 | `rt_sigqueueinfo` | Sentry | siginfo read first; code>=0 or SI_TKILL EPERM unless pid is the calling thread's own id, so a thread that does not lead its process cannot name it; then missing target ESRCH, bad signal number EINVAL; RT signal past the target's RLIMIT_SIGPENDING EAGAIN; RT bound per target queue, not per user |
| 130 | `rt_sigsuspend` | Sentry | sigsetsize!=8 EINVAL; ERESTARTNOHAND |
| 131 | `sigaltstack` | Sentry | ss read first; on the alternate stack EPERM; mode not 0, SS_ONSTACK or SS_DISABLE EINVAL, SS_AUTODISARM beside any; size<2048 ENOMEM unless SS_DISABLE; SS_AUTODISARM honored: the stack is off from a handler's entry to its return and never counts as in use; old stack written last, not on a refusal |
| 132 | `utime` | Guest | Sentry trees EPERM, except a /proc fd link (that descriptor's file). View-mount checks by the path-call rule ([files-and-paths.md](files-and-paths.md#metadata-calls)) |
| 133 | `mknod` | Guest | REG/FIFO/SOCK only, the name by mkdir's order; DIR EPERM and LNK/unknown EINVAL before the path is read; CHR/BLK EPERM even with CAP_MKNOD, after EEXIST, EROFS, a removed directory's ENOENT and the guest's check of write and search of the directory; dev ignored |
| 135 | `personality` | Sentry | MMAP_PAGE_ZERO/ADDR_COMPAT_LAYOUT/READ_IMPLIES_EXEC/ADDR_LIMIT_32BIT/ADDR_LIMIT_3GB EINVAL (Linux accepts); others stored, as Linux (gVisor refuses a bit outside its list) |
| 137 | `statfs` | Both | Guest statfs, f_flags from view mount; sentry trees fixed magic, counts 0; a /proc link leads to its descriptor's file or to its path, whose mount answers (ELOOP past 40 links). View-mount checks by the path-call rule ([files-and-paths.md](files-and-paths.md#metadata-calls)) |
| 138 | `fstatfs` | Both | As statfs; sentry objects fixed magics ([mounts](files-and-paths.md#mount-views)) |
| 140 | `getpriority` | Sentry | Answers 20-nice |
| 141 | `setpriority` | Both | Nice -20..19 stored; sentry thread gets max(nice,0); RLIMIT_NICE EACCES, for root too: no process holds CAP_SYS_NICE and the limit starts at 0; a thread of another owner EPERM |
| 142 | `sched_setparam` | Both | As sched_setscheduler, policy kept |
| 143 | `sched_getparam` | Sentry | Stored priority |
| 144 | `sched_setscheduler` | Both | policy<0, null param or pid<0 EINVAL; OTHER/BATCH/IDLE stored, priority!=0 EINVAL; FIFO/RR with priority 1..99 always EPERM, even root, any other priority EINVAL; DEADLINE EINVAL, as its parameters are 0; unknown EINVAL; no process holds CAP_SYS_NICE: another owner's thread EPERM |
| 145 | `sched_getscheduler` | Sentry | Stored policy \| RESET_ON_FORK |
| 146 | `sched_get_priority_max` | Sentry | FIFO/RR 99; others 0, SCHED_EXT (7) among them; unknown EINVAL |
| 147 | `sched_get_priority_min` | Sentry | FIFO/RR 1; others 0, SCHED_EXT (7) among them; unknown EINVAL |
| 148 | `sched_rr_get_interval` | Guest | Calling sentry thread's interval; target only checked (ESRCH) |
| 149 | `mlock` | Sentry | Marks only, guest pages not locked; MEMLOCK/CAP_IPC_LOCK EPERM/ENOMEM, before the range: an end that wraps EINVAL, a hole ENOMEM; a range that cannot be read is marked and answers ENOMEM |
| 150 | `munlock` | Sentry | Clears marks; an end that wraps EINVAL; a hole ENOMEM |
| 151 | `mlockall` | Sentry | MCL_CURRENT/FUTURE/ONFAULT; marks only |
| 152 | `munlockall` | Sentry | Clears marks |
| 153 | `vhangup` | Refused | EPERM, before any check; uncounted |
| 155 | `pivot_root` | Sentry | View table only; CAP_SYS_ADMIN; [mounts](files-and-paths.md#mount-views) |
| 157 | `prctl` | Sentry | [prctl](memory-and-processes.md#prctl-and-arch_prctl); unlisted options EINVAL |
| 158 | `arch_prctl` | Sentry | SET/GET_FS, SET/GET_GS only; addr>=TASK_SIZE EPERM; others EINVAL |
| 159 | `adjtimex` | Guest | Read-only modes; any change EPERM |
| 160 | `setrlimit` | Sentry | cur>max EINVAL; NOFILE>nr_open EPERM; raising max needs CAP_SYS_RESOURCE |
| 161 | `chroot` | Sentry | CAP_SYS_CHROOT else EPERM; root per fs context |
| 162 | `sync` | Guest | syncfs of each mount root of caller's view; always 0 |
| 163 | `acct` | Refused | EPERM, before any check; uncounted |
| 164 | `settimeofday` | Refused | EPERM, even for invalid args |
| 165 | `mount` | Both | View-table mounts; real tmpfs by the broker; ramfs a scratch dir; a directory bind and a ramfs get a guest mount (a copy by the broker), which a remount changes first; proc/sysfs/mqueue: CAP_SYS_ADMIN over their namespace's owner, non-default options EINVAL; MS_SHARED, MS_NOSYMFOLLOW (Linux takes) EINVAL; disk fs EPERM; [mounts](files-and-paths.md#mount-views) |
| 166 | `umount2` | Both | View table; the broker unmounts the guest mount with its last holder. MNT_FORCE needs CAP_SYS_ADMIN over the userns of the mount's superblock (EPERM; gVisor EINVAL) and forces nothing; MNT_EXPIRE: caller's root EINVAL, in use EBUSY, else always EAGAIN; [mounts](files-and-paths.md#mount-views) |
| 167 | `swapon` | Refused | EPERM (root holds CAP_SYS_ADMIN per capget) |
| 168 | `swapoff` | Refused | EPERM |
| 169 | `reboot` | Refused | EPERM; no PID-namespace reboot, no magic check |
| 170 | `sethostname` | Sentry | CAP_SYS_ADMIN over UTS owner; len read as a 32-bit int, <0 or >64 EINVAL; the bytes are kept as given, with no UTF-8 conversion |
| 171 | `setdomainname` | Sentry | As sethostname |
| 172 | `iopl` | Refused | EPERM |
| 173 | `ioperm` | Refused | EPERM |
| 175 | `init_module` | Refused | EPERM |
| 176 | `delete_module` | Refused | EPERM |
| 179 | `quotactl` | Refused | EPERM |
| 186 | `gettid` | Sentry | Published, switcher answers later calls |
| 187 | `readahead` | Guest | As POSIX_FADV_WILLNEED; not open for reading (write-only, access mode 3, O_PATH) EBADF, then non-regular EINVAL |
| 188 | `setxattr` | Both | Only user.*, system.posix_acl_{access,default}, system.sockprotoname pass; security.*, trusted.* EPERM (setcap fails), other names EOPNOTSUPP, an unknown prefix after the write check; before the lookup: bad flags EINVAL, name empty or >255 bytes ERANGE, >64 KiB E2BIG; ACL ids from caller's userns |
| 189 | `lsetxattr` | Both | As setxattr, no follow |
| 190 | `fsetxattr` | Both | As setxattr; RO view EROFS; an O_PATH descriptor EBADF, after the flags, the name and the value are read |
| 191 | `getxattr` | Both | Name empty or >255 bytes ERANGE, before the lookup; security./trusted. ENODATA (file caps invisible), other hidden names EOPNOTSUPP, an unknown prefix after the read check (EACCES); ACL ids shown in the caller's userns (unmapped -1) |
| 192 | `lgetxattr` | Both | As getxattr, no follow |
| 193 | `fgetxattr` | Both | As getxattr on fd; an O_PATH descriptor EBADF, after the name is read |
| 194 | `listxattr` | Both | Guest list filtered to allowed names; ERANGE vs filtered size |
| 195 | `llistxattr` | Both | As listxattr, no follow |
| 196 | `flistxattr` | Both | As listxattr on fd; an O_PATH descriptor EBADF |
| 197 | `removexattr` | Both | Name rule and errors as setxattr: security.* and trusted.* EPERM, other refused names EOPNOTSUPP; name empty or >255 bytes ERANGE, before the lookup |
| 198 | `lremovexattr` | Both | As removexattr, no follow |
| 199 | `fremovexattr` | Both | As removexattr on fd; an O_PATH descriptor EBADF, after the name is read |
| 200 | `tkill` | Sentry | tid<=0 EINVAL; then missing thread ESRCH, bad signal number EINVAL, permission EPERM, in this order |
| 201 | `time` | Guest | Guest CLOCK_REALTIME seconds |
| 202 | `futex` | Sentry | Sentry queues plus switcher atomics; FUTEX_FD, *_REQUEUE_PI, unknown ENOSYS; FUTEX_CLOCK_REALTIME only with WAIT_BITSET and LOCK_PI2, else ENOSYS after the timeout of WAIT or LOCK_PI is checked; a wake count <=0 wakes one; a negative REQUEUE count EINVAL; a timed WAIT or WAIT_BITSET whose end passed before a sleep (a timeout of 0 among them) sleeps the thread's slack once, the PI locks never ([futexes](signals-and-time.md#futexes)) |
| 203 | `sched_setaffinity` | Guest | Size is an unsigned int; a mask longer than the guest kernel's is cut, a shorter one zero-filled; mask read (EFAULT) before the target lookup (ESRCH); sentry checks EPERM unless caller's euid is the target's euid or uid, or CAP_SYS_NICE over the target's user ns; guest call on target's sentry thread |
| 204 | `sched_getaffinity` | Guest | Target's sentry thread mask; size is an unsigned int, 0 or not a multiple of 8 EINVAL before the target is found (ESRCH); size capped 1024 B; a size short of the guest's CPUs is the guest kernel's EINVAL; answers the count of bytes written |
| 206 | `io_setup` | Sentry | nr is 32 bits; *ctxp read first (EFAULT); nr 0 or *ctxp!=0 EINVAL, then nr>4,194,304 EINVAL; nr past 65,536 for all contexts together EAGAIN; the context id is the address of a read-only page of zeroes: no user ring |
| 207 | `io_destroy` | Sentry | Unknown context EINVAL |
| 208 | `io_getevents` | Sentry | min_nr>nr or either negative EINVAL, then the context EINVAL, then the relative timeout (EFAULT; bad timespec EINVAL; 0 one look; another sleeps the slack when its end passed before a sleep); events completed at submit; at most nr taken; a fault of the copy gives them back (EFAULT); none: interrupted EINTR, dead EINVAL, else 0 ([AIO](io-and-pseudo-files.md#linux-aio)) |
| 209 | `io_submit` | Both | nr<0 EINVAL, context EINVAL, nr cut to the capacity; each pointer and 64-byte request read (EFAULT); completes synchronously via pread/pwrite/preadv/pwritev/fsync/fdatasync; POLL/NOOP EINVAL; IOCB_FLAG_IOPRIO checks aio_reqprio as ioprio_set does; one buffer is cut to MAX_RW_COUNT before its checks; a failed write-out of RWF_DSYNC/RWF_SYNC is the request's event, not the call's error |
| 210 | `io_cancel` | Sentry | A handler that always ends in EINVAL after key and context checks (nothing in flight); the key is read before the context is looked up, so an unreadable iocb EFAULT |
| 212 | `lookup_dcookie` | No handler | The default arm: `ENOSYS`, counted and logged (listed again below) |
| 213 | `epoll_create` | Both | size<=0 EINVAL; real guest epoll plus sentry mirrors |
| 217 | `getdents64` | Both | Real dir: guest getdents64 at the enter where the whole buffer is writable; O_PATH EBADF, then not a directory ENOTDIR, then count>INT_MAX EINVAL; count capped 64 KiB; sentry dirs synthesized; a partly writable buffer gets the whole entries that fit (EFAULT where none), the directory keeps the rest |
| 218 | `set_tid_address` | Sentry | Stores clear_child_tid |
| 219 | `restart_syscall` | Sentry | Resumes sleep/poll/futex block; none EINTR |
| 220 | `semtimedop` | Sentry | nsops (the low 32 bits of its register) 1..500: 0 EINVAL, more E2BIG; EFBIG; a relative timeout whose end passed before a sleep (0 among them) sleeps the thread's slack once; timeout EAGAIN; signal EINTR never restarted; SEM_UNDO, with one undo record for each process |
| 221 | `fadvise64` | Guest | O_PATH EBADF; sentry file: len<0 or advice outside 0 to 5 EINVAL, else 0 with nothing done, as the kernel answers a file with no backing device |
| 222 | `timer_create` | Both | Guest timer signalling the watcher; PROCESS_CPUTIME by tick; MONOTONIC_RAW/COARSE EOPNOTSUPP; other process CPU clock EINVAL; 64-byte sigevent read before the clock check; EAGAIN once the caller's user holds as many timers as its soft RLIMIT_SIGPENDING, before the sigev_notify and signal checks |
| 223 | `timer_settime` | Both | NULL new_value EINVAL; both times checked before the timer is looked up: tv_sec<0 or tv_nsec outside 0..999999999 EINVAL, then unknown id EINVAL; TIMER_ABSTIME |
| 224 | `timer_gettime` | Both | Guest timer or tick state |
| 225 | `timer_getoverrun` | Sentry | Overrun of last delivered signal |
| 226 | `timer_delete` | Both | Unknown id EINVAL |
| 227 | `clock_settime` | Refused | EPERM, before the clock id is checked |
| 228 | `clock_gettime` | Both | Guest clocks; process CPU clock summed by sentry; by-fd clocks EINVAL |
| 229 | `clock_getres` | Both | Guest; process CPU clocks 1 ns |
| 230 | `clock_nanosleep` | Sentry | Clock checked per ID (unknown `EINVAL`; `CLOCK_THREAD_CPUTIME_ID`, `MONOTONIC_RAW`, the coarse clocks and a clock by descriptor `EOPNOTSUPP`; the caller's own thread CPU clock `EINVAL`); an absolute value on a wall or boot clock converted once to a monotonic deadline; a process CPU clock or another thread's CPU clock waited on that clock; on any other clock an end that passed before a sleep still sleeps the thread's slack once ([time](signals-and-time.md#time)) |
| 231 | `exit_group` | Sentry | code&0xff |
| 232 | `epoll_wait` | Both | maxevents<=0 or >INT_MAX/12 EINVAL; signal EINTR even with SA_RESTART |
| 233 | `epoll_ctl` | Both | Bad op EINVAL; regular/dir/unpollable sentry file EPERM, /dev/random is taken; EPOLLEXCLUSIVE with EPOLL_CTL_MOD, or added for an epoll or with a flag outside EPOLLIN, EPOLLOUT, EPOLLERR, EPOLLHUP, EPOLLWAKEUP, EPOLLET, EINVAL; second interest of a terminal EEXIST |
| 234 | `tgkill` | Sentry | tgid<=0 or tid<=0 EINVAL; then tid not in tgid ESRCH, bad signal number EINVAL, permission EPERM, in this order |
| 235 | `utimes` | Guest | usec outside [0,1e6) EINVAL; sentry trees EPERM, except a /proc fd link (that descriptor's file). View-mount checks by the path-call rule ([files-and-paths.md](files-and-paths.md#metadata-calls)) |
| 237 | `mbind` | Sentry | Recorded per range; only node 0 (else EINVAL); moves nothing; MPOL_MF_MOVE_ALL without CAP_SYS_NICE EPERM; an unmapped page in the range EFAULT; a split past vm.max_map_count ENOMEM |
| 238 | `set_mempolicy` | Sentry | Modes 0..6 stored, nothing moved |
| 239 | `get_mempolicy` | Sentry | One node; MPOL_F_MEMS_ALLOWED with another flag EINVAL; an address without MPOL_F_ADDR EINVAL; MPOL_F_ADDR of an unmapped address EFAULT; a maxnode whose rounding wraps writes no word, as Linux (gVisor EINVAL) |
| 240 | `mq_open` | Sentry | Queues per IPC ns; always close-on-exec; empty name ENOENT, then a full fd table EMFILE before a queue is made; 256 queues ENOSPC, then mq_maxmsg 1..10, mq_msgsize 1..8192 else EINVAL (CAP_SYS_RESOURCE: no count, 65536, 16 MiB); RLIMIT_MSGQUEUE EMFILE, charged to the real user across namespaces |
| 241 | `mq_unlink` | Sentry | The queue's owner, the user that made the IPC namespace (0 for the first) or CAP_FOWNER, else EPERM; an empty name or no such queue ENOENT; a name of . or .. or with a slash EACCES |
| 242 | `mq_timedsend` | Sentry | prio (the low 32 bits of its register) >=32768 EINVAL; EMSGSIZE; ETIMEDOUT |
| 243 | `mq_timedreceive` | Sentry | len<msgsize EMSGSIZE |
| 244 | `mq_notify` | Sentry | SIGEV_THREAD EOPNOTSUPP; other unknown EINVAL; SIGEV_SIGNAL of a signal above 64 EINVAL; all 64 bytes of sigevent are read (EFAULT); registered EBUSY; a registration ends at each end of the queue's descriptor in its process, and nothing is sent after an exec |
| 245 | `mq_getsetattr` | Sentry | Only O_NONBLOCK settable, else EINVAL |
| 246 | `kexec_load` | Refused | EPERM |
| 247 | `waitid` | Sentry | [wait](memory-and-processes.md#exit-and-wait); none of WEXITED, WSTOPPED, WCONTINUED EINVAL; P_PID id<=0, P_PGID or P_PIDFD id<0 EINVAL; P_PIDFD on no pidfd EBADF; WNOHANG with nothing zeroes 128 B; a pidfd with O_NONBLOCK waits as WNOHANG and, without WNOHANG, answers EAGAIN where no child changed |
| 250 | `keyctl` | Sentry | Only GET_KEYRING_ID, JOIN_SESSION_KEYRING, SETPERM, DESCRIBE; else ENOSYS; special ids: session keyring served, group keyring EINVAL, the other six ENOSYS; another id below 1 EINVAL; quota EDQUOT, not for a thread's first unnamed session keyring; join name with a leading dot EPERM, empty or >4,095 B EINVAL |
| 251 | `ioprio_set` | Sentry | Stored only; RT class needs CAP_SYS_NICE/ADMIN; other-uid target EPERM even with CAP_SYS_NICE |
| 252 | `ioprio_get` | Sentry | Stored value |
| 253 | `inotify_init` | Guest | Real guest inotify |
| 254 | `inotify_add_watch` | Both | Mask 0 or with a bit outside ALL_INOTIFY_BITS EINVAL before the descriptor; IN_MASK_ADD with IN_MASK_CREATE EINVAL; path resolved in view; guest watches via /proc/self/fd; /proc,/sys via scratch mirrors; other sentry nodes ENOENT |
| 255 | `inotify_rm_watch` | Both | Not held or O_PATH EBADF; not an inotify EINVAL; the guest's rm_watch answers (unknown watch EINVAL); then the sentry drops its record of a mirror watch and each mirror no live watch sees ([inotify](io-and-pseudo-files.md#inotify-and-o_async)) |
| 257 | `openat` | Both | As open |
| 258 | `mkdirat` | Guest | As mkdir |
| 259 | `mknodat` | Guest | As mknod |
| 260 | `fchownat` | Both | NOFOLLOW\|EMPTY_PATH else EINVAL. View-mount checks by the path-call rule ([files-and-paths.md](files-and-paths.md#metadata-calls)) |
| 261 | `futimesat` | Guest | As utimes. View-mount checks by the path-call rule ([files-and-paths.md](files-and-paths.md#metadata-calls)) |
| 262 | `newfstatat` | Both | NOFOLLOW\|EMPTY_PATH\|NO_AUTOMOUNT and the AT_STATX_SYNC_TYPE bits else EINVAL; NULL path with AT_EMPTY_PATH is the empty path, without it EFAULT; an empty path needs AT_EMPTY_PATH (ENOENT) and stats dirfd as fstat does |
| 263 | `unlinkat` | Both | Flags beyond AT_REMOVEDIR EINVAL |
| 264 | `renameat` | Guest | As rename |
| 265 | `linkat` | Guest | FOLLOW\|EMPTY_PATH else EINVAL; EMPTY_PATH needs opener creds or CAP_DAC_READ_SEARCH else ENOENT; a descriptor's file (EMPTY_PATH or a followed /proc fd link) on another view mount EXDEV too. View-mount checks by the path-call rule ([files-and-paths.md](files-and-paths.md#metadata-calls)) |
| 266 | `symlinkat` | Guest | As symlink |
| 267 | `readlinkat` | Both | As readlink; an empty path reads the link that dirfd holds (a link opened O_PATH\|O_NOFOLLOW), ENOENT for any other descriptor and for AT_FDCWD |
| 268 | `fchmodat` | Both | As chmod, flags 0. View-mount checks by the path-call rule ([files-and-paths.md](files-and-paths.md#metadata-calls)) |
| 269 | `faccessat` | Both | As access. View-mount checks by the path-call rule ([files-and-paths.md](files-and-paths.md#metadata-calls)) |
| 270 | `pselect6` | Both | sigset size!=8 EINVAL; bad timespec EINVAL; nfds bound, EBADF, sets and the slack as select; time left written back unless STICKY_TIMEOUTS |
| 271 | `ppoll` | Both | sigsetsize!=8 or bad timespec EINVAL; nfds bound, events and the slack as poll; time left written back after the events unless STICKY_TIMEOUTS |
| 272 | `unshare` | Both | NEWNS/UTS/IPC/PID/USER/CGROUP/NET, FS, FILES, SYSVSEM only; NEWTIME EINVAL; THREAD/SIGHAND/VM: a no-op where the caller shares none, EINVAL where it shares (gVisor EINVAL always); each namespace is made before any change; each real directory mount of a NEWNS copy is a guest mount of its own (a copy by the broker) |
| 273 | `set_robust_list` | Sentry | len!=24 EINVAL; walked at exit (<=2048) |
| 274 | `get_robust_list` | Sentry | EPERM without ptrace-read |
| 275 | `splice` | Both | len 0 answers 0 before the flags; flags>0xf EINVAL; two real fds guest splice; sentry-side file or netlink copies <=64 KiB through sentry: no pipe side, no splice_read, no splice_write or an O_APPEND output EINVAL; a pipe input goes by tee first and gives up only what the output took |
| 276 | `tee` | Guest | flags>0xf EINVAL, then len 0 answers 0; input not open for reading or output not for writing EBADF; side without real fd EINVAL |
| 277 | `sync_file_range` | Guest | O_PATH EBADF; sentry file: flags beyond 7 or a bad range EINVAL, then a device, a terminal or an anonymous file ESPIPE, else 0 |
| 280 | `utimensat` | Guest | NOFOLLOW\|EMPTY_PATH else EINVAL; bad nsec EINVAL; NULL path: the file of dirfd, O_PATH EBADF; an empty path with EMPTY_PATH takes O_PATH too; sentry trees EPERM, except a /proc fd link (that descriptor's file). View-mount checks by the path-call rule ([files-and-paths.md](files-and-paths.md#metadata-calls)) |
| 281 | `epoll_pwait` | Both | sigsetsize!=8 EINVAL |
| 282 | `signalfd` | Sentry | sizemask!=8 EINVAL; fd not a signalfd EINVAL; readiness via guest eventfd |
| 283 | `timerfd_create` | Guest | Flags beyond CLOEXEC\|NONBLOCK EINVAL; clock checked by guest |
| 284 | `eventfd` | Guest | Real eventfd; count I/O run by enter |
| 285 | `fallocate` | Guest | Order: off<0 or len<=0 EINVAL; mode beyond KEEP_SIZE\|PUNCH_HOLE\|ZERO_RANGE (COLLAPSE/INSERT/UNSHARE/NO_HIDE_STALE) or PUNCH_HOLE without KEEP_SIZE EOPNOTSUPP; not open for writing EBADF; pipe ESPIPE, directory EISDIR, sentry file ENODEV; off+len overflow EFBIG; RLIMIT_FSIZE by sentry |
| 286 | `timerfd_settime` | Guest | The time to set is read and checked before the descriptor: flags beyond TFD_TIMER_ABSTIME\|TFD_TIMER_CANCEL_ON_SET, a negative second or a nanosecond outside 0 to 999,999,999 EINVAL; then O_PATH EBADF, not a timerfd EINVAL |
| 287 | `timerfd_gettime` | Guest | Not a timerfd EINVAL; O_PATH EBADF |
| 288 | `accept4` | Both | Flags beyond NONBLOCK\|CLOEXEC EINVAL before fd check; as accept |
| 289 | `signalfd4` | Sentry | Flags beyond SFD_NONBLOCK\|SFD_CLOEXEC EINVAL |
| 290 | `eventfd2` | Guest | Flags beyond CLOEXEC\|NONBLOCK\|SEMAPHORE EINVAL |
| 291 | `epoll_create1` | Both | Flags beyond EPOLL_CLOEXEC EINVAL |
| 292 | `dup3` | Sentry | old==new or flags beyond O_CLOEXEC EINVAL |
| 293 | `pipe2` | Guest | O_CLOEXEC\|O_NONBLOCK\|O_DIRECT; O_NOTIFICATION_PIPE and others EINVAL |
| 294 | `inotify_init1` | Guest | Flags beyond IN_CLOEXEC\|IN_NONBLOCK EINVAL |
| 295 | `preadv` | Both | off<0 EINVAL before the descriptor; ESPIPE kinds as pread64; array checks as readv; one filled range carried as pread64 |
| 296 | `pwritev` | Both | As preadv; RLIMIT_FSIZE by sentry |
| 297 | `rt_tgsigqueueinfo` | Sentry | siginfo read first; tgid/tid<=0 EINVAL; the caller itself is tid; tid not in tgid ESRCH; as rt_sigqueueinfo |
| 299 | `recvmmsg` | Both | vlen is 32 bits, capped 1024; MSG_CMSG_COMPAT EINVAL, then the timeout (tv_sec <0 or tv_nsec outside 0..999999999 EINVAL), then the descriptor, for vlen 0 too; MSG_WAITFORONE; timeout checked after each message; error after first message returns count |
| 302 | `prlimit64` | Sentry | pid names a process or a thread of the caller's PID ns, else ESRCH; the limit to set is read first; other process needs equal ids or CAP_SYS_RESOURCE, else EPERM; then the checks of setrlimit; the old limit is written last, after success only, and a failed write leaves the limit set |
| 303 | `name_to_handle_at` | Both | Guest's handle of a real file with the view mount's ID (64 bits with AT_HANDLE_MNT_ID_UNIQUE); Linux-order checks: bad flag EINVAL, lookup error, a sentry-tree object EOPNOTSUPP, handle_bytes>128 EINVAL, then the handle, or EOVERFLOW with the size it needs; the mount ID is written in both |
| 304 | `open_by_handle_at` | Refused | EBADF for a dirfd other than AT_FDCWD that names no file or an O_PATH one, then EPERM, for root too (Linux serves a holder of CAP_DAC_READ_SEARCH); an arm of its own, uncounted |
| 305 | `clock_adjtime` | Guest | REALTIME as adjtimex; clocks 1..11 but 10 EOPNOTSUPP; else EINVAL |
| 306 | `syncfs` | Guest | O_PATH EBADF; sentry files answer 0 |
| 307 | `sendmmsg` | Both | vlen is 32 bits, capped 1024; MSG_CMSG_COMPAT EINVAL before fd check; vlen 0 still checks the descriptor; error after first message, a failed write of its length among them, returns count |
| 308 | `setns` | Sentry | ns fd or pidfd, an O_PATH one EBADF; no time ns; a pidfd that names the caller's own user ns EINVAL; mount ns: EPERM (CAP_SYS_ADMIN, CAP_SYS_CHROOT) before EINVAL of a shared fs context; [mounts](files-and-paths.md#mount-views) |
| 309 | `getcpu` | Stub | Always cpu 0, node 0 |
| 310 | `process_vm_readv` | Sentry | flags!=0 or count>1024 EINVAL; the local vectors as readv's (len<0 EINVAL, a range past user space EFAULT, the total cut at MAX_RW_COUNT), a remote len<0 EINVAL; an empty local transfer answers 0 before the remote vector is read, an empty remote one before the target is looked up (ESRCH); attach rights EPERM; partial count, EFAULT where no byte moved; a pending SIGKILL ends the copy |
| 311 | `process_vm_writev` | Sentry | As readv; target page protection obeyed |
| 313 | `finit_module` | Refused | EPERM, before the descriptor is checked |
| 314 | `sched_setattr` | Both | flags arg!=0 EINVAL; size rules E2BIG, with 56 written back to the size field; RT/DEADLINE with valid parameters EPERM, even root, after the kernel's EINVAL checks; util clamp ignored, but its flags with size<56 EINVAL |
| 315 | `sched_getattr` | Sentry | size 48..4096, flags 0 else EINVAL; writes all size bytes: the structure up to its 56 bytes, with the size field min(size,56), and zeros past it |
| 316 | `renameat2` | Guest | As rename; NOREPLACE\|EXCHANGE\|WHITEOUT, another bit or EXCHANGE with either EINVAL; RENAME_WHITEOUT EINVAL after the parents' lookups, EXDEV, EROFS and EBUSY (Linux makes the whiteout, with no capability); NOREPLACE: an existing destination EEXIST before a mount point's EBUSY |
| 317 | `seccomp` | Sentry | [seccomp](memory-and-processes.md#tenant-seccomp-filters); operation in the low 32 bits (gVisor: high half EINVAL); NEW_LISTENER EINVAL, and WAIT_KILLABLE_RECV, which needs it; a failed TSYNC answers the blocking thread's PID-ns id (TSYNC_ESRCH: ESRCH); filters run by sentry, allow cache for nr<512 |
| 318 | `getrandom` | Both | A flag outside NONBLOCK\|RANDOM\|INSECURE, or RANDOM with INSECURE, EINVAL; count cut to 1 MiB; 0 answers 0; carried: the guest fills the application's buffer at the enter and every error is the call's; not carried (a traced thread): the guest's getrandom into the sentry's buffer, the bytes landing at the thread's return ([getrandom](memory-and-processes.md#prctl-and-arch_prctl)) |
| 319 | `memfd_create` | Guest | Flags beyond CLOEXEC\|ALLOW_SEALING EINVAL, counted (HUGETLB, NOEXEC_SEAL, EXEC); name>249 B EINVAL |
| 320 | `kexec_file_load` | Refused | EPERM |
| 322 | `execveat` | Both | AT_EMPTY_PATH\|AT_SYMLINK_NOFOLLOW else EINVAL, after ENOENT of an empty path without AT_EMPTY_PATH and the deferred RLIMIT_NPROC EAGAIN; no-follow on a final link ELOOP; a relative path needs an open dirfd (EBADF); empty path runs fd's regular file or memfd, else EACCES |
| 324 | `membarrier` | Both | QUERY answers 0 on purpose, so a program takes its fallback (Linux the mask); flags!=0 EINVAL; GLOBAL, GLOBAL_EXPEDITED, PRIVATE_EXPEDITED run the guest's MEMBARRIER_CMD_GLOBAL, PRIVATE_EXPEDITED unregistered EPERM; both REGISTER commands recorded, GET_REGISTRATIONS answers them; SYNC_CORE, RSEQ EINVAL |
| 325 | `mlock2` | Sentry | Only MLOCK_ONFAULT else EINVAL; marks only |
| 326 | `copy_file_range` | Guest | Order: both descriptors (O_PATH EBADF), both offsets (EFAULT), flags!=0 EINVAL, sentry file EINVAL; sentry copies offsets in and writes them back only when bytes moved; RLIMIT_FSIZE by sentry: where it would end the call, a guest copy of 0 bytes gives the guest kernel's refusals (EXDEV) first |
| 327 | `preadv2` | Both | off<-1 EINVAL; off -1 is the file's position; RWF beyond HIPRI\|DSYNC\|SYNC EOPNOTSUPP (NOWAIT, APPEND, ATOMIC, DONTCACHE included), checked last as Linux does: after the descriptor and the array, and an array of no bytes answers 0 whatever its flags (gVisor EOPNOTSUPP first) |
| 328 | `pwritev2` | Both | As preadv2; RWF_DSYNC/SYNC fsync after a write |
| 329 | `pkey_mprotect` | Both | pkey (an int) 0 or -1 only, else EINVAL, checked with the prot bits after the range: len 0 answers 0 for any key; then as mprotect |
| 330 | `pkey_alloc` | Refused | ENOSPC, no argument check, uncounted |
| 331 | `pkey_free` | Refused | EINVAL |
| 332 | `statx` | Both | stx_mask always 0x7ff (+MNT_ID if asked); no BTIME/DIOALIGN; attributes only MOUNT_ROOT; [statx](files-and-paths.md#metadata-calls) |
| 333 | `io_pgetevents` | Sentry | The signal argument (set pointer, then size at +8) read first (EFAULT); then as io_getevents; then sigset size!=8 EINVAL; a signal that ends the wait with no event restarts unless a handler runs (io_getevents answers EINTR) |
| 334 | `rseq` | Refused | ENOSYS, uncounted |
| 424 | `pidfd_send_signal` | Sentry | At most one of THREAD/THREAD_GROUP/PROCESS_GROUP; fd pidfd or /proc/<pid> dir else EBADF; a PIDFD_THREAD pidfd signals its thread by default, a group scope on a thread that leads no process ESRCH; target outside the caller's PID namespace and its descendants EINVAL; zombie 0, reaped ESRCH |
| 425 | `io_uring_setup` | Refused | ENOSYS, uncounted |
| 426 | `io_uring_enter` | Refused | ENOSYS, uncounted |
| 427 | `io_uring_register` | Refused | ENOSYS, uncounted |
| 428 | `open_tree` | Both | Clone makes a detached view tree held by O_PATH fd; each directory mount of it is a guest mount of its own (a copy by the broker); the detached mounts of a namespace are bounded by fs.mount-max, apart from the attached ones (ENOSPC); [mounts](files-and-paths.md#mount-views) |
| 429 | `move_mount` | Sentry | SET_GROUP and BENEATH EINVAL; a detached tree that holds a bind of the caller's mount namespace, or of an older one, ELOOP; [mounts](files-and-paths.md#mount-views) |
| 430 | `fsopen` | Sentry | FSOPEN_CLOEXEC only; tmpfs/ramfs/proc/sysfs/devpts/mqueue; disk/fuse EPERM, others ENODEV; sysfs asks CAP_SYS_ADMIN over the owner of the caller's network namespace here (EPERM) |
| 431 | `fsconfig` | Both | SET_BINARY/PATH/PATH_EMPTY/FD EINVAL; CMD_CREATE makes real tmpfs by the broker; CMD_CREATE and CMD_RECONFIGURE need CAP_SYS_ADMIN over the userns of the context (EPERM, and a refused reconfigure fails the context); key or value >255 bytes EINVAL; a proc option but hidepid=0\|off EINVAL; O_PATH fd EBADF |
| 432 | `fsmount` | Both | NOSYMFOLLOW/IDMAP EINVAL; time mode real mount lacks EPERM; a tmpfs's guest mount takes the read-only and noexec attributes, a ramfs is a guest mount of its own (a copy by the broker); detached mounts past fs.mount-max ENOSPC; O_PATH fd EBADF |
| 434 | `pidfd_open` | Sentry | Flags beyond PIDFD_NONBLOCK\|PIDFD_THREAD or pid<=0 EINVAL; the id of a thread that leads no process opens with PIDFD_THREAD only, else ENOENT; no such id ESRCH; fd close-on-exec |
| 435 | `clone3` | Sentry | size <64 EINVAL, >4096 E2BIG; a nonzero byte past the 88 of the structure E2BIG; set_tid_size >32 or exit signal >64 EINVAL; DETACHED, NEWTIME EINVAL; INTO_CGROUP and every higher bit unknown, EINVAL; set_tid EPERM, after the flag, RLIMIT_NPROC, namespace and TLS checks of clone |
| 436 | `close_range` | Sentry | Flags beyond UNSHARE\|CLOEXEC or first>last EINVAL |
| 437 | `openat2` | Both | Struct/resolve rules [paths](files-and-paths.md#opens); flag bits outside the kernel's VALID_OPEN_FLAGS EINVAL (open drops them) and open's O_CREAT\|O_DIRECTORY rule, before the path is read; sentry scoped walk name by name, then guest open with NO_SYMLINKS |
| 438 | `pidfd_getfd` | Sentry | flags!=0 EINVAL; not a pidfd EBADF; a reaped process ESRCH; no attach right EPERM; then a process whose first thread ended, or an ended thread of a PIDFD_THREAD pidfd, ESRCH; a number not held EBADF; a PIDFD_THREAD pidfd of a thread that leads no process reads that thread's table; new fd close-on-exec |
| 439 | `faccessat2` | Both | EACCESS\|NOFOLLOW\|EMPTY_PATH; an empty path with AT_EMPTY_PATH checks the file of dirfd itself, an O_PATH one too (AT_FDCWD: the working directory), without the flag ENOENT. View-mount checks by the path-call rule ([files-and-paths.md](files-and-paths.md#metadata-calls)) |
| 441 | `epoll_pwait2` | Both | Bad timespec or sigsetsize!=8 EINVAL |
| 452 | `fchmodat2` | Both | AT_SYMLINK_NOFOLLOW\|AT_EMPTY_PATH else EINVAL; empty path: ENOENT, or with AT_EMPTY_PATH the file of dirfd, an O_PATH fd too; NOFOLLOW on a link EOPNOTSUPP, after the lookup and EROFS. View-mount checks by the path-call rule ([files-and-paths.md](files-and-paths.md#metadata-calls)) |

## Numbers with no handler

The default arm answers `ENOSYS`, counts the number and logs the first of each count
([Counts of unknown and refused calls](#counts-of-unknown-and-refused-calls)). These Linux numbers have no handler: `uselib` (134),
`ustat` (136), `sysfs` (139), `modify_ldt` (154), `_sysctl` (156), `create_module` (174), `get_kernel_syms` (177), `query_module`
(178), `nfsservctl` (180), 181 to 185, `set_thread_area` (205), `get_thread_area` (211), `lookup_dcookie` (212), 214 to 216,
`vserver` (236), `add_key` (248), `request_key` (249), `migrate_pages` (256), `vmsplice` (278), `move_pages` (279),
`perf_event_open` (298), `fanotify_*` (300, 301), `kcmp` (312), `bpf` (321), `userfaultfd` (323), 335 to 423 (unused in Linux),
`fspick` (433), `process_madvise` (440), `mount_setattr` (442), `quotactl_fd` (443), `landlock_*` (444 to 446), `memfd_secret`
(447), `process_mrelease` (448), `futex_waitv` (449), `set_mempolicy_home_node` (450), `cachestat` (451), `map_shadow_stack` (453),
`futex_wake`, `futex_wait` and `futex_requeue` (454 to 456), `statmount` (457), `listmount` (458), `lsm_*` (459 to 461), `mseal`
(462), the `*xattrat` calls (463 to 466), `open_tree_attr` (467), `file_getattr` and `file_setattr` (468, 469), and every higher
number.

`PIDFD_THREAD` is a flag of `pidfd_open`, not a number. `fchmodat2` (452) is the highest number with a handler.

**Refused with a fixed error, by an arm of the dispatch, and not counted**: 15 calls that act on the guest as a whole or past the
view answer `EPERM` before any argument check (`vhangup`, `acct`, `settimeofday`, `swapon`, `swapoff`, `reboot`, `iopl`, `ioperm`,
`init_module`, `delete_module`, `quotactl`, `clock_settime`, `kexec_load`, `finit_module`, `kexec_file_load`).
`open_by_handle_at` checks its directory descriptor first, as Linux does before the capability (`EBADF` for a number that is
closed or `O_PATH`, unless it is `AT_FDCWD`), then answers `EPERM`. `rseq` and the three `io_uring_*` calls answer `ENOSYS`;
`pkey_alloc` answers `ENOSPC`; `pkey_free` answers `EINVAL`. The tenant's root holds `CAP_SYS_ADMIN` and `CAP_DAC_READ_SEARCH` for
the sentry's own state, so these refusals are the sentry's rule, not a capability check: Linux answers `EPERM` to a caller without
the capability, and the sentry answers it to every caller. `name_to_handle_at` gives the guest kernel's handle of a real file
with the view mount's id, and `EOPNOTSUPP` for an object of the sentry's own trees; no call opens a file by its handle, because a
handle reaches any object of its file system, past the view.

A test build of the sentry with its watchdog probes adds three arms for numbers far past the table (`0x5e0001` to `0x5e0003`):
a stay in the sentry for the seconds of the first argument (600 at most), an overflow of the thread's stack, and a panic. The tests
of the watchdog and the log use them. A release build has no such arm: the three numbers reach the default arm.

## Calls by frequency

The count of a call in the target workloads says how fast its path must be. The table is one pass of 16 everyday workloads (a
file tree walked, listed, searched, copied, archived and removed; `git`; a shell loop of 500 commands; a build with `make -j4`;
interpreters and package managers that start), counted natively by call number: 3,314,923 calls. None of the 16 is a server or
an event loop. The share is an estimate: the count times what one such call costs in the sentry past its native time.

Evidence (sandbox-lab): historical measurement, switcher revision 30, one guest of 4 vCPUs (M-260).

| Call | Calls | Past native, one call | Share of the sentry's extra time |
|---|---|---|---|
| `openat` | 474,981 | 1,836 ns | 28.5 % |
| `readlink` | 912,458 | 873 ns | 26.1 % |
| `newfstatat`, `statx`, `access` | 254,105 | 962 to 987 ns | 8.1 % |
| `mmap`, `munmap`, `mprotect`, `brk` | 169,136 | 554 to 1,214 ns | 5.4 % |
| The start and the end of a process |  | 35 µs | 5.0 % |
| `close` of a file or a directory | 223,794 | 563 ns | 4.1 % |
| `lgetxattr`, `listxattr` | 82,307 | 850 to 895 ns | 2.3 % |
| A write of a file, a read or a write of a pipe | 117,704 | 600 ns | 2.3 % |
| `rt_sigaction`, `rt_sigprocmask`, `fcntl` | 125,374 | 540 to 548 ns | 2.2 % |
| `getdents64` | 44,490 | 1,251 ns | 1.8 % |
| A read of a file | 405,382 | 19 ns | 0.3 % |

What each workload's extra time is made of (the same run):

| Workload | Times native | The calls that make its extra time |
|---|---|---|
| `find` with a stat | 3.02 | `newfstatat` 40 %, `fcntl` 14 %, `getdents64` 13 %, `close` of a directory 11 %, `openat` 9 % |
| `ls -laR` | 2.53 | `statx` 22 %, `lgetxattr` 18 %, `listxattr` 17 %, `getdents64` 6 % |
| `rg -j1` | 1.97 | `openat` 40 %, `statx` 17 %, `close` 10 %, `getdents64` 8 %, `readlink` 5 % |
| `cp -a` and `rm -rf` of a tree | 1.74 | `openat` 19 %, `flistxattr` 14 %, `unlinkat` 13 %, `utimensat` 10 % |
| `tar` of a tree to a pipe | 1.60 | `openat` 27 %, the pipe's reads and writes 34 %, `newfstatat` 14 % |
| `git clone`, `status`, `grep` | 1.38 | `newfstatat` 23 %, `openat` 18 %, `unlinkat` 10 % |
| A shell loop of 500 commands | 1.17 | The start and the end of a process 51 %, `mmap` 14 %, `rt_sigprocmask` 8 %, `rt_sigaction` 6 % |
| A build with `make -j4` | 1.08 | `readlink` 39 %, `openat` 34 %, the start and the end of a process 6 %, `mmap` 4 % |

What the counts decide:

1. **The path calls carry the weight.** `openat`, `readlink`, the stat family, `close` and `getdents64` are two thirds of the
extra time. Each is 3 to 5 times native, not more: its weight is its count. Each costs one round trip and the path's own
work; [files-and-paths.md](files-and-paths.md) holds the rules that keep that work short.

2. **`readlink` of a name that is no link is a hot path.** A compiler resolves each path that it opens, name by name: one build
asks 895,595 times for 1,531 distinct paths, and 86.8 % of the answers are `EINVAL`. The handler reads a link's target into
256 bytes of the thread's stack and asks again with 4,096 bytes of room only where the target fills them (M-264).

3. **A read of a regular file costs nothing past native**, because the switcher answers it
([Calls that never reach the dispatch](#calls-that-never-reach-the-dispatch)). A handler change must never move a file read
back to an exit.

4. **Every other call pays the round-trip floor**, one round trip. Of 134 single calls measured one by one, 54 cost 460 to 760 ns past
native (median 548 ns): the round trip and little else. A request that reads the application's memory adds about 300 ns
(M-261). This is why small arguments come from the switcher's copy and small answers wait for the thread's return.

5. **The calls of a server are rare here.** The calls whose copies and deferred answers this page lists (`select`, `sendmsg`,
`getsockopt`, `capget` and their kin) are 1,161 of the 3.3 million calls. They matter to a server or an event loop, which
this run does not hold.

## Tests

| Test | Checks |
|---|---|
| Dispatch | Every number of the table reaches its handler; `open_by_handle_at` answers `EBADF` for a closed directory descriptor and `EPERM` otherwise; `lookup_dcookie` answers `ENOSYS`; `ENOSYS` is counted by number, and every number from 1,024 up under one key |
| x32 and ia32 | An x32 number exits as a call and answers `ENOSYS`; `int $0x80` and `sysenter` are `SIGSEGV` faults with trap 13 |
| Copy table | The table holds each row of [Argument copies](#argument-copies): `fcntl` as 32 bytes, `rt_sigreturn` as 512 bytes at the stack pointer, `select` as 128 and 16 bytes, a message header as 64, a socket's length as 8; no call has more than two rows; `accept`, `recvfrom` and `ioctl` have none |
| Copy or request | For each row: the call answers the same with the argument at the end of a mapping (the copy fails, the request reads), with a longer argument than the copy (a set of 1,088 bits, nine `poll` entries, two headers), and with the copies dropped by a tracer |
| Deferred answers | For each call of [Answers written at the thread's return](#answers-written-at-the-threads-return): a range that the program may not write answers `EFAULT`; a traced thread's answer is in memory at the exit stop; `getsockopt` lands the value before the length; `ppoll` with a timeout and a read-only array answers `EFAULT` and still writes the time left |
| Answered calls | A filter that does not always allow `read` turns the file answers off and keeps `getpid`; a tracer turns every answer off; an exec changes the answer of `gettid`; a thread in a child user namespace gets its own ids from `fstat` |
| Order | A tracer that changes the call number at the entry stop has the new number filtered and dispatched; a filter's `ERRNO` reaches no handler and no count |
| Area rules | Each area page's tests ([files-and-paths.md](files-and-paths.md), [io-and-pseudo-files.md](io-and-pseudo-files.md), [memory-and-processes.md](memory-and-processes.md), [signals-and-time.md](signals-and-time.md), [network-and-ipc.md](network-and-ipc.md)); the gVisor suites and the census ([gates.md](gates.md)) |
