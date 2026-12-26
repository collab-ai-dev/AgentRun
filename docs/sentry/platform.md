# The sentry's platform

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The sentry's side of the switcher and of the guest kernel: the address space and host interfaces and their Linux implementation, the spare space and the vDSO place, the room of the descriptor table, the enter as numbered steps, argument copies, results and FPU work that land at the enter, carried calls, held descriptor numbers, published answers, the pages of numbers, the futex waiter count, guarded enters and kicks, the end in a thread's place, an exec's old address space and its sweep, I/O that moves once, thread reuse, the asynchronous event watcher, wearing a file identity, close and flush, and the copy routines |
| Owner area | sentry |
| Depends on | [sentry/switcher.md](switcher.md), [sentry/architecture.md](architecture.md), [sentry/signals-and-time.md](signals-and-time.md), [sentry/files-and-paths.md](files-and-paths.md), [sentry/confinement.md](confinement.md) |

[switcher.md](switcher.md) is the kernel's contract. This page is how the sentry uses it. The run loop that calls these pieces is in
[architecture.md](architecture.md#the-run-loop).

## Two interfaces

The kernel crate of the sentry reaches the guest kernel only through two interfaces, `Space` and `Host` ([architecture.md](architecture.md#crates-and-the-platform-boundary)).
The binary implements them on Linux; a test host implements them in memory. Each fast-path hook of `Space` has a default that says
"cannot": no page copies, no deferred writes, no carried call, no deferred FPU work, no published answer, no pages of numbers, no
futex table. `answers(on)` alone defaults to true: with nothing published there is nothing to turn, and a false would make the
caller ask again at every enter. So the kernel crate behaves correctly on a platform with none of them, only slower.

**"Stops the sentry"** on these pages means a panic: the panic hook writes the `panic` record (message, thread, return addresses) and
ends the process with `_exit(134)` ([confinement.md](confinement.md#the-log)), and every tenant process ends with it. It is kept for
a state the sentry cannot leave correctly (a number that cannot be retired, a bind of the spare space that fails, a kick that fails
for a thread still inside). **"Stops the start"** is a start failure: the `start failed` record and status 1.

**Their shape.** Both are object-safe traits (`Send + Sync + Debug`), held as `Arc<dyn Space>` and `Arc<dyn Host>` on every call path:
one indirect call a request costs nothing beside the guest call it makes, and one binary serves both the Linux and the test host. Every
method answers the guest kernel's own errno: `Errno(i32)` and `SysResult<T = u64> = Result<T, Errno>`. **A real descriptor crosses
the boundary as a raw `i32`**; the kernel crate owns it in a number object, `HostFd { number: Arc<FdNumber { fd, host }> }`, whose
`FdNumber` drop calls `Host::close`. A `HostFd` dropped while a hold still names its number (the number's strong count above 1) calls `Host::retire`, which puts the
placeholder on the number (on Linux `dup3(placeholder, fd, O_CLOEXEC)`, and a failure stops the sentry); the last hold's drop frees it.
`close` answers nothing; the close's error comes back once through `close_answer(fd)`. The kernel crate holds no unsafe code; the
binary keeps it to the platform, the confinement, the broker and the copy routines, each module marked as allowing it.

**The host of a number.** A number object's `host` keeps the host alive in one of two forms. A descriptor that an open of a tenant
thread makes keeps the **opening thread's own handle**: each thread context owns one `Arc` of a handle around the host, made when the
thread starts. Any other descriptor (a pipe, a socket, a descriptor the launcher gave) keeps the host itself, and allocates no handle. The
reason is the reference count: every thread opens and closes files, and one count of the host that all of them write is one cache
line that all CPUs share. With the handle, an open and a close write only the opening thread's count. For the same reason the last
close of a file **borrows** the kernel's host, which outlives the call, and takes no count of it. Evidence (sandbox-lab): historical
measurement; these changes, with the open that reads no umask and the free number that counts no change
([When slots leave](#when-slots-leave)), made a search with four threads 2.7 and 2.4 % faster on two sets of host CPUs
([provenance.md](../provenance.md#measurements), M-146).

| Interface | Groups (each method answers `SysResult`) |
|---|---|
| `Space` | Memory: `map(SpaceMap {addr, len, prot, shared, noreserve, populate, fd: Option<i32>, offset})`, `unmap`, `protect`, `madvise`, `remap(old, old_len, new_addr: Option, new_len)`, `read(addr, &mut [u8])` (all or fail), `write`, `atomic(addr, AtomicOp) -> old` (`CompareExchange`, `Set`, `Add`, `Or`, `AndNot`, `Xor`), `set_exe(fd)`, `stat() -> (resident, swapped)`, `counts() -> SpaceCounts {anon, file, shmem, swapped, page_tables}` (default: every resident page is anonymous), `vdso()`. I/O on application pages: `io(op, fd, &[(addr, len)]) -> bytes`, `recvmsg(fd, ranges, name, control, flags) -> (bytes, name_len, control_len, msg_flags)`, `sendmsg`. Path lookups with no descriptor: `path_stat`, `path_access`, `path_readlink`, `path_listxattr`, each `Option<SysResult>` (`None`: not offered, the caller does the work). Life: `fork() -> SysResult<Arc<dyn Space>>`, `handle()`, `id()`, `enter(&mut Regs) -> SysResult<Exit>` (an error is a refused enter), `kick(tid: i32) -> SysResult<()>` (`EAGAIN` while the thread is not inside). The fast path, each with a "cannot" default (in parentheses): `numbers() -> Option<Arc<dyn Numbers>>` (`None`), `more_numbers(fd: i32) -> bool` (false); `copied_string(addr, &mut Vec<u8>) -> bool`, `copied_bytes(addr, &mut [u8]) -> bool` (false), `drop_copied()`; `defer_write(addr, &[u8]) -> bool` (false), `flush_writes() -> SysResult<()>`; `defer_call(nr: u64, args: [u64; 6], errors: CallErrors, least: u64) -> bool` (false: the caller makes the call itself), `call_done() -> Option<SysResult<u64>>` (`None`), `cancel_call()`; `defer_fpu(FrameFpu) -> bool` (false), `take_fpu() -> Option<FrameFpu>` (`None`); `publish(nr: u64, Option<Answer>) -> bool` (false), `answers(on: bool) -> bool` (true), `answered() -> u64` (the calls of the calling thread that the switcher answered so far; 0), `futex_table() -> bool` (makes the space's waiter table where it has none; false: every wake exits), `futex_waiters(addr: u64, delta: i32)` (adds `delta` to the count of the word's slot, from any thread; nothing). `FrameFpu` is `Save {addr: u64, size: usize}` (write the state to the area at `addr` of `size` bytes, then give the initial state), `Restore {addr: u64}` or `Init`. `AtomicOp` acts on a 32-bit word: `CompareExchange(expected: u32, new: u32)`, `Set(u32)`, `Add(u32)` (wrapping), `Or(u32)`, `AndNot(u32)` (clears the bits), `Xor(u32)`; the request answers the word before. `Exit` is `Syscall {nr}`, `Fault {signo, code, trap, addr, error}`, `Signal`, `Kick`, `CallFailed {errno}`, `CallShort {count}`, `CallNotRun` or `FrameFailed`; `Answer` is `Value(i64)`, `Yield`, `Futex` or `File`; `CallErrors` is `Sentry`, `Pass(Errno)` or `PassAll` |
| `Numbers` | The pages of numbers of one address space ([The pages of numbers](#the-pages-of-numbers)): `name_file(fd, real) -> Naming`, `name_sink(fd) -> Naming`, `clear(fd)`. `Naming` is `Named`, `NoPage` (the sentry has not mapped the page of this number) or `Refused` (no slot can hold the number or the descriptor) |
| `Host` | Spaces and FPU (`create_space`, `fpu_size`, `fpu_get`, `fpu_set`, `xfeatures`); threads and scheduling (`spawn`, `spawn_tenant`, `gettid`, `getpid`, `cpu_count`, `min_signal_stack`, `thread_cpu`, `own_usage`, `sched_*`, `set_nice`, `rr_interval`, `membarrier_global`, `set_timer_slack`, `launcher_rlimits`, `park(&AtomicU32, expected, timeout)`, `unpark`, `task_sleep(tid) -> TaskSleep`); the watcher and timers (`async_prepare`, `async_set`, `async_poll`, `async_take`, `async_waiting`, `timer_create/settime/gettime/delete`); guest information and clocks (`getrandom`, `reserved_ranges`, `sysinfo`, `guest_cgroup`, `guest_sys`, `clock_gettime`, `clock_getres`, `adjtimex`, `cycles`); the watchdog's reads (`served_call`, `served_args`, `host_thread`); the answered I/O counts (`answered_io(tid) -> [reads, read bytes, writes, write bytes]`); identity (`wear`, `one_user`, `access`); descriptor life (`close`, `close_answer`, `flush`, `flushes_at_close`, `runs_direct`, `new_file_systems`, `retire`, `dup`); file I/O (read, write and their positioned forms, `lseek`, sync calls, truncate, `fallocate`, `fadvise`, `flock`, `fcntl_lock`, `opened_status`, flags, pipe sizes, seals, `copy_file_range`, `sendfile`, `splice`, `tee`, `getdents64`, `getdents64_into`, `fiemap`, `fsxattr`, `name_to_handle`); paths (`openat2`, `fstat`, `open_stat`, `open_id`, `lstatat`, `statfs`, `readlinkat`, `mkdirat`, `mknodat`, `unlinkat`, `symlinkat`, `linkat`, `renameat2`, the owner, mode and time calls); extended attributes (`f*xattr`); special files (pipes, eventfd, memfd, timerfd, epoll, inotify with `inotify_watches`, `poll`); sockets (every socket call, `ifreq`, `ifconf`, timestamps); the makers (`netns_make`, `netns_socket`, `tmpfs_mount(name, options, attrs)`, `tmpfs_umount`, `tmpfs_reconfigure`, `mount_copy(source, point, set, clear)`, `mount_set_attr(root, set, clear)`) |

`TaskSleep` is `Running`, `Interruptible`, `Killable`, `Uninterruptible` or `Other` (stopped, traced, ending, or a host that cannot
tell). `FileId` is the part of a stat that never changes for an open file: `{kind (the S_IFMT bits), dev, ino}`.

The test host implements both in memory: one file behind every descriptor at fixed numbers, logs of every request it served, scripted
answers and refusals, its own pages of numbers, and an `unimplemented` panic for anything else, so a test that reaches an unscripted
call fails at once.

### The Linux address space

A Linux space is a space descriptor, a serial number unique over the sentry's life, the vDSO text address, the first descriptor of
the space (a thread's own handle points to it), the waiter table and the pages of numbers. The last two are made once and kept in
the first descriptor. The serial exists because a new descriptor can reuse a closed one's number **and** its memory address. The
space's identity, the key of its private futexes, is the address of its first descriptor's record: no two live spaces share it.

| Method | Request | Rule |
|---|---|---|
| map | `MMAP` | Always fixed; anonymous unless a file is named; shared, no-reserve and populate as asked |
| unmap, protect, advise | `MUNMAP`, `MPROTECT`, `MADVISE` | The kernel's errno |
| remap | `MREMAP` | May-move only when a destination is named |
| read | `READ` | **Always the ioctl**: a futex compare through the page made an 8-thread mutex 6 % slower (evidence (sandbox-lab), [provenance.md](../provenance.md#measurements), M-19) |
| write | `WRITE` | Page or ioctl |
| atomic | `ATOMIC` | **Always the ioctl**, as for read |
| set executable | `SET_EXE` | The ioctl |
| I/O | `IO` ops 1 to 4 | An offset above `i64::MAX` answers `EINVAL`; up to 4 ranges on the stack, more on the heap |
| `recvmsg`, `sendmsg` | `IO` ops 5 and 6 | An empty name or control passes address 0 |
| path stat | `PATH_STATX` | Through the page when the thread has one and has bound a space, else the ioctl on this space's descriptor. The mask is the basic stats (`0x7ff`) |
| path access, readlink, listxattr | `PATH_ACCESS`, `PATH_READLINK`, `PATH_LISTXATTR` | **Page only**: without a page and a bound space the method answers "not offered", and the caller opens the path itself. A directory of -1 answers `EBADF`. A listxattr list longer than `u32` answers `EINVAL` |
| path readlink | `PATH_READLINK` | First with a buffer of **256 bytes on the stack**. An answer below 256 bytes is whole. An answer of 256 bytes may be cut: the sentry asks once more with 4,096 bytes of room, and the second answer is the link as it is then |
| fork | `CLONE` | Flushes deferred writes first; the copy gets a new serial, the same vDSO, its own waiter table and its own pages of numbers |
| handle | `HANDLE` | The new descriptor points to the first one; a failure at a thread's clone answers `EAGAIN` |
| numbers | An `mmap` of the first descriptor | [The pages of numbers](#the-pages-of-numbers): made at the first ask and kept; "none" where the mapping fails |
| more numbers | An `mmap` of the first descriptor | Maps the page of one number above 511 |
| kick | `KICK` | The ioctl |
| stat, counts | `STAT` | The ioctl; `stat` reads the resident and swapped pages, `counts` the pages by kind and the bytes of the page tables. The memory watch weighs a process by `stat` through a thread's own handle ([memory-and-processes.md](memory-and-processes.md#the-memory-watch)) |
| enter | The page enter | [The enter](#the-enter) |

**Routing.** A request goes through the page only when the thread has a page and its bound space is this space; otherwise it is an
ioctl on the space's descriptor. So the loader's requests on a new image and a fork's requests on the copy use the ioctl. A path
request names no address space, so any bound space serves it. Every memory, I/O, fork and map request first flushes the thread's
deferred writes ([Results that land at the enter](#results-that-land-at-the-enter)).

**A thread between two tenant threads has no bound space.** When a tenant thread's job ends, its sentry thread binds the spare space
and records no bound space ([Thread reuse](#thread-reuse)): the spare serves no path request. Until the next enter binds a space, the
thread's path requests take the other way: `PATH_STATX` the ioctl, an open with stat `openat2` and `fstat`, and the access, readlink
and listxattr methods "not offered", so the caller opens the path. A new tenant thread's spawn job, which loads its program before
its first enter, opens that way.

**The short readlink.** Most names a program asks are no link: a program that resolves a path asks each of its names, and the answer
is an error, which needs no buffer. Evidence (sandbox-lab): historical measurement; the stack buffer saves 108 of 2,753 user
instructions for a name that is no link, and a link's own read costs the same ([provenance.md](../provenance.md#measurements), M-144).

A process that ended holds a space with no descriptor: map, unmap, protect, advise, remap, read, write, atomic, set executable, I/O,
fork and enter answer `ESRCH`; kick answers success; stat answers zero pages; the vDSO address is 0.

### The Linux host

The host holds the switcher device, the sentry's executable ranges, its own identity and capability sets, the "one user" flag
([Wearing a file identity](#wearing-a-file-identity)), the network broker ([network-and-ipc.md](network-and-ipc.md)), its cgroup, the
guest's sysfs trees, the launcher's rlimits, its process ID and mount namespace, the watcher's signalfd, a cache of filesystem magics
by device, and the **placeholder** descriptor. At its creation it reads its file identity, groups and capability sets and its
process ID, and asks the device for the placeholder; a test host with no device uses an `O_PATH` descriptor of `/`, which also
answers `EBADF` to every call. The host reads the process ID **once, before the sentry's filter**: the filter refuses `getpid`
([confinement.md](confinement.md#the-sentrys-filter)), and the ID does not change.

| Host call | Rule |
|---|---|
| FPU size | `FPU_GET` with a 1-byte buffer on the spare space; the needed size comes back with `EINVAL`; kept for the sentry's life |
| FPU get and set | `FPU_GET`, `FPU_SET` on the spare space; a set of nothing resets the state |
| Threads | A plain thread has a 512 KiB stack; a tenant thread comes from the worker pool ([Thread reuse](#thread-reuse)) |
| Thread CPU time | The three CPU clocks of the thread less their base at the thread's start, split as the kernel splits user and system time (user = runtime × virtual / profiling) |
| Scheduler status | `Cpus_allowed`, `Cpus_allowed_list`, `Mems_allowed`, `Mems_allowed_list` and the context switch counts from the thread's own status file, opened with `RESOLVE_NO_MAGICLINKS`, the counts less the base; a line the guest kernel lacks is left out |
| Affinity, nice, timer slack | Raw calls; a value other than the one every sentry thread inherited stops thread reuse ([Thread reuse](#thread-reuse)); a slack of 0 answers `EINVAL` |
| Signal stack minimum | `getauxval(AT_MINSIGSTKSZ)` of the sentry's own auxiliary vector; no call |
| Park, unpark | `FUTEX_WAIT_PRIVATE` with a relative timeout on a 32-bit word; `FUTEX_WAKE_PRIVATE` of one; errors ignored |
| Task sleep | `TASK_STATE` on the device ([Guarded enters and kicks](#guarded-enters-and-kicks)); a host with no device, or a failed request, answers `Other` |
| Answered I/O | Four volatile word reads of the named thread's page, under the page registry's lock; zeros for a thread with no page |
| Descriptors | Every pipe, eventfd, socket, accepted socket, timerfd and inotify descriptor the sentry makes is close-on-exec and non-blocking; a memfd and an epoll are close-on-exec |
| `epoll_wait`, `poll` | Raw `epoll_pwait` and `ppoll` with no signal mask; 1,024 events on the stack, not cleared, more on the heap |
| `inotify_add_watch` | Watches `/proc/self/fd/<dir>`, never a path |
| `inotify_watches` | The `inotify wd:<hex>` lines of the instance's own `fdinfo` |
| `fchmodat` | `fchmodat2` |
| Opening | `openat2` with the view's resolve rules; `RESOLVE_NO_XDEV` is removed for a directory of the sentry's own files (at most 64); flags or mode above 32 bits answer `EINVAL` |
| Open with stat | `OPEN_STATX` through the page with the basic stats when the thread has a page and a bound space, else `openat2` and `fstat` |
| Open with identity | `OPEN_STATX` through the page with the mask **type and inode only** (`STATX_TYPE |
| Access | `faccessat2(fd, "", mode, AT_EACCESS |
| Opened status | `F_GETFL` masked to the access mode, `O_APPEND`, `O_DIRECT` and `O_NOATIME`; never `O_NONBLOCK`, which is the sentry's |
| `sendfile` | The guest kernel's own `sendfile` on two real descriptors; no byte passes through the sentry |
| `fsxattr` | `FS_IOC_FSGETXATTR` (`0x801C581F`) or `FS_IOC_FSSETXATTR` (`0x401C5820`) on 28 bytes |
| `name_to_handle` | `name_to_handle_at(fd, "", handle, &mount, AT_EMPTY_PATH)`, with `AT_HANDLE_FID` (`0x200`) when asked; a buffer below 8 bytes, or a first field that names more room than the buffer has, answers `EINVAL` |
| `fiemap` | `FS_IOC_FIEMAP`; a request whose extent count (bytes 24 to 28) names more than the buffer holds (32 bytes and 56 for each extent) answers `EINVAL` |
| Filesystem magic | `fstatfs` into 120 bytes; the magic is the first 8 bytes. Kept by device when the caller names the device. `new_file_systems` forgets every kept magic |
| Clocks | The raw clock less the thread's CPU base for a CPU clock; the vDSO path only for the seven vDSO clocks when the vDSO is kept ([The clock source](#the-clock-source)) |

**Why the magics are forgotten.** A device number names a superblock only while the superblock lives; the guest kernel gives a new
one the lowest free number. So the kernel crate calls `new_file_systems` before any file of a new mount can open: at a tenant's
tmpfs mount and at a mount the launcher binds. Without it a FUSE or NFS file could take a tmpfs's answer and owe no flush. A file
holds its superblock alive, so an answer kept after a forget is still of that superblock.

**The sentry's own mappings** (its allocator's, its C library's, a thread's page, the pages of numbers, the waiter table) map no
executable page and take none of `MAP_HUGETLB`, `MAP_GROWSDOWN`, `MAP_LOCKED`, `MAP_32BIT` and `MAP_SYNC`, which reach other memory
paths of the guest kernel; the sentry's filter refuses its own `mmap` with any of them
([confinement.md](confinement.md#the-sentrys-filter)). An application's mapping is a `MMAP` request, which takes none of these flags.

## The spare space and the vDSO place

The host keeps one **spare** address space, with no vDSO and nothing mapped, for the sentry's life. It serves the FPU requests, the
page mapping of **every** sentry thread, and the bind of a thread whose tenant thread ended. A mapping holds the file of its
descriptor, and a binding holds the address space, so neither keeps the memory of an application that ended.

The start makes the spare space before any tenant code runs ([confinement.md](confinement.md#start-order)). A guest kernel whose
32-bit system calls have an entry refuses the create with `EOPNOTSUPP`, and the sentry stops with a message that names
`ia32_emulation=off`; any other error also stops the start.

Each new space is made with a vDSO at a random place:

1. Take 8 random bytes. The place is `0x7f0010000000 + (r & (2^27 - 1)) * 4096`.

2. For each executable range of the sentry, in address order: if the place's 64 pages would touch it, move the place to the end of
the range rounded up to a page.

3. Ask `CREATE` with the vDSO flag. `EPERM` (the vDSO touched the sentry's code) tries again with new bytes, at most 8 more times;
any other error is the answer.

4. The vDSO text address is the one the switcher answers.

### The clock source

Before the first clock read, the sentry finds its own `[vdso]` mapping in `/proc/self/maps`. If there is none, or its range crosses a
4 GiB boundary, it rewrites its own auxiliary vector entry `AT_SYSINFO_EHDR` (33) to `AT_IGNORE` (1), so its C library makes raw
clock calls. The range also feeds the sentry's own filter ([confinement.md](confinement.md#the-sentrys-filter)). The vDSO path serves
only `CLOCK_REALTIME`, `MONOTONIC`, `MONOTONIC_RAW`, `REALTIME_COARSE`, `MONOTONIC_COARSE`, `BOOTTIME` and `TAI`.

## The room of the descriptor table

The sentry's threads share one descriptor table of the guest kernel, which holds the real descriptors of every process of the
sandbox. The guest kernel doubles a table that needs a number past its end. Where more than one thread shares the table, the growth
waits one RCU grace period in whichever thread opened. So each doubling stops one call of one application for that long.

The sentry takes the room while it has **one thread**:

1. The call comes after the last fork whose child the sentry goes on in (a fork sizes the child's table by its open descriptors)
and before the first thread starts ([confinement.md](confinement.md#start-order)).

2. `room = 1,024`. While `room > 64`: `fcntl(any open descriptor, F_DUPFD_CLOEXEC, room - 1)`.

3. On success, close the copy and answer `room`: the table keeps its size when a number closes.

4. `EINVAL` or `EMFILE` (the number is past the limit of open files or past `fs.nr_open`): halve `room` and try again.

5. Any other error stops the start.

6. At 64 the sentry asks nothing: every process starts with 64 numbers.

The start record of the log names the room taken (`descriptor_room`). A sentry past 1,024 descriptors waits at each later doubling.

Evidence (sandbox-lab): historical measurement. The wait was 5.5 to 27.8 ms at each of the sentry's 64th, 128th, 256th, 512th, 1,024th and 2,048th descriptor (M-186). With the room, a sandbox that runs one command and ends takes 4.83 ms where it took 19.6 ms, 20 sandboxes
started at once take 22 % less time, and no case is slower but an open with its close, by 0.6 %. The room costs 8.6 KiB of kernel
memory in each sandbox
([provenance.md](../provenance.md#measurements), M-139). Room for 256 (2.1 KiB) and a thread that grows the table ahead were the
other choices.

## Per-thread state

| State | Holds |
|---|---|
| Page | The thread's shared pages, or "not yet" before the first enter |
| Bound | The serial and the identity of the space last bound |
| Page mapping | Owns the 8 KiB mapping; its end removes the thread from the page registry, then unmaps |
| Deferred bytes | Bytes of results waiting for the next enter |
| Answer slots | Which call each of the 8 answer slots holds (`0xFFFF` for none) |
| Slot serials | The thread's block of serial numbers for the pages of numbers: the next one and the block's end |
| Last close | The thread's last close and its answer |
| Worn identity | The last file identity worn, or "unknown" |
| Usage base | User and system time and switch counts when the current tenant thread was taken |
| Own thread ID | Read once: a thread keeps its ID for its life |

The **page registry** maps host thread IDs to page addresses, under one lock that readers hold while they read. The watchdog reads a
stuck thread's call and its first three arguments from it ([confinement.md](confinement.md#the-watchdog)), and the I/O accounting
reads the answered counts from it ([Published answers](#published-answers)). Each reader uses volatile word reads: a stale word is a
value of a moment before.

## The enter

Every enter comes through the calling thread's page. There is no enter by `ioctl`: the interface has one way into an application
([switcher.md](switcher.md#the-enter-through-the-page)).

1. At the first enter, attach the pages. A sentry that recorded no text range answers `EPERM`. Otherwise: `ATTACH` with the sentry's
text range **on the spare space**; then `mmap` 8 KiB shared of the spare space's descriptor at offset 0; register the page; write
the argument-copy table ([Argument copies](#argument-copies)). An error is returned (the enter is refused, and the process ends
by `SIGSEGV`); the next enter tries again, **and
skips an `ATTACH` that already succeeded** (a second `ATTACH` answers `EBUSY`, which means the pages exist; without the skip, every
later enter on that host thread would fail after one `mmap` failure and, with thread reuse, each later process it serves would die).
**No code of the sentry may use the GS base**: the page enter loads the application's GS base into the register before it enters, so the
sentry, its C library, its allocator and every dependency must keep GS free (the build checks the binary for `gs`-prefixed accesses).

2. If the bound serial differs from this space's: `BIND` on this space's descriptor, then remember the serial and identity.

3. Copy the 20 register words into page 0 with volatile word stores.

4. Write the GS base with `WRGSBASE` unless `RDGSBASE` already reads it; a non-canonical value answers `EINVAL`.

5. Make the enter call (`0x21535001`, no argument) with every caller-saved register and every vector register clobbered.

6. `ENTER_FPU`, or `EFAULT` with an FPU operation pending: clear the FPU operation and the result copies; the exit is "frame failed".

7. `EFAULT` with result copies pending (a result could not land): clear the copies, set the application's `rax` to `-EFAULT`, and
enter again. A second `EFAULT` is a refused enter.

8. `ENTER_CALL`: read and clear the call state. Not run (4) is the exit "call not run", and its result is ignored. Otherwise read
the call's result: zero or more is the exit "call short" with that count (the call moved fewer bytes than `call_least`); below
zero is "call failed" with the errno of the result.

9. Another nonzero answer is a refused enter.

10. Zero: clear the deferred bytes, copy the registers back, read the GS base with `RDGSBASE` (the application may have changed it),
and decode the exit: system call (the number from the exit code), fault (signal, trap, `si_code` as a signed 16-bit value,
address, error code), signal, kick; any other reason answers `EIO`.

The enter does not read the call state on a zero answer. **`call_done`**, which the run loop calls after every exit but the three of
step 8, reads it: a state other than done (2) answers "none"; done stores 0 in the state and answers the result, a value from -4,095
to -1 as the errno that the application took as its answer, any other as the value. `cancel_call` stores 0 in the state.

**The fields of page 0 that the sentry writes** are its inputs (registers, the call slot and its armed state, the answers field, the
FPU operation with its address and size, the answer slots and the argument-copy table) and, only while the thread is outside its
application, these fields that the switcher otherwise writes:

| Field | Value | When |
|---|---|---|
| Call state | 0 | Step 8; `call_done` of a done call; `cancel_call`; a reuse of the thread |
| Result copy count | 0 | Steps 6 and 7; a reuse |
| Argument copy count | 0 | Each drop of the copies ([Argument copies](#argument-copies)); a reuse |
| FPU operation | 0 | Step 6; `take_fpu`; a reuse |
| Answered count, the four answered I/O counters | 0 | A reuse ([Thread reuse](#thread-reuse)) |

So the switcher never reads a value that the sentry wrote while it ran the application.

**Why the page is mapped through the spare space.** The mapping holds the file of its descriptor for the thread's life. A mapping
through the thread's own first address space keeps that space until the thread ends, whatever releases it sooner
([An exec's old address space](#an-execs-old-address-space)): the pages of a fork's parent behind a child that ran another program
long since, and each lock of a file that the old image mapped. The switcher makes a thread's pages for the thread, not for an
address space, so the descriptor only names the file that the mapping holds. Evidence (sandbox-lab): historical measurement; in a
sentry that reuses no thread, a parent of 300 MiB that writes its pages after a fork held 601 MiB before and holds 321 to 323 MiB
with this rule, and a lock of a mapped file is free 20 ms after the exec in 100 of 100 rounds where it was held in 100
([provenance.md](../provenance.md#measurements), M-141).

**Why no enter by `ioctl`.** One way in is less kernel code and one hook line less in an upstream file. Evidence (sandbox-lab):
historical measurement; without the request's answer frame a round trip takes 0.582 us where it took 0.604 us
([provenance.md](../provenance.md#measurements), M-135).

**A refused enter**: `EINVAL` with a stack pointer that is not canonical and a `rip` in the user half forces `SIGBUS` with `si_code`
128 and trap 12; any other refusal, including `EIO`, `EPERM` and a bad GS base, ends the process by `SIGSEGV` with no core.

A request through the page is the call `0x21535002` with the request number and its argument; an answer between -4,095 and -1 is an
errno. The sentry also makes its own `close` and `epoll_pwait` as raw system calls by an instruction of its own text, to avoid the C
library's errno and cancellation work.

## Argument copies

At attach and at each thread reuse, the sentry writes the argument-copy table of page 0 from its call list
([system-calls.md](system-calls.md#argument-copies)). A path is a string; a fixed buffer of n bytes is kind 1 with class
`log2(next_pow2(max(n, 8))) - 3`; a buffer sized by the next argument is kind 2 (at most 256 bytes); `rt_sigreturn` copies 512 bytes
at the stack pointer. A call names at most two arguments: the first in the low byte of its entry, the second in the high byte.
Examples: `fcntl` copies its third argument as 32 bytes; `rt_sigreturn` is `(6, fixed, 6)`; `select` copies its second argument as
128 bytes and its fifth as 16.

A handler that needs an argument asks for its copy by address. The lookup takes the first `min(count, 2)` input slots, keeps a slot
whose address matches, whose length is not "not copied", and whose kind (string or not) matches the request, and checks that the copy
lies within the first 2,048 bytes of page 1. A byte copy must be at least as long as the buffer asked. With no copy, the handler reads
with `READ` (a string: at most 256 bytes first, then page by page).

**Which arguments the list may name.** Only an argument that the call always reads, at an address that is a pointer whenever it is
not null. The switcher reads with the application's own protection, and a read that fails copies nothing: the handler then reads by
a request. A tenant has no `userfaultfd` and no mapping of a device, so a read by the switcher has no side effect. The list leaves
out an argument that Linux reads **after** a wait: the length of the address of `accept` and of `recvfrom`. A copy from before the
wait is the one read that a program could tell from the kernel's. A call that can wait and reads its arguments before the wait
(`rt_sigtimedwait`, `recvmmsg`, `select`) is in the list. A call that restarts exits again and is copied again.

Evidence (sandbox-lab): historical measurement. A request that reads the application's memory costs about 300 ns. With the set and
the timeout of `select` and the header of a message copied, and the sets of `select` written at the thread's return, a `select`
that does not wait takes 1,057 ns where it took 1,756 ns, and a `sendmsg` with its `recvmsg` 2.65 us where it took 3.03 us (M-142). With the length of `getsockopt`, `getsockname` and
`getpeername`, the set and timeout of `rt_sigtimedwait`, the header of `capget` and the first header of `sendmmsg` and `recvmmsg`
copied, `capget` takes 691 ns where it took 2,481 ns and `getsockopt` 1,023 ns where it took 1,653 ns (M-143;
[provenance.md](../provenance.md#measurements)).

The sentry drops the copies (sets the count to 0) at a call exit of a traced thread (its tracer may change the memory at the entry
stop), on the slow path of signal delivery, and at exec. An answered call has at most one copy, in the low byte: publishing an answer
keeps the low byte and writes the high byte.

## Results that land at the enter

A handler writes its result to application memory as its **last step**. Instead of a `WRITE` request, it may defer the bytes, an
**answer at the thread's return** ([system-calls.md](system-calls.md#answers-written-at-the-threads-return) lists the calls):

1. Refuse (the handler writes now) when 4 results are pending or the bytes do not fit in the 2,048 bytes of page 1 from offset 2,048.

2. Copy the bytes to page 1 at `2048 + used`; fill the next result slot; raise the count; add the length rounded up to 8.

The switcher copies them out at the next enter, in the order written. A traced thread never defers: its tracer reads the result at
the exit stop.

**Which calls may defer.** Only a call with nothing to undo: when a range cannot take the bytes, the enter makes the call answer
`EFAULT` ([The enter](#the-enter), step 7), as a write by the sentry does, and the call's effect stands. `getsockopt`, `getsockname`
and `getpeername` defer the value and then its length; `capget` defers its sets as one result, as the kernel makes one copy;
`getrusage` defers its record; `select` defers its sets; the stat calls and `readlink` defer their answer; so does each other
handler that ends with one write of its answer ([system-calls.md](system-calls.md#the-call-table)). `getsockopt(SO_ERROR)` takes
the socket's pending error before its copy can fail, and Linux does too.

**Flush**: before any other memory, I/O, fork or map request, a thread with deferred bytes writes them with `WRITE` now (one load
decides the common case of none). A failed flush answers `EFAULT`. Deferred results are never pending across a request on another
space: the "last step" rule keeps them so. **A thread never defers results and arms a carried call for the same enter.**

## FPU work that lands at the enter

Signal delivery and `rt_sigreturn` use the page's FPU frame operation ([switcher.md](switcher.md#the-fpu-frame-operation)):

1. Settle first: an operation an earlier frame left is made now with host calls; a failure ends the process.

2. The FPU image is the state size (the host's FPU size, the application's state as `FPU_GET` reads it) plus 4 bytes for the magic
`0x46505845`, placed 64-aligned below `rsp - 128` (the red zone). The deferred save names that whole length as its size: the
guest kernel's frame code refuses an area smaller than the user state plus the 4-byte magic.

3. Defer a save of the image. The switcher's save is the guest kernel's own code of a signal frame: it writes the state, the
software area at offset 464 of the image (magic `0x46505853`, the length with the magic, the feature mask, the state size) and the
trailing magic, then gives the application the initial state. When the operation cannot be deferred, the sentry makes the same
bytes itself: get the state, write the software area at 464 with the host's feature mask, append the magic, write the image,
and reset the state.

4. The fixed signal frame (440 bytes: 8 + 304 + 128) is a deferred write when the FPU save was deferred, else a `WRITE`. A failed
write ends the process by `SIGSEGV` with a core.

`rt_sigreturn` takes the user context from the 512-byte copy at the stack pointer (or a read), then defers a restore of the named
image, or an init when the image address is 0. Signal delivery cancels a pending carried call before it builds a frame, and
`rt_sigreturn` arms no call. Before a tracer reads or writes a thread's FPU state, the sentry settles the pending operation.

## Carried calls

A handler may leave its call to the next enter instead of serving it: the switcher runs the same call on the sentry's real descriptor
with the application's buffer ([switcher.md](switcher.md#the-call-slot)).

**Conditions**: the thread asked no "serve it yourself" (set during a redo), it has no ptrace work bit, and the call cannot make a
file with `O_ASYNC` signal: either no file has the flag, or the kinds of the call's files meet none of the kinds of the files with
the flag ([The asynchronous event watcher](#the-asynchronous-event-watcher)). A seccomp filter does not forbid a carry: the filter
ran at the call's entry. The call being served must be the one carried,
with the application's exact buffer (for a call of one range, that range equals the call's own arguments; a vectored call of two or more
ranges passes the application's own array) and a real descriptor. **Why the limits**: a real descriptor of the sentry is non-blocking,
so a blocking write could come back short and pass as success; a pipe or FIFO write of at most `PIPE_BUF` bytes is whole or nothing, so one
enter suffices, and a longer blocking write stays in the sentry until every byte is written. `getdents64` is carried only when the whole
buffer is writable: the rare path in the sentry gives back the entries that do not fit by seeking the directory back.

| Served call | Carried as | Call pass | Least count | Further conditions |
|---|---|---|---|---|
| `read`, `pread64` | Itself | `EAGAIN` for a non-blocking file, else none | 0 | Not a socket shut for reading |
| `write`, `pwrite64` | Itself | As above | 0 | The whole write fits `RLIMIT_FSIZE`; and the target is a file, or non-blocking, or a pipe or FIFO write of at most 4,096 bytes (`PIPE_BUF`) |
| `write` of one non-empty range to a **blocking socket** | `sendto` with `MSG_DONTWAIT \| MSG_NOSIGNAL` and no address | None: `EAGAIN` comes back to the sentry | **The length** |  |
| `readv`, `writev` of one non-empty range | `read` or `write` of that range | As `read` | 0 |  |
| `readv`, `writev` of 2 or more ranges | Itself, with the application's array | As `read` | 0 | Not positioned; a write needs a file or a non-blocking target and no `RLIMIT_FSIZE` |
| `preadv`, `pwritev` | Only as the plain call of one range | As `read` | 0 |  |
| `lseek` | Itself | Every error | 0 | Not a pipe, FIFO or socket |
| `fstat`, and `newfstatat` with an empty path | `fstat` | Every error | 0 | Not `AT_FDCWD`, not in a child user namespace, not `O_PATH`, a real file |
| `getdents64` | Itself, the count clamped to 65,536 bytes (a larger buffer is still carried); a count above `INT_MAX` goes as 0, which takes no entry, as the kernel's signed count | Every error | 0 | A real directory; the whole buffer writable |
| `getrandom` | Itself, the count clamped to 1 MiB | Every error | 0 | More than 0 bytes |
| `mincore` | Itself | `EFAULT` | 0 |  |
| `sendto` | Itself, with `MSG_DONTWAIT` and `MSG_NOSIGNAL` added | `EAGAIN` | 0 | Non-blocking, no address, no control |
| `recvfrom` | Itself, with `MSG_DONTWAIT` added and `MSG_NOSIGNAL` removed | `EAGAIN` when non-blocking, else none | 0 | No address, no control, and no flag but `MSG_DONTWAIT` and `MSG_NOSIGNAL` (a `MSG_WAITALL` receive stays in the sentry, which reads a blocking stream until full) |
| `read` or `write` of an eventfd, `read` of a timerfd | 8 bytes | `EAGAIN` when non-blocking, else none | 0 | The access mode allows it |

**The least count.** Arming a call writes `call_least` beside the pass. The enter gives the application no count below it: a count
of zero or more below the least ends the enter as an error does, and the sentry goes on from the bytes that moved
([switcher.md](switcher.md#the-call-slot)). A least of 0 lets every count through. Only the blocking socket write uses a nonzero
least: the application takes that write only whole, as a blocking write is whole. Evidence (sandbox-lab): historical measurement of
a lab build with the send at the enter; a messaging bench of many threads took 16.0 % less time and one of many processes 9.5 %
less, with a fifth fewer kernel instructions ([provenance.md](../provenance.md#measurements), M-148).

The life of a carried call:

1. Dispatch arms the call (number, arguments, pass, least, then the armed state), holds the descriptor number
([Held descriptor numbers](#held-descriptor-numbers)), names the file in the pages of numbers when its turn came
([The pages of numbers](#the-pages-of-numbers)), records the real descriptor when the least is above 0, and marks the thread. The call's
exit work (`rax`, I/O accounting, the exit stop) is skipped.

2. Signal delivery at the loop top: with nothing pending the call stays armed. Otherwise cancel it, interrupt the thread itself (so a
wait of the redo ends as interrupted), and serve the call again in the sentry.

3. The guarded enter: an interrupted thread answers a kick without entering, and the call stays armed.

4. The switcher runs the call. Done: the application runs on, and the I/O is accounted at the next exit (one exit late).

5. Failed: the errno stands for the answer of the redo's first request, and the sentry serves the call again with no carry.

6. Short: the count stands for the answer of the redo's first request, and the sentry serves the call again with no carry
([I/O that moves once](#io-that-moves-once)).

7. Not run: the sentry serves the call again with no carry and no standing error.

## Held descriptor numbers

Between the dispatch that arms a call and the enter that runs it, another thread may close the descriptor or `dup2` over it. The
sentry keeps the number taken:

1. A descriptor's number is a shared object that closes the real number when the last holder drops it. The open file holds it, and a
**hold** keeps the number with no access to the file.

2. Each thread keeps holds on the numbers of the last two descriptors it carried (two slots, filled in turn; a number held already
takes no slot). It drops them at the next call exit whose number cannot name a held descriptor (anything but `read`, `write`,
`pread64`, `pwrite64`, `readv`, `writev`, `recvfrom`, `sendto`, `lseek`, `fstat`, `newfstatat`, `getdents64`).

3. When the file's last owner drops while a hold remains, the sentry **retires** the number: `dup3(placeholder, N, O_CLOEXEC)`. The
kernel closes the file and installs the placeholder in one step, so the number is never free. A failed `dup3` stops the sentry.

4. A carried call that meets the placeholder is not run, and the sentry serves the call again on the file its table names now: the
file `dup2` put there, or `EBADF` for a closed number.

5. The last hold's drop closes the placeholder copy and frees the number.

6. A close of a held descriptor answers nobody, so the sentry makes the filesystem's close flush explicitly
([Close and flush](#close-and-flush)).

**The rest of a short write goes to the same file.** The kernel's `write` holds its file for the whole call, so every byte goes to
one file. After a "call short" exit the sentry writes the rest only to the open file whose real descriptor has the number that the
thread recorded when it armed the call; the hold of rule 2 keeps that number from naming another file. Where the process's number
names another file by now or none, or the socket's write must now carry its sender, the write ends with the bytes that moved, as a
write that a signal stopped: no byte goes out again and none goes to another file.

## Published answers

The sentry publishes answers for `getpid`, `gettid`, `sched_yield` and an uncontended private futex wake
([switcher.md](switcher.md#answered-calls)), for the four file calls, and for the write of a sink ([The pages of numbers](#the-pages-of-numbers)):

| Call | When published | Answer |
|---|---|---|
| `getpid`, `gettid` | At the call | The value, in a slot the call holds or the first free one (no free slot: not published) |
| `sched_yield` | At the call, after the sentry's own yield | Kind 8 |
| `futex` | At a futex call, once the space's waiter table exists | Kind 9 |
| `read`, `pread64`, `lseek`, `fstat` | When the thread meets a table that has its pages of numbers | Kind 10, for all four or none |
| `write` | When the table names a sink at a number of the thread's call | Kind 10 |

Publishing writes the high byte of the call's descriptor and keeps the low byte. A thread records which answers it published as six
bits (process ID, thread ID, yield, futex, file, sink), and publishes each at most once.

**Settling**, inside the guarded enter after "in application" is stored: answers are wanted when the thread has no work bit, or only
a filter that always allows every answered call. The sentry computes that when the filter is installed, apart for the four value
calls, for the four file calls and for `write`. The sentry writes the page's enabled field only on a change. At every enter the four
file answers are withdrawn when the thread may no longer have them, and the sink answer when the thread may no longer have that
([Who may have the answers](#who-may-have-the-answers)). At exec the sentry withdraws every published answer and its record. A thread
that gives another a filter or a tracer sets the work word first and then kicks it if it is inside, so either the target's settle or
the kick sees the change.

**An answer that a signal ends.** A file answer that ends with `-EINTR` in the switcher exits to the sentry as a system call exit,
and the sentry serves the call: the restart rules are the sentry's ([signals-and-time.md](signals-and-time.md#restarts)).

**The counts of answered I/O.** The switcher counts in the thread's page each answered call of the read family and of the write
family, and their bytes: four 64-bit counters that only the switcher writes. A call that its descriptor or its arguments refused
(`EBADF`, `EINVAL`) counts nothing, as for a call the sentry serves. A thread's I/O account records the host thread whose page counts
for it. A reader of `/proc/<pid>/io` adds the page's four counters to the thread's own. At the thread's end the sentry folds the
counters into the thread's own counts and clears the record, under the lock of the process's state. The sentry zeroes the page's
counters before the host thread runs another tenant thread ([Thread reuse](#thread-reuse)).

## The pages of numbers

The **pages of numbers** of an address space ([switcher.md](switcher.md#the-pages-of-numbers)) hold one 64-bit **number slot** for
each descriptor number of the application. The sentry writes a number slot with a store, with **no request**. For an answered file call the
switcher reads the slot of the call's number, takes the file of the real descriptor that the slot names, reads the slot again, and
runs the call on that file where the slot holds the same value. The address space holds no reference to a file.

### Pages, slots and serials

| Item | Rule |
|---|---|
| A page | 512 number slots of 64 bits: 4,096 bytes. Number `n` has slot `n % 512` of page `n / 512` |
| Making a page | `mmap(NULL, 4096, PROT_READ |
| Pages of a space | At most 512: a number at or above 262,144 has no slot, and its calls exit to the sentry |
| The first page | Mapped when a descriptor table takes the pages. A failed mapping leaves the space with none, for its life |
| A later page | Its cells (511 atomic pointers) are allocated at the first number above 511; a page is mapped at the first of its numbers that a table names. Two threads that map one page race with a compare-and-exchange; the loser unmaps its own mapping |
| A number slot of zero | Names nothing |
| A number slot that names a file | `serial << 20 |
| A number slot that names a sink | `serial << 20 |
| A serial | A number that no number slot of any page of any space ever holds twice. A thread takes serials in blocks of 4,096 from one process-wide counter that starts at 1 (a relaxed add), so an open writes no line that another thread's open writes. When a block would start at or above `2^44 - 4096` the sentry names nothing from then on |
| Naming | A store with release order |
| Clearing | A store of zero with **sequentially consistent** order: a full barrier, which stands before the real descriptor can close and its number can name another file |
| The end of a space | Unmaps every page |

**Why the answers stay right.** The sentry writes a slot only under the lock of the descriptor table, sets it while the number
holds the open file of that real descriptor, and clears it before the number changes. A real descriptor names one file while its
open file lives. A serial is never used twice, so two reads of one value lie between one naming and its clearing, and the file the
switcher took between them is the named one. A call that races a change of its number is answered from the file before the change
or exits, as Linux answers such a race. The guest kernel's memory safety rests on none of this: the switcher takes the file through
the sentry's own descriptor table with a reference, as any system call does.

**Why slots and not requests.** A table that the sentry fills with a set request and a clear request, both under the descriptor
table's lock, costs 0.88 us for each file and makes a process of many threads wait at that lock. Evidence (sandbox-lab): historical
measurement; with an entry at each open by requests, a search with one thread was 8 % faster and a search with 16 threads 11 %
slower (M-137). With slots, the sentry is 17 % nearer to native on a search with one thread and 12 % with 16 threads, and an open
with its close costs 2 to 3 % more (M-136; [provenance.md](../provenance.md#measurements)).

### The table's slots

The descriptor table ([files-and-paths.md](files-and-paths.md#the-processs-table)) keeps, for the pages, a handle to the pages it
took, a count of the entries the pages name, and one flag in each entry: "the pages name this entry". The rule that no slot outlives
its number's hold of the file is kept **by the shape of the table's slot store**, so no caller can break it:

1. An entry leaves a number only through the store's insert (which answers the entry it replaced) and its remove. Both clear the
slot first when the flag is set: clear the flag, lower the count, clear the slot.

2. The value of a slot is read from the table's own entry, never from a caller: the real descriptor of a **regular** real file, or a
sink for the sentry's `/dev/null` device. Any other file kind is refused.

3. No function hands out a mutable entry. The close-on-exec flag changes through the store.

4. A copy of a table is another table: it has no pages, and the flag of each copied entry is clear.

5. The end of a table clears every slot it wrote. The address space can outlive the table: a process that waits for its reap holds
its memory.

Naming one number: with no pages, or no entry at the number, answer "no"; an entry whose flag is set answers "yes"; otherwise write
the slot. On "no page", map the page of the number once and write again. On "named", set the flag and raise the count.

### When a table takes the pages and names a file

A table records the space whose pages it wrote (a weak reference and the space's identity), whether naming is off, and a count of
**units** while it has no pages. The pages cost a process one mapping of the sentry and one page of kernel memory, which a command
that opens a few files and ends would pay for nothing. So a table takes the pages only at **64 units**: an open of a regular file
counts 2, and a call that asks for a slot counts 3 (32 opens, or 22 asks).

Evidence (sandbox-lab): historical measurement. The mapping and its end cost about 13 us. With no count, 1,600 short commands, 16 at
once, took 2.2 % more time and 4.2 % more cycles; with the count they are even with the base
([provenance.md](../provenance.md#measurements), M-138).

**At a call.** When dispatch arms a carried call ([Carried calls](#carried-calls)) the sentry asks for the slot when every
condition holds, in this order:

1. The served call is `read`, `pread64`, `lseek` or `fstat` itself (a `readv` carried as `read` does not count).

2. The thread may have file answers ([Who may have the answers](#who-may-have-the-answers)).

3. The number of the call still holds the same real file.

4. The file's **direct count** says yes. The count is one byte in the open file (relaxed: racing threads may lose a count, which
delays the entry by a call). The file must be regular and not `O_PATH`. Calls 1 to 7 only count. The 8th asks the host once
whether its filesystem may serve answers, and stores 8 (yes) or 255 (never), so later calls ask nothing.

5. Under the table's lock: naming is not off; no other holder shares the address map (a `vfork` child or a `CLONE_VM` sharer has a
table of its own in the space); the number holds this very file. The map's check takes no lock: before the table's lock the thread
copies the space and a weak reference of the map (through the process's address-map sharing slot, released at once), and under
the table's lock it reads the map's strong count, which must be 1, the process's own hold. A process that shares the map takes its
hold before its clone empties this table, under this table's lock, so the two cannot pass each other. A short hold of a call that
changes the mappings delays the slot to a later call. A table whose recorded space is alive and is another space
clears every slot and turns naming off. A table whose recorded space ended clears its slots, lets the pages go, starts its units
at 0 again and goes on (an identity is an address, which a later space can take). A table with no pages adds 3 units and stops
below 64; at 64 it takes the pages of the thread's space and records the space.

6. The table names the number. On success the thread publishes the four file answers.

**At an open.** `open`, `creat` and `openat` give a regular real file its slot as they give it its number, under the same lock, so
the switcher answers its calls from the first one (`openat2` installs its file as any file, which then asks at its 8th call):

1. The file is a regular real file and the thread may have file answers; else it is installed as any file.

2. `direct` is true when the thread has published the file answers **and** the file's filesystem may serve answers (asked now, and
stored in the direct count as 8 or 255). Only a thread that published met a table with pages, so only such a thread asks the
filesystem before the lock.

3. Under the lock, after the insert: naming off answers "nothing". A table with no pages adds 2 units; at 64 it answers "due",
else "nothing". A table whose recorded space is not the thread's, or ended, answers "due". Without `direct` it answers "bound".
Otherwise it names the number: "entered" or "nothing".

4. "Entered" and "bound" publish the file answers. "Due" takes the slower path: ask the filesystem, read the address map, and run
steps 5 and 6 of the call's rule.

A file that its open did not name asks at its 8th call, by the call's rule: a file from before the table took the pages, the file of
a thread's first open on a table with pages, or a file that another kind of call made.

**Other threads** of the process publish their own file answers at their own first open or file call on a table with pages:
answers live in each thread's page, nothing publishes for another thread, and a new or reused thread starts with none.

### Sinks

A write to the sentry's `/dev/null` moves no byte. The table names a **sink** at the number, and the switcher answers each later
`write` of the number with its count (at most `MAX_RW_COUNT`) and reads no byte; a buffer outside the user half exits to the
sentry.

1. At each `write` of a file of the `/dev/null` device, after the call's own checks: the thread may have the sink answer, and the
file is open for writing.

2. The file's direct count: writes 1 to 7 count; the 8th and each later one asks. The device takes no question of a filesystem.

3. The table names the number by steps 5 and 6 of the call's rule (3 units for each ask).

4. On success the thread publishes the answer of `write`.

Evidence (sandbox-lab): historical measurement; an answered write of `/dev/null` takes 0.0887 us against 0.0974 us natively, where
the same write took 0.600 us with an exit ([provenance.md](../provenance.md#measurements), M-147).

### Who may have the answers

| Answer | The thread may have it when |
|---|---|
| The four file calls | It has no work bit, or only a filter that always allows the four calls whatever their arguments; it is not in a child user namespace (the sentry writes that namespace's IDs into an `fstat`); and no file with `O_ASYNC` is of **every kind** ([The asynchronous event watcher](#the-asynchronous-event-watcher)): an inotify instance signals for the I/O of any file |
| The write of a sink | It has no work bit, or only a filter that always allows `write`. The answer writes no ID, and the device's write moves no I/O whose signal the sentry takes |

### Which filesystems

The sentry alone names the filesystems; the switcher's code is the same for all. `runs_direct` reads the magic of the file's
filesystem ([The Linux host](#the-linux-host)):

| Filesystem | Magic | Answers |
|---|---|---|
| ext4, tmpfs, XFS, Btrfs | `0xEF53`, `0x01021994`, `0x58465342`, `0x9123683E` | Every regular file. A read waits for a disk or for nothing |
| NFS | `0x6969` | Every regular file. A read waits for its server in a sleep that only a fatal signal ends; a kick does not end it ([Guarded enters and kicks](#guarded-enters-and-kicks)), and an NFSv4 wait that a kick ends answers a restart code |
| An overlay | `0x794C7630` | Every regular file. The switcher runs the overlay's own code, which the system call runs too: the call waits where the file of the layer below waits. An overlay opens no file as a stream. The tree of a tenant is an overlay of its template |
| FUSE, virtio-fs among it | `0x65735546` | A regular file **that seeks**: `lseek(fd, 0, SEEK_CUR)` succeeds. A FUSE daemon may open a file as a stream, which the system call reads with no position, where the answer reads at the file's position. A kick of a thread whose read waits for a FUSE daemon asks the daemon to interrupt; virtio-fs passes no interrupt |
| Any other, or a failed `fstatfs` |  | None |

A call that a signal or a kick stops ends as it ends in the system call: with a short count, with `EINTR`, which exits to the
sentry, or with a restart code, which the switcher gives back to the sentry to restart.

Evidence (sandbox-lab): historical measurement. On NFS a read of 4 KiB from the guest's cache takes 0.71 of the time it took with
no answer. On an overlay, random reads of 4 KiB cost 1.03 times native where they cost 1.70, and sequential reads of 4 KiB 1.07
where they cost 2.07 ([provenance.md](../provenance.md#measurements), M-145).

### When slots leave

| Event | Effect |
|---|---|
| A descriptor number is replaced (`dup2`) or removed | Clear that number's slot, by rule 1 of the table's slots |
| A table ends | Clear every slot it wrote |
| A clone with `CLONE_VM` and `CLONE_THREAD` but not `CLONE_FILES`, or `unshare(CLONE_FILES)` of a shared table by a process that has another thread | Clear every slot; naming off in both tables until exec |
| `unshare(CLONE_FILES)` of a shared table by a process of one thread | Clear every slot of the old table; the copy has none. A table that no other thread holds is not copied and keeps its slots |
| A clone with `CLONE_VM` but not `CLONE_FILES` (a `vfork` among them) | Clear every slot; the child's hold of the address map keeps every table of the map from naming while it lasts |
| Exec | Clear every slot; naming on again; the units start at 0 |
| A copy of a table | Holds no slot |

A file that comes into a **free** number counts no change in the table's change counts
([files-and-paths.md](files-and-paths.md#the-processs-table)): no thread's cache holds a free number, so an open writes no count
that the lookups of other threads read. An open that makes no file reads no umask, and an open reads the limit of open files with
no lock of the process's state: both are lines that every thread shares.

## The futex waiter count

The waiter table is mapped once for each address space, on its first descriptor, with `FUTEX_TABLE` after the mapping; a failure is
kept and the space has no table. Counting rules, for private futex keys of a counted space only:

1. A waiter adds 1 to its slot **before** it takes the queue lock and compares the futex word; a failed compare subtracts 1.

2. A dequeue or a wake subtracts 1.

3. A requeue adds 1 on the target slot before it moves the waiter, and subtracts 1 on the source after.

4. A PI waiter counts too: it adds 1 when it queues, and its hand-over, retry or dequeue subtracts 1. A plain wake of a word a PI
waiter waits for is then the sentry's, which answers `EINVAL`.

A hash collision only costs an exit. A wait spins for 5 us before it parks, only with more than one CPU, and reads the clock every 8
looks.

## Guarded enters and kicks

The progress word is `(sequence << 32) | in-application`, written only by its thread. The guarded enter raises the sequence, stores
the word with "in application" (sequentially consistent), reads the interrupted flag (sequentially consistent), and either returns a
kick at once or runs the settles and the enter, then stores the word without the bit (release). The interrupt, the park word and
`block_until` are in [architecture.md](architecture.md#waiting-waking-and-interruption). A kick re-reads the target's host thread
and address space at each try; `ESRCH` returns, `EAGAIN` tries again, and any other error stops the sentry unless the target left
its application or its host thread ended while the kick ran. A kick yields every 64 tries and writes one log line at 100,000 tries;
it never gives up.

## The end in a thread's place

A kick is no fatal signal for the guest kernel. So it does not end a **killable sleep**, a sleep of the guest kernel that only a fatal
signal ends: a read of NFS, or a fault of a mapping of an NFS file, whose server does not answer. A native `SIGKILL` ends that sleep at
once. A sentry thread sleeps on after the kick of its process's end, and without this mechanism the process stays until the server
answers. So another sentry thread makes the sleeping thread's end **in its place**: the **end in a thread's place**.

**The state.** Each thread has an **end word**, an atomic byte: free 0, held 1 (the thread makes its own end), elsewhere 2 (another
thread made it), claiming 3 (for the moment another thread checks whether it may). Every operation on it is sequentially consistent.
Each process has a **later-look flag**. The host reads how a sentry thread sleeps with `TASK_STATE` on the device
([switcher.md](switcher.md#requests)): running, interruptible, killable, uninterruptible, or other.

**The callers.** Each runs the looks below for the process after it sent its interrupts:

| Caller | When |
|---|---|
| A tenant's call that sent `SIGKILL` (`kill`, `tkill`, `tgkill`, `rt_sigqueueinfo`, `rt_tgsigqueueinfo`, `pidfd_send_signal`) | After a send that succeeded; a `SIGKILL` to one thread counts as its process's ([signals-and-time.md](signals-and-time.md#sending)) |
| A group exit (`exit_group`, a fatal signal, a filter's kill) of a process with more than one thread | After it marked the process exiting and interrupted every thread |
| An exec, for its other threads | After it interrupted them, and again at each timeout of its wait for their end: 10 ms, then twice as long each time, at most 1 s |
| A `SIGKILL` that the sentry sends itself: the control channel's kill, signal and session kill, and its end of a held process whose connection left; the memory watch's end; the end of a namespace's init, which kills every other member | After the send |

**The looks.**

1. Read the process's threads, whether it is exiting, and the thread that execs. The process is **killed** when `SIGKILL` is pending
in the process's queue or in any thread's queue. When the process is not exiting, not killed, and no thread execs, stop.

2. For each thread but the one that execs, that is inside its application (the "in application" bit of its progress word) and whose
end word is not elsewhere, ask the host how its sentry thread sleeps.

3. A thread in a killable sleep: when the process is killed, not yet exiting, and no thread execs, request the group exit with the
status "killed by `SIGKILL`" (no core), as a thread that took the signal would. Then try the claim (below). A claim that stands
makes the end (below).

4. The look answers two facts. **Inside**: a thread is in its application, neither claimed nor in an uninterruptible sleep.
**Later**: a thread inside can still start a killable sleep: it runs, sleeps in an uninterruptible sleep, or its claim went back.

5. While a thread is inside and less than **1 ms** passed: sleep **20 us** and look again.

6. Then, when "later" holds and no exec ends the threads, the looks go on apart on a plain sentry thread, the **later-look thread**,
and the caller returns. An atomic swap of the later-look flag keeps one such thread for a process, so a kill sent again starts
none. The thread sleeps 1 ms, looks, and doubles the pause up to 1 s, until a look finds no "later" or the process no longer ends,
is killed or execs; then it clears the flag. A thread that cannot start clears the flag at once. An exec starts none: it looks
again itself, at each timeout of its own wait.

A read that the switcher answers can copy cached bytes for longer than 1 ms and then wait for its server: the later looks end it, as a
native `SIGKILL` ends such a sleep whenever it starts.

**The claim.**

1. Refuse when the thread has no sentry thread (its host thread ID is 0 or less), is traced (its tracer must see its end), or owes a
`vfork` parent its release. A `vfork` child sleeps in the parent's memory, and its sleep, when it ends, writes there: it ends
itself.

2. Read the progress word and the sleep. Refuse unless the word says "in application" and the sleep is killable.

3. Compare-and-exchange the end word from free to claiming. A failure refuses.

4. Read the sleep, the progress word and the traced bit again: the sleep is still killable, the word is the same, and no tracer
attached. Store elsewhere when all three hold, else free. A thread asleep runs no code, so a thread that woke in between moved its
word or no longer sleeps.

**The thread's side.** Only a kicked thread can have been ended in its place, so it reads its end word only after it found its
interrupted flag set. A thread that no one kicked pays one load of its own flag.

| Point | Rule |
|---|---|
| The exit of an enter | Interrupted and the end word elsewhere: the thread serves **no exit**, whatever the exit is. The switcher can end the sleep of an argument copy with the exit of a call; that call must not run after the process's end |
| The start of signal delivery | The clear of a set interrupted flag is a sequentially consistent store, a full barrier; then elsewhere means the thread ends ([signals-and-time.md](signals-and-time.md#delivery)) |
| Its own end | Compare-and-exchange free to held. Held already, or set now: the thread makes its end. Elsewhere: it lets go of what it holds alone (its descriptor cache) and reports nothing. Claiming: spin, a claim lasts two reads |
| An attach | The attach sets the traced bit, then reads the end word after a full barrier. Elsewhere: the attach undoes itself and answers `EPERM`. The claim reads the traced bit after its exchange, so one of the two sees the other ([signals-and-time.md](signals-and-time.md#ptrace)) |

The read sits at the clear and not around each enter, because the second form costs every round trip. The group exit stays out of
line, so that its call does not move the blocks of the call loop. Evidence (sandbox-lab): historical measurement; the end in a thread's
place costs a round trip 3 user instructions ([provenance.md](../provenance.md#measurements), M-147).

**The end**, in order. The claimer first reads the CPU time of the thread's sentry thread and the thread's I/O counts, at the claim
and while the thread sleeps: a later read can find the sentry thread given back and serving another tenant thread.

1. Start a plain sentry thread for the end; where none can start, the claimer makes the end itself. The end closes descriptors, and
the close of a FUSE file waits for its daemon: the killer's own call must return at once, as the kernel's does. The new thread
starts with the identity of the thread that made it (the killer, or the exec), so it first wears the **ended thread's** file
identity, which a FUSE daemon reads from each flush and release; where that change fails, it wears the sentry's own.

2. Release the thread's `vfork` parent.

3. End the traces that the thread holds as a tracer ([signals-and-time.md](signals-and-time.md#ptrace)).

4. Walk its robust list and release its `clear_child_tid` word, through the address space of its last enter
([signals-and-time.md](signals-and-time.md#futexes)).

5. Give it a private copy of its filesystem context: it lives on while it sleeps, and an exec that counts the sharers of the context,
to run a program that gains an identity, must not count it.

6. Make the end visible as the thread's own end does ([memory-and-processes.md](memory-and-processes.md#exit-and-wait)): mark it not
alive, close its descriptor table when it holds it last, add the CPU time and I/O counts read at the claim to the process (and no
context switches: only a thread reads its own), take it off the thread list, count it for a stop that waits for it, send the
parent-death signal to the children it made, free its ID, wake an exec that waits. When it was the last thread, the process ends.

**The process's status.** The first status set wins. A process that was exiting keeps its status (`exit_group`'s code, or the fatal
signal). A process ended only by a pending `SIGKILL` that no thread took gets "killed by `SIGKILL`". An exec sets no status: the exec's
thread goes on.

**What stays.** A thread in an uninterruptible sleep keeps its process, as natively. A thread whose answered `read` or `lseek` waits
for the file position lock behind a read of the same file that sleeps on (the switcher takes the lock with the uninterruptible
`mutex_lock`, as the system call does) is such a thread: it keeps its process until the read ahead of it ends, since that read's
sentry thread sleeps on after its own end in its place. Natively the fatal signal ends the read ahead and frees the lock. A known
difference. A thread that sleeps in a call the sentry serves
itself is never claimed: its code may hold what another thread must not take, and the interrupt ends its wait. A process that shares
its memory by `CLONE_VM` with neither `CLONE_VFORK` nor `CLONE_THREAD` can be claimed; the call that slept writes its result into the
shared memory when its server answers later (a known difference, which the owner left as it is).

Evidence (sandbox-lab): historical observation, switcher revision 26, one lab guest. A probe of a read that waits for a stopped server
answers as native in its six cases of an end: on NFS the process ends while the server stays stopped, at a `SIGKILL`, at its first
thread's exit while another thread's read waits, and at an exec; on FUSE it ends only after the server goes on, as natively, since the
close of the file waits for the daemon's flush ([provenance.md](../provenance.md#measurements), M-184).

## An exec's old address space

The guest kernel ends an address space when its last holder lets go, and the teardown of a fork's copy of a large process takes
long. A thread that execs therefore **keeps** its **old address space**, so the teardown leaves the exec's path, and lets it go at the
first of three events:

| Event | Where the teardown runs | Why this event |
|---|---|---|
| The thread's first sleep in a wait of its new program: any sleep on its park word or in a poll (a futex, a sleep, a child's end, a stop, descriptors) | On the thread itself, before it parks or polls | A program that waits has time, and its parent often waits for it |
| The thread's end | On the thread, after its parent heard of the end | A short program ends before it waits |
| 10 ms after the exec | On the end-wait thread, at a sweep | A program that computes and never waits. While the old address space of a fork's child lives, each page the parent writes is copied and both copies stay, and each record lock or `flock` of a file that the old image mapped stays held |

An exec keeps nothing when the old address map has another holder (a `vfork` child's old address space is its parent's: keeping it
saves no teardown and holds the parent's memory after the parent ends), or when the process runs its first image (the old address
space is the empty one the process was made with, whose teardown is no work). An exec whose thread still keeps an earlier space ends
its own old address space on its path: one more teardown off the path would need one more old-space slot. Where the exec keeps its
space in its order is step 11 of [memory-and-processes.md](memory-and-processes.md#exec).

**The old-space slot.** Each thread has one, made at its first exec that keeps a space: a time word (the monotonic time of the exec,
never 0, so an exec at time 0 records 1; 0 while nothing is kept) and a lock around the old address space. The space has a type of its
own, so the lock-order record tells the slot's lock apart ([architecture.md](architecture.md#the-lock-order-record)). Keeping stores
the space, then the time, under the lock. The thread's release reads the time with no lock (0: nothing to do, one load), then under
the lock stores 0 and takes the space, and drops it outside the lock. The sweep's release does the same only when the time still
equals the exec's time it listed: a space that a later exec left is younger and stays. So the lock makes one of the thread and the
sweep the last holder, and the teardown runs there with no lock held.

**The sweep.** The kernel object holds a timer descriptor (a `CLOCK_MONOTONIC` timerfd made at the start; -1 with none), an "armed"
flag and a list of `(exec time, old-space slot)`, oldest first.

1. An exec that kept a space appends its slot and time. If the flag was clear (a swap to set), it sets the timer for
`exec time + 10 ms`, as an **absolute** time (`TFD_TIMER_ABSTIME`): a late expiration ends what is due.

2. At an expiration the end-wait thread reads the timer's count, reads the clock (a failed read counts as time 0, at which nothing is
due), and sweeps.

3. A sweep takes the whole list out of its lock, so a teardown runs with no lock held while an exec lists. For each entry: a slot
whose time is no longer the listed one let go by itself and is dropped; a slot that is due (`time + 10 ms <= now`) is released; the
rest stay.

4. If entries stay, the sweep puts them back before the entries listed meanwhile and sets the timer for
`max(oldest time + 10 ms, now + 1 ms)`. The 1 ms gap groups the ends of programs started close together (design goal, not
measured).

5. If none stay, it clears the flag. If the list is not empty by then and the flag swap finds it clear, it sweeps again: an exec that
listed between the look and the clear found the timer armed and set nothing.

6. A refused timer set ends the sweep for the sentry's life: the timer becomes -1, the list is cleared, the error record
`sweep of old address spaces ended` is logged once with the errno ([confinement.md](confinement.md#the-log)), and each space then
goes at its thread's wait or end. A sentry that made no timer lists nothing either.

So a run of short programs wakes the sweeping thread about once in 10 ms, not once for each exec, and a sentry in which nothing is
kept has no timer armed and wakes for nothing. For a release to free the space, no mapping of the thread may hold it: each sentry
thread maps its shared pages through the spare space ([The enter](#the-enter)).

**The end-wait thread.** The sweep runs on a thread that waits for the end of a first process and for nothing else: the first
thread of a sentry that runs one command, or, where the control channel is the sentry's only work, the channel's end-wait thread
(64 KiB stack). The control channel always has its end-wait thread; beside a command that thread holds no timer
([confinement.md](confinement.md#the-server)). Neither serves a request or runs a tenant, so a teardown there delays nobody. It
polls two descriptors with no timeout: an eventfd that the end's reporter writes (after the event is in its channel), and the
sweep's timer where it holds it. A timer event runs the sweep and the wait goes on. `EINTR` polls
again; any other poll error pauses 1 ms (design goal, not measured) and polls again.

**Why 10 ms.** The time bounds what a fork's parent copies and holds twice to the pages it writes within it. Evidence (sandbox-lab):
historical measurement. A parent of 300 MiB that writes every page at once after a fork took 168 ms and held 601 MiB before; with
the three events it takes 99 ms and holds 319 MiB at most (Linux: 98 ms, 300 MiB), and 301 MiB when it writes 20 ms later (M-140,
M-171). A sweep at 100 ms, 10 ms and 1 ms left 60 %, 6 % and 1 % of the copy, and 16 rounds of A/B ordered the three times in no case
(M-172). One fork, exec and wait costs about 600 user instructions more, 0.05 % (M-173). The sandbox holds a timer descriptor and an
event descriptor more, and one address space descriptor less ([provenance.md](../provenance.md#measurements), M-140).

**Known difference.** Until the first event the old address space holds its pages and its locks: 10 ms at most for a program that
does not wait, and 1 ms more where another sweep came within that time. Linux ends the old memory at the exec.

## I/O that moves once

A real descriptor of a regular file, memfd, pipe, FIFO or socket moves data with `IO` between the application's pages and the file,
with no copy in the sentry. Directories, eventfds, timerfds and inotify descriptors use copies.

**Batching**: each request takes up to 64 non-empty ranges and 1 MiB, skipping what is done. A single range of at most 1 MiB is the
request itself. A datagram goes direct only when it fits one request; a socket read or write above 1 MiB uses the copy path.

**The first request after an enter's call.** When the redo of a carried call makes its first request, a standing count ("call
short") is that request's answer, and a standing errno ("call failed") is that request's answer. A socket reports an error of its
connection once, so the sentry does not ask again.

**Read**: `O_WRONLY` answers `EBADF`; try the carried call (not for a socket shut for reading); then loop: 0 bytes ends; a short
request ends; a full one goes on; `EAGAIN` with nothing read on a blocking descriptor waits (a socket for `POLLIN` within its receive
timeout, a shut socket answers 0, others wait for readiness and answer `ERESTARTSYS` when interrupted); another error answers the bytes
so far, or the error. A read of 0 bytes still makes one request. A fatal signal ends a read that moved bytes with what moved.

**Write**: `O_RDONLY` answers `EBADF`; a netlink socket goes to the route filter ([network-and-ipc.md](network-and-ipc.md)); an
overflowing total answers `EINVAL`; the allowed part is bounded by `RLIMIT_FSIZE` or the position limit; the carried call is tried
only when the whole write is allowed and is one call. Then **a blocking write of one range to a socket** tries the send at the enter
with the length as its least count ([Carried calls](#carried-calls)). Then loop: stop at the allowed part, or after one request on a
non-blocking non-file; `EAGAIN` on a blocking descriptor waits for `POLLOUT` (a socket within its send timeout); `EPIPE` sends
`SIGPIPE` to the thread (for a socket only when nothing went) and answers the bytes so far or `EPIPE`; `EFAULT` with nothing sent on
a socket follows the socket's fault rule. A socket that holds an error ends a send that moved bytes: the error is the next call's.

## Thread reuse

The worker pool holds up to 32 waiting sentry threads, each with a 512 KiB stack, each waiting at most 2 s for a new tenant thread:

1. Each idle thread is an object with its own job slot (a mutex of an optional job), its own condition variable and the CPU on which
its wait began (relaxed). The giver takes the pool's idle list under its lock, removes the latest idle thread whose CPU is the
giver's own, else the last of all, releases the lock, puts the job in that thread's job slot and signals its condition variable; with
no idle thread it starts a new thread. An idle thread checks its job slot under the slot's mutex before every sleep and at its
deadline, so a job given as its wait times out is still taken; an idle thread whose deadline passed leaves the idle list and ends, unless a giver took it from the list already, and then
it waits for that job with no deadline. The CPU is `RDTSCP`'s auxiliary value masked with `0xfff` (CPUID leaf `0x80000001`,
bit 27 of EDX, says the CPU has `RDTSCP`; without it the CPU is "none"). The CPU is a hint: a wrong one costs speed only.
Evidence (sandbox-lab): a fork's child had gone to the thread that began to wait last, woke on another shell's CPU and queued there; the CPU match cut four shell loops at once from 1.69 to 1.36 times native, and the pool
grew from 8 to 32 idle threads ([provenance.md](../provenance.md#measurements), M-108).

2. Before each job but the first, the thread resets: the page's answers field, its answered count, its four answered I/O counters,
its copy counts, call state and FPU operation are zeroed; the argument-copy table is zeroed (the marks of the answered calls go
with it) and written again; the deferred bytes and answer slots are cleared; the usage and CPU clock bases are taken again.

3. When the job ends, the thread ends at once when reuse stopped or 32 threads wait. Otherwise it binds the spare space (a failure
stops the sentry), records its CPU, joins the idle list (both conditions are checked again under the list's lock) and waits: a
thread keeps a reference to the last space it bound, and the spare holds no application memory, so an idle pooled thread pins no
ended process's memory for its 2 s.

A reused thread still wears the last tenant's file identity in the guest kernel. The new tenant thread's context starts with its worn
identity unknown, so its first call asks the host to wear the new identity; the host keeps the identity that its thread wears last
and makes no kernel call when the two are equal ([Wearing a file identity](#wearing-a-file-identity)).

**Reuse stops for the sentry's life** when a tenant changes an inherited thread setting (timer slack, nice, or CPU affinity) to a value
other than the inherited one, or makes a timer on a per-thread CPU clock: a reused thread would carry it to the next tenant thread.
The stop changes nothing else: a thread maps its page through the spare space whether a later thread reuses it or not
([The enter](#the-enter)).

## The asynchronous event watcher

One watcher thread (a plain 512 KiB thread) starts at the first `O_ASYNC` file, the first signalling timer, or the first CPU-time
watch. It reads three signals, blocked in every thread from the start, through a signalfd:

| Signal | Source |
|---|---|
| 62 | `O_ASYNC` on a real descriptor, with `F_SETOWN_EX` naming the sentry's process and `F_SETSIG` 62 |
| `SIGIO` | The kernel's fallback when its signal queue is full |
| 61 | A host timer with `SIGEV_THREAD_ID` to the watcher, its key in the signal value |

The watcher polls the signalfd, then takes every event under a "taking" lock; a round counter is odd during a round, and the watchdog
reads it. An I/O event goes to the file by real descriptor and sends its signal to the file's owner (thread, process or group), each
send checked by the kill permission rule: signal 0 means `SIGIO` with `SI_KERNEL`; another signal carries `SI_SIGIO` for `SIGILL`,
`SIGFPE`, `SIGSEGV`, `SIGBUS`, `SIGTRAP`, `SIGCHLD` and `SIGSYS`, else the event's `POLL_*` code and its band and descriptor. An
overflow sends `SIGIO` to every flagged file. Timer key 0 is the CPU tick; other keys fire their timer with the overrun.

### Kinds, and the look after a call

The guest kernel queues the signal of a file's I/O inside the call that moved the data. So a tenant thread takes the events that
wait before its own I/O call returns: the tenant's signal is then pending when its call returns, as natively. The sentry bounds that
work by the **kinds** of files through which a call can make a flagged file signal:

| Kind | Bit | Files |
|---|---|---|
| Unix | 1 | A socket of `AF_UNIX` |
| Internet | 2 | A socket of `AF_INET` or `AF_INET6` |
| Pipe | 4 | A pipe or a FIFO |
| Every | 128 | An inotify instance, a socket of another family, a terminal of the sentry, and a number that a call names and the table does not hold |
| None | 0 | A regular file, a directory, an eventfd, a file of the sentry's own |

The guest kernel signals a pipe from the calls on that pipe, a socket from the calls on it or on its peer (which has its family),
and an inotify instance from an event of any watched file. Two kind sets **may signal** each other when either has the "every" bit
or they share a bit.

**Only a file with a real descriptor arms.** `F_SETFL` with `O_ASYNC` on a file of the sentry (a terminal, a pseudo file) keeps the
flag in the file's status and arms nothing: the file enters neither the watcher's map nor the published kinds, starts no watcher,
and sends no signal. A terminal's kind "every" applies only where a call names the terminal: such a call is of every kind for the
look after it.

The kernel object publishes two atomics: the union of the kinds of the files with the flag, written first, then whether any file
has the flag. The files are kept by real descriptor with a weak reference and their kinds, under one lock that orders concurrent
`F_SETFL` calls.

1. At dispatch, a call's kinds are: "every" while no file has the flag (the flag may come during the call); else, for a call that
moves I/O, the kinds of its files as it starts (the first argument; the second for `dup2` and `dup3`; the first and second for
`sendfile` and `tee`; the first and third for `splice` and `copy_file_range`; "every" for `close_range`); else none. The calls
that move I/O are the read and write families with their vectored and positioned forms, the socket send and receive calls,
`sendfile`, `splice`, `tee`, `copy_file_range`, `close`, `close_range`, `dup2`, `dup3`, `shutdown`, `connect`, `accept` and
`accept4`.

2. A call may be carried ([Carried calls](#carried-calls)) when no file has the flag, or its kinds may not signal the published
kinds: the sentry does not see a carried call return.

3. After a call that moves I/O, while a file has the flag: if the count of ended flagged files changed, drop the dead entries, and
stop when none is left. If the call's kinds may not signal the published kinds, do not look.

4. The look takes no lock: ask the host whether an event waits (`ppoll` of the signalfd with a zero timeout). If none waits and the
round counter is even, return. If none waits and the counter is odd, a thread may hold an event of this call: take and release
the "taking" lock, which waits for that round, and return. If one waits, take every event under the lock.

5. A round: under the lock, store the counter odd, take and dispatch each event, store the counter even. One writer, so each store
is a load and a store.

File answers stay published while no flagged file is of every kind ([Who may have the answers](#who-may-have-the-answers)): the I/O
of a regular file signals only an inotify instance. Evidence (sandbox-lab): historical measurement. A web server whose master arms
`O_ASYNC` on each channel to a worker paid three shared locks at each read, write, `sendfile` and close of every worker. The look
with no lock gave 9.9 % more requests a second at 32 connections and 13.9 % at 1,000; the kinds rule 8.1 % and 7.5 % more again;
the kinds of a `close` and a `dup2` 1.3 to 1.8 % more ([provenance.md](../provenance.md#measurements), M-149).

**The CPU tick**: one `CLOCK_MONOTONIC` host timer, period 4 ms, with key 0, armed while a process has a CPU-time timer or limit, and
disarmed when none is left ([signals-and-time.md](signals-and-time.md)). Host timers on a per-thread CPU clock add the thread's base to
an absolute value; a timer on the caller's own CPU clock names the thread that made it, whichever thread sets it later.

## Wearing a file identity

A file identity is the filesystem user and group, the supplementary groups, and the file capabilities: the tenant's effective set
masked to `CAP_CHOWN`, `CAP_DAC_OVERRIDE`, `CAP_DAC_READ_SEARCH`, `CAP_FOWNER`, `CAP_FSETID` and `CAP_NET_BIND_SERVICE` in the first
user namespace, else none.

1. If the thread wears this identity already, do nothing.

2. **One user**: a sentry started for a tenant with no root runs as the one user of its tenant and holds no capability
([confinement.md](confinement.md#the-confinement)). It makes no call: an identity with the same filesystem user and group, the
same groups in any order and no capability is recorded as worn; any other answers `EPERM`, and the caller ends the process,
which could hold another identity only by a fault of the sentry.

3. Mark the worn identity unknown.

4. Set the effective capabilities to the permitted `CAP_SETUID` and `CAP_SETGID` only.

5. Set the groups with the raw call (it acts on this thread only; the C library's acts on every thread).

6. Set the filesystem group, then the filesystem user, with raw calls.

7. Read both back; a difference answers `EPERM`.

8. Set the effective capabilities to the identity's, masked by the sentry's own.

9. Record the worn identity.

The core compares the credentials' generation at every call exit, and wears the identity on a change. A failure ends the process by
`SIGKILL`. Work the sentry does as itself wears its own identity and then settles the tenant's again.

## Close and flush

A close forgets the descriptor's own-files slot, closes it with the raw call, and records the thread's last close and its answer; the
answer is given once, to that thread. A **flush** duplicates the descriptor with `F_DUPFD_CLOEXEC` and closes the copy, which runs the
filesystem's close work and leaves the file open at its position; a copy that cannot be made answers `EIO`. A file's close flushes
explicitly when its filesystem is NFS (`0x6969`), FUSE (`0x65735546`) or unknown. Closing a descriptor answers the close's own result
when it is the last holder, else the explicit flush's.

The order for a regular real file that is open for more than its path:

1. If, by the counts, the entry is not the last holder (another descriptor, a call in flight or a mapping holds the open file, or a
thread holds the number): flush now when the filesystem owes one, and answer that.

2. Otherwise the closer keeps the real descriptor across the drop of the entry, and what it then holds decides: a thread whose
cache holds the number can take the open file until that drop.

3. The sole owner of a number that no thread holds: discard an answer an earlier close of the number left, drop the descriptor (the
guest kernel's close runs), and answer `close_answer`. **The last close asks the filesystem nothing**: the guest kernel's own
close flushes where the filesystem flushes.

4. Any other case: flush when `flushes_at_close` says so, and answer that.

An open file remembers what its filesystem owes in one byte: unread, none, or owed. Two ends that read it at once store the same
answer.

## Copy routines

The static build replaces `memcpy` and `memmove` with SSE2 routines:

| Length | `memcpy` |
|---|---|
| 1 to 3 | The first byte and the last two |
| 4 to 16 | Two overlapping loads and stores |
| 17 to 64 | Two or four overlapping 16-byte moves |
| 65 to 512 | Hold the last 64 bytes in registers, copy 64 bytes a step, store the held tail last |
| Above 512 | Hold the last 8 bytes, `rep movsq` of the 8-byte words, store the tail |

`memmove` copies forward unless the destination lies within the source's range above it and the length is above 64; then it copies
backward 64 bytes a step and stores the held first 64 bytes last. Each insert into a process's tree of mappings is such a move.
Evidence (sandbox-lab): a string instruction had moved an overlapping backward copy one byte at a time; the 64-byte copy made an
`mmap` and its `munmap` 6 % cheaper ([provenance.md](../provenance.md#measurements), M-108).

## Constants

| Constant | Value |
|---|---|
| Thread pages; data offset; argument bytes; result bytes | 8,192; 4,096; 2,048; 2,048 |
| Argument copy slots; result copy slots; argument-copy table entries; answer slots | 2; 4; 512; 8 |
| vDSO floor; random mask; room; tries | `0x7f0010000000`; `2^27 - 1` pages; 64 pages; 8 more |
| Descriptor table room; the floor that asks nothing | 1,024; 64 |
| Worker pool | 32 threads, 2 s wait, 512 KiB stacks |
| Number pages: slots a page; pages a space; mapping offset | 512; 512; `0x20000` |
| Number slot: descriptor bits; sink value; serial shift; serial block; serial end | `0xFFFFF`; `0xFFFFF`; 20; 4,096; `2^44 - 4096` |
| A table takes the pages at; an open counts; an ask counts | 64 units; 2; 3 |
| A file or a sink asks for its slot | At its 8th call; a stored 255 means never |
| Held numbers a thread | 2 |
| `PIPE_BUF`; `getrandom` cap; `getdents64` cap | 4,096; 1 MiB; 65,536 |
| Readlink buffers | 256 bytes, then 4,096 |
| Futex wait spin | 5 us, the clock read every 8 looks |
| The end in a thread's place: wait after the kicks; look period; first and longest pause of the later-look thread; first and longest look of an exec | 1 ms; 20 us; 1 ms and 1 s; 10 ms and 1 s |
| An exec's old address space: sweep after; least gap between sweeps | 10 ms; 1 ms |
| End-wait thread: stack; pause after a refused poll | 64 KiB; 1 ms |
| Watcher signals | 62 for I/O, 61 for timers |
| Kinds | Unix 1, Internet 2, pipe 4, every 128 |
| CPU tick | 4 ms |
| Own-file directories | 64 |
| Kick | yield every 64 tries; one log line at 100,000 |

## Tests

The tests of this boundary run on the test host and, where they need the kernel, under a test guest. On the test host no enter
runs code: a test of an exit hands the exit to the thread's exit handler, and a test of a carried call first lets the test space take
calls ([architecture.md](architecture.md#the-test-host)).

| Test | Checks |
|---|---|
| Enter answers | An enter error is the call's answer with no second request; "call not run" makes the sentry serve the read; a failed call's errno, `ENOSYS` included, is an answer; a short answer ends a read of a file |
| Carry rules | A filter does not stop a carried call, and a refusing filter answers its errno; `recvfrom` with no address is carried and with one is not; the vectored and `RLIMIT_FSIZE` rules; a carried call is served before signals and does not wait; a blocking write to a socket is left to the enter whole, and a write whose number holds the same file goes on after the enter's part; a write to a socket of sequenced packets is not the enter's send |
| Answers | Publish and withdraw at exec; settling with filters and tracers; the answers stay on for a filter that always allows the answered calls; the I/O counts take the calls that the switcher answered |
| Pages of numbers | A model test of 200,000 random steps of the table's number slots against the pages; a number slot is cleared at each change of its number; a slot names a regular file or a sink at a number of any page; the pages name only what a number holds; the count of 32 opens or 22 asks; a file its open did not name gets its slot at its 8th call through the enter; a file of a filesystem off the list never gets a slot; a copy of a table has no slot; no slot while another table shares the map; a split table has no slot until an exec; a table of two live spaces has no slot; the end of a table clears its slots; a number of `/dev/null` gets the slot of a sink at its 8th write, and the sink's answer waits for a filter that allows each write |
| Filesystem list | Local filesystems, NFS and an overlay answer every regular file; FUSE only a file that seeks |
| Held numbers | The `dup2` race: a retired number, then "not run" reads the new file; retire closes the file (the pipe reader sees end of file) while the number stays taken, and `read`, `write`, `pwrite`, `lseek` and `send` answer `EBADF` |
| Descriptor room | The table grows to the room and the number that made it names no file; a room of 64 asks nothing of the guest kernel |
| Old address space | An old-space slot keeps one space until it lets go; a sweep with no timer lists nothing; a run of execs sets the timer once; a sweep ends what is old enough and sets the timer for the rest; the next sweep comes no sooner than its gap; a run of short programs costs one sweep; an earlier exec's time does not end a later one's space; an old-space slot that let go leaves the list at the next sweep; a refused timer ends the sweep and empties its list |
| End wait | A wake ends one wait; an expiration runs the sweep and the wait goes on |
| The end in a thread's place | A `SIGKILL` ends in its place a thread in a killable sleep and leaves one in an uninterruptible sleep, and so does an exec, which goes on; a claim goes back for a thread that woke between the looks; no traced thread and no `vfork` child whose parent waits is claimed; a thread ended in its place serves no exit after its enter; a thread that sleeps on after the first looks is ended by the later ones; a `SIGKILL` sent to the sleeping thread itself ends its process; the end counts the CPU time and I/O read at the claim |
| Identity | Wearing the same identity makes no call; a child thread inherits nothing the sentry knows; without the set-ID capabilities `EPERM`; a sentry of one user starts no process of another user |
| vDSO place | Never touches a mapping, edges included, across a megabyte of pages |
| Thread reuse | A reused thread counts CPU time from its base; only a differing slack, nice or CPU set stops reuse; the pool prefers the giver's CPU and loses no job given as a wait ends |
| Host | The process ID answers under the filter; the kept filesystem magics go at a mount that can bring a new superblock; a `fiemap` request holds the extents it names; the watches of an inotify instance are its `fdinfo` lines; a timer of the caller's CPU clock names the thread that made it; the last close answers what the file's own host answered |
| Batching | 1 MiB and 64 ranges; resume at an offset; empty ranges take no slot |
| Copy routines | Every length from 0 to 300 and edges to 4,099 at 81 alignments touch no neighbour byte; moves at distances -513 to +1,024 equal a reference |
| Asynchronous events | The siginfo layout of a custom signal; the `SIGIO` default; `SI_SIGIO` codes; the overflow fallback; the permission matrix; each file has the kinds of the signals that its I/O can make; a call through a kind that no flagged file has does not look; a `close` and a `dup2` are of the kind of the file that they end |
