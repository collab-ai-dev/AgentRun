# Open questions: the sentry

| Field | Value |
|---|---|
| Status | Register. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The gaps the sentry on the switcher, its pages of numbers and its dump tool met, with the reading each took |
| Owner area | decisions |
| Depends on | [decisions/open-questions.md](open-questions.md), [decisions/register.md](register.md) |

A part of [open-questions.md](open-questions.md). Each entry is a gap or a conflict that an implementation step met in this design; **Meanwhile** or **Reading taken** names what the implementation does until the owning page decides it.

## Found while running the sentry on the switcher

### Opens of `/proc/<pid>/fd/N`

[sentry/files-and-paths.md](../sentry/files-and-paths.md#opens) gives each kind of linked file its open. **Reading taken**: a
directory or a FIFO of a stored view path opens by that path (a walk continues from it); a regular file or a memfd opens again
through the sentry's own `/proc/self/fd/<real>` with the open's own flags, keeping the file's view mount (a write or truncate of a
mount that is read-only now `EROFS`); a socket answers `ENXIO` unless `O_PATH`; every other object is the same open file. A followed
`stat` of such a link answers its object's. A link of a tree file shows its path in the tree, `self` and `thread-self` named by the
opener's IDs; a memfd's shows the guest's `/memfd:<name> (deleted)`.

### A tenant's memory counts and the last lines of `status`

**Reading taken**: `VmRSS`, `RssAnon`, `RssFile`, `RssShmem`, `VmSwap` and `VmPTE`, the resident field of `stat` and the two counts
of `statm` come from one `STAT` of the address space at each read; the peaks rise to the highest a read saw. The six lines that end
`status` are read from the guest's `/proc/self/task/<tid>/status` of the sentry thread (through `/proc/self`, which a confined
sentry's rules name); the switches count past the base the sentry thread took with its tenant thread, kept beside its CPU clock
base, so taking the base costs no read of its own.

### `smaps`

**Reading taken**: each mapping's `maps` line, then the kernel's fields with every mapped page counted resident, private and dirty
(`Anonymous` for a private mapping of no file), `THPeligible` 0 and `VmFlags` from the mapping's rights and marks (`rd wr ex sh mr mw
me ms gd lo dc ac dd`); `smaps_rollup` sums them under one line from the first mapping's start to the last one's end. A `maps` head
ends in a space, and a name starts at column 73.

### The guest's sysfs trees and the cgroup2 line

**Reading taken**: `/sys/devices/system/cpu` and `node` and `/sys/fs/cgroup` read the guest through the descriptors the start opened
before the confinement (their confined copies when confined); the host keeps its own copies of them. A mount "with no source" is a
tree mount of the first view, which now records an empty source (`mounts` shows its type): binds and copies of it keep the empty
source, and a `sysfs` a process mounts records its own. The cgroup2 line shows where the host reads the sentry's cgroup root.

### inotify mirrors

**Reading taken**: a mirror is named by the node's path with `self` and `thread-self` named by the caller's IDs, below
`/scratch/i` of the confined sentry; an unconfined sentry answers `ENOENT`. The watch's `IN_DONT_FOLLOW` is the sentry's own lookup's:
the guest's watch through `/proc/self/fd/<n>` follows that link to the descriptor's object alone, so a watch of a link watches the
link. The instance's live watches are read from its `fdinfo` in the guest at its next mirror watch, and the records of the ones the
guest ended (an `IN_ONESHOT` watch after its event) go then, with the mirrors no live watch sees.

### The fast path the Linux platform serves

**Reading taken**: the Linux space now serves results that land at the enter (four slots and 2,048 bytes of page 1, flushed before any
other memory, I/O, fork or map request, a fault answering `EFAULT` once), the published answers of `getpid`, `gettid` and
`sched_yield`, and carried calls: `read` and `pread64` of a regular file, memfd, pipe or FIFO; `write` and `pwrite64` of a regular file
or memfd with no `RLIMIT_FSIZE`, or of a pipe or FIFO that is non-blocking or takes at most 4,096 bytes; `lseek` of a regular file,
memfd or directory. Since: argument copies by the call table, the FPU part of a frame, the blocking socket write with its least
count, and the futex answer with the space's waiter table. Not yet: the file answers and sinks (the pages of numbers) and the other
carried calls of the table.

### A script with no newline

**Reading taken**: a `#!` line of a file shorter than 256 bytes ends at the file's end, as the guest kernel's zero-padded buffer
ends it; a longer file whose first 256 bytes end no name answers `ENOEXEC`.

### The parent of a process of the sentry's process 1

**Reading taken**: `status` and `stat` show the parent as `getppid` answers it: 0 for the sentry's process 1, which no process sees.

### The blocking opens of a FIFO

**Reading taken**: a blocking write-only open whose real open answers `ENXIO`, of a FIFO, tries again every 20 ms; a blocking
read-only open waits for a write open of the same FIFO through the sentry since it began, or for input or a hang-up on its descriptor,
polling every 20 ms. A writer that is already open when the reader begins, with nothing written, keeps the reader waiting until it
writes or another writer opens: a known difference.

### A new terminal's termios

[sentry/io-and-pseudo-files.md](../sentry/io-and-pseudo-files.md#terminals) gives a new terminal the older gVisor defaults (`ICRNL`,
`HUPCL`, no `ECHOKE`, no `VSTART`, `VSTOP`, `VREPRINT` or `VDISCARD`), and says they differ from a Linux pty slave's; gVisor's tests at
the pin expect the Linux pty's, so the case passes natively and fails in the sentry. **Reading taken**: a new terminal has the Linux
pty's termios: `c_iflag` `ICRNL | IXON` (0x500), `c_cflag` `B38400 | CS8 | CREAD` (0xbf), `c_lflag` with `ECHOKE` (0x8a3b), and the
control characters `VSTART` ^Q, `VSTOP` ^S, `VREPRINT` ^R and `VDISCARD` ^O. Flow control, `VREPRINT` and `VDISCARD` stay unserved:
the flags and characters are stored and the bytes are data.

### `RESOLVE_NO_XDEV` through a magic link

The pages refuse every magic link under `RESOLVE_NO_XDEV`; Linux refuses one only where its object lies on another mount than the
walk's. **Reading taken**: a link to a file of the same pseudo tree (`/proc/self/fd/N` naming `/proc/self/status`) is no crossing; a
link whose object has a view path crosses where another mount holds that path; any other object (a pipe, a socket, an anonymous file)
crosses.

### The options of a tenant `tmpfs` in `mounts` and `mountinfo`

The pages show a mount's flags and no filesystem options. **Reading taken**: a tenant `tmpfs` shows the options it was mounted with
(`mode=`, `size=` and the rest it took), its owner only where it is not root, in the reader's user namespace, as Linux does.

### A zombie's `status` and `exe`

**Reading taken**: a zombie's `Threads:` counts its leader (1), its `exe` link is gone (`ENOENT`), and `SigIgn` and `SigCgt` show the
process's actions (ignored, caught) rather than zero. A named shared anonymous mapping shows `[anon_shmem:<name>]` in `maps`.

### A confined sentry's own process ID

A confined sentry runs as the child of its own PID namespace, so the process ID read before confining it is not the one `O_ASYNC`
owners must name (`F_SETOWN_EX` refused `ESRCH`, and no `SIGIO` reached the watcher). **Reading taken**: the host reads the process ID
again after confinement.

### The credentials of a stream part that carried no identity

[sentry/network-and-ipc.md](../sentry/network-and-ipc.md#sender-identity) kept the sender of a read that exactly filled its
buffers for the next read, but the guest cannot tell whether the part had a rest: the next part, written while the reader had no
`SO_PASSCRED`, came with no identity, and a part with named credentials sent before the reader asked for them shows PID 0 for its
rest too. **Reading taken**: a send with a token to a paired end records the part's length there, in the stream's order; a read that
takes a token takes that length, and the rest of the part keeps its sender for exactly its bytes; past them, a part the guest shows
with PID 0 is nobody's and any other the peer's. A bound socket's listener is keyed by its socket file, looked up through the held
directory (the walk follows no magic link), so connections made through a path pair their halves as a socket pair does, and an
accepted connection keeps its listener's name in `/proc/net/unix`.

### Writes of `ip_local_port_range`

gVisor's stress and port-exhaustion cases narrow `/proc/sys/net/ipv4/ip_local_port_range`. The `/proc/sys` rules make `net/*` the
guest's, read-only to a tenant (an open for writing `EACCES`). **Reading taken**: it stays read-only: the guest's network
namespace is the agent's and the guest's services' too, and a tenant changes none of its settings. The 37 cases are listed
known failures with that reason.

### Change sources

[sentry/architecture.md](../sentry/architecture.md#change-notification) names change sources and their watches; nothing had built
them. **Reading taken**: the host name, the domain name and every other sysctl are three sources of the sentry, a view's mounts a
fourth of each view (raised by each change of its table). A `/proc/sys` file, `mounts` and `mountinfo` keep a watch from their
open; `poll` answers a change once (`POLLIN | POLLPRI | POLLERR | POLLRDNORM`) and else the file's own events, and an `epoll`
watches the watch's eventfd and answers the change once, `EPOLLERR` always among it. An `epoll` interest asking the file's own
readable events gets them only with a change.

### `mountinfo` roots and parents

**Reading taken**: a bind shows its root as the bound directory's path below its filesystem's root (a bind of a bind adds its
own path); the root of a namespace shows parent 1, an ID no mount has (mount IDs are even, the cgroup2 lines odd above 1), as a
namespace root over a hidden mount shows it, so a program that looks for the kernel's first root filesystem does not find it.

### Detached trees as targets

[sentry/files-and-paths.md](../sentry/files-and-paths.md#the-descriptor-mount-api) refused a move into a detached tree; Linux
6.18 takes a detached tree onto a place of another one. **Reading taken**: a detached tree a descriptor holds moves onto a place
of another detached tree of the same view (`ELOOP` into itself); an attached mount still does not. A descriptor whose mount a
detaching unmount took out answers `EINVAL` as a place. `open_tree` of a regular file holds that file (an `O_PATH` open of it),
and `/proc/self/fd/N` of a regular file names its view place for the mount calls.

### Fresh `proc` and `sysfs` in a child user namespace

The reveal rule of the mount rules was not built. **Reading taken**: in a view a child user namespace owns, a fresh `proc` or
`sysfs` (by `mount` or `fsmount`) needs a mount of the tree's root that shows it whole: its locked read-only flag (or a
read-only superblock) needs a read-only new mount, and no locked mount below it may cover anything but the empty `/proc/fs`; the
new mount keeps that mount's locked read-only flag. Else `EPERM`.

### The dump flag of a script and the memory's user namespace

**Reading taken**: only the program that runs and its ELF interpreter decide the dump flag; an execute-only script whose
interpreter the caller may read stays dumpable. An image that some file of the exec makes undumpable belongs to the nearest user
namespace (from the caller's) that maps that file's owner and group; an attach or a peek of an undumpable image needs
`CAP_SYS_PTRACE` over that namespace. A fork keeps the dump flag and the namespace. An exec whose filesystem context a live thread
of another process shares is unsafe, as the kernel's `LSM_UNSAFE_SHARE`.

### `fs.nr_open`

**Reading taken**: a written `fs.nr_open` bounds `RLIMIT_NOFILE` at `setrlimit`; a descriptor table takes numbers up to the soft
limit, bounded only by the most `fs.nr_open` may become (2,147,483,584).

### Argument copies

**Reading taken**: the Linux platform writes the call table's descriptors at each thread's first enter and answers a handler's
lookup from the copies of the thread's last system call exit of the same space; a fault, a signal, a kick, another enter, a
drop (traced exit, slow signal delivery, exec) and a thread's reuse end them.

### The FPU part of a frame and the blocking socket write

**Reading taken**: the Linux platform leaves a frame's FPU save, restore or init in page 0 for the next enter of the same space,
never beside an armed call and at most one; a settle or a thread's reuse takes it back, and an enter consumes it. A `write` of one
non-empty range to a blocking socket whose bytes the sentry need not see (no credential token, no netlink rewrite, no message one
request would cut, no ICMP or IPv4 UDP datagram past 65,535 bytes) is carried as `sendto` with `MSG_DONTWAIT | MSG_NOSIGNAL`, its
least count its length; a short count or any error comes back and the sentry writes the rest, waiting with the socket's send
timeout. The futex answer publishes once the space's waiter table is mapped and declared at its first futex call; the waiters of private
words of the space count in it. The file answers and sinks (the pages of numbers) are built since; see
[The pages of numbers in the sentry](#the-pages-of-numbers-in-the-sentry).

### Socket timeouts of `read` and `write`

**Reading taken**: a blocking `read` or `write` of a socket served by the sentry waits until the socket's `SO_RCVTIMEO` or
`SO_SNDTIMEO` (`EAGAIN`), as `recvfrom` and `sendto` do; a close of the descriptor by another thread changes nothing.

### Scoped `..` races

**Reading taken**: under `RESOLVE_BENEATH` or `RESOLVE_IN_ROOT`, every `..` (at the floor too) answers `EAGAIN` when a rename
anywhere, or a change of the caller's view's mounts, came since the call's start, as the kernel checks its rename and mount
sequences.

### A thread's end and its children

**Reading taken**: the end of a thread of a process that lives on passes the children it created to another live thread and
sends each its parent-death signal, as the kernel does at the end of the creating thread. A finite `RLIMIT_CPU` set by
`setrlimit` or `prlimit64` puts the process on the CPU tick.

### The tracer of a process's first thread

**Reading taken**: where the first thread of a process is traced by a thread of another process than the parent, its end is held
for that tracer: the parent's wait finds the zombie and waits on, and hears of it once the tracer's wait reaped the end or the
tracer ended. A non-leader's `exec` gives `VFORK_DONE` after the wait of a `vfork` parent, where the tracer asked it; `SYSEMU`
as it was when the call stopped decides the skip; a `PTRACE_KILL` ends a signal-delivery stop with its signal dropped; a detach
with a signal delivers it.

### The leader's `PIDFD_THREAD` pidfd

**Reading taken**: as the pages say, it polls the process's pipe, so it reads at the process's end whatever the first thread's
own end; a thread whose `exec` takes the process's ID makes its own `PIDFD_THREAD` pidfds read and hang up. A process whose first
thread ended while others run shows the state `Z` in its `stat` and `status`.

### mqueue mounts

**Reading taken**: an mqueue mount lists the queues of the reader's IPC namespace (the mounter's in Linux), each a file of the
queue's owner and mode, size 80; an open of one is the queue's file (the access check of `mq_open`), a read gives its status
line, and an unlink unlinks the queue. Its root is `01777`. A queue's file polls its eventfd, with `POLLRDNORM` and `POLLWRNORM`
beside a ready `POLLIN` and `POLLOUT`. `CAP_DAC_READ_SEARCH` grants an open of a queue for reading.

### The cost of a recursive bind's copies

**Reading taken**: a copy of a real directory mount (a bind, each mount of a recursive bind, an `open_tree` clone, each mount of a
new view) shares its source's guest mount while its `ro` and `noexec` equal the guest mount's, so a copy costs no broker call. A
remount that would change a guest mount another view mount reads through gives the remounted mount a copy of its own first, and
changes that copy; a guest mount no other view mount reads through changes in place. Every guest mount so carries the flags of every
view mount on it, and the guest kernel still enforces `ro` and `noexec` however a file is named. What one shared guest mount cannot
tell apart the view keeps: the bounds of a link and a rename (by mount ID, as before); the files open for writing through each view
mount, so a remount to read-only still answers `EBUSY` as Linux does; and each view mount's `noexec` now, which a file's mapping reads
through the view mount its open went through, so a remount to `noexec` reaches a file that the remount left on the shared guest mount.
The share and the remount's choice are made under the remount lock, after the copy holds the guest mount's record, so a remount either
sees the copy and takes its own guest mount or changed the guest mount before the copy compares flags (a copy of a stale value then
takes the broker's copy). One difference remains: a hard link by descriptor between two views' mounts of one ID that still share a
guest mount succeeds where Linux answers `EXDEV`. Copying at the bind (the old behaviour) cost one host mount per copy: `MountTest.MaxRecursiveBind`
doubles a tree 16 times (65,536 copies), which Linux does in 0.35 s under TCG and the sentry did in more than 200 s.

### Delivery of a `SIGKILL` to a stopped process

**Reading taken**: a `SIGKILL` waits in the queue before job control sets the process running and wakes its threads; a woken stopped
thread found no `SIGKILL` yet and returned to the application (gVisor's `PidfdTest.WaitMultipleStates` saw `CLD_EXITED`). In Linux
both happen under the signal lock.

## Found while building the pages of numbers

### The pages of numbers in the sentry

The kernel side (the slot read around a counted take of the file, the file answers of `read`, `pread64`, `lseek` and `fstat`,
sinks, the answer counts, and the four self-test groups of the `page` program) was already in the switcher patch at revision 30,
and its groups passed on the default and the KASAN kernels; the sentry's slots are written to that interface, so no revision
was added. **Readings taken** on the sentry side:

- The interface `Numbers` carries the mapping of a later page (`more(fd)`) and the space's end (`ended()`), in place of
  `Space::more_numbers` and of the table's weak reference of the space: a table holds the pages it took, so a clear is a plain
  store with no upgrade of a shared count, and it learns the space's end from the pages themselves.
- An open names a number with no look at the address map (the pages' rule), which would let a thread of a process whose `vfork`
  child still runs name a slot that the child's own table gives another meaning. A clone that shares the map but not the table
  clears the parent's slots and records the shared map in the parent's table; while another holder keeps that map, an open
  names nothing. A call's ask reads the map's count as the pages say.
- The ask runs at every served `read`, `pread64`, `lseek` and `fstat` of a regular real file (after the call's own checks; for
  `fstat`, after its answer was written), whether or not the call is carried: `fstat` is not carried by the sentry.
- A memfd counts as a regular file: the guest's file is regular, on tmpfs.
- The sink's `write` is published with the same answer kind as the four file calls (kind 10).
- `Space::answered()` reads the page's answered count; no statistic consumes it yet.

## Found while building the sentry's dump tool

### The dump's lock list and the sentry's own locks

The dump lists a thread under a lock where its chain holds the standard library's contended lock, keyed by the `futex` word the
thread waits on ([sentry/confinement.md](../sentry/confinement.md#dumps), step 5). The sentry's own locks are `parking_lot`'s (the
workspace's code rules forbid `std::sync::Mutex`), whose waits park on a word of the waiting thread, not of the lock. **Reading
taken**: a thread whose chain holds `parking_lot::parking_lot::park` under one of `parking_lot`'s lock slow paths (`lock_slow`,
`lock_exclusive_slow`, `lock_shared_slow`, `lock_upgradable_slow`, `upgrade_slow`) is listed under the place that takes the lock:
the return address into the first frame past the code of `parking_lot`, `parking_lot_core` and `lock_api`, printed
`lock at <frame>: <n> threads`. Two threads waiting at the same call wait on the same lock in all but rare cases (a lock chosen by
an index), and threads that take one lock at two places show as two lines; at equal counts a futex word comes before a place. A
wait on a `parking_lot` condition variable (`Condvar::wait_until_internal`) is not a lock wait and is not listed. A slot a thread
fills with the lock's address before it parks was not taken: it costs a store on every contended take, needs a wrapper at every
lock of the sentry, and the dump could read it only through each thread's thread pointer, which `/proc` does not give.

### Smaller readings of the dump and the panic record

- The `locks waited for` header is printed even when no thread waits; a frame outside the image is its bare address (`0x...`); a
  thread whose `stat` no longer reads (it ended while the dump read) is passed over; a build ID that is absent prints empty.
- CIEs of the augmentations `zR`, `zPLR` and `zPR` (with `S`) are read: the toolchain's unwinding build gives every function with a
  landing pad a personality and an LSDA, so a reader of `zR` alone would miss most of the sentry.
- The panic record's frames walk by `.eh_frame` from the hook's own registers over a copy of at most 64 KiB of the thread's stack
  (to the end the thread recorded at its start, else the C library's end for a thread other than the first), at most 40 frames, and fall back to the scanned return addresses
  where the walk finds fewer than 3; a frame past the image's code ends the list.
- The image's base, of the `start` record's `base`, a `fault`'s `offset` and the panic record's frames, is the image's first
  mapping (file offset 0), as the dump's header names it, rather than the start of the text; the `start` record carries the build
  ID read from the sentry's own note segment.
- **Reading taken** for the fault handler's `fault frames` record ([sentry/confinement.md](../sentry/confinement.md), "Last words",
  which scans only and gives the first thread none):
  - Every thread of the sentry records its stack bounds as it starts (one spawn helper for all of them), in a constant thread-local
    the handler reads with no call; the first thread records its own before the filter, so it gets fault and panic frames too. A
    thread that recorded none gets no `fault frames` record.
  - The first frame is the faulting instruction (its offset is the `fault` record's `offset`); then an `.eh_frame` walk from the
    interrupted `rip`, `rsp` and `rbp`, with the scanned return addresses where the walk finds fewer than 3, 40 frames in all, read
    in place from at most 64 KiB of the stack from the stack pointer up (from the stack's low end where the pointer is below it).
    A row's remembered states are bounded at 16 so that a walk allocates nothing.
  - The first fault writes its records on a static 64 KiB stack of the sentry rather than the thread's alternate stack, which is
    the C library's minimum (8 KiB, much of it taken by the kernel's signal frame) and too small for the walk in a debug build; the
    stack is zero until a fault and costs no memory. A fault of another thread while it is taken writes on its own alternate stack.
  - The handler puts back the default action itself (`rt_sigaction`, which the filter allows) before it returns, as
    `SA_RESETHAND` does: a translator of x86_64 code was found to leave the handler in place, which ran the fault for ever.
