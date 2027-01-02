# Sentry I/O, readiness and pseudo files

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | What each kind of open file does for each call; how reads and writes move data; `poll`, `select` and `epoll`; `splice`, `tee`, `sendfile` and `copy_file_range`; Linux AIO; record locks and `flock`; inotify and `O_ASYNC`; `ioctl` and `fcntl`; the descriptor makers; the flush at the end of a descriptor; `/proc`, `/sys` and `/dev`; terminals and devpts |
| Owner area | sentry |
| Depends on | [sentry/platform.md](platform.md), [sentry/architecture.md](architecture.md), [sentry/files-and-paths.md](files-and-paths.md), [sentry/signals-and-time.md](signals-and-time.md) |

## Kinds of open file

| Kind | Backing | A wait polls |
|---|---|---|
| Regular, directory, symlink (`O_PATH`), FIFO | A real descriptor opened through the view ([files-and-paths.md](files-and-paths.md#opens)) | The real descriptor |
| Pipe | A real `pipe2`; `O_DIRECT` makes a packet pipe | The real descriptor |
| Socket | Real; in a namespace a process made, made by that namespace's helper ([network-and-ipc.md](network-and-ipc.md)) | The real descriptor |
| eventfd, timerfd, memfd, inotify | Real. A memfd is named `/memfd:<name> (deleted)` | The real descriptor |
| `epoll` | A real guest `epoll` plus the sentry's interest table | The real `epoll` |
| signalfd | The sentry's own, with an eventfd that says a signal waits | That eventfd |
| pidfd | The sentry's own, with the read end of a guest pipe that every pidfd of the process shares, made at the first pidfd: the sentry writes one byte at the process's end (its zombie), which nothing reads, and closes the write end at its reap. A `PIDFD_THREAD` pidfd of a thread that leads no process has a pipe of the thread's own: the byte at the thread's end, the hang-up when its ID goes (the thread's drop, after a tracer's wait, or an exec that gives it its process's ID). A `PIDFD_THREAD` pidfd of the leader polls the process's pipe | The read end: `POLLIN` (with `POLLRDNORM`) from the end, `POLLHUP` beside it from the reap or the ID's end; never `POLLOUT`. An eventfd would have no hang-up, and a pipe made after the end gets its byte at once |
| Terminal side | The sentry's own, with four semaphore eventfd mirrors | Its read mirror (and room mirror for output) |
| Message queue | The sentry's own, with a ready eventfd | That eventfd |
| `/proc`, `/sys` file or directory; `/proc/<pid>/mem`; a namespace file; a filesystem context | The sentry's own | Nothing: always ready for input and output, unless a change source is attached |
| A path-only object | The sentry's own: a path of the view, or the anonymous object that an `O_PATH` open through a `/proc/<pid>/fd` link named | Nothing |
| `/dev/null`, `zero`, `full`, `urandom` | The sentry's own devices: no device node is ever opened | Nothing |
| `/dev/random` | The sentry's own device | Nothing: ready for input and never for output; an `epoll` watches a stand-in eventfd |
| AIO context | The sentry's own | — |

| Kind | read | write | `pread`, `pwrite` | `lseek` | `fsync` |
|---|---|---|---|---|---|
| Regular, memfd | Carried call, else I/O requests ([platform.md](platform.md#io-that-moves-once)) | The same, within `RLIMIT_FSIZE` | Positioned | Carried, else the guest's | The guest's |
| Pipe, FIFO | As regular; a blocking empty read waits | Carried only when non-blocking or at most 4,096 bytes; a blocking write loops until done | `ESPIPE` | `ESPIPE` | The guest's |
| Socket | Carried (one range of at most 1 MiB, or vectored); 0 after a read shutdown; above 1 MiB one copy of at most 8 MiB through the sentry | Netlink rewritten; one range above 1 MiB copied in pieces of at most 8 MiB; a vectored write to a socket that is no byte stream, beyond one request, one copy, above 8 MiB `EMSGSIZE` ([network-and-ipc.md](network-and-ipc.md#a-write-to-a-socket)) | `ESPIPE` | `ESPIPE` | The guest's |
| eventfd | 8 bytes carried at the enter, else copied | The same | `ESPIPE` | The guest's answer | The guest's |
| timerfd | 8 bytes carried at the enter, else copied | The guest's `EINVAL` | `ESPIPE` | The guest's answer | The guest's |
| inotify | Copied in pieces of 1 MiB; a blocking empty read waits | `EINVAL` (`EBADF` first: it opens read-only) | `ESPIPE` | The guest's answer | The guest's |
| Directory | `EISDIR` | `EBADF` | `EISDIR` | Carried, else the guest's | The guest's |
| Pseudo file | Copied; a read at offset 0 renders again; at most 1 MiB a call | The tree's writer (`EIO` for a file with none) | A positioned read at 0 renders again; a write passes its offset to the tree's writer | `SEEK_SET`, `SEEK_CUR`; `SEEK_END` from 0 for a `/proc/sys` file and a process's `environ`, `cmdline` and `auxv`, from 4,096 under `/sys`, from the content's length in the other trees, and `EINVAL` for every other `/proc` file (Linux's seq files); a negative result `EINVAL` | 0 under `/sys`; `EINVAL` elsewhere |
| `/proc/<pid>/mem` | Stops at the first unmapped address (`EIO` when it is the first byte, 0 once the address map is gone) | Refuses read-only pages (`EIO`) | Positioned; takes every offset | `SEEK_SET` and `SEEK_CUR` only, wrapping; `SEEK_END` `EINVAL` | `EINVAL` |
| Pseudo directory | `EISDIR` | `EBADF` | — | `SEEK_SET`, `SEEK_CUR`; `SEEK_END` from 0 under `/proc` and `/sys`, `EINVAL` under `/dev`; a negative result `EINVAL` | 0 for a directory of `/dev`, of a devpts mount or of an mqueue mount; `EINVAL` elsewhere |
| `/dev/null` | 0 | The length, reading no byte | As read and write | 0 | `EINVAL` |
| `/dev/zero`, `/dev/full` | Zeros, the whole count in 1 MiB pieces | `zero` as `null`; `full` answers `ENOSPC` | As read and write | 0 | `EINVAL` |
| `/dev/random`, `/dev/urandom` | The guest's `getrandom`, the whole count in 1 MiB pieces (each shows its own path) | Accepted | As read and write | 0 | `EINVAL` |
| Terminal | [Terminals](#terminals) | [Terminals](#terminals) | `ESPIPE` | `ESPIPE` | `EINVAL` |
| signalfd | One 128-byte record a call; a buffer below 128 `EINVAL` | `EINVAL` | `ESPIPE` | 0 | `EINVAL` |
| `epoll` | `EINVAL` | `EINVAL` | `ESPIPE` | 0 | `EINVAL` |
| pidfd, namespace file | `EINVAL` | `EINVAL` | `ESPIPE` | `ESPIPE` | `EINVAL` |
| Filesystem context | `ENODATA` | `EINVAL` | `ESPIPE` | `ESPIPE` | `EINVAL` |
| Message queue | The queue's status text, from the file's position | `EINVAL` | `ESPIPE` | `ESPIPE` | `EINVAL` |

A file is **open for reading** when it is not `O_PATH` and its access mode is `O_RDONLY` or `O_RDWR`, and **open for writing** when
the mode is `O_WRONLY` or `O_RDWR`. Access mode 3 opens for neither: every read, write, lock and `flock` of it answers `EBADF`. An
`O_PATH` or path-only descriptor answers `EBADF` to every read and write, to `lseek`, to every `ioctl`, to `getdents`, to `flock`, to
`ftruncate`, `fsync`, `fdatasync`, `syncfs`, `fadvise64`, `sync_file_range`, `readahead` and `copy_file_range`, to the timerfd and
inotify calls, and to every `fcntl` but `F_DUPFD`, `F_DUPFD_CLOEXEC`, `F_GETFD`, `F_SETFD` and `F_GETFL`.

**An `O_PATH` open through `/proc/<pid>/fd/N`** of an `epoll`, a signalfd, an eventfd, a timerfd, an inotify instance, a pidfd, a
namespace file, a message queue or a filesystem context makes a path-only object that holds that object. Its `fstat` answers the
object's own stat and its link shows the object's link; it does no I/O; `O_DIRECTORY` answers `ENOTDIR`, and the `*at` calls refuse it as
a directory (`ENOTDIR`). The object lives while the descriptor lives. With `O_NOFOLLOW` the open names the link itself.

A signalfd record fills the signal, errno, code, pid and uid, and the descriptor and band of a `SIGIO` poll event; the other fields
are 0. `F_GETFL` and `fdinfo` add `O_LARGEFILE` for a file that an open made: not for a pipe, a socket, an eventfd, a timerfd, an inotify
instance, an `epoll`, a signalfd or a pidfd, and not with `O_PATH`.

## Reads and writes

### Checks before a byte moves

Every read and write makes the kernel's checks in the kernel's order, from the registers and the file's status alone:

1. A positioned call with a negative offset answers `EINVAL` before the descriptor lookup (`preadv2`, `pwritev2`: an offset below -1).

2. The descriptor: `EBADF`.

3. A positioned call: an `O_PATH` descriptor `EBADF`; then a file with no position `ESPIPE`. A pipe, a FIFO, a socket, an eventfd, a
timerfd, an inotify instance, a terminal and every sentry kind but a device, a pseudo file and `/proc/<pid>/mem` have none. This
answer comes **before the access mode**, as the kernel opens such a file with no positioned mode.

4. The access mode: `EBADF`.

5. A kind with no such operation: `EINVAL`. An `epoll`, a pidfd and a namespace file have neither; a signalfd, a message queue, a
filesystem context and an inotify instance have no write.

6. The buffer: `buf + count` that wraps or ends above the top of user space (2^47 - 4,096) answers `EFAULT`. A count with its sign bit
set never fits, so it answers `EFAULT` too.

7. A positioned call whose offset plus count passes 2^63 - 1 answers `EINVAL`, except on `/proc/<pid>/mem`.

8. The count is cut to `INT_MAX & !4095`.

A vectored call makes steps 2 to 5, then reads its array: more than 1,024 vectors or a negative length `EINVAL`; a vector that ends
above user space `EFAULT`, even with no bytes; the total is capped at `INT_MAX & !4095`, which cuts the vector that crosses it and
leaves the later ones empty. **An array with no bytes answers 0** and moves nothing, not even an empty datagram. A positioned vectored
call checks step 7 against the total.

### How data moves

1. **Direct kinds** (regular, memfd, pipe, FIFO, socket; a socket only up to 1 MiB) move data once
([platform.md](platform.md#io-that-moves-once)): first the carried call, then I/O requests. For a carried call on a non-blocking
descriptor `EAGAIN` passes to the application; on a blocking one every error comes back to the sentry as the answer of its first
request. A read or write of no bytes still reaches the descriptor. A blocking socket read waits under `SO_RCVTIMEO`: the time's end
answers `EAGAIN`, a signal `ERESTARTSYS` (`EINTR` when a timeout is set). An unread entry of the socket's error queue does not keep
the read or a write awake ([network-and-ipc.md](network-and-ipc.md#connect-accept-send-and-receive)).

2. **eventfd and timerfd counts** are carried at the enter; after the enter's `EAGAIN` on a blocking descriptor the sentry copies. Any
other error of the enter's call is the answer: the guest took the count before it failed.

3. **Every other kind copies** through a buffer each thread keeps: pieces of 1 MiB (8 MiB for a socket). A read loops past the first
piece only for a regular file and for `/dev/zero`, `/dev/full`, `/dev/random` and `/dev/urandom`, which fill the whole count. A write
loops until a short piece, or after one piece on a non-blocking file that is not regular. A fault mid-copy answers the bytes before
it, or `EFAULT` when none moved; a buffer that grew past 1 MiB is dropped after the call. A write to `/dev/null` or `/dev/zero`
answers the count and reads no byte.

4. **A long transfer stops at a fatal signal** between two pieces or requests, with the bytes that moved. Fatal means: `SIGKILL`, the
process's end, or, for a thread that no one traces, an unblocked pending signal whose action is the default that ends the process
with no core. A signal that dumps core does not stop the copy.

5. **Vectored calls**: a socket `readv` that does not fit one request reads at most 1 MiB once and spreads it; a stream or pipe write
above 4,096 bytes may take several requests; a datagram above one request is copied, above 8 MiB `EMSGSIZE`; a terminal or a
datagram socket sees one write a piece.

6. **Positioned calls**: `preadv2` and `pwritev2` take -1 as the file position. Flags beyond `RWF_HIPRI`, `RWF_DSYNC` and `RWF_SYNC`
answer `EOPNOTSUPP` **after** every check above, and 0 for an array with no bytes. A `DSYNC` or `SYNC` write that moved data to a
regular file or memfd then runs the guest's `fdatasync` or `fsync`.

7. **Limits**: `RLIMIT_FSIZE` applies to a regular file and a memfd, while the limit is set, to a write of more than 0 bytes. The
position is the file's size for an `O_APPEND` file (also for a positioned write), else the write's position. A write at or past the
limit raises `SIGXFSZ` to the thread and answers `EFBIG`; a write that crosses it is cut.

8. **`EPIPE`**: a pipe or FIFO write raises `SIGPIPE` to the thread whatever moved before; a socket send raises it **only where no byte
moved**, as the kernel's one send answers the part and leaves the closed stream to the next call.

**A blocking socket send** that the sentry serves in several steps keeps the kernel's one-send behavior:

| Rule | Reason |
|---|---|
| A blocking `write` of one range to a socket is carried as `sendto` with `MSG_DONTWAIT` and `MSG_NOSIGNAL`, with the whole length as its least count ([platform.md](platform.md#carried-calls)) | The application takes the count only when whole; a part, or `EAGAIN`, comes back to the sentry, which goes on from the bytes that moved. Evidence (sandbox-lab): historical measurement (M-202) |
| A Unix socket that is not a byte stream, or that the sentry did not make, keeps the plain write | The kernel's write ends a record on a sequenced-packet socket; a send with these flags does not |
| The rest of a write that the enter began goes only to the open file that the enter wrote to: the file whose real descriptor has the number the thread holds since it armed the call | The kernel's write holds its file for the whole call. When the number names another file or none, or the socket must now carry its sender, the write ends with the bytes that moved |
| Before each further step of a send that moved bytes, the sentry polls the socket for `POLLOUT` with no wait; `POLLERR` that is the socket's own error, and no unread entry of its error queue, ends the send with its bytes. So does the look after a wait for room | A second send would take the socket's error, and the next call would meet `EPIPE` with a signal where Linux answers the error once |
| A wait for room runs under `SO_SNDTIMEO`; `EAGAIN` and `EINPROGRESS` (a deferred TCP Fast Open connect) both wait | As the kernel's send |
| A first send whose buffer faults asks the protocol (`SO_PROTOCOL`) of an `AF_INET` or `AF_INET6` socket: a UDP datagram of `AF_INET`, or an ICMP echo (ICMP over `AF_INET`, ICMPv6 over `AF_INET6`), above 65,535 bytes answers `EMSGSIZE`; an ICMP echo shorter than its 8-byte header `EINVAL`; every other case `EFAULT` | The kernel checks the length before it reads the buffer; the switcher reads the pages first |

**The `/dev/null` sink.** At the eighth write through one open file of `/dev/null` that is open for writing, the sentry names the
descriptor number a sink in the address space's pages of numbers, and publishes the answer of `write`
([platform.md](platform.md#published-answers)). The switcher then answers each write of that number with its count and no exit, and reads
no byte. The rule holds only while no tracer must see each call and the thread's seccomp filter allows `write` whatever its arguments.
The switcher counts each such write for `/proc/<pid>/io`. Evidence (sandbox-lab): historical measurement (M-196).

### File calls

| Call | Rule |
|---|---|
| `ftruncate` | A negative length `EINVAL`; an `O_PATH` descriptor `EBADF`; not a regular file or memfd, or not open for writing, `EINVAL`, before the size limit, so a pipe gets no `SIGXFSZ`; growth past `RLIMIT_FSIZE` `EFBIG` and `SIGXFSZ` |
| `truncate` | A negative length `EINVAL` before the path is read. The sentry names the file by an `O_PATH` descriptor and opens nothing. A directory `EISDIR`, any other non-regular file `EINVAL`. A real file: the mount's read-only (`EROFS`); for a length past `RLIMIT_FSIZE` the right to write (`EACCES`) before the limit's `SIGXFSZ`; then the guest truncates by the descriptor's path. **A regular file of the sentry's trees** takes the mount's read-only and the right to write (`EACCES`), and the change of size does nothing: 0 |
| `fallocate` | In order: the descriptor; an offset below 0 or a length of 0 or less `EINVAL`; a mode outside keep-size, punch-hole and zero-range, punch-hole with zero-range, or punch-hole without keep-size `EOPNOTSUPP`; not open for writing `EBADF`; a pipe or FIFO `ESPIPE`; a directory `EISDIR`; any other file that is not regular or memfd `ENODEV`; an end that wraps `EFBIG`; growth past `RLIMIT_FSIZE` without keep-size `EFBIG` and `SIGXFSZ` |
| `fsync`, `fdatasync` | The guest's on a real descriptor; a sentry file answers 0 or `EINVAL` by the table above (a file with no `fsync` in the kernel answers `EINVAL`) |
| `syncfs` | The guest's; a sentry file answers 0 |
| `sync` | `syncfs` on each view mount root; always 0 |
| `readahead` | Not open for reading, or path-only, `EBADF`; not regular or memfd `EINVAL`; then `fadvise(WILLNEED)` |
| `fadvise64` | The guest's; a sentry file: a negative length or an advice outside 0 to 5 `EINVAL`, else 0 |
| `sync_file_range` | The guest's; a sentry file: flags outside 1, 2 and 4, a negative offset, or an end that is negative or before the offset `EINVAL`; then a file that is not regular, block, directory or link `ESPIPE`; else 0 |
| `getdents64`, `getdents` | An `O_PATH` descriptor `EBADF`; a file that is no directory `ENOTDIR`, whatever the count; a count above `INT_MAX` takes no entry, as a count of 0 (the kernel's count is signed): `EINVAL` while an entry is left, 0 at the end; the count is capped at 65,536. A real directory: carried at the enter when the whole buffer is writable (a count above `INT_MAX` goes as 0), else the guest fills the writable part, and a buffer that faults part way keeps the whole entries that fit and seeks back (`EFAULT` when none fits). Old `getdents` is the 64-bit form converted in place: the name one byte sooner, the type in the last byte. A pseudo directory renders again at offset 0, begins with `.` and `..`, gives each entry a position (its index, or in a directory of numbers alone listed ascending, `fd`, `fdinfo` and `task`, its number plus 2, so a listing that changes between two reads skips no entry), numbers entries `d_ino = position + 1000`, `d_off = position + 1`, record length `(19 + name + 8) & !7`; `EINVAL` when the first entry does not fit the count, `EFAULT` when it fits the count and not the writable part |
| `lseek` | An `O_PATH` descriptor `EBADF`; a whence above 4 (`SEEK_HOLE`) `EINVAL` for every file; then the kind's rule of the table above |

## poll and select

A **poll source** is a real descriptor (any file that has one to wait on), "always ready" for a file with nothing to poll, a terminal
(its read mirror for input, its room mirror for output), or a change source (a pseudo file with a change watch,
[architecture.md](architecture.md#change-notification)). "Always ready" answers `POLLIN | POLLOUT | POLLRDNORM | POLLWRNORM`, the
kernel's default mask; `/dev/random` answers `POLLIN | POLLRDNORM` and never `POLLOUT`. A signalfd is settled before the wait.

1. More entries than the smaller of the soft `RLIMIT_NOFILE` and 2^20 answer `EINVAL`. A negative descriptor gives no event; a bad one
`POLLNVAL`; a pidfd drops `POLLOUT` from the asked events (its pipe's read end never answers it either).

2. A call of more than four descriptors looks its files up together: runs of 256 numbers, each under one hold of the descriptor
table's lock, with no use of the thread's descriptor cache. A shorter call looks each number up through the cache.

3. Poll every real source once with no timeout. A ready entry, or a change not yet reported, answers at once; a timeout of 0 answers,
and reads no clock.

4. Otherwise block until the sources, the deadline or an interrupt ([architecture.md](architecture.md#waiting-waking-and-interruption)),
and collect again; a change already reported elsewhere keeps the wait going. A timeout other than 0 whose end has passed before a
sleep timed the wait still sleeps the thread's slack once, as Linux's `select_estimate_accuracy` arms it
([signals-and-time.md](signals-and-time.md#time)); the `epoll` waits take no slack.

5. Terminals and message queues add `POLLRDNORM` and `POLLWRNORM` to a ready `POLLIN` and `POLLOUT`; a packet-mode master with status
adds those of `POLLPRI | POLLIN | POLLRDNORM` that the entry asks; a master whose slave closed with no output answers `POLLHUP` (and `POLLOUT`, `POLLWRNORM` if
asked).

6. A change source answers its change once, then its base events.

| Call | Restart | Time left |
|---|---|---|
| `poll` | `ERESTART_RESTARTBLOCK`, with a restart block of the descriptors and the absolute deadline | — |
| `ppoll`, `select`, `pselect6` | `ERESTARTNOHAND` | Written back unless the timeout is null or 0, or the personality has `STICKY_TIMEOUTS`; a fault writing it turns the restart into `EINTR` |
| The `epoll` waits | `EINTR` even with `SA_RESTART` | — |

A timeout timespec with a negative second or a nanosecond outside 0 to 999,999,999 answers `EINVAL`; `select` refuses a negative
second or microsecond and does not refuse a microsecond above 999,999. `poll` and `ppoll` take the count as an unsigned `int`.
`ppoll`, `pselect6` and `epoll_pwait` need a signal set size of 8 (`EINVAL`), swap the mask without `SIGKILL` and `SIGSTOP`, and leave
the old mask for the handler when they answer `EINTR` or `ERESTARTNOHAND`.

**`select`** takes `nfds` as an `int` (negative `EINVAL`). A count above 64 is cut to the capacity of the descriptor table, as the
kernel reads no number past the table; a count of at most 64 takes no lock, since no table is smaller. A count above 2^20 after the cut
answers `EINVAL`. It refuses a set bit on a closed number (`EBADF`; the first such number answers), maps read to `IN | HUP | ERR`,
write to `OUT | ERR`, except to `PRI`, and rewrites each non-null set whole.

**What the calls read and write without a request.** The switcher copies some arguments at the call's exit
([platform.md](platform.md#argument-copies)), and the sentry reads them from the copy:

| Call | From the copy | By a request |
|---|---|---|
| `poll`, `ppoll` | The first 64 bytes of the array (eight entries); the timeout of `ppoll` | A longer array |
| `select`, `pselect6` | The first 128 bytes of the read set (1,024 bits, `FD_SETSIZE`); the 16-byte timeout | A longer read set; the write and except sets |
| `sendmsg`, `recvmsg`; `sendmmsg`, `recvmmsg` | The 56-byte message header (the first header of a vector); the timeout of `recvmmsg` | The array of buffers and the control data, which the header points at |

A copy's size is a power of two of at least 8 bytes, so the switcher copies 64 bytes for the 56-byte header. An argument whose
copy faults, or a read longer than its copy, goes by a request.

`poll` writes its array, and `select` its sets, as results that land at the thread's return
([platform.md](platform.md#results-that-land-at-the-enter)): the wait is over and nothing is left to undo. The time left is written
after that answer: the sentry first lands the pending answer, then writes the time left. An answer that its range cannot take answers
`EFAULT` once the time left is written, as the kernel does. Evidence (sandbox-lab): historical measurement (M-200).

## epoll

An `epoll` holds a real guest `epoll`, the interest table keyed by real descriptor (a hash map: a wait looks up each event in it), the
terminal room table (always taken after the interest table), a "has rooms" flag set before a room mirror joins, and the interest count,
stored under both locks. An interest holds the file (weakly), the tenant's data and events, the tenant's number, the key it duplicates,
and whether its events pass as they are ("plain": not a terminal, a signalfd, a device, or a change source). A second map finds an
interest by the tenant's number and the file, so an `epoll_ctl` costs the same however many interests there are.

**`epoll_ctl`** checks in the kernel's order: read the 12-byte event unless the operation is `EPOLL_CTL_DEL` (`EFAULT`); both
descriptors (`EBADF`); the target pollable (a regular file or directory, or a kind with nothing to poll and no change source, answers
`EPERM`; `/dev/random` is pollable, `/dev/urandom`, `null`, `zero` and `full` are not); the `epoll` an `epoll`, and not the target
(`EINVAL`). An `EPOLLEXCLUSIVE` interest: `EPOLL_CTL_MOD` answers `EINVAL`; an add answers `EINVAL` for a nested `epoll` target or for
any bit outside `EPOLLIN`, `EPOLLOUT`, `EPOLLERR`, `EPOLLHUP`, `EPOLLWAKEUP`, `EPOLLET` and `EPOLLEXCLUSIVE`. The sentry checks this
itself for every file, because it rewrites the bits of its own files before the guest sees them. Then:

1. Drop the interests that must not outlive their file, each with its room mirror: one that holds a duplicate, for the duplicate keeps
the real file open; one whose key the call needs, for the number is another file's now; and every dead one once the table has doubled
since it was last looked through (from 64). A dead interest that waits for that costs its table entry and says nothing: the guest took
its key out when the real file closed.

2. Find the interest of this (number, file): `EPOLL_CTL_ADD` of an existing one `EEXIST`; `MOD` or `DEL` of a missing one `ENOENT`; an
unknown operation `EINVAL`. A second interest of a terminal under another number `EEXIST`.

3. The mask the guest watches: a pidfd drops `EPOLLOUT`; a terminal drops `EPOLLOUT | EPOLLWRNORM` (the room mirror watches them); a
change source watches `EPOLLIN`, `EPOLLOUT` if its base has an asked event, and the flags; `/dev/random` watches `EPOLLIN` if
`EPOLLIN` or `EPOLLRDNORM` is asked, and the flags. `EPOLLEXCLUSIVE`, `EPOLLWAKEUP`, `EPOLLONESHOT` and `EPOLLET` pass to the real
`epoll` unchanged.

4. A second interest of one file under another number uses a duplicate of the real descriptor that the file holds; its key is the
duplicate. The stand-in of `/dev/random` is an eventfd with count 1, made at the first interest and held by the file the same way.

5. Apply to the real `epoll` with the key as the data; a failed add drops its new duplicate.

6. A terminal's room mirror joins, changes or leaves with `EPOLLIN` and the flags. **A failed room change leaves the `epoll` as it
was**: a failed add removes the side's interest again and answers the error; a failed change restores the side's earlier mask and
answers the error; a failed removal is ignored.

Nested `epoll`s join as plain interests; loop and depth rules are the guest kernel's. An `epoll` that ends drops the duplicates that
carried its second and later interests, so a process that makes and closes `epoll`s does not fill the sentry's descriptor table.

**The waits**: `maxevents` of 0 or less, or above `INT_MAX / 12`, `EINVAL` before the descriptor; not an `epoll` `EINVAL`. The capacity is
`min(maxevents, max(interests + room mirrors, 1))`: it grows with what the process registered, never with `maxevents`. The per-thread buffers (the
guest's events and the 12-byte records) grow only and are kept up to 1,024 events.

1. Take the real `epoll`'s events with no timeout. None and a timeout other than 0: block on the real `epoll` and the wake eventfd,
then take again; none again means another reader took the readiness, and the wait goes on.

2. Under the interest table (and the room table when it exists), map each event **once, in the guest's order, straight into its
12-byte record**: a room event to its interest with `(EPOLLOUT | EPOLLWRNORM) & events`; a plain interest passes its events, after a
check that its file still lives, with no reference taken; a terminal read gives `(EPOLLIN | EPOLLRDNORM | EPOLLPRI) & events | EPOLLIN`, and without `EPOLLIN` only the guest's `EPOLLERR | EPOLLHUP`; `/dev/random` gives `(EPOLLIN | EPOLLRDNORM) & events`; a
signalfd whose mirror is stale is skipped, else it gives `EPOLLIN` and the asked `EPOLLOUT`; a change source answers its change once.
A terminal's read and room events merge into one record: the second adds its bits to the record of the first. Only an interest
with a room mirror is looked up for a merge.

   **A one-shot interest reports once.** The guest disarms a key at its first event, also at one that the application did not ask for:
where the record would be empty, the wait arms the key again with its mask. A terminal's interest has two keys: the one that reports
disarms the other, and an event of the other that a later wait takes is dropped, until `EPOLL_CTL_MOD` arms both. The files that a pass
looked at are dropped after both tables are free: the last hold of a file runs its end, which takes locks of its own.

3. An event of a missing or dead interest is stale. The wait **ends such interests**: it removes each dead entry and each room mirror
whose interest is gone, and deletes from the real `epoll` every such key that no interest still holds. Without this a level-triggered
event of a mirror that outlives its file would come back to every later wait.

4. Only stale events and a timeout other than 0: an interrupt answers the restart code, a passed deadline answers 0, else wait again
toward the absolute deadline. Otherwise write `count * 12` packed bytes (`u32` events, `u64` data) at the thread's return.

A terminal's semaphore mirror is drained and written again at each change, so an edge-triggered waiter sees a new edge each time.
Evidence (sandbox-lab): historical measurement of the hash map and the single pass (M-199).

## splice, tee, sendfile and copy_file_range

Two tests decide what a sentry file does in a transfer. They mirror the kernel's file of the same kind, so a file that the kernel
refuses is refused before a byte moves:

| Test | True for | False for |
|---|---|---|
| **Gives a splice** (the kernel's file has `splice_read`) | A real file; `/dev/zero`, `full`, `random`, `urandom`; a terminal; a `/sys` file; a `/proc/sys` file; `/proc/<pid>/mounts` and `mountinfo`; the root files `cpuinfo`, `stat`, `meminfo`, `uptime`, `loadavg`, `version`, `cmdline`, `filesystems`, `devices`, `cgroups`, `diskstats`, `partitions`, `vmstat`, `zoneinfo`, `buddyinfo`, `interrupts`, `softirqs` | `/dev/null`; `/proc/<pid>/mem`; a pseudo directory; a path-only object; an `epoll`, a signalfd, a pidfd, a namespace file, a message queue, a filesystem context; every other `/proc` file (a process's files, `net/*`, `swaps`, `modules`, `pressure/*`) |
| **Takes a splice** (`splice_write`) | A real file but an eventfd, a timerfd and an inotify instance; `/dev/null`, `zero`, `random`, `urandom`; a terminal; a `/sys` file; a `/proc/sys` file | `/dev/full`; `/proc/<pid>/mem`; an eventfd, a timerfd, an inotify instance; an `epoll`, a signalfd, a pidfd, a namespace file, a message queue, a filesystem context; every `/proc` file outside `/proc/sys` |

The `/proc` rows follow the files of Linux 6.18. A file of a process's directory, also under `task/<tid>/`, has `splice_read` only for
its tables of mounts (`mounts`, `mountinfo` and `mountstats`; the sentry serves the first two). Its `net` files read with
`seq_read` alone, and so do `/proc/swaps`, `/proc/modules` and the files of `/proc/pressure`: none gives a splice. A file at the top of
`/proc` that the kernel makes with its single-show or sequence helpers reads with `seq_read_iter` and gives one. No file of `/proc`
outside `/proc/sys` takes a splice. `/dev/full` and an eventfd take none either, so a `sendfile` into one answers `EINVAL`.

### sendfile

Checks, in order:

1. The input descriptor, open for reading: `EBADF`.

2. With an offset pointer: read 8 bytes (`EFAULT`); an input that is not a regular file, a memfd, a directory or a pseudo file `ESPIPE`.

3. A count with its sign bit set, an offset below 0, or an offset plus count past 2^63 - 1: `EINVAL`. The count is cut to
`INT_MAX & !4095`.

4. The output descriptor, open for writing: `EBADF`.

5. An output that is not a pipe or FIFO, with `O_APPEND`: `EINVAL`.

6. **The input is a regular file**: a real regular file, a memfd, or a pseudo file. Any other input answers `EINVAL`: a socket, a
terminal, a device, a pipe, a FIFO, a directory, an anonymous file, `/proc/<pid>/mem`.

7. With a count above 0: an input that gives no splice, or an output that is no pipe and takes no splice, answers `EINVAL`. A count of 0
answers 0.

**Why a regular file alone.** The kernel also takes any input with `splice_read` into a pipe, and an input that seeks into a file. The
sentry would copy such an input itself, and a socket or a terminal cannot take back the bytes that a short or full pipe did not take.
The stricter rule loses no byte. A program such as Go's `io.Copy` falls back to its own copy on `EINVAL`, and a `splice` of a socket
into a pipe runs in the guest kernel.

| Input | Output: real regular file or memfd | Output: pipe or FIFO | Output: socket | Output: sentry file that takes a splice | Output that takes none |
|---|---|---|---|---|---|
| Real regular file or memfd | The guest's `sendfile`; the sentry's copy while `RLIMIT_FSIZE` is set | The guest's `sendfile` | The guest's `sendfile`; the sentry's copy for a netlink socket, for a Unix socket whose peer wants the sender's identity, and for an Internet socket that is no byte stream (UDP, ping) | The sentry's copy | `EINVAL` |
| Pseudo file that gives a splice | The sentry's copy | The sentry's copy | The sentry's copy | The sentry's copy | `EINVAL` |
| Pseudo file that gives none | `EINVAL` | `EINVAL` | `EINVAL` | `EINVAL` | `EINVAL` |
| Any other kind | `EINVAL` | `EINVAL` | `EINVAL` | `EINVAL` | `EINVAL` |

**The guest's `sendfile`** runs on the two real descriptors, so no byte passes through the sentry, and the sentry's own filter allows
the call. Evidence (sandbox-lab): historical measurement (M-195).

1. Move pieces of at most 1 MiB. Between two pieces look at the thread's interrupt, and stop with the count; the first piece moves
whatever is pending.

2. A blocking output waits for room as a write does, and goes on until the piece is gone or nobody can read the rest; `EPIPE` follows
the write rule.

3. An `EAGAIN` while the output has room (a `poll` for `POLLOUT` with no wait) is the **input's** (a FUSE server's answer to a read). It
ends the call: `EAGAIN` when nothing moved, else the count. A wait for room would return at once and the call would spin.

4. A given offset moves by what the output took and is written back. With none, the guest moves the input's own position the same
way, so a byte that it read and the output did not take stays for the next read.

5. A netlink socket keeps the copy because the sentry reads each message it sends; a sender-identity socket because the guest's move
would carry the sentry's identity ([network-and-ipc.md](network-and-ipc.md#sender-identity)); a file under `RLIMIT_FSIZE` because
the copy keeps the kernel's order: an input at its end answers 0 before the limit signals.

6. **A UDP or ping socket takes bytes, never pages.** The kernel would build the datagram around the file's cached pages. A tenant
that may only read a file must have no way by which something writes into a datagram made of that file's cache, so no page of a file
or of a pipe enters one. A `sendfile` stays one datagram: past the largest it answers `EMSGSIZE`.

**The sentry's copy** moves 1 MiB a step. A real input reads at an offset (with no offset given: at its position, which the sentry
reads first and sets after the bytes that the output took). A pseudo file with no offset reads at its own position and moves back by
what the output left. The output takes what `RLIMIT_FSIZE` lets a write take. The copy ends at a read of 0, at a short write, at an
interrupt between two steps, or at an error. A write error answers the count when bytes moved, else the error. A given offset, or
the real input's position, is written back. **A read error answers the error even after a piece moved**. A given offset is then not
written back, and a real input's position stays where the call found it, so the next read meets bytes that the output already took
(a known difference: Linux answers the count).

### splice

Checks, in order: a length of 0 answers 0, before the flags; flags above `0xf` `EINVAL`; both descriptors (`EBADF`); an input not open
for reading or an output not open for writing `EBADF`. The call is non-blocking with `SPLICE_F_NONBLOCK` or a non-blocking descriptor
on either side.

| Input | Output | What moves the bytes |
|---|---|---|
| Real | Real, and no socket of the `tee` row below | **The guest's `splice`** with `SPLICE_F_NONBLOCK`, bounded by `RLIMIT_FSIZE` of a regular output. The guest refuses a pair with no pipe (`EINVAL`) and an eventfd output. `EAGAIN` on a blocking call polls both sides once and waits on the one not ready, a socket no longer than its timeout; a side is ready with the wanted event or its end, and an unread entry of a socket's error queue is neither; both ready and still no room: an interrupt answers `ERESTARTSYS`, else the thread yields and tries again. `EPIPE` raises `SIGPIPE`. The offsets are read before and written back after |
| Pipe or FIFO | `/dev/null`, `zero`, `random`, `urandom` | A plain copy: read the pipe, the device takes every byte |
| Pipe or FIFO | A terminal; a `/sys` file; a `/proc/sys` file; a netlink socket; a Unix socket whose peer wants the sender's identity; a UDP or ping socket, as one datagram | **A copy through `tee`** (below). `SPLICE_F_MORE` goes to a socket as `MSG_MORE` |
| Pipe or FIFO | A sentry file that takes no splice, or any of these outputs with `O_APPEND` | `EINVAL`, and the pipe keeps its bytes |
| A terminal | Pipe or FIFO | **The terminal gives the pipe its bytes while it stays locked** and keeps what the pipe did not take ([Terminals](#terminals)). A blocking call waits for room in a full pipe; `EPIPE` raises `SIGPIPE` |
| `/dev/zero`, `full`, `random`, `urandom`; a pseudo file that gives a splice | Pipe or FIFO | A plain copy; a pseudo file with no offset moves its position back by what the pipe left |
| A sentry file that gives no splice | Pipe or FIFO | `EINVAL` |
| Neither side a pipe, one side the sentry's | — | `EINVAL` |

The sentry's paths (every row but the first) move at most 64 KiB a call and check, in order: an offset on a pipe side `ESPIPE`; the
offsets (`EFAULT`); neither side a pipe `EINVAL`; an offset below 0, or on a side that is not a pseudo file or a device, `EINVAL`; then
the refusals of the table. A non-blocking splice into a full pipe answers `EAGAIN` and never sleeps on its output: the sentry writes
the pipe's real descriptor itself. A blocking empty input waits on its poll source. The side that is not a pipe works at the given
offset, which is written back moved, and its own position stays.

**A copy through `tee`** keeps the kernel's rule that a splice takes from its input only what its output took:

1. Make a pipe of the call's own. `tee` at most 64 KiB from the input into it, which leaves the bytes in the input. `EAGAIN` on a
blocking call waits for the input; 0 answers 0.

2. Read the copy and write it to the output. An error answers the error, and the input keeps every byte.

3. Read from the input as many bytes as the output took: the same bytes, at its front. Write the offset back.

The two pipes cost five more guest calls, only on this path. **A stated limit**: the kernel holds the input pipe's lock over the whole
call, and no process can lock a guest pipe. Another reader of the same pipe that reads between steps 1 and 3 reads bytes that the output
took too, and step 3 then removes later ones.

### tee, copy_file_range and vmsplice

| Call | Rule |
|---|---|
| `tee` | Flags above `0xf` `EINVAL`, then a length of 0 answers 0; the descriptors and their modes as `splice`; both sides real (`EINVAL`); the guest's `tee` with `SPLICE_F_NONBLOCK`; waits and `SIGPIPE` as `splice` |
| `copy_file_range` | In order: both descriptors, neither `O_PATH` (`EBADF`); the offsets (`EFAULT`); flags, a 32-bit value, other than 0 `EINVAL`; a side without a real descriptor `EINVAL`. While `RLIMIT_FSIZE` is set, the limit rule below. Then one guest call. The offsets are written back only when bytes moved |
| `vmsplice` | Not served (`ENOSYS`) |

**`copy_file_range` at the file size limit** makes the kernel's checks itself, because it must cut the count: a directory on either
side `EISDIR`; a side that is not regular or memfd `EINVAL`; an input not open for reading, an output not open for writing or with
`O_APPEND`, `EBADF`. A position below 0 is the guest's to refuse. The count is cut at the input's end. Where the offsets wrap, or the
output position is at or past the limit, the sentry first asks the guest for **a copy of no bytes**, which makes the guest's refusals of
the two files (two filesystems that no copy spans `EXDEV`, an output that cannot change, a swap file) and moves nothing. Then wrapping
offsets answer `EOVERFLOW`, and a position at or past the limit raises `SIGXFSZ` and answers `EFBIG`, even when nothing is left to copy.

## Linux AIO

A context is a page address in the process's address map (a fork's child has none; `mremap` moves it with its page and refuses growth
with `EFAULT`; a lookup needs the page mapped and readable, `EINVAL`). It holds its capacity, a queue of 32-byte events, waiters and a
"dead" mark.

| Call | Rule |
|---|---|
| `io_setup(nr, ctxp)` | `nr` is the low 32 bits of its register. In order: read the 8 bytes at `ctxp` (`EFAULT`); a value there other than 0, or `nr` 0, `EINVAL`; `nr` above 4,194,304 `EINVAL`; `nr` above 65,536, or the sum of all contexts' capacities past 65,536, `EAGAIN` (the sum changes by one atomic update); map one zeroed private read-only page (its error, such as `ENOMEM`, gives the capacity back); write the page's address at `ctxp`, and a fault there ends the context again and answers `EFAULT`. Answers 0. libaio finds no ring in the page and falls back to `io_getevents`. A context gives its capacity back at `io_destroy`, at an exec and at the end of its address space |
| `io_submit(id, nr, list)` | `nr` is a `long`: negative `EINVAL`; then the context (`EINVAL`); `nr` above the capacity is **cut** to the capacity, not refused. For each request `i` in order: read the pointer at `list + 8i` (`EFAULT`), then the 64 bytes it names (`EFAULT`); reserved field or negative size `EINVAL`; a full context `EAGAIN`; a bad descriptor `EBADF`; `IOCB_FLAG_RESFD` with a bad descriptor `EBADF`, with a non-eventfd `EINVAL`; the key (4 bytes at 8) is written 0 (`EFAULT`). `PREAD`, `PWRITE`, `PREADV`, `PWRITEV` check in order: with `IOCB_FLAG_IOPRIO` the priority (a signed 16-bit field) as `ioprio_set` checks it; `aio_rw_flags` beyond `RWF_HIPRI`, `RWF_DSYNC`, `RWF_SYNC` `EOPNOTSUPP`; the access mode `EBADF`; the buffers (one buffer for its length cut to `INT_MAX & !4095`, each of at most 1,024 vectors for its whole length: `EFAULT`, a negative length `EINVAL`); a negative offset `EINVAL`. They then run as the positioned calls with the cut length (falling back to the plain ones on `ESPIPE`). `FSYNC` and `FDSYNC` need `aio_buf`, `aio_offset`, `aio_nbytes` and `aio_rw_flags` 0 (`EINVAL`), and run as `fsync` and `fdatasync`. `POLL`, `NOOP` and unknown codes `EINVAL`. **Each request runs inside `io_submit`**, so a blocking read blocks the submitter; its result (a restart code becomes `-EINTR`; a failed write-out after a `DSYNC` or `SYNC` write becomes the result) becomes the event (data, request address, result, 0), and a `RESFD` eventfd gets 1. The first failure answers its errno; a later one answers the count done |
| `io_getevents(id, min_nr, nr, events, timeout)` | `min_nr` and `nr` are `long`s. In order: `min_nr > nr`, or either negative, `EINVAL`; the context (`EINVAL`); the timeout: a null pointer waits with no end; else read 16 bytes (`EFAULT`), a negative second or a nanosecond outside 0 to 999,999,999 `EINVAL`; 0 means one look with no wait; any other value is **relative**, an end of now plus the value on the monotonic clock. Wait until the context holds `min_nr` events, or is dead, or the end passed, or a signal interrupts; a timeout other than 0 whose end passed before a sleep sleeps the thread's slack once ([signals-and-time.md](signals-and-time.md#time)). A `min_nr` of 0 answers at once. Then take at most `nr` events, oldest first, and write them (32 bytes each: data, request address, result, 0); a fault of that write puts them back at the front and answers `EFAULT`. Some taken: their count. None: interrupted `EINTR`, a dead context `EINVAL`, else 0. A wait that ends leaves no waiter behind |
| `io_pgetevents` | First reads the signal argument when it is not null: the set pointer (8 bytes) and the size at that address plus 8 (`EFAULT`, also for an address whose plus 8 wraps). Then the checks of `io_getevents`; then the mask: a null set pointer swaps none, a size other than 8 `EINVAL`, the set read (`EFAULT`) less `SIGKILL` and `SIGSTOP` and swapped in for the wait. None taken and interrupted answers `ERESTARTNOHAND`: it restarts unless a handler runs, which sees the old mask |
| `io_cancel(id, iocb, result)` | Read the request's 4-byte key at `iocb + 8` first (`EFAULT`, also where the address wraps); a key other than 0 `EINVAL`; then the context (`EINVAL`); nothing is ever in flight, so every call that passes them answers `EINVAL`. It is a handler: its checks run before the fixed answer |
| `io_destroy` | Unknown `EINVAL`; unmaps the page, marks it dead and wakes its waiters |

## Record locks and flock

**Why the sentry keeps POSIX locks**: the guest kernel sees one owner, the sentry, so only the sentry can make two tenant processes
exclude each other.

| Part | Rule |
|---|---|
| Table | 32 cache-padded shards, made at the first lock, keyed by file: a real file by device and inode; a terminal or other object by its address; a pseudo file by path; a sentry file's `flock` by its own key. Shard = `(mix * 0x9e3779b97f4a7c15) >> 59`, where mix is `ino ^ rotl(dev, 32)`, the FNV-1a of a path, or `addr >> 4` |
| Bound | 16,384 ranges a shard: a lock that would grow past it `ENOLCK`. **One owner holds at most a quarter of a shard's room** (4,096 ranges over all its files): a lock that adds ranges past it `ENOLCK`, so one process cannot fill a shard and refuse every other's locks there |
| Owners | A POSIX lock's owner is the descriptor table (a fork's copy gets a new one); an OFD lock's owner is the open file (reported pid -1). Each owner counts its ranges, so a close reads one atomic |
| Region | Base by `whence` (0; the position; the size, 0 for a pseudo file), else `EINVAL`; a start past `OFFSET_MAX` from the base `EOVERFLOW`; a negative start `EINVAL`; a positive length ends at `start + len - 1` (overflow `EOVERFLOW`), a negative one covers `[start + len, start - 1]` (underflow `EINVAL`), 0 runs to `OFFSET_MAX`; then a type other than `F_RDLCK`, `F_WRLCK` and `F_UNLCK` `EINVAL`. The 32-byte `struct flock` is read first (`EFAULT`) |
| `F_GETLK`, `F_OFD_GETLK` | POSIX with `F_UNLCK` `EINVAL`; OFD with a pid `EINVAL`; the first overlapping range of another owner where either side writes; if none, the guest's `F_GETLK` on the real descriptor reports a holder outside the sentry (pid 0). The answer lands at the thread's return ([platform.md](platform.md#results-that-land-at-the-enter)) |
| `F_SETLK`, `F_SETLKW`, `F_OFD_*` | A read lock needs a descriptor open for reading and a write lock one open for writing, else `EBADF`; access mode 3 takes neither. Under the shard lock: a conflict is "busy"; a blocking POSIX request walks the wait graph at most 10 steps and answers `EDEADLK` when it returns to the owner (OFD locks take no part); an unlock of nothing makes no guest call; the owner's ranges join and split; then the range is also taken on the real descriptor with `F_SETLK` (a guest refusal is "busy outside"), and an unlock frees only the gaps no other sentry owner holds; every waiter of the file is woken |
| Waiting | Busy: sleep until a wake. Busy outside: retry every 10 ms. An interrupt `ERESTARTSYS`. Non-blocking: `EAGAIN`. A POSIX lock whose descriptor another thread closed meanwhile is undone and answers `EBADF` |
| Release | Any close of a descriptor of the file drops the table's POSIX ranges on it; the table's end drops all; the last drop of an open file ends its OFD locks; an unshare of a table that is not shared keeps them |
| Guest side | A close of any sentry descriptor of an inode drops all its guest POSIX locks; only processes outside the sentry see that |
| The switch | `--no-guest-record-locks` turns the guest side off ([confinement.md](confinement.md#the-command-line)): `F_SETLK` and `F_GETLK` of the real descriptor are not made, so a lock costs no guest call and is never busy outside, and the table alone excludes the tenants. The agent passes it: its sentry is the only process that locks a tenant file (the agent takes none, and a live mount is mounted `nolock`), so the guest's locks exclude nobody. The OCI runtime does not: containers of a pod share a volume, each with a sentry of its own, and only the guest kernel makes those two sentries exclude each other |

**`flock`** goes to the guest kernel: each open file description is a distinct real description, so the guest itself excludes tenants.
The checks come before the descriptor lookup: an operation with `LOCK_MAND` answers 0, as the kernel ignores a mandatory lock; an
operation other than `LOCK_SH`, `LOCK_EX` or `LOCK_UN` (with or without `LOCK_NB`) answers `EINVAL`. Then an `O_PATH` descriptor answers
`EBADF`, and a lock through access mode 3 `EBADF`. A blocking `flock` retries with `LOCK_NB` every 10 ms until it takes the lock or a
signal interrupts it (`ERESTARTSYS`, so the restart rules answer `EINTR` or wait again, as Linux's blocking `flock`); no other end of
a pause ends the request. On a sentry tree file it is a sentry lock of the whole file, owned by the open file.

## inotify and O_ASYNC

**`inotify_add_watch`** checks, before it walks the path or makes a mirror: a mask of 0 or with a bit outside `0xF700EFFF` `EINVAL`,
before the descriptor; the descriptor (`EBADF`, also for `O_PATH`), an inotify instance (`EINVAL`); `IN_MASK_ADD` with
`IN_MASK_CREATE` `EINVAL`. A link of the sentry's trees is followed, at most 40 links (`ELOOP`), unless `IN_DONT_FOLLOW`.

A real file is watched by the guest kernel through an `O_PATH` descriptor opened under the bound (`IN_DONT_FOLLOW` becomes
`O_NOFOLLOW`). A `/proc` or `/sys` node is watched through a **mirror** in the scratch tmpfs: the node must be a file, a link or a
directory, readable by the caller (`EACCES`); the sentry makes, as itself, the mirror directories along its path and the node (a file of
one newline byte, mode 0666, or a directory with a mirror of each entry but links), and watches the mirror. While any mirror watch
lives, an open of a mirrored node also opens its mirror, and a read (`IN_ACCESS`), a write (`IN_MODIFY`), a listing (`IN_ACCESS`) and
the close repeat on it. Mirrors no watch needs any more are removed, deepest first. Entries added later are invisible; other sentry
nodes, and every node where the sentry has no scratch tmpfs, answer `ENOENT`. The guest ends an `IN_ONESHOT` watch at its first event
and tells only the instance, so at an instance's next watch the sentry reads the instance's live watch descriptors from the guest and
drops its records of the ended ones; `IN_MASK_ADD` keeps a watch's one-shot mark. Every tenant shares the sentry user's inotify limits.
fanotify is not served (`ENOSYS`).

**`inotify_rm_watch`**, in order: the descriptor (a number not held, or an `O_PATH` one, `EBADF`); not an inotify instance `EINVAL`;
then the guest kernel's `inotify_rm_watch` on the instance's real descriptor, whose answer is the call's (a watch descriptor the
instance does not hold `EINVAL`). After it succeeds, and only while any mirror watch lives, the sentry drops its record of that
watch of that instance and removes, deepest first, each mirror that no live watch sees any more: one that is not watched, not an
entry of a watched mirror directory and not above a watched node. The guest kernel's `IN_IGNORED` event of the removed watch reaches
the instance as natively.

**`O_ASYNC`**, by `F_SETFL` or `FIOASYNC` (`FIOASYNC` that changes the flag only on sockets, pipes, FIFOs, inotify and terminals, else
`ENOTTY`): a real descriptor is armed with the watcher ([platform.md](platform.md#the-asynchronous-event-watcher)); a sentry file (a
terminal, a pseudo file) keeps the flag and **sends nothing**: it has no real descriptor, never enters the watcher's map and adds
nothing to the published kinds (below). The owner (`F_SETOWN`, `F_SETOWN_EX` with kinds 0 to 2) must exist in the
caller's PID namespace as a thread, a process or a group (`ESRCH`); `F_SETOWN` of `INT_MIN` `EINVAL`; `F_GETOWN` shows a group as
negative, and 0 once the owner is gone or invisible; `F_GETOWN_EX` writes its kind and ID as a result that lands at the thread's
return. Delivery needs the setter's effective uid 0, or its effective or real uid equal to
the target's saved or real uid. A signal names the descriptor number that set the flag, even after that number closes.

The signal of an event: with no `F_SETSIG` signal, `SIGIO` with code `SI_KERNEL`. With one, that signal with the event's code
(`SI_SIGIO` for `SIGILL`, `SIGFPE`, `SIGSEGV`, `SIGBUS`, `SIGTRAP`, `SIGCHLD` and `SIGSYS`, whose codes mean other things), the
event's band and the descriptor number. An event that says the guest's signal queue overflowed sends `SIGIO` with `SI_KERNEL` to the
owner of every armed file. A file whose flag is clear by then, or whose owner is 0, sends nothing. The owner is a thread
(`F_OWNER_TID`), a process (`F_OWNER_PID`) or each member of a group.

### The events of a call

The guest kernel queues the signal of a file's I/O inside the call that moved the data. So a call of the sentry that moves I/O takes
the waiting events before it returns: the tenant's signal is then pending at its return, as natively. The watcher takes the events of
I/O that no call of the sentry made. While no file has the flag, a call pays one load.

**Kinds.** Each file has a set of kinds, one byte:

| Bit | Kind | Files |
|---|---|---|
| `0x01` | Unix | A Unix socket |
| `0x02` | INET | A socket of `AF_INET` or `AF_INET6` |
| `0x04` | Pipe | A pipe or FIFO |
| `0x80` | Every | An inotify instance; a socket of another family, or of a family the sentry does not know; a terminal; a number that a call names and the table does not hold |
| 0 | None | A regular file, a directory, an eventfd, every other sentry file |

A terminal and an unheld number are "every" only as files that a call names: neither is ever armed, so the union `kinds` below holds
"every" only while an armed inotify instance or an armed socket of another family exists, in any process of the sentry.

**Why kinds decide.** The guest signals a pipe's readers and writers from the calls on that pipe, and a socket from the calls on it or
on its peer, which has its family. An inotify instance signals for an event of any watched file. So a call whose files share no kind
with the armed files, where neither side holds "every", queues none of their signals: it makes no look and keeps its carried call.

State of the sentry: `armed` (a flag), `kinds` (the union of the armed files' kinds), `rounds` (a counter, odd while a thread takes
events), the watcher's map from real descriptor to the file (weak) and its kinds, a "taking" lock, and a process-wide count of ended
open files that had the flag.

1. 

   **Arming.** Under the map's lock: on an arm, drop dead entries; arm or disarm the real descriptor in the guest; on an arm, record
the tenant's number; insert or remove the entry with its kinds; publish `kinds`, then `armed`. A change to the flag the file
already has does nothing. `F_SETFL` sets the real descriptor's other flags, then arms, and stores the file's flags last, so a
failed arm puts the real descriptor's flags back and changes none.

2. 

   **At the dispatch of each call.** The call's kinds are: "every" while `armed` is clear (the flag may come during the call); 0 for
a call that moves no I/O; else the kinds of the files that the call names as it starts.

| Call | Its files |
|---|---|
| `close` | The file at argument 0, which it ends |
| `dup2`, `dup3` | The file at argument 1, which it ends |
| `close_range` | Every kind |
| `sendfile`, `tee` | Arguments 0 and 1 |
| `splice`, `copy_file_range` | Arguments 0 and 2 |
| `read`, `write`, `readv`, `writev`, `pread64`, `pwrite64`, `preadv`, `pwritev`, `preadv2`, `pwritev2`, `sendto`, `recvfrom`, `sendmsg`, `recvmsg`, `sendmmsg`, `recvmmsg`, `shutdown`, `connect`, `accept`, `accept4` | Argument 0 |

3. 

   **May signal** is true when either side holds "every", or the call's kinds and `kinds` share a bit. A call may be carried
([platform.md](platform.md#carried-calls)) only while `armed` is clear or "may signal" is false. The switcher's published file
answers are off while an armed file is of every kind.

4. 

   **After the call**, while `armed` is set and the call moves I/O:

   1. If the count of ended files changed since the last look, drop the dead entries and publish again; with none left, stop.

   2. If "may signal" is false, stop: no look.

   3. Look with no lock: a `ppoll` of the watcher's signalfd with no wait. An event waits: take the "taking" lock, store `rounds`
odd, take and dispatch every event, store `rounds` even, release.

   4. No event waits: load `rounds`. Even: stop. Odd: take and release the "taking" lock, which waits for the round that runs, then
stop.

**Why step 4 is enough.** A thread takes events only under the "taking" lock and marks the round odd before its first take. A call
that finds no event waiting and then finds the round even knows that each event its own I/O queued was taken by a round that has
ended, which sent its signal. A call that finds no event takes no lock and writes no shared cache line. Evidence (sandbox-lab):
historical measurements of the look with no lock (M-197), of the kinds (M-198) and of the kinds of the file that a close or a
`dup2` ends (M-204).

## ioctl

Generic requests on any non-`O_PATH` file: `FIOCLEX`, `FIONCLEX`; `FIONBIO` (the sentry's flag only; the real descriptor stays
non-blocking); `FIOASYNC`; `FIOSETOWN`, `SIOCSPGRP`, `FIOGETOWN`, `SIOCGPGRP` on sockets only (else `ENOTTY`).

A request that only reads a value writes it as a result that lands at the thread's return
([platform.md](platform.md#results-that-land-at-the-enter)): `FIONREAD` of every file, `TIOCOUTQ` of a socket, `FS_IOC_GETFLAGS`,
`FS_IOC_FSGETXATTR`, and a terminal's `TCGETS`, `TCGETS2`, `TIOCGWINSZ` and `TIOCGPGRP`. The other requests write at once.

| File | Requests |
|---|---|
| A real descriptor | `FIONREAD` (any kind); `TIOCOUTQ` (sockets); `FS_IOC_FIEMAP` on a regular file: an extent count above `UINT_MAX / 56 - 1` `EINVAL`, at most 512 extents mapped, the caller's count left as it was; on sockets `SIOCGSTAMP`, `SIOCGIFCONF` (a buffer of at most 64 KiB, a null buffer answers the length) and 12 network device reads (`0x8910`, `0x8913`, `0x8915`, `0x8917`, `0x8919`, `0x891B`, `0x891D`, `0x8921`, `0x8927`, `0x8933`, `0x8942`, `0x8970`), which for a Unix socket of a namespace a process made go to that namespace's helper; `SIOCETHTOOL` `EOPNOTSUPP`; terminal requests `ENOTTY`; everything else `ENOTTY` (`SIOCS*` too, where Linux answers `EPERM`). The sentry's own filter lets only these through |
| A real file that is no socket | `FS_IOC_GETFLAGS` and `FS_IOC_FSGETXATTR`: the guest's, on the file's own descriptor. `FS_IOC_SETFLAGS` and `FS_IOC_FSSETXATTR`: read the argument, then the mount's read-only (`EROFS`), then the guest's call with the thread's identity. The sentry holds no `CAP_LINUX_IMMUTABLE`, so the immutable and append-only flags answer `EPERM` to root too: a file that no one may change would hold the agent's own work in the guest |
| A real descriptor: clones | `FICLONE` and `FICLONERANGE` (its 32-byte argument read whole): the source descriptor (`EBADF`); two filesystems `EXDEV`; a directory `EISDIR`; not two regular files `EINVAL`; a source open write-only, a destination open read-only or with `O_APPEND`, `EBADF`; then `EOPNOTSUPP`: the sentry serves no shared extents. `FIDEDUPERANGE`: a request above one page `ENOMEM`; a source not open for reading or a non-zero reserved field `EINVAL`; a directory `EISDIR`; a regular file `EOPNOTSUPP`; else `EINVAL` |
| A terminal | [Terminals](#terminals) |
| A pseudo file, `/proc/<pid>/mem` | `FIONREAD` answers the size less the position, as an `int`; everything else `ENOTTY` |
| `/dev/random`, `/dev/urandom` | `FIONREAD` `EINVAL`; everything else `ENOTTY` |
| Any other sentry file | `ENOTTY` |
| A namespace file | `NS_GET_NSTYPE` (`0xb703`): answers the kind's `CLONE_NEW*` flag. `NS_GET_USERNS` (`0xb701`): the user namespace that owns the namespace (of a user namespace, its parent); none (the first user namespace) or one that is not the caller's user namespace or below it `EPERM`. `NS_GET_PARENT` (`0xb702`): only a PID or a user namespace (another kind `EINVAL`); no parent, or a parent that is not the caller's own PID namespace or below it (a PID namespace), the caller's user namespace or below it (a user namespace), `EPERM`. Both install a new namespace file, read-only and close-on-exec, and answer its number. `NS_GET_OWNER_UID` (`0xb704`): a user namespace only (`EINVAL`); writes its owner's uid in the caller's user namespace (4 bytes, 65,534 when unmapped; `EFAULT`) and answers 0. Every other request `ENOTTY` |
| `epoll`, signalfd, pidfd, message queue, filesystem context | The generic requests only |

## fcntl

| Command | Rule |
|---|---|
| `F_DUPFD`, `F_DUPFD_CLOEXEC` | The descriptor first (`EBADF`); the argument is an `int` compared as unsigned, so a negative one, or one at or above the soft `RLIMIT_NOFILE`, answers `EINVAL`; the first free number from it (`EMFILE`) |
| `F_GETFD`, `F_SETFD` | `FD_CLOEXEC` only |
| `F_GETFL`, `F_SETFL` | `F_SETFL` changes `O_APPEND`, `O_NONBLOCK`, `O_DIRECT`, `O_ASYNC`, `O_NOATIME`; `O_APPEND`, `O_DIRECT` and `O_NOATIME` reach the real descriptor, whose guest checks answer, only when they change; `O_NONBLOCK` stays the sentry's. **A description shared outside the sentry** (its real descriptor sent where no peer of the sentry takes it, or received from outside) may have those three changed by the other process: `F_SETFL` then always sets them on the real descriptor, and `F_GETFL` answers them as the real descriptor has them. **A sentry file makes the kernel's two checks itself**: a new `O_NOATIME` needs the file's owner or `CAP_FOWNER` (`EPERM`), and `O_DIRECT` answers `EINVAL` |
| `F_GETOWN`, `F_SETOWN`, `F_GETOWN_EX`, `F_SETOWN_EX`, `F_GETSIG`, `F_SETSIG` | [inotify and O_ASYNC](#inotify-and-o_async); a signal above 64 `EINVAL` |
| `F_GETLK`, `F_SETLK`, `F_SETLKW`, `F_OFD_*` | [Record locks and flock](#record-locks-and-flock) |
| `F_SETPIPE_SZ`, `F_GETPIPE_SZ` | The guest's, on a real descriptor; a sentry file `EBADF` |
| `F_GET_SEALS` | The guest's, on a real descriptor; a sentry file `EINVAL` |
| `F_ADD_SEALS` | Needs a descriptor open for writing first, of any file (`EPERM`; access mode 3 does not write); then a sentry file `EINVAL`; then the guest's |
| `F_SETLEASE`, `F_GETLEASE`, `F_NOTIFY`, `F_DUPFD_QUERY`, `F_CREATED_QUERY`, `F_CANCELLK`, the read-write hints, any unknown command | `EINVAL`, not counted |

## Descriptor makers

| Call | Accepted | Refused |
|---|---|---|
| `memfd_create` | `MFD_CLOEXEC`, `MFD_ALLOW_SEALING`; a name of at most 249 bytes | Any other flag `EINVAL`, counted (`MFD_HUGETLB`, `MFD_NOEXEC_SEAL`, `MFD_EXEC`); a longer name `EINVAL` |
| `eventfd2` | `EFD_CLOEXEC`, `EFD_NONBLOCK`, `EFD_SEMAPHORE` | Others `EINVAL` |
| `timerfd_create` | `TFD_CLOEXEC`, `TFD_NONBLOCK`; the clock is the guest's check | Others `EINVAL` |
| `timerfd_settime` | `TFD_TIMER_ABSTIME`, `TFD_TIMER_CANCEL_ON_SET` | Before the descriptor lookup: the new time read (`EFAULT`); other flags, a negative second or a nanosecond outside 0 to 999,999,999 in the value or the interval, `EINVAL`. Then an `O_PATH` descriptor `EBADF`, a file that is no timerfd `EINVAL` |
| `inotify_init1` | `IN_CLOEXEC`, `IN_NONBLOCK` | Others `EINVAL` |
| `signalfd`, `signalfd4` | A mask size of 8; `SFD_NONBLOCK`, `SFD_CLOEXEC`. With a descriptor of an existing signalfd the call sets its mask, and sets its mirror when a signal of the new mask waits already | A size other than 8 or any other flag `EINVAL`, before the mask is read; a descriptor that is not a signalfd `EINVAL` |
| `epoll_create`, `epoll_create1` | A size above 0; `EPOLL_CLOEXEC` | Others `EINVAL` |
| `pipe2` | `O_CLOEXEC`, `O_NONBLOCK`, `O_DIRECT` | `O_NOTIFICATION_PIPE` and others `EINVAL`. A failed install of the second end, or a failed copy of the numbers, **takes the installed numbers back**: the call leaves the table as it found it. A number that another thread changed since holds another file, and stays |

## The end of a descriptor

A descriptor ends at a `close`, a `dup2` onto its number, a `close_range`, an exec's close and the end of its table
([files-and-paths.md](files-and-paths.md#close-dup-and-friends)). The guest kernel flushes a file at the close of **each** descriptor
of it, and a filesystem that keeps writes until then, NFS or FUSE (virtio-fs among them), shows them to another client only after it.
The sentry keeps one real descriptor for an open file, so it makes that flush itself where the guest's close does not come:

| Case | What the end does | The answer of `close` |
|---|---|---|
| Not a regular file, or `O_PATH` | Nothing more | 0 |
| A regular file; this end is **the last holder**: no other descriptor, call in flight or mapping holds the open file, and no thread holds the number ([platform.md](platform.md#held-descriptor-numbers)) | The real descriptor closes on this thread. **The sentry asks nothing of the filesystem**: the guest's own close flushes | The guest's answer of that close: the flush's error where the filesystem flushes at a close, else 0 |
| A regular file with another holder, on NFS, FUSE or a filesystem whose type cannot be read | An explicit flush ([platform.md](platform.md#close-and-flush)) | The flush's result; `EIO` when the flush cannot be made |
| A regular file with another holder, on any other filesystem | Nothing more | 0 |
| An end that answers nobody (`dup2`, `close_range`, exec, the table's end) | The same flush where one is owed | — |

1. The last holder is decided in **one step**: the closer takes its own reference of the real descriptor, drops the table's entry,
and then tries to take the real descriptor out of its count. A look at the counts before the drop would be wrong: a thread whose
descriptor cache holds the number can take the open file between the look and the drop. That thread would close the file later,
and the error of that close's flush would reach no call.

2. A closer that turns out not to be the last holder makes the explicit flush then.

3. Whether a filesystem flushes at a close is asked once for each open file and kept; two ends that ask at once store the same answer.

4. **A file in a detached tree** (a tree that a lazy unmount left) holds the tree's pin. The last pin's end closes the tree's own
descriptors on the same thread, after the file's. The closer keeps the pin until it has read the file's answer, so a `close` after
a lazy unmount answers its own flush and not the last of those closes.

5. An end of a descriptor holds no lock of the sentry while it flushes: a flush waits for a server.

Evidence (sandbox-lab): historical measurements of the flush at each end (M-201) and of the last close that asks nothing (M-203).

## /proc

A pseudo file is rendered at its open and again at each read or positioned read from offset 0 (a refresh that answers `EACCES` keeps the
old content; `ENOENT` becomes `ESRCH`, except for the ID maps). **A file of a process's directory holds its process, not its number**:
once the ID names another process or none, a read from offset 0 answers `ESRCH` (the ID maps and `setgroups` read on), and a write
reaches the held process whatever its ID names now, or answers `ESRCH` once it ended. Its size is 0, its mode 0644 when writable, else
0444. Text goes
through the name map ([files-and-paths.md](files-and-paths.md#names-that-are-not-utf-8)). Each tree has an anonymous device no real
filesystem shares (`anon_dev(m) = (m & 0xff) | ((m & !0xff) << 12)` with minors `0xFFF00` proc, `0xFFF01` sysfs, `0xFFF02` cgroup,
`0xFFF03` `/dev`, `0xFFF04` mqueue, `0xFFF10 + id % 0xE0` devpts); `epoll`, signalfd and pidfd objects show device `0x13`. Inodes: the
root 1; every other node the FNV-1a 64 of its canonical path (at least 2); devpts `ptmx` 2 and terminal N the inode N + 3. A tree node's stat: `nlink` 1 (a directory 2 plus its subdirectories), `blksize` 4,096, every timestamp 0 (the epoch);
its directory's `getdents64` gives `d_ino` as the entry's position plus 1,000 and `d_off` as the position plus 1, so `d_ino` and `st_ino` differ
(Linux keeps them equal: a known difference). The directory of a process or a thread (`<id>`, `self`, `thread-self`, `<id>/task/<tid>`)
is immutable: a write access to it answers `EPERM` whatever its mode and the caller's capabilities.

**The root** lists, in order: the PIDs of the reader's namespace, ascending; `self` and `thread-self`; `swaps`, `diskstats`,
`partitions`, `vmstat`, `zoneinfo`, `buddyinfo`, `interrupts`, `softirqs`; `pressure` (only when the guest has it); `modules`, `cgroups`,
`cpuinfo`, `meminfo`, `stat`, `uptime`, `loadavg`, `filesystems`, `devices`, `version`, `cmdline`; the links `mounts` (to `self/mounts`)
and `net` (to `self/net`); the directories `sys` and `fs`. `self` links to the reader's PID and `thread-self` to `<pid>/task/<tid>`.

| Root file | Content |
|---|---|
| `cpuinfo`, `cgroups`, `meminfo`, `stat`, `uptime` and the eight listed above | The guest's `/proc/<name>`, read whole (64 KiB reads, at most 1 MiB) from the sentry's own private procfs in its empty root |
| `pressure/cpu`, `io`, `memory`, `irq` | The guest's files; the directory lists those the guest has; a missing one `ENOENT` |
| `modules` | Empty |
| `cmdline` | `BOOT_IMAGE=/vmlinuz-6.18.0-sentry quiet` |
| `version` | `Linux version 6.18.0-sentry (sentry) #1 SMP` |
| `filesystems` | Five lines of two columns, a tab between them, the first `nodev` or empty: `nodev\tproc`, `nodev\ttmpfs`, `\text4`, `\terofs`, `\toverlay` |
| `devices` | `Character devices:`, then `  1 mem`, `  5 /dev/tty`, `  5 /dev/ptmx`, `136 pts`, an empty line, `Block devices:` |
| `loadavg` | The guest's three loads, `running/total` sentry threads (the reader counts as running), and the last thread ID that the reader's PID namespace gave, whether its thread lives or not |
| `fs` | An empty directory |

**What the sentry reads of the guest's `/proc`.** The sentry's confinement lets it read its own process directory and this list
alone ([confinement.md](confinement.md#the-confinement)): `cpuinfo`, `cgroups`, `meminfo`, `stat`, `uptime`, `loadavg`, `swaps`,
`diskstats`, `partitions`, `vmstat`, `zoneinfo`, `buddyinfo`, `interrupts`, `softirqs`, `pressure`, `sys/net`, `sys/fs`,
`sys/vm/overcommit_ratio`, `sys/vm/swappiness`, `sys/kernel/random`, `sys/kernel/threads-max`. A sentry that tenant code took over
reads no other file of the guest's `/proc`. A test build fails a read of a path off the list. The guest's files open with
`RESOLVE_NO_SYMLINKS | RESOLVE_NO_MAGICLINKS`, but a per-thread file, which opens with `RESOLVE_NO_MAGICLINKS` alone, is named
through `/proc/self/task/<tid>` of the sentry thread (`/proc/self`, the one process directory a confined sentry's rules name, is no
magic link, and it names the sentry's process whatever PID the host recorded before the confinement), never through `/proc/net`.

**`/proc/<pid>` and `/proc/<pid>/task/<tid>`**: `cmdline`, `comm`, `environ`, `exe`, `cwd`, `root`, `fd`, `fdinfo`, `maps`, `smaps`,
`smaps_rollup`, `stat`, `statm`, `status`, `limits`, `mounts`, `mountinfo`, `cgroup`, `oom_score_adj`, `uid_map`, `gid_map`,
`setgroups`, `ns`, `auxv`, `io`, `mem`, `oom_score`, `coredump_filter`, `personality`, `loginuid`, `sessionid`, `timerslack_ns`, `cpuset`,
`net`, and `task` (a process) or `children` (a thread); nothing else (no `map_files`, `pagemap`, `stack`, `wchan`, `sched`). Names are
plain decimal with no leading zero; any thread ID names a directory, but the root lists only processes. `environ`, `maps`, `smaps`,
`smaps_rollup`, `fd`, `fdinfo`, `cwd`, `root`, `exe`, `mem`, `auxv`, `ns`, `io` and `personality` need the ptrace read right with
filesystem IDs ([signals-and-time.md](signals-and-time.md#ptrace), "The read right"), checked at the lookup (`EACCES`); the
memory places of `stat` show only to a reader that holds it. An ended process shows empty `cmdline`, `environ`, `maps`, `smaps` and `smaps_rollup`, no `exe` (`ENOENT`), and empty `fd` and
`fdinfo`.

| Entry | Content |
|---|---|
| `cmdline`, `environ` | The address space's argument and environment ranges |
| `comm` | The name and a newline; writable by a thread of the same process only (`EINVAL`): the first 15 bytes up to a NUL. A thread's `task/<tid>/comm` opens for writing for each thread of its own process, whatever its owner |
| `exe` | A link to the path that the process's last exec opened. The exec stores the path as given and walks nothing. The first reader that resolves paths as the process does (the same view, and neither the reader nor the process's first thread below a root of its own) walks that path once, following each link, and the process keeps the walked path until its next exec; every later reader reads the kept path. A reader of another view or root, before that first walk, and a walk that fails, read the path as given |
| `cwd`, `root` | Magic links to the first thread's working directory and to the thread's root (`/` with none). Each keeps the place's whole view path: a reader with a root of its own reads it below that root, and whole where that root does not reach it, as Linux's `d_path`; a walk through it goes on from the place itself, outside the reader's root or in a detached tree too |
| `fd/N` | `pipe:[ino]`, `socket:[ino]`, a path, a terminal path, a namespace link, `anon_inode:[fscontext]`; a path-only object of an anonymous object shows that object's link; an `epoll`, signalfd, pidfd or message queue without a path shows `anon_inode:[N]`, where N is the descriptor's own number (Linux shows the kind, `anon_inode:[eventpoll]`: a known difference) |
| `fdinfo/N` | `pos`, `flags` (octal, the shown status with `O_CLOEXEC`), `mnt_id` (the view mount that holds the file's path, or 1), `ino`; a pidfd adds `Pid` and `NSpid` (-1 once reaped or once its thread ended, 0 when invisible); `pos` and `ino` are 0 for a sentry file |
| `stat` | The kernel's format: state `t`, `Z`, `T`, `R` or `S`; `tty_nr` (136, index) for a terminal of any devpts instance; `PF_EXITING` for an ended process; the start time in ticks of 100 a second; the memory places only for a reader that may inspect, else `1 1 0` and zeros |
| `statm` | `size resident shared 0 0 0 0`: the mapped pages, the resident pages, and the resident pages of files and shared memory |
| `status` | `Name`, `Umask`, `State`, `Tgid`, `Ngid` 0, `Pid`, `PPid`, `TracerPid`, `Uid` and `Gid` (four each), `FDSize`, `Groups`, the `NS*` chains, `Kthread` 0, the `Vm*` and `Rss*` lines (absent when ended), `Threads`, `SigQ`, the five signal masks, the five capability sets, `NoNewPrivs`, `Seccomp`, `Seccomp_filters`, then the guest's scheduling lines of the sentry thread |
| `limits` | The kernel's table, `unlimited` for infinity |
| `mounts`, `mountinfo` | The first thread's view. A reader with a root of its own sees the mounts at and below it, shown from it. **The guest's cgroup2 line**: where the sentry runs in a cgroup of the guest (it opened its cgroup2 directory at its start), each line of a `sysfs` tree mount that has no source (the first view's `/sys` and every bind or copy of it; a `sysfs` that a process mounts has its source and gets none) whose root in sysfs is `/` or `/fs` is followed by one line: ID the sysfs line's ID + 1, parent the sysfs line's ID, device `0:1048322` (minor `0xFFF02`), root `/`, point the sysfs point plus `/fs/cgroup` (or plus `/cgroup` for a root of `/fs`), the sysfs line's options with `noexec` added where they lack it, no optional field, type and source `cgroup2`, super `rw` or `ro` as the options begin. A sysfs mount of a deeper root gets no such line |
| `mountinfo` fields | `id parent major:minor root point options[ unbindable] - type source super`, no `shared:` or `master:` fields; a view mount's device is the guest's `st_dev` of its root, a sentry tree's `0:` and a minor (`0xFFF00` proc, `0xFFF01` sysfs, `0xFFF02` cgroup, `0xFFF03` devtmpfs, `0xFFF04` mqueue, `0xFFF10 + i` the devpts instances); root `/` for a view mount, the bound subdirectory's path below its filesystem's root for a bind (the bind of a bind adds its own path); the parent of a namespace's root is 1, an ID no mount has, as a namespace root over a hidden mount shows it; the source is the type, a tmpfs's as given; super `rw` or `ro` from the view's flags, a tmpfs's the guest's options of its scratch mount; a `ramfs` shows as `tmpfs`; detached mounts are hidden |
| `cgroup`, `cpuset`, `oom_score` | `0::/`, `/`, `0` |
| `oom_score_adj` | Read and write, -1,000 to 1,000; lowering below the floor needs `CAP_SYS_RESOURCE` |
| `coredump_filter`, `personality` | Eight hex digits; the filter writable (9 bits) |
| `loginuid`, `sessionid` | The unset ID, 2^32 - 1 in decimal, no newline |
| `timerslack_ns` | The first thread's slack and a newline |
| `uid_map`, `gid_map`, `setgroups` | The user namespace's text; writable ([memory-and-processes.md](memory-and-processes.md)) |
| `ns/` | `cgroup`, `ipc`, `mnt`, `net`, `pid`, `pid_for_children`, `user`, `uts` |
| `io` | `rchar`, `wchar`, `syscr`, `syscw`; the byte counts of storage always 0 ([The I/O counts](#the-io-counts)) |
| `mem` | `/proc/<pid>/mem`, mode 0600 |
| `children` | The IDs the thread created, ascending, each followed by a space |
| `net/` | The guest's 21 network files and `unix`, in the first network namespace only (else `ENOENT`). `unix` drops a path no tenant bound, shows a bound one as the tenant's path, and drops a namespace-tagged abstract name |

### The I/O counts

Each thread keeps four counters: `rchar`, `wchar`, `syscr`, `syscw`. Only the thread itself writes them, each change a load and a
store, so no other thread shares the cache line.

1. After each call of the read family (`read`, `pread64`, `readv`, `preadv`, `preadv2`) the thread adds the bytes to `rchar` and 1 to
`syscr`; the write family (`write`, `pwrite64`, `writev`, `pwritev`, `pwritev2`) adds to `wchar` and `syscw`. `sendfile` and
`copy_file_range` count as a read and a write of what they moved.

2. A call that answers `EBADF` or `EINVAL` counts nothing: its descriptor or its arguments refused it before any I/O. Any other error
counts one call of 0 bytes.

3. **The switcher's answers count too.** The switcher counts the reads and writes that it answers with no exit (a published file
answer, a sink's write) in the page of the sentry thread that runs the tenant thread
([switcher.md](switcher.md#answered-calls)). The tenant thread records that sentry thread, and a reader adds the page's four
counts (reads, read bytes, writes, write bytes) to the thread's own. The sentry clears the page before the sentry thread runs
another tenant thread.

4. At a thread's end the sentry takes its final counts, the page's among them, under the lock of the process's state, and adds them to
the process's sum of ended threads. A thread that another thread ends in its place takes the counts read at the claim.

5. A process's `io` is that sum plus each live thread's counts; a thread's `io` under `task/` is its own.

**`/proc/sys`**:

| Group | Files |
|---|---|
| The sentry's values, read-only | `kernel/osrelease` `6.18.0-sentry`, `ostype` `Linux`, `pid_max` 4,194,304, `ngroups_max` 65,536, `overflowuid` and `overflowgid` 65,534, `randomize_va_space` 2, `cap_last_cap` 40; the IPC constants `shmmax`, `shmall`, `shmmni`, `sem` (four numbers with tabs), `msgmax`, `msgmnb`, `msgmni` ([network-and-ipc.md](network-and-ipc.md#ipc)); `random/uuid` (a new version 4 UUID each render); `vm/overcommit_memory` 0 (a write `EACCES`), `vm/mmap_min_addr` 65,536; `fs/suid_dumpable` 0, `aio-max-nr` 65,536, `aio-nr`, `file-nr` (open descriptors of every table, 0, the guest's `file-max`); `fs/mqueue/msg_default` 10, `msg_max` 10, `msgsize_default` 8,192, `msgsize_max` 8,192, `queues_max` 256; `crypto/fips_enabled` 0; `net/ipv4/ping_group_range` (the thread's network namespace's range, in the reader's groups, two numbers with a tab; it has no write: a write opens with `EACCES`) |
| The sentry's values, writable | `kernel/hostname` and `domainname` (per UTS namespace; cut at the first newline or NUL and to 64 bytes); `kernel/keys/*` (`gc_delay` 300, `maxbytes` 20,000, `maxkeys` 200, `persistent_keyring_expiry` 259,200, `root_maxbytes` 25,000,000, `root_maxkeys` 1,000,000; a decimal `int` of at least 0 for the two times and 1 for the others); `fs/nr_open` (1,048,576; 64 to 2,147,483,584); `fs/mount-max` (100,000; at least 1); `vm/max_map_count` (65,530; 0 to `INT_MAX`); `user/max_user_namespaces` (the reader's user namespace's limit; a write 0 to `INT_MAX`) |
| From the guest | `kernel/threads-max`; `random/boot_id`, `entropy_avail`, `poolsize`; `vm/overcommit_ratio`, `swappiness`; `fs/file-max`, `protected_fifos`, `protected_hardlinks`, `protected_regular`, `protected_symlinks`, `pipe-max-size`, `pipe-user-pages-hard`, `pipe-user-pages-soft`; `fs/inotify/max_queued_events`, `max_user_instances`, `max_user_watches`; `net/*` (names of `[A-Za-z0-9_.-]`, the first 4,096 bytes; a guest directory there renders empty; `net` itself lists `core`, `ipv4`, `ipv6`, `unix`) |

`/proc/sys` lists `kernel`, `vm`, `crypto`, `fs`, `net` and `user`; `kernel` holds the directories `keys` and `random` beside its
files, and `fs` the directories `inotify` and `mqueue`. Every `/proc/sys` file has a change watch: the host and domain names have
their own sources, every other sysctl shares one that nothing notifies, so a poll of it is always ready.

### Writes of /proc

| Rule | Detail |
|---|---|
| Open for writing | `hostname`, `domainname`, `nr_open`, `mount-max`, `max_map_count` and the keys open only for effective uid 0, whatever the capabilities (`EACCES`). `max_user_namespaces` needs `CAP_SYS_RESOURCE` over the caller's user namespace. A writable file of a process's directory opens for the owner of that directory's files (the caller's filesystem uid) or with `CAP_DAC_OVERRIDE`. A file with no write mode opens only with `CAP_DAC_OVERRIDE`, and its writes then answer `EIO`. `CAP_DAC_OVERRIDE` never overrides a `/proc/sys` mode |
| A sysctl asks again at each write | The same test as at the open answers `EPERM` at the write. `max_user_namespaces` sets the limit of the **opener's** user namespace, which the open file keeps |
| Numbers of the sysctls | One decimal number, the first word of the write (UTF-8, else `EINVAL`), outside its range `EINVAL`; `max_user_namespaces` reads the whole write with the space around it stripped, so a second word answers `EINVAL`. Each answers the count written |
| `coredump_filter` | At most 34 bytes up to a NUL, read as the kernel's base-0 unsigned parser reads them: an optional `+`, then `0x` and hex digits, `0` and octal digits, or decimal digits, with at most one newline after. A number past 32 bits `ERANGE`, other text `EINVAL`. The number is checked first, then the process (`ESRCH`); nine bits stay |
| `oom_score_adj` | At most 12 bytes up to a NUL, with the space around them stripped, read as a signed base-0 number (`ERANGE` past an `int`); outside -1,000 to 1,000 `EINVAL`; below the process's floor without `CAP_SYS_RESOURCE` `EACCES`; a holder of the capability sets the floor too |
| ID maps and `setgroups` | One write at offset 0 of less than 4,096 bytes, else `EINVAL`. The opener's credentials, which the open keeps, decide each rule beside the writer's; the map is of the user namespace that the held process has at the write |
| `comm` | Bytes that are not UTF-8 read as replacements, and the name stays within 15 bytes |
| Any other file | `EIO` |

## /sys and /dev

| Path | Content |
|---|---|
| `/sys` | `devices`, `fs`, `kernel`; anything else `ENOENT` |
| `/sys/devices` | `system`, which lists `cpu` and `node` where the guest has them |
| `/sys/devices/system/cpu`, `node` | The guest's trees, through descriptors opened before the confinement (names of `[A-Za-z0-9_.:-]`; opened beneath the tree's descriptor with no link followed; a file read once, at most 64 KiB; a directory lists only files and directories, no links) |
| `/sys/kernel` | `mm`, which holds `transparent_hugepage` |
| `/sys/kernel/mm/transparent_hugepage` | `enabled` `always [madvise] never`; `hpage_pmd_size` 2,097,152; `shmem_enabled` `always within_size advise [never] deny force` |
| `/sys/fs` | `cgroup` |
| `/sys/fs/cgroup` | The subset of 22 cgroup files the sentry's own cgroup has, read from it; with no cgroup of the sentry, empty |
| `/sys/hypervisor` | A directory with `uuid`, whose lookup answers `ENOENT`; `/sys` does not list it |
| No `class/net` | — |

`/dev` lists `null`, `zero`, `full`, `random`, `urandom`, `tty`, `ptmx` (character devices), `pts`, `shm` (directories), and the links
`fd` (to `/proc/self/fd`), `stdin`, `stdout`, `stderr`. `pts` is the first devpts instance; `shm` is a real view mount. An open of
`/dev/stdin`, `stdout` or `stderr` answers **the same open file** as descriptor 0, 1 or 2 (shared offset; the open's flags ignored),
though the three list and stat as links to `/proc/self/fd/0`, `1`, `2`, whose open reopens a regular file or memfd as a new open file
(Linux reopens through both names: a known difference). An `O_PATH` open of a device names it and opens none: no terminal is made. A
device opened with `O_DIRECTORY` answers `ENOTDIR` before it opens. A `/dev` mounted `nodev` refuses each device (`EACCES`).

### Exact renderings

**`net/` names passed through** (read from the sentry thread's own `/proc/<pid>/task/<tid>/net/<name>`): `arp dev if_inet6 igmp igmp6 ipv6_route netlink netstat packet protocols raw raw6 route snmp snmp6 sockstat sockstat6 tcp tcp6 udp udp6`; `unix` is rewritten; any
other name `ENOENT`, and every name in a network namespace a process made. **cgroup2 files** at `/sys/fs/cgroup/<name>`, listed only
where the sentry's cgroup has them: `cgroup.controllers cgroup.type cpu.max cpu.pressure cpu.stat cpu.weight cpuset.cpus.effective cpuset.mems.effective io.pressure memory.current memory.events memory.high memory.low memory.max memory.min memory.peak memory.pressure memory.stat memory.swap.current memory.swap.max pids.current pids.max`.

**`/proc/<pid>/stat`**, 52 fields: pid; `(comm)`; state (`R`, `S`, `T`, `t` or `Z` only; a first thread that ended while others run is
`Z`); ppid; pgrp; session; `tty_nr` (`136` major and the index, else 0); `tpgid` (the foreground group in the reader's PID namespace, or -1); flags (4 for a zombie,
else 0); 4 fault counts 0; `utime`, `stime`, `cutime`,
`cstime` in ticks of 10 ms (a group sums its threads); priority (`20 + nice`, or `-1 - priority` for `SCHED_FIFO` and `SCHED_RR`); nice;
threads; `itrealvalue` 0; start time in ticks since the guest's boot (the guest's `CLOCK_BOOTTIME` at the first thread's creation); virtual bytes; resident pages (from the guest kernel); `rsslim` 2^64 - 1 (18446744073709551615);
`startcode`, `endcode`, `startstack`; 9 fields 0 (`kstkesp` to `cnswap`); `exit_signal` 17; 6 fields 0 (`processor` to `cguest`);
`start_data`, `end_data`, `start_brk`, `arg_start`, `arg_end`, `env_start`, `env_end`; `exit_code`. A reader that may not inspect the
process sees `startcode` and `endcode` 1 and the stack, places and exit code 0; an ended process 0 for all of them.

**`status`**, in order: `Name`, `Umask` (`%04o`), `State` (`R (running)`, `S (sleeping)`, `T (stopped)`, `t (tracing stop)`,
`Z (zombie)`), `Tgid`, `Ngid` 0, `Pid`, `PPid`, `TracerPid`, `Uid`
and `Gid` (four each, in the reader's user namespace), `FDSize` (the table's capacity), `Groups` (each ID followed by a space),
`NStgid`, `NSpid`, `NSpgid`, `NSsid`,
`Kthread` 0; unless ended, `VmPeak VmSize VmLck VmPin(0) VmHWM VmRSS RssAnon RssFile RssShmem VmData VmStk VmExe VmLib VmPTE VmSwap HugetlbPages(0)` as `%8 kB`, then
`CoreDumping 0`, `THP_enabled 1`, `untag_mask 0xffffffffffffffff`; `Threads`, `SigQ` (queued/limit), `SigPnd`, `ShdPnd`, `SigBlk`,
`SigIgn`, `SigCgt`, `CapInh`, `CapPrm`, `CapEff`, `CapBnd`, `CapAmb` (`%016x`), `NoNewPrivs`, `Seccomp`, `Seccomp_filters`; then the
guest kernel's own `Cpus_allowed`, `Cpus_allowed_list`, `Mems_allowed`, `Mems_allowed_list`, `voluntary_ctxt_switches` and
`nonvoluntary_ctxt_switches` of the sentry thread that runs the tenant thread, read from the guest's `status` of that thread (the
switches less the counts at the moment it took this tenant thread). A tenant thread that ended, or whose sentry thread's file cannot
be read, shows the lines of the sentry's process with 0 switches; all six are absent when that read fails too, and a guest line
that the guest lacks is absent. Each line is `<name>:\t<value>`. `VmRSS`,
`RssAnon`, `RssFile`, `RssShmem`, `VmSwap` and `VmPTE` come from the switcher's count of the address space by kind
([switcher.md](switcher.md#requests)); `VmHWM` and `VmPeak` are the highest values a read of `status` saw. `VmExe` is the program's
code range, page-aligned, within the mappings that may run and not write and are no stack; `VmLib` is the rest of those. No
speculation lines.

**`maps`** lines: the head `{start:08x}-{end:08x} {rwxs} {offset:08x} {major:02x}:{minor:02x} {inode} ` (ending in a space). A
mapping with a name: the head left-aligned and padded with spaces on its right to 72 characters (a longer head is not cut), one space,
then the name unescaped, so the name starts at the 74th character, as Linux pads it. A mapping with no name: the head alone, which
keeps its trailing space.
A private anonymous mapping with a name shows `[anon:<name>]`, a shared one `[anon_shmem:<name>]`, a shared one with none
`/dev/zero (deleted)`. A file's path is shown as a reader of the reader's root reads it. **Adjacent records that the kernel holds as
one mapping show as one line**: the join is made for the reader alone, and no record changes
([memory-and-processes.md](memory-and-processes.md#the-mapping-record)); the page of an AIO context stays a line of its own.
**`smaps`**: per shown mapping its `maps` line, then 22 lines `{name:<16}{value:>8} kB`: `Size`, `KernelPageSize` 4,
`MMUPageSize` 4, `Rss` = `Pss` = Size, `Pss_Dirty` (Size if writable), `Shared_Clean` 0, `Shared_Dirty` 0, `Private_Clean` (Size less
dirty), `Private_Dirty`, `Referenced` = Size, `Anonymous` (Size for private anonymous, heap and stack), then `KSM`, `LazyFree`,
`AnonHugePages`, `ShmemPmdMapped`, `FilePmdMapped`, `Shared_Hugetlb`, `Private_Hugetlb`, `Swap` and `SwapPss`, each 0, and `Locked`
(Size if locked); then `THPeligible:    0` and `VmFlags: ` with `rd wr ex sh mr mw me ms lo dc dd` as they apply, joined by spaces,
and a trailing space (`rd`, `wr`, `ex` by the protection; `sh` for a shared mapping that may write; `mr` and `me` always; `mw` for one
that may write; `ms` for a shared one; `lo` locked; `dc` for `MADV_DONTFORK`, `dd` for `MADV_DONTDUMP`).
**`smaps_rollup`**: a header `<first start>-<last end> ---p 00000000 00:00 0 ` padded to 72 characters as a `maps` line with a name,
one space and `[rollup]`, over every record, joined or not; then the sums without the three sizes, with `Pss_Anon` (private memory
that no file backs), `Pss_File` (file mappings) and `Pss_Shmem` (shared memory that no file backs) after `Pss_Dirty`; empty with no
mapping or when ended.

**`io`**: seven lines `rchar: N`, `wchar: N`, `syscr: N`, `syscw: N`, `read_bytes: 0`, `write_bytes: 0`, `cancelled_write_bytes: 0`.
**`fdinfo/N`**: `pos:\t<pos>`, `flags:\t0<octal>`, `mnt_id:\t<id>`, `ino:\t<inode>`, each on a line; a pidfd adds `Pid:\t<id>` and
`NSpid:\t<chain with tabs>`. **`limits`**: a header `Limit`, `Soft Limit`, `Hard Limit`, `Units` in columns of 25, 20, 20 and 10
characters, left-aligned with one space between, then 16 rows in the kernel's order (`Max cpu time` to `Max realtime timeout`), the
unit column absent for the two priority rows. **`mounts`** lines: `source point type options 0 0`; a path writes a space, a tab, a
newline and a backslash as `\040`, `\011`, `\012` and `\134`. **`uid_map` and `gid_map`** of the first user namespace:
`         0          0 4294967295` (three numbers right-aligned in 10 characters).

**Modes and owners**: every sentry directory `0555` but a process's `ns`, `0511` as in Linux (Linux uses `0500` for `fd` and
`fdinfo`); files `0444`, the writable ones `0644` (`oom_score_adj`, `comm`, `uid_map`, `gid_map`, `setgroups`, `coredump_filter`, the
writable sysctls), `mem` `0600`; links `0777`, a magic link (`exe`, `cwd`, `root`, an `ns` link, `fd/N`) with size 0 as in Linux, another with its
target's length as size. A `/proc/<pid>` directory and its
directories (`task`, `fd`, `fdinfo`, `ns`, `net`) are owned by the task's effective IDs, its files by them when the process is
dumpable, else by 0, mapped into the reader's namespace. A `/sys` file has size 4,096.

**`fd/N` targets**: a pipe `pipe:[ino]`; a socket `socket:[ino]`; a real file its stored view path (no ` (deleted)` for an unlinked
file: nothing tracks the unlink; an `O_TMPFILE` file shows its directory; a file in a detached tree shows its path from the tree's
root); a memfd `/memfd:<name> (deleted)`; System V shared memory
`/SYSV%08x (deleted)`; `anon_inode:[eventfd]`, `anon_inode:[timerfd]`, `anon_inode:inotify`, `anon_inode:[fscontext]`; a pty slave
`/dev/pts/N`, a master `/dev/ptmx` (in another devpts instance: that mount's path in the reader's view); a namespace `<type>:[id]`; the
devices `/dev/null`, `/dev/zero`, `/dev/full`, `/dev/random`, `/dev/urandom`; epoll, signalfd and pidfd `anon_inode:[N]`, N the descriptor's own number.

**`/dev`**: `null`, `zero`, `full` character devices `0666` (1:3, 1:5, 1:7); `random` 1:8 and `urandom` 1:9, `0666`; `tty` 5:0 `0666`
(`ENXIO` with no controlling terminal); `ptmx` and `pts/ptmx` 5:2 `0666`; `pts` a directory `0755` owned by root; `pts/N` `0620`, group 5,
its owner, device `((136 + (N >> 8)) << 8) | (N & 0xff)`, inode N + 3; `shm` the guest's tmpfs passed in as a view mount (`ENOENT`
without it, though listed); `fd` a link to `/proc/self/fd`, `stdin`, `stdout`, `stderr` to `/proc/self/fd/0`, `1`, `2`. The tree's
device is anonymous with minor `0xFFF03`; inode numbers are FNV-1a of the relative path, the root 1.

## Terminals

A terminal holds its index, its state (termios, window size, the input, the canonical line, the ready count, the end-of-file marks and
the count of bytes ever taken from the input, the output, the flip buffer, open counts and closed flags of each side, the column, packet
mode and status, the speeds, and signals that wait), four semaphore eventfds (master and slave readable, master and slave room), its
foreground group with a "group gone" mark, its session, its slave node's owner, group and mode (0620), a lock on its slave, its devpts
instance, the agent's pipes when the agent spawned it, and a hang-up handler.

**Default termios**: `ICRNL`; `OPOST | ONLCR`; `B38400 | CS8 | CREAD | HUPCL`; `ISIG | ICANON | ECHO | ECHOE | ECHOK | ECHOCTL | IEXTEN`;
As numbers: `c_iflag` 0x100, `c_oflag` 0x5, `c_cflag` 0x4bf, `c_lflag` 0x823b, `c_line` 0. The 19 control characters by index: 0 `VINTR`
0x03, 1 `VQUIT` 0x1c, 2 `VERASE` 0x7f, 3 `VKILL` 0x15, 4 `VEOF` 0x04, 5 `VTIME` 0, 6 `VMIN` 1, 7 `VSWTC` 0, 8 `VSTART` 0, 9 `VSTOP` 0,
10 `VSUSP` 0x1a, 11 `VEOL` 0, 12 `VREPRINT` 0, 13 `VDISCARD` 0, 14 `VWERASE` 0x17, 15 `VLNEXT` 0x16 (not processed), 16 `VEOL2` 0,
17 and 18 0. The termios is 36 bytes; `TCGETS2` adds the two speeds (44 bytes); speeds default to 38,400. A new terminal's window is
0 by 0; the launcher's console terminal takes the request's rows and columns and follows the console's `SIGWINCH`.

**Echo**: with `ECHOE` an erase echoes `\b \b`, without it the erase character; a word erase always `\b \b` a character; `VKILL` with
`ECHOK` echoes `\b \b` once for each byte of the line, whatever `ECHO` says (as Linux's `ECHOKE`); `ECHONL` echoes an end of line with
`ECHO` off, in canonical mode only; `ECHOCTL` shows `^X` for a byte below 0x20 but tab and newline (DEL is not shown as `^?`); `ECHOKE`
and `ECHOPRT` are not served. **An echo that the output has no room for is dropped**: one byte's echo needs room for 8 bytes below
65,536 (the longest form of one byte is a tab's spaces), and a `\b \b` goes whole or not at all. So a master that writes and never
reads fills a bounded part of the sentry's memory. **No flow control**: `IXON`, `IXOFF` and `IXANY` are stored and ignored, so `^S` and
`^Q` are data; `TCXONC` answers `ENOTTY`, `TCSBRK` and `TCSBRKP` 0, `TIOCSTI` `EPERM`,
as gVisor's terminal does. The defaults differ from a Linux pty slave's
(`ICRNL | IXON`, no `HUPCL`, `ECHOKE` set) by these choices.

| Mirror | Readable while |
|---|---|
| Slave read | Input is ready, an end-of-file mark waits, or the master closed |
| Master read | Output waits, the slave closed, or packet status waits |
| Slave room | The output can take another byte (8 for a tab with `OPOST`) below 65,536, or the master closed |
| Master room | The flip buffer holds less than 65,536 bytes |

**Input** (a master write): while the flip buffer is not empty or the input is full, bytes go to the flip buffer (a full flip buffer
stops the write); otherwise each byte is received:

1. `CR`: dropped with `IGNCR`, `LF` with `ICRNL`; `LF` becomes `CR` with `INLCR`.

2. With `ISIG`, `VINTR`, `VQUIT` and `VSUSP` (a 0 character matches nothing) echo, flush the input, the line and the end-of-file marks
unless `NOFLSH`, and raise `SIGINT`, `SIGQUIT` or `SIGTSTP` to the live foreground group (when it is above 0).

3. Canonical: `VERASE` erases one character (with `IUTF8` a whole character; a lone continuation byte stays), `VWERASE` with `IEXTEN` a
word (alphanumerics and `_`), `VKILL` the line; erase echoes `\b \b` with `ECHO` and `ECHOE`; a byte joins the line while it holds
fewer than 4,095 bytes or is an end of line (`\n`, `VEOL`, `VEOL2`); an end of line moves the line to the input. **`VEOF` ends the
line with an out-of-band mark**, never a byte of the input, so every byte value a tenant types reaches the reader.

4. Non-canonical: a byte joins while the input holds fewer than 4,095 bytes.

5. Echo with `ECHOCTL` shows a control byte (not tab or newline) as `^` and the byte plus 0x40; other echo goes through output
processing.

**The end-of-file mark.** The terminal keeps a queue of positions beside its input and a count of the bytes ever taken from the
input's front. `VEOF` moves the line to the input and appends the position "taken plus the input's length". A mark takes one slot of
the input's bound, as the kernel's end-of-file character takes a slot of its buffer, so marks of empty lines fill the input too. Used
is the input's bytes plus the marks: the input counts as full in canonical mode when used is above 0 and used plus the line reaches
4,095 bytes, and in non-canonical mode when used reaches 4,095. Leaving canonical mode, a signal's flush and an input flush clear the
marks. A non-blocking master takes
4,095 + 65,536 bytes before `EAGAIN`; a blocking one waits on its room mirror, retrying every 10 ms, until all of it went, and an
interrupt answers the bytes that went. Signals from bytes the flip buffer later drains wait for the next master write.

**Output** (a slave write): a closed master answers `EIO`; a byte stops the write when the output would pass 65,536; with `OPOST`:
`ONLCR` writes `\r\n`, `ONLRET` and `\r` reset the column, `ONOCR` drops `\r` at column 0, `OCRNL` makes it `\n`, a tab advances to the
next multiple of 8 (spaces with `XTABS`), `OLCUC` upper-cases. Nothing written: `EAGAIN`, or a wait on the room mirror.

**Reads**: a slave read applies job control first; a zero-length read answers 0. A slave with nothing ready answers 0 when the master
closed, else waits or answers `EAGAIN`. **A canonical read** takes bytes from the input's front until one of: a mark at the current
position, which it consumes (an empty line answers 0); the room is full; a `\n`, which it takes. The mark is tested before the room, so
a read that its room fills right before a mark consumes the mark too, and the next read waits for a new line. **Non-canonical reads serve
`VMIN` and `VTIME`** as the kernel does: `VMIN` 0 and `VTIME` 0 answer at once, `VTIME` bounds the wait. A master read takes a
pending status byte alone in packet mode; with no output and a closed slave it answers `EIO`; packet mode prefixes data with a 0 byte.

The non-canonical algorithm, with `need = min(max(VMIN, 1), count)` and a tick of `VTIME` tenths of a second:

1. With `VMIN` 0 the deadline starts at now plus the tick: it bounds the wait for a first byte. With `VMIN` above 0 there is no
deadline yet.

2. Take what is ready. A hung-up terminal answers the bytes so far. With `need` bytes, answer. Otherwise, with `VTIME` above 0, the
deadline restarts at now plus the tick: it bounds the gap between two bytes, after the first.

3. Nothing ready: a non-blocking descriptor answers the bytes so far, or `EAGAIN` with none; a passed deadline answers the bytes so
far; else wait on the read mirror until the deadline. A timeout answers the bytes so far; an interrupt answers them, or
`ERESTARTSYS` with none.

**A read into a sink.** A read gives its bytes to a sink while the terminal stays locked: a copy into the reader's memory, or a
`splice`'s write into a pipe. Only the bytes that the sink takes leave the terminal. The rest go back to the front of the input or the
output, with the mark that the read reached. In packet mode the status byte, or the 0 byte before data, counts as one byte that the
sink takes first.

**Changes**: leaving canonical mode releases the line and clears the marks; `TCSETSF` flushes the input first; `TCFLSH` 0, 1, 2 (else
`EINVAL`), the sides swapped from the master, and a slave flush in packet mode sets `FLUSHREAD` and `FLUSHWRITE`.

**Job control** applies on the caller's controlling terminal when the foreground group is set and is not the caller's. A slave read
raises `SIGTTIN` and answers `ERESTARTSYS`; when the signal is ignored or blocked, **or the caller's group is orphaned**, it answers
`EIO`. A change raises `SIGTTOU` and answers `ERESTARTSYS`; it proceeds when the signal is ignored or blocked, and answers `EIO` for an
orphaned group. A change is: a slave write with `TOSTOP`, `TCSETS*` through either side, `TIOCSPGRP`, and `TCFLSH`, `TCSBRK` and
`TCSBRKP` on a slave. A group is **orphaned** when no live member has a parent in another group of the same session; a parent that is
the sentry's init counts for nothing. Without the rule such a group stops for ever: no shell is left to resume it.

**The foreground group.** When the last member of the foreground group leaves the process table, the terminal marks the group gone.
`TIOCGPGRP` still answers the number, but a signal from input and the hang-up reach nobody, so a later group that takes the number
gets none: the kernel's terminal holds the group, not its number. Setting a foreground group clears the mark.

| ioctl | Rule |
|---|---|
| Any request on a slave whose master closed | `EIO`; `TIOCSPGRP` `ENOTTY` |
| `TCGETS`, `TCGETS2` | 36 and 44 bytes |
| `TCSETS`, `TCSETSW`, `TCSETSF` and the `2` forms | Job control first, through the master too; then set (the `2` forms set the speeds); no drain wait |
| `TIOCGWINSZ`, `TIOCSWINSZ` | A change sends `SIGWINCH` to the foreground group |
| `TIOCGPGRP`, `TIOCGSID` | On a slave only when it is the controlling terminal, else `ENOTTY`; a session of 0 `ENOTTY`; the ID in the caller's PID namespace, 0 where that namespace does not show it |
| `TIOCSPGRP` | Job control (an orphaned group's `EIO` reads as `ENOTTY`); then the argument (a negative group `EINVAL`); then not controlling or another session `ENOTTY`; then the group, by its ID in the caller's PID namespace: one that namespace does not show, or an unknown or empty group, `ESRCH`; a group with no member in the session `EPERM` |
| `TIOCSCTTY` | A leader that holds it: 0; not a leader, or already with a terminal: `EPERM`; another session's terminal needs argument 1 (read as an `int`) and `CAP_SYS_ADMIN`, and that session loses it; a descriptor not open for reading needs `CAP_SYS_ADMIN` (`EPERM`) |
| `TIOCNOTTY` | On a master or a terminal that is not controlling `ENOTTY`; a leader sends `SIGHUP` and `SIGCONT` to the foreground group and clears the session |
| `TIOCPKT`, `TIOCGPTN` | Master only |
| `TIOCSPTLCK`, `TIOCGPTLCK` | Master only: set and read the slave's lock. **An open of `ptmx` locks the new terminal**; while it is locked, an open of the slave by name and `TIOCGPTPEER` answer `EIO` |
| `TIOCGPTPEER` | On a slave `EIO`. On a master: the argument is an `int` of open flags; `O_PATH` or a bit above the low 23 `EINVAL`; a locked terminal `EIO`; no free number below the soft `RLIMIT_NOFILE` `EMFILE`, **before the slave opens**, since the close of a slave that found no number would read as a hang-up on the master. Opens a new slave with the argument's access mode, `O_APPEND` and `O_NONBLOCK`, close-on-exec with `O_CLOEXEC`; without `O_NOCTTY` it may become the controlling terminal |
| `TIOCOUTQ`, `FIONREAD` | `TIOCOUTQ` 0; `FIONREAD` the output length (master) or the ready count (slave) |
| `TCFLSH` | On a slave job control first; 0, 1 or 2, else `EINVAL` |
| `TCSBRK`, `TCSBRKP` (`tcsendbreak`, `tcdrain`) | On a slave job control first; then 0: a pty has no break |
| `TCXONC` (`tcflow`) | `ENOTTY` |
| `TIOCSTI` | `EPERM` |
| Any other | `ENOTTY` |

**The controlling terminal at an open.** An open of a terminal without `O_NOCTTY` makes it the controlling terminal of a session
leader that has none, when no session holds it **and the open's access mode reads**: an open that may only write gives none.

**Hang-up**: the master's last close queues `SIGHUP` and `SIGCONT` for the live foreground group; any thread delivers the queue at the
end of a call, after a thread let its descriptors go, or after the watcher's events, holding no lock.

**devpts**: each mount is an instance with its own numbering (the lowest free index; at most `max`, by default and at most 2^20 (a larger
value `EINVAL`), else `ENOSPC`; a terminal whose master closed and that has no open slave is dropped first, whether a slave ever opened
or not).
Options `ptmxmode` (default 0; the first instance 0666), `mode` (0600; first 0620), `uid` and `gid`
from the caller's user namespace (unset: the opener's filesystem IDs; the first instance group 5), `max` (at most 2^20), `newinstance`
(no effect); others `EINVAL`. A node exists while its master is open; its name is decimal with no leading zero; an open by name checks
the node's mode and owner (a node with no owner opens for anyone), then the lock (`EIO`). `/dev/ptmx` opens the instance mounted at the
`pts` beside it, else the first; the open checks `ptmx`'s mode and owner (`EACCES`). The agent's terminal pump stops reading the agent's
pipe while the terminal is full
([confinement.md](confinement.md#the-server)).

## Known differences

| Difference | Reason |
|---|---|
| An open of `/dev/stdin`, `/dev/stdout` or `/dev/stderr` answers the descriptor's own open file (Linux reopens) | Kept as the source has it |
| A tree directory's `d_ino` (index plus 1,000) differs from its entry's `st_ino` | Kept as the source has it |
| `sendfile` takes a regular file alone as its input: a socket, a terminal or a device input answers `EINVAL`, also into a file, where Linux takes an input that seeks | No input may lose a byte that a short or full pipe did not take; as gVisor's rule |
| A `splice` from a pipe into a terminal, a sentry tree file or a netlink socket is not atomic against another reader of the same pipe | A guest pipe has no lock that a process can take ([splice](#splice)) |
| A blocking pipe write that a signal interrupts after it moved bytes answers its count; with none, `ERESTARTSYS` | As Linux |
| An array with no bytes answers 0 to `preadv2` and `pwritev2` before the flags; `lseek` of a signalfd or an `epoll` answers 0; `select` reads a count past the table to the table's end | As Linux, where gVisor refuses; none loses a byte or changes a state |
| An inotify mirror never sees entries added to a watched sentry tree later | The mirror is made at the watch |
| `preadv2`, `pwritev2` and an AIO request's `aio_rw_flags` with a flag other than `RWF_HIPRI`, `RWF_DSYNC` and `RWF_SYNC` (`RWF_NOWAIT`, `RWF_APPEND`, `RWF_NOAPPEND`, `RWF_ATOMIC`, `RWF_DONTCACHE`) answer `EOPNOTSUPP`, after every other check; Linux serves them on a regular file | The switcher's I/O takes no flag; gVisor refuses the same flags |
| An `epoll` wait checks no range of its events buffer before it takes the events: a buffer the application may not write answers `EFAULT` after the events were taken from the guest's `epoll` (Linux answers `EFAULT` before it waits) | Kept as the source has it, as gVisor's does; a level-triggered event comes back at the next wait |
| An AIO poll request (`IOCB_CMD_POLL`) answers `EINVAL`, as a kernel before 4.18; there is no user ring of events | Every request completes inside `io_submit`; a poll would complete later, and the sentry has no worker to complete it |
| `fsync` of a sentry file answers 0 only where the kernel's file has an `fsync` (a `/sys` file; a directory of `/dev`, devpts or mqueue), else `EINVAL`; `syncfs` of one answers 0 | A sentry file has no real descriptor; the answers are the kernel's |
| Interface-changing `SIOCS*` requests answer `ENOTTY` (Linux `EPERM`); `SIOCDEVPRIVATE` `ENOTTY` | Only the reads that change nothing pass, as gVisor's host network does; a change of an interface stays refused |
| The immutable and append-only file flags answer `EPERM` to root | The sentry holds no `CAP_LINUX_IMMUTABLE` |
| No flow control on terminals; `ECHOKE` and `ECHOPRT` not served | As gVisor's terminal ([Terminals](#terminals)) |
| A hang-up at the session leader's end is not recorded on the terminal | Only the master's last close hangs a slave up |
| `fd/N` of an unlinked real file shows no ` (deleted)` | Nothing tracks an unlink |
| `self` and `thread-self` show their target's length as size, where Linux shows 0; an `fd/N` link has mode `0777`, where Linux gives `0500`, `0300` or `0700` by the open's access and size 64 | Kept as the source has it; no call reads a link's size for more than a hint |
| `fd/N` of an `epoll`, a signalfd or a pidfd shows `anon_inode:[N]` with the descriptor's number, where Linux names the kind (`anon_inode:[eventpoll]`, `anon_inode:[signalfd]`, `anon_inode:[pidfd]`) | Kept as the source has it |
| A `sendfile` that the sentry copies and whose input fails a read after a piece moved answers the error, and neither a given offset nor a real input's position moves past the bytes that went (Linux answers the count) | Kept as the source has it |
| `smaps` counts every mapped page resident and private; `status` and `statm` show the guest's real counts | The sentry cannot read an application space's page tables; the switcher answers counts for a whole space only |
| The files of a process that is not dumpable are owned by uid and gid 0 of the first user namespace, where Linux names the root of its memory's user namespace; its `fd`, `fdinfo` and `ns` directories keep the effective owner, where Linux (modes `0500` and `0511`) gives them that root too, keeping the owner only for directories of mode `0555` | Simpler than the kernel's dump owner: a process's directories keep its owner whatever their mode (issue 0191) |
| `/proc/<pid>/io` shows `read_bytes` and `write_bytes` 0 | The guest kernel charges storage to the sentry |
| All tenants of one sentry share the guest's inotify limits and the watcher's signal queue | The guest sees one user |

## Lock order

| Structure | Rule |
|---|---|
| `epoll` | The interest table before the room table |
| Record locks | A shard before the wait list; the shard lock is held across the guest's `fcntl` |
| Hang-ups | Never sent from a close: queued |
| `/proc/<pid>/status` | Reads the memory map with the process state released, and copies the table before taking the state |
| AIO | A waiter registers under the context's lock; completion takes the waiters out, then wakes them |
| `O_ASYNC` | A "taking" lock while events are taken, and only then; a call that finds no event takes no lock. The watcher's start lock is never held through a dispatch |
| The end of a descriptor | A table hands an entry out, and the entry drops with no lock held: its flush waits for a server |
| A terminal read into a sink | The sink (a pipe's write) runs under the terminal's lock and takes no lock of the sentry |

## Constants

| Constant | Value |
|---|---|
| I/O request | 1 MiB, 64 ranges |
| Copy piece; socket piece; `splice` piece; `sendfile` piece | 1 MiB; 8 MiB; 64 KiB; 1 MiB |
| Most bytes of one read or write | `INT_MAX & !4095` |
| Vectors | 1,024; total `INT_MAX & !4095` |
| `getdents` count | 65,536 |
| `poll` entries; `select` numbers | The soft `RLIMIT_NOFILE`, at most 2^20; 2^20 |
| Files looked up together | More than 4 descriptors; runs of 256 |
| Argument copies | 64 bytes of a `poll` array; 128 bytes of a read set; 56 bytes of a message header (a copy of 64); 16 bytes of a timeout |
| `epoll` kept buffer | 1,024 events |
| AIO | 65,536 events in all contexts; a context of at most 4,194,304 |
| Record locks | 32 shards; 16,384 ranges a shard; 4,096 ranges an owner; deadlock walk 10 steps; outside retry 10 ms |
| `flock` retry; terminal writer retry; FIFO writer retry | 10 ms; 10 ms; 20 ms |
| Sink entry | The eighth write of one open file of `/dev/null` |
| Terminal input; flip buffer; output | 4,095; 65,536; 65,536 bytes |
| `SIOCGIFCONF` buffer | 64 KiB |
| Guest `/proc` file; sysfs file; guest `/proc/sys/net` file | 1 MiB; 64 KiB; 4,096 bytes |
| Links of a tree that an inotify watch follows | 40 |

## Tests

| Test | Checks |
|---|---|
| Terminals | Canonical input waits for a line and echoes; erase, kill and word erase with their echo; UTF-8 erase; control characters raise their signals and flush; `VEOF` answers 0 on an empty line and ends a line without a newline; a 0xff byte typed in canonical mode reaches the reader; a read that fills its room before a mark consumes the mark; `VMIN` and `VTIME` waits; raw mode; output processing; an echo with no room is dropped; the last slave close ends master reads; a master close hangs up once; packet mode; input past 4,095 enters as reads make room; a full terminal takes 4,095 + 65,536 bytes; a slave writes 65,536 bytes then `EAGAIN`; break and stop; job-control refusals; an orphaned group answers `EIO`; a new terminal is locked until unlocked; `TIOCGPTPEER` flags and a full table; a hung-up slave's requests; `TIOCNOTTY`; a deferred hang-up; a foreground group that left gets no signal |
| devpts | Defaults; options; a bad option; the lowest free number; the `max` bound; a pair whose master closes before a slave opens frees its number |
| Locks | Ranges join and split; conflicts only where a write overlaps; a release wakes only its file's waiters; `EDEADLK` across shards; OFD locks outside the deadlock check; `ENOLCK` for a shard and for one owner's quarter; the guest keeps another owner's gaps; an unlock of nothing reaches no guest; an outside holder; a close ends POSIX locks; OFD locks until the last close; `flock` of a sentry file; access mode 3 takes no lock; an unshare keeps the locks; a blocking request asks the guest again while a holder outside keeps the bytes; with `--no-guest-record-locks` no lock and no look reaches the guest, and the table alone excludes the tenants, as it does on a filesystem that holds no record lock |
| poll and epoll | A duplicate descriptor is its own interest; signalfd mirror staleness; `poll` resumes and `epoll` answers `EINTR`; time left, and an answer that its range cannot take with and without it; the `select` bounds; lookups of 4, 5, 256, 257 and 1,024 descriptors equal the lookups one by one; the copies of a `select` and of a message header; `epoll_ctl` errors in order; `EPOLLEXCLUSIVE` rules; `/dev/random` in an `epoll`; 1,100 ready events; a wait takes a dead interest out of the real `epoll`; a failed room change leaves the `epoll` as it was; change polls of the host name, a sysctl and `mountinfo`; a wait with no eventfd answers `ENOMEM` |
| Data | The checks before a byte moves, each in its order; the eventfd at the enter; `/dev/null` reads no byte and enters the sink at its eighth write; `preadv2` and `pwritev2`; `RLIMIT_FSIZE` for a memfd, an append and an empty write; `SIGPIPE` for a pipe and for a socket only where nothing went; a send that moved bytes leaves the socket's error to the next call; the rest of an enter's send goes to the same file; a fatal signal ends a long copy and a core signal does not; vectored stream, pipe and datagram rules; AIO |
| Transfers | `sendfile` of each kind of input; the guest's call, a signal before the first piece, pieces of 1 MiB, the copy of a netlink socket, of a sender-identity socket and of a file under a size limit; an input's `EAGAIN` while the output has room; `splice` refusals before a byte; a short and a failed output leave the pipe's bytes; a terminal keeps what a full pipe did not take; a non-blocking splice into a full pipe answers `EAGAIN`; a tree file moves only where the kernel's file does; `copy_file_range` at the limit answers the guest's refusal first |
| The end of a descriptor | A copy's close flushes; the last close asks nothing and answers the guest's close; a closer that is not the last owner flushes; two threads in the window; the last close in a detached tree answers its own flush; a filesystem that cannot be read counts as one that flushes |
| inotify and `O_ASYNC` | Mirror keys and order; directory entries but links; deepest-first removal; read, write and listing reach the mirror; one-shot records are dropped; the mask checks; the siginfo of a custom signal; the `SIGIO` fallback; the permission rule; a call of no armed kind makes no look; a close and a `dup2` take the kinds of the file they end; a held "taking" lock delays only a call that finds the round odd |
| `/proc` and `/sys` | Render on read; a file holds its process (`ESRCH` after reuse); `mem`; `SEEK_END` rules; `status` and `stat`; `statm`; `loadavg`; guest files and the list of guest reads; cgroup files and lines; sysfs CPUs; `net` and the Unix table; `fdinfo`; `io` with the switcher's counts; an `O_PATH` open of an anonymous object; `ns`; sysctl writes, their numbers and the second check at the write; mirrors |
