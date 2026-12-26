# Census probes: files and descriptors

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The nine census workloads that pin an answer the switcher or the sentry gives for a file or a descriptor on a path of its own (`answer-probe`, `async-probe`, `fd-reuse-probe`, `inflight-probe`, `longlink-probe`, `create-order-probe`, `mknod-order-probe`, `splitcount-probe`, `sockwrite-probe`): every line each one prints, the call behind the line and its answer |
| Owner area | sentry |
| Depends on | [sentry/census-probes.md](census-probes.md), [sentry/gates.md](gates.md#the-census), [census/workloads.tsv](census/workloads.tsv), [census/known-differences.tsv](census/known-differences.tsv) |

The sentry serves most calls of a tenant's program on one path: the call exits to the sentry, and the sentry answers it. For some
calls the design takes a second path, for speed or to bound a resource. The switcher answers a read of a regular file and a write of
`/dev/null` inside the guest kernel, with no exit to the sentry ([switcher.md](switcher.md)). The sentry leaves a blocking write to a
full socket to one send of the guest kernel, reads a link's target into a short buffer first, keeps records of its own for mappings,
for files in flight and for the files with `O_ASYNC`, and makes the checks of a create before the guest kernel sees the call.

Each second path can differ from the first in a way that no other workload shows: a counter that only the first path keeps, a check
in another order, a record that still names the file a number held before. The nine workloads of this page hold each such path to the
guest kernel's answer. [census/known-differences.tsv](census/known-differences.tsv) holds no entry for them: every line of each
workload must be the same in its native run and in its sentry run.

[census-probes.md](census-probes.md) states how the census runs a workload and how the gate compares two runs
([gates.md](gates.md#the-census)). All nine workloads compare their output, so no line holds an address, a process id, a time, or a
count that differs between two runs of one kernel.

## Notation

- **E** is the name of an errno (`EBADF`), as the C library's `strerrorname_np` or Python's `errno.errorcode` gives it.

- **RP** is `ok` for a call that succeeds, else **E**.

- **RC** is the decimal result of a call that succeeds (`0` for a result of zero), else **E**.

- **N** is a decimal count.

- **The Answer column** gives what the guest kernel (Linux 6.18, x86-64) answers, and so what both runs must print. `recorded` means
that the native run of the same guest is the expected answer.

- `<d>` is the workload's temporary directory. The workload removes it at its exit unless its section says otherwise.

- **An answered call** is a call that the switcher answers inside the guest kernel, with no exit to the sentry.

- **A number slot** (a slot, on this page) is the record of one descriptor number of a tenant process in the pages of numbers, which
the sentry writes and the switcher reads. A slot names the regular file of the number, or names the number a sink, or names nothing.

- **A sink** is a descriptor number whose number slot says that a write moves no byte: a number of the sentry's `/dev/null`.

- **A compiled probe** is a C program that the workload writes into `<d>` and compiles in the guest with the image's `gcc` at `-O1`
(and `-pthread` where the program starts a thread). Where the compiler fails, the workload prints `gcc: ` and the first 300 bytes
of the compiler's messages and ends with status 1, unless its section says otherwise. An equivalent program in any language is
free as long as the lines are the same.

- A call written as `write(nul, buf, 64)` names the C library's wrapper of the call of that name. Flag lists use `+` between flags.

## answer-probe

| Field | Value |
|---|---|
| Runs as | uid 1000 |
| Modes | native and sentry |
| Compared by | every output line |
| Needs | `gcc`; `/tmp`; `/proc/self/io`; `/dev/null`. No network |
| Written as | A compiled probe with one thread, and a second thread in each round of its last check. It ends with status 0 |

**Purpose.** The probe pins the answered calls. An answered read or write must count in `/proc/self/io` as a served one does. An
answered write of a sink must check its arguments as the guest kernel's write of `/dev/null` does. A number that stops being a sink
must stop at once: after its close, after a `dup2` of another file onto it, and while another thread writes it.

**Setup.**

1. The workload makes `<d>` with `mktemp -d /tmp/answer-probe.XXXXXX` and gives it to the program as its one argument. A program
with another count of arguments ends with status 2.

2. The program creates `<d>/file` (`O_CREAT + O_TRUNC + O_RDWR`, mode 0644) and writes 65,536 bytes of `x` to it from `buf`, a static
buffer of 65,536 bytes that every later call uses. A short write prints `write of the file: E` and ends with status 1.

3. A reader of `/proc/self/io` takes the values of the lines `rchar:`, `wchar:`, `syscr:` and `syscw:`. A file that does not open
reads as four zeros.

### The counts of an answered call

The program reads the four counters, makes 1,000 calls, and reads the counters again. **C(want)** prints the difference of one
counter: `at least <want>` where the difference is `want` or more, else its decimal. The probe's own reads of `/proc/self/io` add a
few calls, so the exact difference is not printed.

| Line | Calls between the two reads | Answer |
|---|---|---|
| `1,000 preads of 64 bytes of a file: syscr C(1000), rchar C(64000)` | 1,000 times `pread(file, buf, 64, 0)` | `syscr at least 1000, rchar at least 64000` |
| `1,000 reads of 64 bytes of a file: syscr C(1000), rchar C(64000)` | `lseek(file, 0, SEEK_SET)` before the first read of the counters, then 1,000 times `read(file, buf, 64)` | `syscr at least 1000, rchar at least 64000` |
| `1,000 writes of 64 bytes of /dev/null: syscw C(1000), wchar C(64000)` | `nul = open("/dev/null", O_WRONLY)` before the first read of the counters, then 1,000 times `write(nul, buf, 64)` | `syscw at least 1000, wchar at least 64000` |
| `1,000 pwrites of 64 bytes of a file: syscw C(1000), wchar C(64000)` | 1,000 times `pwrite(file, buf, 64, 0)` | `syscw at least 1000, wchar at least 64000` |

A sentry whose switcher answers a call and counts nothing prints the few calls that reached the sentry, a decimal far below 1,000.

### The writes of a sink

By now `nul` has taken 1,000 writes, so in the sentry its number is a sink. Each line makes all its calls first and prints once.

Line 5 is `/dev/null: a write of no bytes RC, of 2 GiB RC, from the kernel's half RC, past the user half RC`.

| Part of line 5 | Call and arguments | Answer |
|---|---|---|
| `a write of no bytes RC` | `write(nul, buf, 0)` | `0` |
| `of 2 GiB RC` | `write(nul, buf, 2147483648)`: a count of 2 GiB over the buffer of 65,536 bytes, which the device never reads | `of 2 GiB 2147479552`: the largest count of one call, 2 GiB less one page of 4,096 bytes |
| `from the kernel's half RC` | `write(nul, p, 16)` with `p` = 0xffff800000000000, the first address of the kernel's half | `EFAULT` |
| `past the user half RC` | `write(nul, p, 1048576)` with `p` = 0x7ffffffff000, the last page of the user half, so the range ends past it | `1048576`: the guest kernel's check of the range accepts it, and the device reads no byte |

Line 6 is `/dev/null: a write of a descriptor of reading RC, writev of 150 bytes RC, pwrite at -1 RC, at 4096 RC`.

| Part of line 6 | Call and arguments | Answer |
|---|---|---|
| `a write of a descriptor of reading RC` | `ro = open("/dev/null", O_RDONLY)`, then `write(ro, buf, 16)` | `EBADF` |
| `writev of 150 bytes RC` | `writev(nul, iov, 3)` with three entries over `buf` of 100, 0 and 50 bytes | `150` |
| `pwrite at -1 RC` | `pwrite(nul, buf, 16, -1)` | `EINVAL` |
| `at 4096 RC` | `pwrite(nul, buf, 16, 4096)` | `16` |

Line 7 is `/dev/null: a write after the close of its number RC; after a dup2 of a pipe onto it RC, the pipe reads N bytes "TEXT"`.
`TEXT` is the bytes read from the pipe, up to the first zero byte.

| Part of line 7 | Call and arguments | Answer |
|---|---|---|
| `a write after the close of its number RC` | `n = dup(nul)`; 16 times `write(n, buf, 8)`, so that in the sentry the new number is a sink too; `close(n)`; then `write(n, buf, 8)` | `EBADF` |
| `after a dup2 of a pipe onto it RC` | `pipe(pipes)`; `n = dup(nul)`; 16 times `write(n, buf, 8)`; `dup2(pipes[1], n)`; then `write(n, "abcdefgh", 8)` | `8` |
| `the pipe reads N bytes "TEXT"` | `read(pipes[0], got, 16)` into 16 zero bytes | `8 bytes "abcdefgh"` |

A `pipe` that fails prints `pipe: E` and ends the program with status 1. After line 7 the program closes `n` and both ends of the
pipe.

### A dup2 onto a sink's number under a writer

Line 8 is `a dup2 of a pipe onto a sink's number while another thread writes it, 50 rounds: N writes that began after it did not reach the pipe`. The answer is `0` for N. The program runs 50 rounds and adds up the missing writes of all rounds. One round:

1. `race_fd = dup(nul)`; 16 times `write(race_fd, buf, 8)`; `pipe(pipes)` (a failure prints `pipe: E` and ends with status 1). Set
the shared sequence number to 0.

2. Start the writer thread. It loops until told to stop: it loads the sequence number `s` and calls `write(race_fd, &s, 8)` with `s`
as one 64-bit word. It ends where the result is not 8, else it stores `s + 1`. Both threads use atomic loads and stores.

3. The main thread calls `sched_yield` until the sequence number is 200 or more. It then calls `dup2(pipes[1], race_fd)` and, after
the call returns, loads the sequence number as `v`.

4. The main thread calls `sched_yield` until the sequence number is `v + 100` or more, tells the writer to stop, joins it, and loads
the sequence number as `end`.

5. It sets `O_NONBLOCK` on `pipes[0]` and reads 8-byte words until a read gives no whole word. It marks each word from 0 to 65,535
as seen.

6. Each `s` with `v < s < end` (and below 65,536) that is not marked adds one to the count. The round closes its three descriptors.

The writer stored `v` before the main thread read it, so the write of word `v` may have begun before the `dup2` returned. The write
of each later word began after it, and must reach the pipe. A sentry whose `dup2` returns while the number's slot still names a sink
loses such a write: the switcher answers the write's count, and no byte reaches the pipe.

## async-probe

| Field | Value |
|---|---|
| Runs as | uid 1000 |
| Modes | native and sentry |
| Compared by | every output line |
| Needs | `gcc`; `/tmp`; `/proc/self/stat`; TCP over the loopback interface of the sandbox. No other network |
| Written as | A compiled probe with one thread and line-buffered output. It ends with status 0 |

**Purpose.** A file with `O_ASYNC` sends its owner a signal when I/O becomes possible. For a pipe, a Unix socket and an inotify
instance the guest kernel queues the signal inside the call that moved the I/O, so the signal is pending when that call returns. The
sentry looks for such events after an I/O call, and only where a file of that call's kind has the flag
([io-and-pseudo-files.md](io-and-pseudo-files.md)). The probe pins both sides of that rule: the signal is pending at once where the
kernel queues it in the call, and no signal comes from a call through a kind of file that no flagged file has.

**Setup and helpers.**

- The program blocks `SIGIO` with `sigprocmask` for its whole run. A queued signal therefore stays pending, and nothing delivers it.

- **arm(fd)** is `fcntl(fd, F_SETOWN, getpid())`, then `fcntl(fd, F_SETFL, flags + O_ASYNC)` with the flags that `F_GETFL` gives. A
failure of either prints `arm: E`; no arm fails on Linux.

- **P** is `pending` where `sigpending` holds `SIGIO`, else `not pending`.

- **A** is `arrives` where `sigtimedwait` of `SIGIO` with a timeout of 1 second returns `SIGIO`, else `does not arrive`.

- **drain** takes every pending `SIGIO` with `sigtimedwait` and a timeout of zero, so the next check starts with none.

- Every transfer is the one byte `x`.

- **A TCP pair** is a listener on 127.0.0.1 with port 0 and a backlog of 1, a second socket that connects to the listener's address,
and the accepted socket. The program closes the listener.

The steps run in the order of the table. The descriptors stay open until the step that closes them.

| Line | Step | Answer |
|---|---|---|
| `pipe, a write: SIGIO P when it returns` | `pipe(p)`; arm `p[0]`, the read end; `write(p[1], &c, 1)`; print; drain | `pending` |
| `pipe, a read of the end with the flag: SIGIO P` | `read(p[0], &c, 1)`; print | `not pending` |
| `unix, a send to the peer with the flag: SIGIO P when it returns` | `socketpair(AF_UNIX, SOCK_STREAM, 0, u)`; arm `u[0]`; `send(u[1], &c, 1, 0)`; print; drain; `recv(u[0], &c, 1, 0)` | `pending` |
| `tcp, 64 writes and reads while a pipe and a Unix socket have the flag: SIGIO P` | Make the TCP pair `t` (`t[0]` connects, `t[1]` is accepted); 64 times `write(t[0], &c, 1)` then `read(t[1], &c, 1)`; print | `not pending` |
| `tcp, a write to the peer with the flag: SIGIO A` | arm `t[1]`; `write(t[0], &c, 1)`; print; drain; `read(t[1], &c, 1)` | `arrives` |
| `a close of a regular file while a pipe and a Unix socket have the flag: SIGIO P` | `r = open("/proc/self/stat", O_RDONLY)`; `close(r)`; print | `not pending` |
| `unix, a dup2 onto the peer with the flag: SIGIO P when it returns` | `socketpair(AF_UNIX, SOCK_STREAM, 0, v)`; arm `v[0]`; `r = open("/proc/self/stat", O_RDONLY)`; `dup2(r, v[1])`, which ends the peer of `v[0]`; print; drain; close `r`, `v[1]`, `v[0]` | `pending` |
| `pipe, the close of the other end: SIGIO P when it returns` | `close(p[1])`; print; drain | `pending` |
| `unix, the close of the peer: SIGIO P when it returns` | `close(u[1])`; print; drain | `pending` |
| `inotify, a write to the watched file: SIGIO P when it returns` | `mkdtemp("/tmp/async-probe-dir.XXXXXX")`; `f = open("<dir>/f", O_CREAT + O_WRONLY, 0600)`; `in = inotify_init1(IN_NONBLOCK)`; `inotify_add_watch(in, "<dir>/f", IN_MODIFY)`; arm `in`; `write(f, &c, 1)`; print; drain; close `f` and `in`; unlink the file; remove the directory | `pending` |
| `tcp, writes after the ends with the flag closed: SIGIO P` | `close(p[0])`; `close(u[0])`; `close(t[1])`; 8 times `send(t[0], &c, 1, MSG_NOSIGNAL)`; print; `close(t[0])` | `not pending` |

Three more lines exist for a failed setup, and none prints on Linux: `arm: E`, `mkdtemp: E` (the program then ends with status 1)
and `inotify_add_watch: E`.

Notes for a rebuilt probe:

- On TCP the kernel queues the signal when the segment arrives, which may be after the `write` returns. The probe therefore waits
for it (**A**) and never asks whether it is pending at once.

- At the sixth line the TCP socket `t[1]` has the flag too. The line's text names the pipe and the Unix socket only.

- A `close` and a `dup2` are of the kind of the file that they end. A sentry that takes the kind of the `dup2` from the file it
installs, a regular file here, makes no look for events and fails the seventh line: the file that the `dup2` ends is a Unix socket
whose peer has the flag.

- The sixth line guards the other side: a close of a regular file queues no signal, whatever the sentry does after it.

## fd-reuse-probe

| Field | Value |
|---|---|
| Runs as | uid 1000 |
| Modes | native and sentry |
| Compared by | every output line |
| Needs | `gcc`; the user's home directory on the root's file system; `/tmp`. No network |
| Written as | A compiled probe (`-w -O1 -pthread`) of 12 threads that runs for 6 seconds. A compile that fails ends the workload with status 2 and prints only the compiler's messages |

**Purpose.** A sentry that keeps a slot for each descriptor number beside its descriptor table must clear the slot before the number
names another file or none. The probe passes numbers between regular files and pipes in 12 threads of one table with no pause. A
thread owns a number from its open to its close, so each answer of a call on that number must be of the thread's own file. A slot
that outlives its number shows as the content, the size or the kind of another thread's file, or as an answer where only `EBADF` is
right. The workload `fd-probe` replaces a number with `dup2` under readers; this probe closes and reuses numbers. Each finds a fault
that the other does not.

**Setup.**

1. The workload makes two directories: `<d>` with `mktemp -d` for the program, and `<e>` with `mktemp -d -p "$HOME"` for the files.
It removes both at its exit. It runs the program with the arguments `<e>` and `6`.

2. The program creates `<e>/shared` (`O_RDWR + O_CREAT + O_TRUNC`, mode 0600), sets its size to 777,777 bytes with `ftruncate` and
writes the 64-bit integer 777777 at offset 0. A failure prints `shared: <text>` through `perror` and ends with status 1.

3. It starts 12 threads with the arguments 1 to 12, sleeps 6 seconds, sets a stop flag, and joins them.

4. A shared atomic counter gives ids from 4096 upward. A thread takes a new id at each turn of its loop, whatever the step.

5. Thread `k` seeds its own `rand_r` state with `k` and owns the number `200 + 2k` (202 to 224). No other thread uses that number.

**The loop.** Until the stop flag is set, a thread draws `rand_r(&state) % 4` and runs one step:

| Draw | Step | Calls checked, in order |
|---|---|---|
| 0, file | Create `<e>/g<id>` (`O_RDWR + O_CREAT + O_TRUNC + O_CLOEXEC`, mode 0600); `ftruncate` to `id` bytes; write the 64-bit `id` at offset 0; unlink the name; run **the file checks** with `id`; close | the file checks |
| 1, pipe | `pipe2(pp, O_NONBLOCK + O_CLOEXEC)`; write the 64-bit `id` to `pp[1]`; then the checks; close both ends | `read(pp[0], &got, 8)` gives 8 bytes equal to `id`; `fstat(pp[0])` gives a FIFO; `lseek(pp[0], 0, SEEK_CUR)` gives -1 with `ESPIPE` |
| 2, dup | `fd = open("<e>/shared", O_RDONLY + O_CLOEXEC)`; `d = dup(fd)`; `close(fd)`; run the file checks on `d` with 777777; `close(d)` | the file checks |
| 3, gone | Create `<e>/h<id>` as in step 0, with size and first word `id`; unlink the name; `dup2(fd, mine)` onto the thread's own number; `close(fd)`; 10 times `pread(mine, &got, 8, 0)`; `close(mine)`; `t = open("<e>/shared", O_RDONLY + O_CLOEXEC)`, which takes a descriptor that closed a moment ago; then the three calls on the closed number; `close(t)` | each of the 10 `pread` gives 8 bytes equal to `id`; `pread(mine, &got, 8, 0)`, `fstat(mine)` and `lseek(mine, 0, SEEK_CUR)` each give -1 with `EBADF` |

**The file checks** of a descriptor and a value `x`, in order: `read(fd, &got, 8)` gives 8 bytes equal to `x`; `pread(fd, &got, 8, 0)` the same; `fstat(fd)` gives a regular file of size `x`; `lseek(fd, 0, SEEK_END)` gives `x`.

A call of a step's setup that fails (`open`, `ftruncate`, the first write, `pipe2`, `dup`, `dup2`) prints its name through `perror`
and ends the program with status 1. A checked call that fails where it must succeed counts its errno as an error.

**The lines.** The program prints four verdicts after the join. The counts of calls differ between two runs and are not printed.

| Line | `no` where any of these was seen | Answer |
|---|---|---|
| `each answer of a number that a thread owns is of its own file: yes` or `no` | A wrong value from `read`, from `pread` (also one of the 10 of step 3), a wrong size or kind from `fstat`, or a wrong offset from `lseek`, in the file checks | `yes` |
| `a pipe at a number that held a file reads as a pipe: yes` or `no` | In step 1: a wrong value from `read`, a kind other than FIFO from `fstat`, or an `lseek` that does not answer `ESPIPE` | `yes` |
| `a number that its thread closed answers EBADF: yes` or `no` | In step 3: one of the three calls on the closed number that does not give -1 with `EBADF` | `yes` |
| `no call failed that may not fail: yes` or `no` | A checked call that failed where it must succeed | `yes` |

Where any verdict is `no`, the program also writes one line to its standard error, which the census records with the output: `calls N wrong: read N pread N fstat N lseek N pipe N fifo N espipe N closed-pread N closed-other N; errors:` followed by ` errno<number>=N`
for each errno seen. The program then ends with status 1. That line holds counts, so it differs from the native output by itself.

## inflight-probe

| Field | Value |
|---|---|
| Runs as | root. The census of a tenant with no root does not run it |
| Modes | native and sentry |
| Compared by | every output line |
| Needs | `python3` with `os.unshare`; the right to make a network namespace. No network |
| Written as | A shell script that prints a header, runs a Python program, and prints the program's status |

**Purpose.** A file in flight is a file that a Unix socket's message carries (`SCM_RIGHTS`) and that no process has received. A
socket sent into its own queue holds itself: once every process closes it, no process can receive the message, and the kernel's
collection of such cycles frees the socket and every file beside it in the message. The probe puts the file of a network namespace
into such a cycle, 80 times. A sentry holds at most 64 network namespaces at once ([network-and-ipc.md](network-and-ipc.md)). A
sentry that never collects the cycle keeps each namespace until the sandbox ends, and refuses a new namespace before round 80.

**One round.** The program forks. The child:

1. calls `unshare(CLONE_NEWNET)`;

2. opens `/proc/self/ns/net` with `O_RDONLY`;

3. makes a Unix stream socket pair `a`, `b`;

4. sends on `b` one byte `x` with one `SCM_RIGHTS` message that holds two descriptors, `a` and the namespace's file, so the message
waits in the queue of `a` and holds `a`;

5. ends with status 0 through `_exit`, which closes `a` and `b`.

A call of the child that fails ends the child with status 1. The parent waits for the child and stops the rounds at a status other
than 0. The child's own report of the failed call never reaches the output: the child ends through `_exit`, which drops what Python
buffered. A rebuilt probe may print a line that names the failed round; such a line shows only in a run that fails.

| Line | Call or condition | Answer |
|---|---|---|
| `== a socket and a namespace in the socket's own queue, 80 rounds` | The script's header, printed first | fixed |
| `80 rounds: each made its namespace` | Printed where all 80 children ended with status 0. Where a round fails, this line is absent | present |
| `a namespace after the rounds: made`, or `a namespace after the rounds: <exception> <errno number>` | The parent's own `unshare(CLONE_NEWNET)` after the rounds; the second form names the Python exception's type and the decimal errno | `made` |
| `rc=N` | The Python program's exit status | `rc=0` |

## longlink-probe

| Field | Value |
|---|---|
| Runs as | uid 1000 |
| Modes | native and sentry |
| Compared by | every output line |
| Needs | `python3` with `ctypes` and `zlib`; `/tmp` on a tmpfs; the user's home directory on the root's file system. No network |
| Written as | A Python program that calls the C library's `readlink` and `readlinkat` through `ctypes`, so the buffer and its size are the program's own. It prints 158 lines and flushes each |

**Purpose.** The sentry reads a link's target into a buffer of 256 bytes first, and asks again with room for 4,096 bytes where the
answer fills the short buffer ([files-and-paths.md](files-and-paths.md)). A reader that takes a short buffer first must give the
same bytes as one read. The probe reads targets of each length around 256 and around 4,096 bytes, on two file systems, by path and
through a directory's descriptor, into buffers that hold the target, that are one byte short, and of 255, 256 and 1 byte.

**Setup.** The workload makes two directories and removes both at its exit: one with `mktemp -d` (on `/tmp`, label `tmpfs`) and one
with `mktemp -d "$HOME/longlink.XXXXXX"` (label `root`). The program runs the whole sequence below for `tmpfs`, then for `root`.
**L** stands for the label.

**One read.** A read with a size `s` takes a buffer of `max(s, 1) + 8` bytes, fills its first `s + 8` bytes with 0x55, and makes the
call with the size `s`. It gives:

- **E** where the call fails;

- else `<r> crc <c>, the rest <k>`: `r` is the call's result in decimal, `c` is the CRC-32 (as zlib computes it) of the first `r`
bytes of the buffer, as 8 lowercase hexadecimal digits, and `k` is `kept` where the bytes from `r` to `s + 8` all still hold 0x55,
else `written`.

**The sequence for one label.**

1. Open the directory with `O_RDONLY + O_DIRECTORY`.

2. For each `n` of 1, 100, 254, 255, 256, 257, 511, 1000, 4000, 4094, 4095, 4096: the target is the first `n` bytes of a pattern: the 16
ASCII characters "0123456789abcdef", repeated. Make the link `l<n>` in the directory with `symlink`. Where `symlink` fails, print `L, a target of <n> bytes: E` and go to the next `n`.

3. For a link that exists, take the sizes 4096, `n + 1`, `n`, `max(n - 1, 1)`, 256, 255 and 1, each once, in ascending order. For
each size make two reads: `readlink(<absolute path of the link>, buf, size)` and `readlinkat(dirfd, "l<n>", buf, size)`. Print `L, a target of <n> bytes into <size>: <read by path>; <S>`. `S` is `the same through the directory` where the two reads gave the same
text, else `through the directory: <read through the directory>`.

4. Create an empty regular file `file` in the directory. For each of `a file` (the name `file`), `a missing name` (`none`) and `the directory` (`.`), and for each size of 255, 256 and 4096: read with `readlinkat(dirfd, name, buf, size)` and print `L, <what> into <size>: <read>`.

5. Read `l256` with `readlinkat` and a size of 0, and print `L, a buffer of no byte: <read>`.

6. Close the directory.

### The reads of a link

A read answers the smaller of the target's length and the buffer's size, writes that many bytes of the target, and leaves every
later byte of the buffer as it was. Both file systems keep a target of 4,095 bytes. The table holds the 68 lines of one label; each
line prints once with `tmpfs` for **L** and once with `root`.

| Line | Link and size of both reads | Answer |
|---|---|---|
| `L, a target of 1 bytes into 1: 1 crc f4dbdf21, the rest kept; the same through the directory` | `l1`, buffer of 1 | 1 bytes, the whole target |
| `L, a target of 1 bytes into 2: 1 crc f4dbdf21, the rest kept; the same through the directory` | `l1`, buffer of 2 | 1 bytes, the whole target |
| `L, a target of 1 bytes into 255: 1 crc f4dbdf21, the rest kept; the same through the directory` | `l1`, buffer of 255 | 1 bytes, the whole target |
| `L, a target of 1 bytes into 256: 1 crc f4dbdf21, the rest kept; the same through the directory` | `l1`, buffer of 256 | 1 bytes, the whole target |
| `L, a target of 1 bytes into 4096: 1 crc f4dbdf21, the rest kept; the same through the directory` | `l1`, buffer of 4096 | 1 bytes, the whole target |
| `L, a target of 100 bytes into 1: 1 crc f4dbdf21, the rest kept; the same through the directory` | `l100`, buffer of 1 | 1 bytes, the first 1 of 100 bytes |
| `L, a target of 100 bytes into 99: 99 crc cb621c73, the rest kept; the same through the directory` | `l100`, buffer of 99 | 99 bytes, the first 99 of 100 bytes |
| `L, a target of 100 bytes into 100: 100 crc a415cc01, the rest kept; the same through the directory` | `l100`, buffer of 100 | 100 bytes, the whole target |
| `L, a target of 100 bytes into 101: 100 crc a415cc01, the rest kept; the same through the directory` | `l100`, buffer of 101 | 100 bytes, the whole target |
| `L, a target of 100 bytes into 255: 100 crc a415cc01, the rest kept; the same through the directory` | `l100`, buffer of 255 | 100 bytes, the whole target |
| `L, a target of 100 bytes into 256: 100 crc a415cc01, the rest kept; the same through the directory` | `l100`, buffer of 256 | 100 bytes, the whole target |
| `L, a target of 100 bytes into 4096: 100 crc a415cc01, the rest kept; the same through the directory` | `l100`, buffer of 4096 | 100 bytes, the whole target |
| `L, a target of 254 bytes into 1: 1 crc f4dbdf21, the rest kept; the same through the directory` | `l254`, buffer of 1 | 1 bytes, the first 1 of 254 bytes |
| `L, a target of 254 bytes into 253: 253 crc b63abdc0, the rest kept; the same through the directory` | `l254`, buffer of 253 | 253 bytes, the first 253 of 254 bytes |
| `L, a target of 254 bytes into 254: 254 crc 030fb2c1, the rest kept; the same through the directory` | `l254`, buffer of 254 | 254 bytes, the whole target |
| `L, a target of 254 bytes into 255: 254 crc 030fb2c1, the rest kept; the same through the directory` | `l254`, buffer of 255 | 254 bytes, the whole target |
| `L, a target of 254 bytes into 256: 254 crc 030fb2c1, the rest kept; the same through the directory` | `l254`, buffer of 256 | 254 bytes, the whole target |
| `L, a target of 254 bytes into 4096: 254 crc 030fb2c1, the rest kept; the same through the directory` | `l254`, buffer of 4096 | 254 bytes, the whole target |
| `L, a target of 255 bytes into 1: 1 crc f4dbdf21, the rest kept; the same through the directory` | `l255`, buffer of 1 | 1 bytes, the first 1 of 255 bytes |
| `L, a target of 255 bytes into 254: 254 crc 030fb2c1, the rest kept; the same through the directory` | `l255`, buffer of 254 | 254 bytes, the first 254 of 255 bytes |
| `L, a target of 255 bytes into 255: 255 crc 03ba87ce, the rest kept; the same through the directory` | `l255`, buffer of 255 | 255 bytes, the whole target |
| `L, a target of 255 bytes into 256: 255 crc 03ba87ce, the rest kept; the same through the directory` | `l255`, buffer of 256 | 255 bytes, the whole target |
| `L, a target of 255 bytes into 4096: 255 crc 03ba87ce, the rest kept; the same through the directory` | `l255`, buffer of 4096 | 255 bytes, the whole target |
| `L, a target of 256 bytes into 1: 1 crc f4dbdf21, the rest kept; the same through the directory` | `l256`, buffer of 1 | 1 bytes, the first 1 of 256 bytes |
| `L, a target of 256 bytes into 255: 255 crc 03ba87ce, the rest kept; the same through the directory` | `l256`, buffer of 255 | 255 bytes, the first 255 of 256 bytes |
| `L, a target of 256 bytes into 256: 256 crc 0a0c7ed0, the rest kept; the same through the directory` | `l256`, buffer of 256 | 256 bytes, the whole target |
| `L, a target of 256 bytes into 257: 256 crc 0a0c7ed0, the rest kept; the same through the directory` | `l256`, buffer of 257 | 256 bytes, the whole target |
| `L, a target of 256 bytes into 4096: 256 crc 0a0c7ed0, the rest kept; the same through the directory` | `l256`, buffer of 4096 | 256 bytes, the whole target |
| `L, a target of 257 bytes into 1: 1 crc f4dbdf21, the rest kept; the same through the directory` | `l257`, buffer of 1 | 1 bytes, the first 1 of 257 bytes |
| `L, a target of 257 bytes into 255: 255 crc 03ba87ce, the rest kept; the same through the directory` | `l257`, buffer of 255 | 255 bytes, the first 255 of 257 bytes |
| `L, a target of 257 bytes into 256: 256 crc 0a0c7ed0, the rest kept; the same through the directory` | `l257`, buffer of 256 | 256 bytes, the first 256 of 257 bytes |
| `L, a target of 257 bytes into 257: 257 crc 7202018b, the rest kept; the same through the directory` | `l257`, buffer of 257 | 257 bytes, the whole target |
| `L, a target of 257 bytes into 258: 257 crc 7202018b, the rest kept; the same through the directory` | `l257`, buffer of 258 | 257 bytes, the whole target |
| `L, a target of 257 bytes into 4096: 257 crc 7202018b, the rest kept; the same through the directory` | `l257`, buffer of 4096 | 257 bytes, the whole target |
| `L, a target of 511 bytes into 1: 1 crc f4dbdf21, the rest kept; the same through the directory` | `l511`, buffer of 1 | 1 bytes, the first 1 of 511 bytes |
| `L, a target of 511 bytes into 255: 255 crc 03ba87ce, the rest kept; the same through the directory` | `l511`, buffer of 255 | 255 bytes, the first 255 of 511 bytes |
| `L, a target of 511 bytes into 256: 256 crc 0a0c7ed0, the rest kept; the same through the directory` | `l511`, buffer of 256 | 256 bytes, the first 256 of 511 bytes |
| `L, a target of 511 bytes into 510: 510 crc 84c765cc, the rest kept; the same through the directory` | `l511`, buffer of 510 | 510 bytes, the first 510 of 511 bytes |
| `L, a target of 511 bytes into 511: 511 crc 7d8c33a4, the rest kept; the same through the directory` | `l511`, buffer of 511 | 511 bytes, the whole target |
| `L, a target of 511 bytes into 512: 511 crc 7d8c33a4, the rest kept; the same through the directory` | `l511`, buffer of 512 | 511 bytes, the whole target |
| `L, a target of 511 bytes into 4096: 511 crc 7d8c33a4, the rest kept; the same through the directory` | `l511`, buffer of 4096 | 511 bytes, the whole target |
| `L, a target of 1000 bytes into 1: 1 crc f4dbdf21, the rest kept; the same through the directory` | `l1000`, buffer of 1 | 1 bytes, the first 1 of 1000 bytes |
| `L, a target of 1000 bytes into 255: 255 crc 03ba87ce, the rest kept; the same through the directory` | `l1000`, buffer of 255 | 255 bytes, the first 255 of 1000 bytes |
| `L, a target of 1000 bytes into 256: 256 crc 0a0c7ed0, the rest kept; the same through the directory` | `l1000`, buffer of 256 | 256 bytes, the first 256 of 1000 bytes |
| `L, a target of 1000 bytes into 999: 999 crc 75a5d8a9, the rest kept; the same through the directory` | `l1000`, buffer of 999 | 999 bytes, the first 999 of 1000 bytes |
| `L, a target of 1000 bytes into 1000: 1000 crc c5c0f416, the rest kept; the same through the directory` | `l1000`, buffer of 1000 | 1000 bytes, the whole target |
| `L, a target of 1000 bytes into 1001: 1000 crc c5c0f416, the rest kept; the same through the directory` | `l1000`, buffer of 1001 | 1000 bytes, the whole target |
| `L, a target of 1000 bytes into 4096: 1000 crc c5c0f416, the rest kept; the same through the directory` | `l1000`, buffer of 4096 | 1000 bytes, the whole target |
| `L, a target of 4000 bytes into 1: 1 crc f4dbdf21, the rest kept; the same through the directory` | `l4000`, buffer of 1 | 1 bytes, the first 1 of 4000 bytes |
| `L, a target of 4000 bytes into 255: 255 crc 03ba87ce, the rest kept; the same through the directory` | `l4000`, buffer of 255 | 255 bytes, the first 255 of 4000 bytes |
| `L, a target of 4000 bytes into 256: 256 crc 0a0c7ed0, the rest kept; the same through the directory` | `l4000`, buffer of 256 | 256 bytes, the first 256 of 4000 bytes |
| `L, a target of 4000 bytes into 3999: 3999 crc ef59cae7, the rest kept; the same through the directory` | `l4000`, buffer of 3999 | 3999 bytes, the first 3999 of 4000 bytes |
| `L, a target of 4000 bytes into 4000: 4000 crc 485205f1, the rest kept; the same through the directory` | `l4000`, buffer of 4000 | 4000 bytes, the whole target |
| `L, a target of 4000 bytes into 4001: 4000 crc 485205f1, the rest kept; the same through the directory` | `l4000`, buffer of 4001 | 4000 bytes, the whole target |
| `L, a target of 4000 bytes into 4096: 4000 crc 485205f1, the rest kept; the same through the directory` | `l4000`, buffer of 4096 | 4000 bytes, the whole target |
| `L, a target of 4094 bytes into 1: 1 crc f4dbdf21, the rest kept; the same through the directory` | `l4094`, buffer of 1 | 1 bytes, the first 1 of 4094 bytes |
| `L, a target of 4094 bytes into 255: 255 crc 03ba87ce, the rest kept; the same through the directory` | `l4094`, buffer of 255 | 255 bytes, the first 255 of 4094 bytes |
| `L, a target of 4094 bytes into 256: 256 crc 0a0c7ed0, the rest kept; the same through the directory` | `l4094`, buffer of 256 | 256 bytes, the first 256 of 4094 bytes |
| `L, a target of 4094 bytes into 4093: 4093 crc 73499742, the rest kept; the same through the directory` | `l4094`, buffer of 4093 | 4093 bytes, the first 4093 of 4094 bytes |
| `L, a target of 4094 bytes into 4094: 4094 crc 007c23e7, the rest kept; the same through the directory` | `l4094`, buffer of 4094 | 4094 bytes, the whole target |
| `L, a target of 4094 bytes into 4095: 4094 crc 007c23e7, the rest kept; the same through the directory` | `l4094`, buffer of 4095 | 4094 bytes, the whole target |
| `L, a target of 4094 bytes into 4096: 4094 crc 007c23e7, the rest kept; the same through the directory` | `l4094`, buffer of 4096 | 4094 bytes, the whole target |
| `L, a target of 4095 bytes into 1: 1 crc f4dbdf21, the rest kept; the same through the directory` | `l4095`, buffer of 1 | 1 bytes, the first 1 of 4095 bytes |
| `L, a target of 4095 bytes into 255: 255 crc 03ba87ce, the rest kept; the same through the directory` | `l4095`, buffer of 255 | 255 bytes, the first 255 of 4095 bytes |
| `L, a target of 4095 bytes into 256: 256 crc 0a0c7ed0, the rest kept; the same through the directory` | `l4095`, buffer of 256 | 256 bytes, the first 256 of 4095 bytes |
| `L, a target of 4095 bytes into 4094: 4094 crc 007c23e7, the rest kept; the same through the directory` | `l4095`, buffer of 4094 | 4094 bytes, the first 4094 of 4095 bytes |
| `L, a target of 4095 bytes into 4095: 4095 crc d1b471a2, the rest kept; the same through the directory` | `l4095`, buffer of 4095 | 4095 bytes, the whole target |
| `L, a target of 4095 bytes into 4096: 4095 crc d1b471a2, the rest kept; the same through the directory` | `l4095`, buffer of 4096 | 4095 bytes, the whole target |

### The other lines of a label

| Line | Call and arguments | Answer |
|---|---|---|
| `L, a target of 4096 bytes: E` | `symlink` with a target of 4,096 bytes, one more than the longest path less its end | `ENAMETOOLONG`; no read of `l4096` follows |
| `L, a file into 255: E` | `readlinkat(dirfd, "file", buf, 255)` | `EINVAL`: the name is no link |
| `L, a file into 256: E` | The same with 256 | `EINVAL` |
| `L, a file into 4096: E` | The same with 4096 | `EINVAL` |
| `L, a missing name into 255: E` | `readlinkat(dirfd, "none", buf, 255)` | `ENOENT` |
| `L, a missing name into 256: E` | The same with 256 | `ENOENT` |
| `L, a missing name into 4096: E` | The same with 4096 | `ENOENT` |
| `L, the directory into 255: E` | `readlinkat(dirfd, ".", buf, 255)` | `EINVAL`: a directory is no link |
| `L, the directory into 256: E` | The same with 256 | `EINVAL` |
| `L, the directory into 4096: E` | The same with 4096 | `EINVAL` |
| `L, a buffer of no byte: E` | `readlinkat(dirfd, "l256", buf, 0)` | `EINVAL`: a size of 0 or less |

A label prints 79 lines in this order: the lines of each `n` in the order of step 2 with the sizes ascending, the line of 4,096
bytes, the nine lines of step 4, and the line of step 5.

## create-order-probe

| Field | Value |
|---|---|
| Runs as | root. The census of a tenant with no root does not run it |
| Modes | native and sentry |
| Compared by | every output line |
| Needs | `python3` with `ctypes`; the rights to make a mount namespace and to mount; `/tmp`. No network |
| Written as | A shell script that prints a header, runs a Python program, and prints the program's status. The program calls `mount` through the C library and makes each create through Python's `os` and `socket` modules. It prints 40 lines with the header and the status |

**Purpose.** Each call that makes a name answers in the guest kernel's order: for a link, the old name first; then `EEXIST` for a
new name that exists; then `ENOENT` for a trailing slash on a call that makes no directory; and only then `EROFS` for a read-only
mount. A `bind` of a Unix socket answers `EADDRINUSE` for a name that exists. A trailing slash makes nothing. The sentry makes these
checks itself, because the guest kernel sees a writable mount below a read-only view mount ([files-and-paths.md](files-and-paths.md)).
A sentry that checks the mount first answers `EROFS` where the kernel answers `EEXIST`.

**Setup.**

1. `unshare(CLONE_NEWNS)`, then `mount(NULL, "/", NULL, MS_REC + MS_PRIVATE, NULL)` (flags 16384 + 262144).

2. Make `<base>` with a name of the form `/tmp/create-XXXXXXXX` (Python's `tempfile.mkdtemp`), and in it the directories `src` and
`ro`. The probe does not remove `<base>`.

3. In `src`: an empty regular file `f`, a directory `d`, and a Unix stream socket bound at `sock` and closed again, so its name stays.

4. `mount("<base>/src", "<base>/ro", NULL, MS_BIND, NULL)` (flag 4096), then `mount(NULL, "<base>/ro", NULL, MS_BIND + MS_REMOUNT + MS_RDONLY, NULL)` (flags 4096 + 32 + 1). `ro` now shows `src` read-only. A `mount` that fails raises an exception: the program
prints a traceback and the workload prints `rc=1`.

The first line is `== the order of a create's checks`. Every later line but the last two is `<label>: RP`.

### Creates on the read-only mount

`<W>` is each of `f` (a file that exists), `d` (a directory that exists) and `new` (no such name), in that order. For each `<W>` the
program prints the nine lines below in the order of the table, so 27 lines. The fifo's mode is `S_IFIFO + 0644`, the link's target is
`t`.

| Line | Call | `f` | `d` | `new` |
|---|---|---|---|---|
| `ro mkdir <W>: RP` | `mkdir("<base>/ro/<W>", 0777)` | `EEXIST` | `EEXIST` | `EROFS` |
| `ro mkdir <W>/: RP` | `mkdir("<base>/ro/<W>/", 0777)` | `EEXIST` | `EEXIST` | `EROFS`: a directory's name may end in a slash |
| `ro mknod <W>: RP` | `mknod("<base>/ro/<W>", S_IFIFO + 0644, 0)` | `EEXIST` | `EEXIST` | `EROFS` |
| `ro mknod <W>/: RP` | `mknod("<base>/ro/<W>/", S_IFIFO + 0644, 0)` | `EEXIST` | `EEXIST` | `ENOENT` |
| `ro symlink <W>: RP` | `symlink("t", "<base>/ro/<W>")` | `EEXIST` | `EEXIST` | `EROFS` |
| `ro symlink <W>/: RP` | `symlink("t", "<base>/ro/<W>/")` | `EEXIST` | `EEXIST` | `ENOENT` |
| `ro link into <W>: RP` | `link("<base>/ro/f", "<base>/ro/<W>")` | `EEXIST` | `EEXIST` | `EROFS` |
| `ro link into <W>/: RP` | `link("<base>/ro/f", "<base>/ro/<W>/")` | `EEXIST` | `EEXIST` | `ENOENT` |
| `ro link of a missing name into <W>: RP` | `link("<base>/ro/none", "<base>/ro/<W>")` | `ENOENT` | `ENOENT` | `ENOENT` |

### Missing directories and binds on the read-only mount

| Line | Call | Answer |
|---|---|---|
| `ro link into a missing directory: RP` | `link("<base>/ro/f", "<base>/ro/none/x")` | `ENOENT` |
| `ro link of a missing name into a missing directory: RP` | `link("<base>/ro/none", "<base>/ro/none/x")` | `ENOENT` |
| `ro mkdir in a missing directory: RP` | `mkdir("<base>/ro/none/x", 0777)` | `ENOENT` |
| `ro bind sock: RP` | A new Unix stream socket; `bind` to the path `<base>/ro/sock`; close | `EADDRINUSE` |
| `ro bind f: RP` | The same with `<base>/ro/f` | `EADDRINUSE` |
| `ro bind new: RP` | The same with `<base>/ro/new` | `EROFS` |

### A trailing slash in the writable directory

| Line | Call | Answer |
|---|---|---|
| `symlink new/: RP` | `symlink("t", "<base>/src/new/")` | `ENOENT` |
| `link into new/: RP` | `link("<base>/src/f", "<base>/src/new2/")` | `ENOENT` |
| `link into f/: RP` | `link("<base>/src/d", "<base>/src/f/")`: the old name is a directory, the new name a file that exists | `EEXIST` |
| `link of a missing name into f/x: RP` | `link("<base>/src/none", "<base>/src/f/x")`: the old name is missing, the new name lies below a file | `ENOENT`: the old name's answer comes first |
| `names left: <list>` | The sorted names of `<base>/src`, printed as a Python list | `names left: ['d', 'f', 'sock']`: no call made a name |
| `rc=N` | The Python program's exit status | `rc=0` |

## mknod-order-probe

| Field | Value |
|---|---|
| Runs as | uid 1000, with no `CAP_MKNOD` in either run |
| Modes | native and sentry |
| Compared by | every output line |
| Needs | `python3` with `ctypes`; `/tmp`. No network |
| Written as | A shell script that prints a header, runs a Python program, and prints the program's status. The program makes the raw call `mknodat` (number 259) through the C library's `syscall`, so it can pass no path at all. It prints 18 lines with the header and the status |

**Purpose.** `mknod` answers in the guest kernel's order: the kind of the node before the path, then the name, a trailing slash and
the rights on the directory, and last `EPERM` for a device that a caller without `CAP_MKNOD` asks for. A trailing slash makes
nothing. The sentry never makes a device node on a disk of the view, whatever the caller's capabilities, so it makes each of these
checks itself and then answers `EPERM` ([files-and-paths.md](files-and-paths.md)).

**Setup.** The program makes `<base>` with a name of the form `/tmp/mknod-XXXXXXXX` and does not remove it. In it: an empty regular
file `file` and a directory `ro` made with mode 0555. Every call is `mknodat(AT_FDCWD, path, mode, dev)` with `AT_FDCWD` = -100. The
13 calls of the first table pass `dev` = 259, the device number of major 1 and minor 3, also where the node is no device.

The first line is `== mknod's order of checks`. Every line but the last and `names left` is `<label>: RP`.

| Line | Path | Mode | Answer |
|---|---|---|---|
| `a kind that no file has, no path: RP` | a null pointer | 0030000 + 0644 | `EINVAL`: the kind comes before the path |
| `a link's kind, no path: RP` | a null pointer | `S_IFLNK` + 0644 | `EINVAL` |
| `a directory's kind, no path: RP` | a null pointer | `S_IFDIR` + 0755 | `EPERM` |
| `a device, no path: RP` | a null pointer | `S_IFCHR` + 0600 | `EFAULT`: a kind that `mknod` takes, so the path is read |
| `a device: RP` | `<base>/dev` | `S_IFCHR` + 0600 | `EPERM` |
| `a block device: RP` | `<base>/blk` | `S_IFBLK` + 0600 | `EPERM` |
| `a device at a name that exists: RP` | `<base>/file` | `S_IFCHR` + 0600 | `EEXIST` |
| `a device in a missing directory: RP` | `<base>/none/dev` | `S_IFCHR` + 0600 | `ENOENT` |
| `a device in a directory with no write: RP` | `<base>/ro/dev` | `S_IFCHR` + 0600 | `EACCES` |
| `a device with a trailing slash: RP` | `<base>/dev2/` | `S_IFCHR` + 0600 | `ENOENT` |
| `a file with a trailing slash: RP` | `<base>/new/` | `S_IFREG` + 0644 | `ENOENT` |
| `a file that exists, with a trailing slash: RP` | `<base>/file/` | `S_IFREG` + 0644 | `EEXIST` |
| `a fifo: RP` | `<base>/fifo` | `S_IFIFO` + 0644 | `ok` |
| `names left: <list>` | The sorted names of `<base>`, printed as a Python list | - | `names left: ['fifo', 'file', 'ro']`: only the fifo was made |

The program then makes the directory `<base>/gone`, makes it its working directory, and removes it. Two calls with a relative path
follow, the first with `dev` = 259 and the second with `dev` = 0.

| Line | Path | Mode | Answer |
|---|---|---|---|
| `a device in a removed directory: RP` | `dev` | `S_IFCHR` + 0600 | `ENOENT`: the removed directory comes before the caller's missing capability |
| `a fifo in a removed directory: RP` | `fifo` | `S_IFIFO` + 0644 | `ENOENT` |
| `rc=N` | The Python program's exit status | - | `rc=0` |

The probe runs as uid 1000, where both runs answer `EPERM` for a device. The sentry answers `EPERM` for a device to every caller,
and the guest kernel only to a caller without `CAP_MKNOD`.

## splitcount-probe

| Field | Value |
|---|---|
| Runs as | uid 1000 |
| Modes | native and sentry |
| Compared by | every output line |
| Needs | `gcc`. No network |
| Written as | A compiled probe with one thread. It prints three lines and ends with status 0 |

**Purpose.** A program sets a guard page inside a mapping and clears it again. Each such pair leaves one mapping in the guest
kernel, which joins the parts that agree again. A sentry that keeps a record for each part and never joins records counts three
records for each pair. Its count then reaches `vm.max_map_count`, and it answers `ENOMEM` to a split and to an `mmap` that the kernel
serves ([memory-and-processes.md](memory-and-processes.md)). The probe makes the pair at 40,000 places of one mapping. The sentry
may show each part as a line of `/proc/self/maps`; the probe does not read that file.

**Setup.** With `pg` the page size from `sysconf(_SC_PAGESIZE)`: `a = mmap(NULL, 80000 * pg, PROT_READ + PROT_WRITE, MAP_PRIVATE + MAP_ANONYMOUS + MAP_NORESERVE, -1, 0)`. Where it fails the program prints `mmap: E` and ends with status 1.

| Line | Call and arguments | Answer |
|---|---|---|
| `a guard page at 40000 places, each set and cleared: N calls failed`, with `, the first with E` after it where N is not 0 | For `i` from 0 to 39,999, on the page at `a + (2i + 1) * pg`: `mprotect(page, pg, PROT_READ)`, then `mprotect(page, pg, PROT_READ + PROT_WRITE)`. A place where either call fails counts once, and the second call is not made where the first fails. E is the errno of the first place that failed | `a guard page at 40000 places, each set and cleared: 0 calls failed` |
| `an mmap after it: RP` | `mmap(NULL, pg, PROT_READ + PROT_WRITE, MAP_PRIVATE + MAP_ANONYMOUS, -1, 0)` | `ok` |
| `a page of the mapping that may only be read after it: RP` | `mprotect(a + 4 * pg, pg, PROT_READ)`: one more split of the large mapping, which stays | `ok` |

## sockwrite-probe

| Field | Value |
|---|---|
| Runs as | uid 1000 |
| Modes | native and sentry |
| Compared by | every output line |
| Needs | `gcc`; TCP over the loopback interface of the sandbox. No other network |
| Written as | A compiled probe with a writer thread in each check and line-buffered output. It prints 12 lines and ends with status 0 |

**Purpose.** The sentry leaves a blocking `write` to a stream socket that is full to one send of the guest kernel, and goes on from
the bytes that moved ([network-and-ipc.md](network-and-ipc.md)). The probe pins three rules of such a write. Each write to a slow
reader answers its whole count, and the reader gets every byte once and in order. A write that sent a part before its stream closed
answers the part with no `SIGPIPE`; the kernel sends the signal only where no byte went. A write that sent a part before the peer
reset the connection answers the part and leaves the socket's error to the next call.

**Setup and helpers.**

- A handler counts each `SIGPIPE` (`sigaction` with no flag). The count is set to 0 at the start of each of the last three checks.

- **A Unix pair** is `socketpair(AF_UNIX, SOCK_STREAM, 0)`. **A small Unix pair** also sets `SO_SNDBUF` to 4096 on the writer's end.

- **A TCP pair** is a listener with `SO_REUSEADDR` on 127.0.0.1 with port 0 and a backlog of 1, a socket that connects to it (the
writer's end) and the accepted socket (the reader's end); the listener is closed. **A small TCP pair** also sets `SO_RCVBUF` to
4096 on the listener before `bind` and `SO_SNDBUF` to 4096 on the connecting socket before `connect`.

- A pair that fails prints `pair: E`, and the check prints nothing more. No pair fails on Linux.

- **W** names a write's result: `a count` for 0 or more, else **E**.

- **PART** names the result of the blocked write of 524,288 bytes: **E** where it failed, `nothing` for 0, `a part` for fewer than
524,288 bytes, `all of it` for 524,288.

### 64 writes to a slow reader

The check runs on a Unix pair, then on a TCP pair, neither small. A writer thread makes 64 blocking calls `write(fd, chunk, 65536)`
and then `shutdown(fd, SHUT_WR)`. The byte at position `o` of the stream, counted from 0, is `(o * 7) mod 251`. The writer counts a
result below 0 as a failed write and any other result that is not 65,536 as a short write. The main thread reads with `read(fd, buf, 32768)` until a result of 0 or less, compares each byte with the pattern at its position, and sleeps 1 ms after each read while it
has read fewer than 2,097,152 bytes, so the writer's socket fills.

| Line | Answer |
|---|---|
| `unix, 64 writes of 64 KiB to a slow reader: N bytes read, N wrong, N short writes, N failed writes` | `unix, 64 writes of 64 KiB to a slow reader: 4194304 bytes read, 0 wrong, 0 short writes, 0 failed writes` |
| `tcp, 64 writes of 64 KiB to a slow reader: N bytes read, N wrong, N short writes, N failed writes` | `tcp, 64 writes of 64 KiB to a slow reader: 4194304 bytes read, 0 wrong, 0 short writes, 0 failed writes` |

### A write that blocks while its reader closes

On a small Unix pair. A thread calls `write(fd, part, 524288)` once, with a buffer of zero bytes, and keeps the result and the
errno. The main thread sleeps 300 ms, reads once with `read(fd, buf, 8192)`, sleeps 200 ms, closes the reader's end and joins the
thread.

| Line | Call or condition | Answer |
|---|---|---|
| `unix, a write that blocks while its reader reads some and closes: PART, N SIGPIPE`; the word after `reads` is `some` where the main thread's read gave more than 0 bytes, else `nothing` | The blocked write's result and the count of signals so far | `unix, a write that blocks while its reader reads some and closes: a part, 0 SIGPIPE` |
| `unix, the next write: W, N SIGPIPE` | `write(fd, "x", 1)` on the writer's end after the join | `unix, the next write: EPIPE, 1 SIGPIPE` |

### A write that blocks while its peer resets the connection

On a small TCP pair, twice: first without the two `SO_ERROR` lines, then with them. A thread calls `write(fd, part, 524288)` once.
The main thread sleeps 300 ms, sets `SO_LINGER` with `l_onoff` 1 and `l_linger` 0 on the reader's end, closes it, which resets the
connection, and joins the thread. The lines of the first run:

| Line | Call | Answer |
|---|---|---|
| `tcp, a write that blocks while its peer resets the connection: PART, N SIGPIPE` | The blocked write's result and the count of signals | `tcp, a write that blocks while its peer resets the connection: a part, 0 SIGPIPE` |
| `tcp, write 1 after it: W, N SIGPIPE` | `write(fd, "x", 1)` | `tcp, write 1 after it: ECONNRESET, 0 SIGPIPE`: this call takes the socket's error |
| `tcp, write 2 after it: W, N SIGPIPE` | `write(fd, "x", 1)` again | `tcp, write 2 after it: EPIPE, 1 SIGPIPE` |

The lines of the second run. An `SO_ERROR` line prints **E** of the call where `getsockopt` fails, else the name of the error that
the option holds, else `0`:

| Line | Call | Answer |
|---|---|---|
| `tcp, a write that blocks while its peer resets the connection: PART, N SIGPIPE` | As in the first run | `tcp, a write that blocks while its peer resets the connection: a part, 0 SIGPIPE` |
| `tcp, SO_ERROR after it: E` or `0` | `getsockopt(fd, SOL_SOCKET, SO_ERROR)` | `tcp, SO_ERROR after it: ECONNRESET`: the option takes the error |
| `tcp, SO_ERROR again: E` or `0` | The same call again | `tcp, SO_ERROR again: 0` |
| `tcp, write 1 after it: W, N SIGPIPE` | `write(fd, "x", 1)` | `tcp, write 1 after it: EPIPE, 1 SIGPIPE`: the error is gone, the stream is closed |
| `tcp, write 2 after it: W, N SIGPIPE` | `write(fd, "x", 1)` again | `tcp, write 2 after it: EPIPE, 2 SIGPIPE` |

Notes for a rebuilt probe:

- No line prints the count of bytes of a part: it differs between two runs. The small buffers and the write of 524,288 bytes make
sure that the write blocks with a part sent on any kernel.

- A sentry that loops over sends of its own, and signals at each closed stream, prints `a part, 1 SIGPIPE` in the third line.

- A sentry whose loop makes a second send after a part, takes that send's `ECONNRESET` and drops it because bytes moved, prints
`EPIPE, 1 SIGPIPE` for `write 1` of the first run and `0` for the first `SO_ERROR` of the second.
