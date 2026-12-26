# Census probes: call arguments

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The five census workloads `callargs-probe`, `waits-probe`, `fd-args-probe`, `path-args-probe` and `rw-args-probe`: each check they make of a call's arguments against the guest kernel, with its exact output line, its call and its answer |
| Owner area | sentry |
| Depends on | [sentry/census-probes.md](census-probes.md), [sentry/gates.md](gates.md#the-census), [census/workloads.tsv](census/workloads.tsv), [census/known-differences.tsv](census/known-differences.tsv) |

The sentry answers most calls itself. It reads each argument from the application's memory or from an argument copy
([platform.md](platform.md)), checks it, and writes the answer back. Linux fixes the order of these checks, the width of each argument
and the errno of each refusal, and programs depend on them. The five probes of this family make calls with arguments at the edges of
those rules: a pointer to the last bytes of a mapping, a length that is negative or short, a range that the program may read and not
write, a flag bit that no call defines, a descriptor of the wrong kind. Each probe prints one line for each check.

Each probe compares by output: the census runs it natively and in the sentry, and each line of the sentry run must equal the line of
the native run ([gates.md](gates.md#the-census)). A probe therefore prints no address, no process id and no time. One group of lines
of `rw-args-probe` is a known difference; its section gives both answers.

A rebuilt probe may be written in any language. It must make the same calls with the same arguments in the same order, and print the
same lines.

## Notation

| Mark | Meaning |
|---|---|
| `{RP}` | `ok` when the call's result is 0 or more, else the errno's name (`EINVAL`) |
| `{N}` | The call's result as a decimal when it is 0 or more (`0` for 0), else the errno's name |
| `{D}` | A decimal number |
| `{a/b}` | One of the texts `a` and `b` |
| `recorded` | This page fixes no value: the line of the native run of the same guest is the expected line |

- The `Line` column gives the output line. Every character outside `{...}` is fixed. No output line of this family holds a brace.

- Inside a table, a vertical bar of a line is written `\|`, as Markdown requires. The line itself holds `|`.

- The `Answer` column gives the variable part of the line as the guest kernel (Linux 6.18, x86-64) answers. The sentry must give the
same answer, except where a row gives two answers.

- "Raw call" means the system call itself through the C library's `syscall` function, so no wrapper changes an argument. The x86-64
call numbers are given where a probe uses them.

- "At the end of a mapping": the object occupies the last bytes of a readable and writable page, and the next page has no access
(`PROT_NONE`). A read or a write of one byte past the object faults.

- "A read-only page": a page that the program may read and not write (`PROT_READ`), which holds the stated bytes at its start.

- A C `struct timespec` is written `{seconds, nanoseconds}` and a `struct timeval` `{seconds, microseconds}`.

## callargs-probe

| Field | Value |
|---|---|
| Runs as | uid 1000 |
| Modes | Native, then sentry |
| Compared by | Output |
| Needs | A C compiler in the image (`gcc`), and a C library with `strerrorname_np` |
| Written as | A shell script that writes a C program to a new temporary directory, compiles it without optimization (`gcc -w -O0`), and runs it five times, once for each section. The program makes raw calls. Its standard output is not buffered |

**Purpose.** The probe pins the handling of the small arguments behind the pointers of `getsockopt`, `getsockname`, `getpeername`,
`rt_sigtimedwait`, `capget`, `sendmmsg`, `recvmmsg` and `getrusage`. The sentry reads such an argument from an argument copy where the
copy exists, and writes such an answer at the thread's return. A sentry whose copy fails at the end of a mapping and that has no second
way to read fails here. So does a sentry that reports success for an answer that its range cannot take.

**Setup.** The script removes its temporary directory at its end. If the compile fails, the script ends with status 1 and prints no
section. The program takes the section's name as its argument: `sockets`, `signals`, `capabilities`, `vectors`, `usage`. Two helpers
make the special memory:

- The **edge** helper maps 8,192 bytes of private anonymous memory to read and write, sets the second page to `PROT_NONE`, and returns
the address of the second page. An object of `s` bytes "at the end of a mapping" lies at that address less `s`. Each use makes a new
mapping.

- The **read-only** helper maps one page of 4,096 bytes, copies the stated bytes to its start, sets the page to `PROT_READ`, and
returns its address.

**Output.** For each section the script prints the header line, runs the program in a subshell with its standard error dropped, and
prints `status {D}` with the subshell's exit status. The status is `status 0` after a normal end. The five headers, in order:

1. `== the lengths of an option and of a name`

2. `== the set and the timeout of a wait for a signal`

3. `== the header of a read of capabilities`

4. `== a vector of messages`

5. `== the usage of a thread`

The probe prints 54 lines: 5 headers, 44 checks and 5 status lines.

### The lengths of an option and of a name

Setup: a Unix stream socket pair `s` (`socketpair(AF_UNIX, SOCK_STREAM, 0)`). `len` is a `socklen_t` at the end of a mapping. `v` is
an `int` on the stack. `four` is a `socklen_t` on the stack.

| Line | Call and arguments | Answer |
|---|---|---|
| `getsockopt, the length at the end of a mapping: {RP}, type {D}, length {D}` | `v` = -1, `*len` = 4. `getsockopt(s[0], SOL_SOCKET, SO_TYPE, &v, len)`. Prints the result, `v` and `*len` | `ok, type 1, length 4` |
| `getsockopt, room for two bytes: {RP}, length {D}, the other bytes {kept/written}` | `*len` = 2, `v` = -1. The same call. `kept` when the high 16 bits of `v` are still `0xffff` | `ok`, the other bytes `kept`; the length is recorded |
| `getsockopt, a negative length: {RP}` | `*len` = `0xffffffff` (-1). The same call | `EINVAL` |
| `getsockopt, no length: {RP}` | The length pointer is NULL | `EFAULT` |
| `getsockopt, a length it may not write: {RP}` | The length pointer is a read-only page that holds 4. The value pointer is `&v` | `EFAULT` |
| `getsockopt, a value it may not write: {RP}` | The value pointer is a read-only page that holds the 4 bytes of `v`. The length pointer is `&four`, which holds 4 | `EFAULT` |
| `getsockopt, the error after a write to a closed peer: {RP}, {none/ERRNO}` | First: close `s[1]`, ignore `SIGPIPE`, write one byte `x` to `s[0]` and drop the result. Then `e` = -1, `four` = 4, `getsockopt(s[0], SOL_SOCKET, SO_ERROR, &e, &four)`. Prints the result, then `none` when `e` is 0, else the name of the errno `e` | recorded |

Then: a new Unix stream socket `b`, bound to the abstract name that is a NUL byte and the 8 bytes `callargs` (`sun_path` holds 9 bytes;
the address length is 11). `got` is a `struct sockaddr_un` (110 bytes) on the stack.

| Line | Call and arguments | Answer |
|---|---|---|
| `getsockname, the length at the end of a mapping: {RP}, length {D}, family {D}, name {text}` | `got` filled with `0xff`, `*len` = 110. `getsockname(b, &got, len)`. Prints the result, `*len`, `sun_family` and at most 8 characters from `sun_path + 1` | `ok, length 11, family 1, name callargs` |
| `getsockname, room for four bytes: {RP}, length {D}, the fifth byte {kept/written}` | `got` filled with `0xff`, `*len` = 4. The same call. `kept` when byte 4 of `got` is still `0xff` | `ok, length 11, the fifth byte kept` |
| `getsockname, a negative length: {RP}` | `*len` = `0xffffffff` | `EINVAL` |
| `getsockname, a length it may not write: {RP}` | `four` = 110. The length pointer is a read-only page that holds `four`. The name pointer is `&got` | `EFAULT` |
| `getsockname, a name it may not write: {RP}` | The name pointer is a read-only page that holds the first 8 bytes of `got`. The length pointer is `&four` | `EFAULT` |
| `getsockname, no length: {RP}` | The length pointer is NULL | `EFAULT` |
| `getpeername, no peer: {RP}` | `*len` = 110. `getpeername(b, &got, len)`: `b` is bound and not connected | recorded |
| `getpeername, a pair: {RP}, length {D}` | A second Unix stream socket pair `p`. `*len` = 110. `getpeername(p[0], &got, len)`. Prints the result and `*len` | recorded |

A short room is no error: the kernel writes what fits and answers the whole length of the name. A negative length is refused before
anything is written.

### The set and the timeout of a wait for a signal

Setup: `set` is an 8-byte signal set at the end of a mapping. `ts` is a `struct timespec` (16 bytes) at the end of another mapping.
The program blocks `SIGUSR1` and `SIGUSR2`. `*set` holds the bit of `SIGUSR1` alone (bit 9), `*ts` = `{0, 0}`. Each call is
`rt_sigtimedwait(set, info, timeout, sigsetsize)`.

| Line | Call and arguments | Answer |
|---|---|---|
| `rt_sigtimedwait, nothing pending: {RP}` | `rt_sigtimedwait(set, NULL, ts, 8)` | `EAGAIN` |
| `rt_sigtimedwait, one pending: {RP}, the signal {SIGUSR1/another}, from this process {yes/no}` | First `kill(getpid(), SIGUSR1)`. `info` is a zeroed `siginfo_t` on the stack. `rt_sigtimedwait(set, &info, ts, 8)`. `SIGUSR1` when the result is 10. `yes` when `info.si_pid` is the caller's process id | `ok, the signal SIGUSR1, from this process yes` |
| `rt_sigtimedwait, a timeout that is no time: {RP}` | `*ts` = `{0, 2000000000}`. `rt_sigtimedwait(set, NULL, ts, 8)` | `EINVAL` |
| `rt_sigtimedwait, 20 ms and nothing pending: {RP}` | `*ts` = `{0, 20000000}`. The same call | `EAGAIN` |
| `rt_sigtimedwait, a set of another size: {RP}` | `rt_sigtimedwait(set, NULL, ts, 4)` | `EINVAL` |
| `rt_sigtimedwait, no set: {RP}` | `rt_sigtimedwait(NULL, NULL, ts, 8)` | `EFAULT` |
| `rt_sigtimedwait, a record it may not write: {RP}` | First `kill(getpid(), SIGUSR2)`, `*set` = the bit of `SIGUSR2` alone (bit 11), `*ts` = `{0, 0}`. The `info` pointer is a read-only page that holds the first 8 bytes of `info`. `rt_sigtimedwait(set, that page, ts, 8)` | `EFAULT` |
| `rt_sigtimedwait, after it: {RP}` | `rt_sigtimedwait(set, NULL, ts, 8)` | `EAGAIN` |

The last two rows pin one rule: the wait takes the signal before it writes the record, so a record that cannot be written loses the
signal, and the next wait finds nothing.

### The header of a read of capabilities

Setup: the header is two 32-bit words, `{version, pid}`. `data` is an array of six 32-bit words on the stack. `h` is a header (8 bytes)
at the end of a mapping. `v` is one 32-bit word at the end of another mapping: a header at `v` has a version that can be read and a
`pid` word that cannot. Each call is `capget(header, data)`.

| Line | Call and arguments | Answer |
|---|---|---|
| `capget, the header at the end of a mapping: {RP}, the sixth word {kept/written}` | `*h` = `{0x20080522, 0}`, `data` filled with `0xff`. `capget(h, data)`. `kept` when `data[5]` is still `0xffffffff` | `ok, the sixth word written` |
| `capget, the first version: {RP}, the fourth word {kept/written}` | `*h` = `{0x19980330, 0}`, `data` filled with `0xff`. `capget(h, data)`. `kept` when `data[3]` is still `0xffffffff` | `ok, the fourth word kept` |
| `capget, a version with no thread behind it: {RP}` | `*v` = `0x20080522`. `capget(v, data)` | `EFAULT` |
| `capget, an unknown version with no thread behind it: {RP}, the version back {hex}` | `*v` = `0x1234`. `capget(v, data)`. Prints the result and `*v` in lowercase hexadecimal with no prefix | `EINVAL, the version back 20080522` |
| `capget, the same with no sets: {RP}, the version back {hex}` | `*v` = `0x1234`. `capget(v, NULL)` | `ok, the version back 20080522` |
| `capget, a negative thread: {RP}` | `*h` = `{0x20080522, -1}`. `capget(h, data)` | `EINVAL` |
| `capget, a thread that is none: {RP}` | `*h` = `{0x20080522, 0x3fffff}`. `capget(h, data)` | `ESRCH` |
| `capget, sets it may not write: {RP}` | `*h` = `{0x20080522, 0}`. The data pointer is a read-only page that holds the 24 bytes of `data` | `EFAULT` |
| `capget, no header: {RP}` | `capget(NULL, data)` | `EFAULT` |

The kernel reads the version first. For a version that it does not know, it writes its own version (`0x20080522`) back and answers
before it reads the `pid` word. For a version that it knows, it reads the `pid` word next. The first version has one word for each of
the three sets (12 bytes); the third has two (24 bytes).

### A vector of messages

Setup: a Unix datagram socket pair `s`. `out` holds the bytes `abc`. `in` is two buffers of 4 bytes. `m` is an array of two
`struct mmsghdr` (64 bytes each) at the end of a mapping: the second entry ends the mapping. `ts` is a `struct timespec` at the end of
another mapping.

| Line | Call and arguments | Answer |
|---|---|---|
| `sendmmsg, two messages: {result}, lengths {D} {D}` | `m` zeroed. Entry 0 has one buffer of 1 byte (`a`), entry 1 one buffer of 2 bytes (`bc`). `sendmmsg(s[0], m, 2, 0)`. Prints the result as a signed decimal (-1 for a failure) and the two `msg_len` fields | `2, lengths 1 2` |
| `recvmmsg, two messages: {result}, lengths {D} {D}, {text} {text}` | `m` and `in` zeroed. Each entry has one buffer of 4 bytes. `*ts` = `{1, 0}`. `recvmmsg(s[1], m, 2, MSG_DONTWAIT, ts)`. Prints the result, the two `msg_len` fields, at most 1 character of the first buffer and at most 2 of the second | `2, lengths 1 2, a bc` |
| `sendmmsg, a header with no room for its length: {RP}` | `last` is one `struct msghdr` (56 bytes) at the end of a mapping, zeroed, with one buffer of 1 byte (`a`). The `msg_len` field of its entry lies past the mapping. `sendmmsg(s[0], last, 1, 0)` | `EFAULT` |
| `the message went all the same: {result}` | `recv(s[1], 1 byte, MSG_DONTWAIT)`. Prints the result as a signed decimal | `1` |
| `recvmmsg, a timeout that is no time: {RP}` | `*ts` = `{0, 2000000000}`. `recvmmsg(s[1], m, 1, MSG_DONTWAIT, ts)` | `EINVAL` |
| `recvmmsg, nothing to receive: {RP}` | `recvmmsg(s[1], m, 1, MSG_DONTWAIT, NULL)` | `EAGAIN` |
| `sendmmsg, no vector: {RP}` | `sendmmsg(s[0], NULL, 1, 0)` | `EFAULT` |

The third and fourth rows pin one rule: the kernel sends a message before it writes the message's length, so a length that cannot be
written fails the call after the message went.

### The usage of a thread

Setup: `u` is a `struct rusage` (144 bytes) at the end of a mapping. The program first runs a loop of 20,000,000 additions, so its user
time is not zero.

| Line | Call and arguments | Answer |
|---|---|---|
| `getrusage of the thread, at the end of a mapping: {RP}, time {counted/none}, memory {counted/none}` | `getrusage(RUSAGE_THREAD, u)` (`RUSAGE_THREAD` is 1). `counted` for the time when `ru_utime.tv_sec + ru_utime.tv_usec` is above 0, and for the memory when `ru_maxrss` is above 0 | `ok, time counted, memory counted` |
| `getrusage of the process: {RP}, time {counted/none}` | `getrusage(RUSAGE_SELF, u)` (`RUSAGE_SELF` is 0) | `ok, time counted` |
| `getrusage, a record it may not write: {RP}` | `getrusage(RUSAGE_THREAD, a read-only page that holds the first 8 bytes of *u)` | `EFAULT` |
| `getrusage, a record with too little room: {RP}` | `getrusage(RUSAGE_THREAD, u + 8 bytes)`: the last 8 bytes of the record lie past the mapping | `EFAULT` |
| `getrusage, of nobody: {RP}` | `getrusage(7, u)` | `EINVAL` |

## waits-probe

| Field | Value |
|---|---|
| Runs as | uid 1000 |
| Modes | Native, then sentry |
| Compared by | Output |
| Needs | A C compiler in the image (`gcc`), a C library with `strerrorname_np`, and a hard limit of open files of 4,096 or more |
| Written as | A shell script that writes a C program to a new temporary directory, compiles it without optimization (`gcc -w -O0`), and runs it four times, once for each section. Its standard output is not buffered |

**Purpose.** The probe pins the arguments behind the pointers of `select`, `pselect6`, `poll`, `ppoll`, `sendmsg` and `recvmsg`: a set,
a timeout and a message header at the end of a mapping, a set longer than `FD_SETSIZE` bits, three sets at once, a set and an array
that the program may read and not write, the time left of a wait, and a `poll` and a `select` of 5 to 1,100 descriptors with a closed
one and a negative one among them. The C library's wrappers of `select` and `pselect` copy the timeout to their stack, so the probe
makes these calls raw. A sentry that reads a set or a header from an argument copy of a fixed length fails here if it has no second way
to read. A sentry that reports a count for a set or an array that it could not write fails here too.

**Setup.** The script removes its temporary directory at its end. If the compile fails, the script ends with status 1. The program
takes the section's name as its argument: `sets`, `readonly`, `many`, `messages`. It uses the **edge** helper of
[callargs-probe](#callargs-probe). A set is an array of bytes: the bit of descriptor `fd` is bit `fd % 8` of byte `fd / 8`.
`select(n, r, w, e, tv)` is the raw `select` call. `pselect6(n, r, w, e, ts)` is the raw `pselect6` call with a NULL sixth argument
(no signal mask).

**Output.** For each section the script prints the header line, runs the program in a subshell with its standard error dropped, and
prints `status {D}` with the subshell's exit status (`status 0` after a normal end). The subshells of the first and third sections set
`ulimit -n 4096` first. The four headers, in order:

1. `== sets and timeouts`

2. `== a set and an array that the program may not write`

3. `== many descriptors`

4. `== messages`

The probe prints 47 lines: 4 headers, 39 checks and 4 status lines.

### Sets and timeouts

Setup: a pipe `p`. `rs` is a set of 8 bytes at the end of a mapping. `tv` is a `struct timeval` (16 bytes) at the end of a second
mapping, and `ts` a `struct timespec` (16 bytes) at the end of a third. "The set `{D}`" in a line is the bit of `p[0]` after the call.

| Line | Call and arguments | Answer |
|---|---|---|
| `select, nothing to read: {result}, the set {D}` | `rs` zeroed, then the bit of `p[0]` set. `*tv` = `{0, 0}`. `select(p[0] + 1, rs, NULL, NULL, tv)`. Each `{result}` of this section is a signed decimal | `0, the set 0` |
| `select, a byte to read: {result}, the set {D}` | First write one byte `x` to `p[1]`. `rs` as before. The same call | `1, the set 1` |
| `pselect6, a byte to read: {result}, the set {D}` | `rs` as before, `*ts` = `{0, 0}`. `pselect6(p[0] + 1, rs, NULL, NULL, ts)` | `1, the set 1` |
| `select, three sets: {result}, read {D}{D} write {D}{D} exceptional {D}{D}` | Three sets of 8 bytes on the stack, each with the bits of `p[0]` and `p[1]`. `select(p[1] + 1, r, w, e, tv)`. Each pair of digits is the bit of `p[0]`, then the bit of `p[1]` | `2, read 10 write 01 exceptional 00` |
| `select, one set twice: {result}` | One set with the bits of `p[0]` and `p[1]`, given as the read set and as the write set. `select(p[1] + 1, r, r, NULL, tv)` | `2` |
| `select, 1,024 bits: {result}, the set {D}` | A set of 128 bytes at the end of a mapping, zeroed, with the bit of `p[0]`. `select(1024, set, NULL, NULL, tv)` | `1, the set 1` |
| `select, 1,088 bits: {result}, the set {D}{D}` | First `dup2(p[0], 1080)`. A set of 136 bytes at the end of a mapping, zeroed, with the bits of `p[0]` and of 1080. `select(1088, set, NULL, NULL, tv)`. The digits are the bit of `p[0]`, then the bit of 1080 | `2, the set 11` |
| `select, 50 ms and a byte to read: {result}, time left {in the timeout/not in it}` | `rs` zeroed with the bit of `p[0]`, `*tv` = `{0, 50000}`. `select(p[0] + 1, rs, NULL, NULL, tv)`. `in the timeout` when afterwards `tv_sec` is 0 and `tv_usec` is above 0 and at most 50000 | `1, time left in the timeout` |
| `pselect6, 20 ms and nothing to read: {result}, the set {D}, time left {D}.{9 digits}` | First read the byte from `p[0]`. `rs` zeroed with the bit of `p[0]`, `*ts` = `{0, 20000000}`. `pselect6(p[0] + 1, rs, NULL, NULL, ts)`. Prints `ts` afterwards as seconds, a dot and 9 digits of nanoseconds | `0, the set 0, time left 0.000000000` |

If the `dup2` fails, the program prints `dup2 to 1080: {ERRNO}` and ends with status 1.

The read end of the pipe reads, the write end writes, and nothing is exceptional. A wait that ends at once leaves most of its time in
the timeout; a wait that runs out leaves none. The kernel reads and writes sets up to the size of the caller's descriptor table, so a
set past 1,024 bits works.

### A set and an array that the program may not write

Setup: a pipe `p` with one byte `x` written to `p[1]`. One page of 4,096 bytes holds a set at its start, with the bit of `p[0]`, and
one `struct pollfd` at offset 1,024, `{fd p[0], events POLLIN}`. The program then sets the page to `PROT_READ`. The timeouts are on
the stack.

| Line | Call and arguments | Answer |
|---|---|---|
| `select, a set it may not write: {RP}` | `tv` = `{0, 0}`. `select(p[0] + 1, page, NULL, NULL, &tv)` | `EFAULT` |
| `select, the same with 50 ms: {RP}, time left {in the timeout/not in it}` | `tv` = `{0, 50000}`. The same call. The verdict as in the section above | `EFAULT, time left in the timeout` |
| `pselect6, a set it may not write: {RP}` | `ts` = `{0, 0}`. `pselect6(p[0] + 1, page, NULL, NULL, &ts)` | `EFAULT` |
| `poll, an array it may not write: {RP}` | Raw `poll(array, 1, 0)` | `EFAULT` |
| `poll, the same with 50 ms: {RP}` | Raw `poll(array, 1, 50)` | `EFAULT` |
| `ppoll, the same with 50 ms: {RP}, time left {in the timeout/not in it}` | `ts` = `{0, 50000000}`. Raw `ppoll(array, 1, &ts, NULL, 8)`. `in the timeout` when afterwards `tv_sec` is 0 and `tv_nsec` is above 0 and at most 50000000 | `EFAULT, time left in the timeout` |
| `the byte is still to read: {result}` | `read(p[0], 1 byte)`. Prints the result as a signed decimal | `1` |

The kernel writes the time left even when it could not write the answer, and then answers `EFAULT`. A sentry that writes the answer at
the thread's return must keep that order: the answer first, then the time left, then `EFAULT` if the answer did not land.

### Many descriptors

Setup: a pipe `p`. The program runs the three checks below for each count `n` of 4, 5, 256, 257 and 1,100, in this order. For one
count: `first` is 20 and `closed` is `first + n / 2` (integer division). The program duplicates `p[1]` onto each descriptor from `first`
to `first + n - 1` except `closed` (`dup2`). After the three checks it closes these duplicates.

| Line | Call and arguments | Answer |
|---|---|---|
| `poll of {n + 1}: {result}, writable {D}, not open {D}, no event {D}, other {D}, the closed one {not open/other}` | An array of `n + 1` entries: entry `i` below `n` is `{fd first + i, events POLLOUT, revents -1}`, and the last is `{fd -1, events POLLOUT, revents -1}`. Raw `poll(array, n + 1, 0)`. The four counts are the entries whose `revents` is exactly `POLLOUT`, exactly `POLLNVAL`, 0, and anything else. `not open` when the `revents` of entry `n / 2` is `POLLNVAL` | `{n}, writable {n - 1}, not open 1, no event 1, other 0, the closed one not open` |
| `select of {n - 1}: {result}, bits {D}` | A write set of 160 bytes, zeroed, with the bit of each of the `n - 1` open duplicates. `tv` = `{0, 0}`. `select(first + n, NULL, set, NULL, &tv)`. `bits` counts the bits of the set from 0 to `first + n - 1` after the call | `{n - 1}, bits {n - 1}` |
| `select with the closed one: {RP}` | The set that the call above left, with the bit of `closed` added. The same call | `EBADF` |

The 15 lines, in order:

| `n` | Lines |
|---|---|
| 4 | `poll of 5: 4, writable 3, not open 1, no event 1, other 0, the closed one not open`, `select of 3: 3, bits 3`, `select with the closed one: EBADF` |
| 5 | `poll of 6: 5, writable 4, not open 1, no event 1, other 0, the closed one not open`, `select of 4: 4, bits 4`, `select with the closed one: EBADF` |
| 256 | `poll of 257: 256, writable 255, not open 1, no event 1, other 0, the closed one not open`, `select of 255: 255, bits 255`, `select with the closed one: EBADF` |
| 257 | `poll of 258: 257, writable 256, not open 1, no event 1, other 0, the closed one not open`, `select of 256: 256, bits 256`, `select with the closed one: EBADF` |
| 1,100 | `poll of 1101: 1100, writable 1099, not open 1, no event 1, other 0, the closed one not open`, `select of 1099: 1099, bits 1099`, `select with the closed one: EBADF` |

If a `dup2` fails, the program prints `dup2 to {D}: {ERRNO}` and ends with status 1.

A `poll` counts a descriptor that is not open (`POLLNVAL`) and skips a negative one with no event. A `select` refuses a set that names
a descriptor that is not open. The counts lie on both sides of 4 and of 256: a sentry that looks many descriptors up together changes
its path at such bounds, and each path must answer as the lookup one by one does.

### Messages

Setup: a Unix stream socket pair `s`. `out` holds the 7 bytes `abcdefg`. `in` is a buffer of 8 bytes.

| Line | Call and arguments | Answer |
|---|---|---|
| `sendmsg, two buffers: {result}` | The C library's `sendmsg(s[0], &h, 0)`. The header `h` is on the stack: two buffers, the first 3 bytes of `out` and the next 4 | `7` |
| `recvmsg, two buffers: {result}, {text}, flags {D}` | `in` zeroed. The C library's `recvmsg(s[1], &g, 0)`: two buffers, the first 2 bytes of `in` and the next 5. Prints the result, at most 7 characters of `in`, and `msg_flags` | `7, abcdefg, flags 0` |
| `sendmsg, a header at the end of a mapping: {result}` | A `struct msghdr` (56 bytes) at the end of a mapping, zeroed, with one buffer of the 7 bytes of `out`. Raw `sendmsg(s[0], header, 0)` | `7` |
| `recvmsg, a header at the end of a mapping: {result}, {text}` | The same header, zeroed, with one buffer of 7 bytes of `in`; `in` zeroed. Raw `recvmsg(s[1], header, 0)` | `7, abcdefg` |
| `sendmsg, a descriptor: {result}` | A pipe `q`. A control buffer of `CMSG_SPACE(4)` bytes (24) with one message: level `SOL_SOCKET`, type `SCM_RIGHTS`, length `CMSG_LEN(4)` (20), the data `q[1]`. One buffer of 1 byte. The C library's `sendmsg(s[0], &m, 0)` | `1` |
| `recvmsg, a descriptor: {result}, control {D} bytes, a write through it {result}, read back {result} {char}` | The C library's `recvmsg(s[1], &m2, 0)` with one buffer of 1 byte and a control buffer of 24 bytes. The program takes the descriptor of the first control message if it is `SCM_RIGHTS`, writes one byte `z` through it, and reads one byte from `q[0]`. Prints the result, `msg_controllen` after the call, the result of the write (-1 with no descriptor), the result of the read, and the byte read (`-` for none) | `1`, then `a write through it 1, read back 1 z`; the control length is recorded |
| `sendmsg, no header: {RP}` | Raw `sendmsg(s[0], NULL, 0)` | `EFAULT` |
| `recvmsg, a header past the mapping: {RP}` | Raw `recvmsg(s[1], address, MSG_DONTWAIT)`, where the address is the first byte of a page with no access | `EFAULT` |

## fd-args-probe

| Field | Value |
|---|---|
| Runs as | uid 1000. The last check depends on it: the caller must lack `CAP_SYS_ADMIN` |
| Modes | Native, then sentry |
| Compared by | Output |
| Needs | `python3` in the image, `/dev/ptmx` and `/dev/pts` |
| Written as | A shell script that prints the header and runs one Python program. The program makes raw calls through the C library's `syscall`, and passes each integer argument as a 64-bit `long`, so a value above 32 bits reaches the kernel whole |

**Purpose.** The probe pins the argument checks of the calls on a descriptor that are not the data path: a descriptor of access mode 3
takes no lock, `F_DUPFD` looks the descriptor up before it reads its argument, `FIONREAD` on the kernel's own files, a sync of an
`O_PATH` descriptor, `getdents64` of a file that is no directory, the mask of `inotify_add_watch`, the order of `timerfd_settime`, the
name of `memfd_create`, and the terminal requests that answer with no job control. A sentry that serves these files from its own
tables must answer each as the guest kernel's file does.

**Output.** The first line is `== the descriptor and terminal argument checks`. The check lines follow in the order of the tables
below. The last line is `rc={D}`, the exit status of the program: `rc=0` after a normal end. The probe prints 32 lines: the header, 30
checks and the `rc` line.

**Setup.** `base` is a new directory `/tmp/fdargs-XXXXXXXX` (a unique suffix). `reg` is an empty regular file `reg` in it. The program
removes `base` at its end. Descriptor 400 is closed in every check that names it. The x86-64 call numbers: `open` 2, `ioctl` 16,
`fcntl` 72, `flock` 73, `fsync` 74, `fdatasync` 75, `getdents64` 217, `inotify_add_watch` 254, `timerfd_settime` 286, `inotify_init1`
294, `memfd_create` 319. A line's `{RP}` falls back to `E` and the decimal errno where Python has no name for it.

### Descriptors

| Line | Call and arguments | Answer |
|---|---|---|
| `open with access mode 3: {RP}` | `m3` = `open(reg, 3, 0)`: the access mode bits are both set | `ok` |
| `flock on an access mode 3 descriptor: {RP}` | `flock(m3, LOCK_EX)` (`LOCK_EX` is 2) | `EBADF` |
| `F_SETLK read lock on access mode 3: {RP}` | `fcntl(m3, F_SETLK, &lock)` (`F_SETLK` is 6). The `struct flock` is `{l_type F_RDLCK (0), l_whence 0, l_start 0, l_len 0, l_pid 0}` | `EBADF` |
| `F_SETLK write lock on access mode 3: {RP}` | The same with `l_type` `F_WRLCK` (1). Then close `m3` | `EBADF` |
| `F_DUPFD of a closed descriptor, huge arg: {RP}` | `fcntl(400, F_DUPFD, 0x100000000)` (`F_DUPFD` is 0) | `EBADF` |
| `F_DUPFD, an arg whose low half is zero: {RP}` | `fcntl(1, F_DUPFD, 0x100000000)`. The argument is an `int`, so it is 0 and the call duplicates descriptor 1. The program closes the duplicate | `ok` |
| `FIONREAD of /dev/null: {ERRNO/D}` | `open("/dev/null", O_RDONLY)`, then `ioctl(fd, FIONREAD, &n)` (`FIONREAD` is `0x541B`). Prints the errno's name for a failure, else the `int` `n`. One `n`, 0 at first, serves the five `FIONREAD` checks | `ENOTTY` |
| `FIONREAD of /dev/zero: {ERRNO/D}` | The same on `/dev/zero`, open `O_RDONLY` | `ENOTTY` |
| `FIONREAD of /dev/full: {ERRNO/D}` | The same on `/dev/full`, open `O_WRONLY` (1) | `ENOTTY` |
| `FIONREAD of /proc/self/status: {ERRNO/D}` | The same on `/proc/self/status`, open `O_RDONLY` | recorded. A regular file answers its size less its position, as an `int` |
| `FIONREAD of a directory: {RP}` | `open(base, O_DIRECTORY)` (`0o200000`), then the same `ioctl` | recorded |
| `fsync of an O_PATH descriptor: {RP}` | `open(reg, O_PATH)` (`0o10000000`), then `fsync(fd)` | `EBADF` |
| `fdatasync of an O_PATH descriptor: {RP}` | `fdatasync` of the same descriptor | `EBADF` |
| `fsync of /dev/null: {RP}` | `open("/dev/null", O_RDWR)`, then `fsync(fd)`: a file with no sync operation | `EINVAL` |
| `getdents64 of a regular file, count 0: {RP}` | `open(reg, O_RDONLY)`, then `getdents64(fd, a buffer of 1,024 bytes, 0)` | `ENOTDIR` |
| `getdents64 of a regular file, a count: {RP}` | `getdents64(fd, the buffer, 1024)` | `ENOTDIR` |
| `inotify_add_watch, empty mask: {RP}` | `ifd` = `inotify_init1(0)`. `inotify_add_watch(ifd, base, 0)` | `EINVAL` |
| `inotify_add_watch, IN_MASK_ADD\|IN_MASK_CREATE: {RP}` | `inotify_add_watch(ifd, base, 0x20000000 \| 0x10000000)` | `EINVAL` |
| `timerfd_settime of a closed fd, NULL new: {RP}` | `timerfd_settime(400, 0, NULL, NULL)` | `EFAULT` |
| `timerfd_settime of a closed fd, a bad flag: {RP}` | `timerfd_settime(400, 0x8, &good, NULL)`. `good` is a `struct itimerspec` of zeros | `EINVAL` |
| `timerfd_settime of a closed fd, an invalid time: {RP}` | `timerfd_settime(400, 0, &bad, NULL)`. `bad` has the interval `{0, 0}` and the value `{0, 2000000000}` | `EINVAL` |
| `memfd_create of a 250-byte name: {RP}` | `memfd_create(250 bytes "a", 0)`. The program closes a descriptor that it gets | `EINVAL` |
| `memfd_create of a short name: {RP}` | `memfd_create("probe", 0)` | `ok` |

The order of each call is the point of three groups. `F_DUPFD` answers `EBADF` for a closed descriptor before it looks at an argument
that is out of range. `getdents64` answers `ENOTDIR` whatever the count. `timerfd_settime` copies the new time (`EFAULT`) and checks
the time and the flags (`EINVAL`) before it looks the descriptor up, so none of its three lines is `EBADF`. `inotify_add_watch` checks
the mask before it walks the path. The longest name of a memfd is 249 bytes.

### Terminals

Setup: `mfd` = `open("/dev/ptmx", O_RDWR | O_NOCTTY)` (flags `2 | 0o400`). If this open fails, the program prints the one line
`open /dev/ptmx: {ERRNO}` in place of the first five rows. `ioctl(mfd, TIOCGPTN, &number)` (`0x80045430`) gives the slave's path,
`/dev/pts/{number}`.

| Line | Call and arguments | Answer |
|---|---|---|
| `slave open while the pty is locked: {RP}` | `open(slave, O_RDWR \| O_NOCTTY)`: a new pty is locked | `EIO` |
| `TIOCSPTLCK with a NULL pointer: {RP}` | `ioctl(mfd, TIOCSPTLCK, NULL)` (`0x40045431`) | `EFAULT` |
| `slave open after the unlock: {RP}` | First `ioctl(mfd, TIOCSPTLCK, &zero)` with an `int` 0. Then `sfd` = `open(slave, O_RDWR \| O_NOCTTY)` | `ok` |
| `TIOCGPTPEER access mode: {O_RDONLY/O_RDWR/D}` | `peer` = `ioctl(mfd, TIOCGPTPEER, 0o400)` (`TIOCGPTPEER` is `0x5441`; the argument is `O_NOCTTY` with the access mode `O_RDONLY`). Then `fcntl(peer, F_GETFL, 0) & 3` (`F_GETFL` is 3): `O_RDONLY` for 0, `O_RDWR` for 2, else the number. If the `ioctl` fails, the line is `TIOCGPTPEER: {ERRNO}` | `O_RDONLY` |
| `TIOCGPTPEER through a slave: {RP}` | `ioctl(sfd, TIOCGPTPEER, O_RDWR \| O_NOCTTY)`: only a master has a peer. Then close `sfd` and `mfd` | `EIO` |
| `TIOCSPGRP on /dev/null: {RP}` | `open("/dev/null", O_RDONLY)`, then `ioctl(fd, TIOCSPGRP, &group)` (`0x5410`) with the caller's own process group | `ENOTTY` |
| `TIOCSCTTY through a write-only descriptor: {RP}` | The program flushes its output and opens a second pty as above, unlocked. A child (`fork`) calls `setsid`, opens the slave with `O_WRONLY \| O_NOCTTY` (`1 \| 0o400`), and calls `ioctl(fd, TIOCSCTTY, 0)` (`0x540E`). The child prints the line and ends; the parent waits for it | `EPERM` |

`TIOCGPTPEER` opens the slave with the access mode that its argument gives; a sentry that opens it to read and write whatever is asked
prints `O_RDWR`. A session leader with no controlling terminal may take one through a descriptor that does not read only with
`CAP_SYS_ADMIN`; the probe's user has none, so the answer is `EPERM`.

## path-args-probe

| Field | Value |
|---|---|
| Runs as | root (`user=root`). The census of a tenant with no root does not run it |
| Modes | Native, then sentry |
| Compared by | Output |
| Needs | `python3` in the image; the right to make a mount namespace and to mount in it; the ids 65534 for the child that drops its rights |
| Written as | A shell script that prints the header and runs one Python program. The program makes raw calls through the C library's `syscall`, and passes each integer argument as a 64-bit `long` |

**Purpose.** The probe pins the argument checks of the path calls: the flag bits that `open` drops and `openat2` refuses, the rules of
`O_TMPFILE` and of `O_DIRECTORY|O_CREAT` before the lookup, the int-wide size of `readlink` and the empty name on an `O_PATH`
descriptor, the bounds and the flags of an extended attribute's name, a trailing slash after a file, a NULL path to the stat calls, a
`truncate` of a file that is not regular, and the order of a create on a read-only mount (`EEXIST` and `ENOENT` before `EROFS`). A
sentry that walks a path before it checks the flags, or that reads a 64-bit register where the kernel reads an `int`, fails here.

**Output.** The first line is `== the path calls' argument checks`. The check lines follow in the order of the tables below. The last
line is `rc={D}`: `rc=0` after a normal end. The probe prints 36 lines: the header, 34 checks and the `rc` line.

**Setup.** `base` is a new directory `/tmp/path-XXXXXXXX` (a unique suffix) of mode 0777. `reg` is an empty file `reg` in it, mode
0666. `now` is an empty file `now` in it, mode 0644, owned by root: others may read it and not write it. The program removes `base` at
its end. The x86-64 call numbers: `open` 2, `truncate` 76, `setxattr` 188, `getxattr` 191, `newfstatat` 262, `readlinkat` 267, `statx`
332, `openat2` 437. `AT_FDCWD` is -100. Each `open` below is `open(path, flags, 0o644)`; the program closes a descriptor that it gets.

The flag values: `O_WRONLY` 1, `O_RDWR` 2, `O_CREAT` `0o100`, `O_EXCL` `0o200`, `O_DIRECTORY` `0o200000`, `O_NOFOLLOW` `0o400000`,
`O_PATH` `0o10000000`, `__O_TMPFILE` `0o20000000`, and `O_TMPFILE` is `__O_TMPFILE | O_DIRECTORY`. `UNKNOWN` is `0x80000000`, a bit that
no open flag uses.

### Flags, sizes and names

| Line | Call and arguments | Answer |
|---|---|---|
| `open of an unknown flag bit: {RP}` | `open(reg, O_WRONLY \| UNKNOWN)` | `ok`: `open` drops the bit |
| `openat2 of a known flag: {RP}` | `openat2(AT_FDCWD, reg, &how, 24)`. `how` is three 64-bit words, `{flags O_RDONLY, mode 0, resolve 0}` | `ok` |
| `openat2 of an unknown flag bit: {RP}` | The same with the flags `O_RDONLY \| UNKNOWN` | `EINVAL` |
| `O_DIRECTORY\|O_CREAT: {RP}` | `open(base + "/nd", O_DIRECTORY \| O_CREAT \| O_WRONLY)` | `EINVAL` |
| `O_TMPFILE\|O_RDONLY (no write): {RP}` | `open(base, O_TMPFILE \| O_RDONLY)` | `EINVAL` |
| `O_TMPFILE\|O_CREAT: {RP}` | `open(base, O_TMPFILE \| O_CREAT \| O_WRONLY)` | `EINVAL` |
| `__O_TMPFILE without O_DIRECTORY: {RP}` | `open(base, __O_TMPFILE \| O_WRONLY)` | `EINVAL` |
| `O_TMPFILE\|O_WRONLY on a writable dir: {RP}` | `open(base, O_TMPFILE \| O_WRONLY)` | `ok` |
| `readlink, size with a high half set: {D}` | `link` is a symbolic link `lnk` in `base` whose target is the ten characters `"0123456789"`. `readlinkat(AT_FDCWD, link, a buffer of 64 bytes, 0x100000005)`. Prints the result as a signed decimal. The size is an `int`: 5 | `5` |
| `readlink, size that is zero as an int: {RP}` | The same with the size `0x100000000` | `EINVAL` |
| `readlinkat of an O_PATH symlink, empty name: {D}` | `lfd` = `open(link, O_PATH \| O_NOFOLLOW, 0)`. `readlinkat(lfd, "", the buffer, 64)`. Prints the result as a signed decimal | `10` |
| `getxattr, empty name, file present: {RP}` | `getxattr(reg, "", NULL, 0)` | `ERANGE` |
| `getxattr, a 256-byte name, file present: {RP}` | `getxattr(reg, name, NULL, 0)`. The name is `user.` and 251 bytes `a` | `ERANGE` |
| `getxattr, a valid unset name: {RP}` | `getxattr(reg, "user.none", NULL, 0)` | recorded |
| `setxattr, empty name, missing path: {RP}` | `setxattr("/no/such/p", "", "v", 1, 0)` | `ERANGE` |
| `setxattr, a 256-byte name, missing path: {RP}` | `setxattr("/no/such/p", the 256-byte name, "v", 1, 0)` | `ERANGE` |
| `setxattr, a bad flag, missing path: {RP}` | `setxattr("/no/such/p", "user.x", "v", 1, 0x4)` | `EINVAL` |
| `open("/dev/null/"): {RP}` | `open("/dev/null/", O_RDONLY)` | `ENOTDIR` |
| `open("/proc/self/status/"): {RP}` | `open("/proc/self/status/", O_RDONLY)` | `ENOTDIR` |
| `newfstatat, NULL path with AT_EMPTY_PATH: {RP}` | `rfd` = `open(reg, O_RDONLY, 0)`. `newfstatat(rfd, NULL, a buffer of 256 bytes, AT_EMPTY_PATH)` (`0x1000`) | `ok` |
| `newfstatat of a sync-type flag: {RP}` | `newfstatat(AT_FDCWD, reg, the buffer, AT_STATX_FORCE_SYNC)` (`0x2000`) | `ok` |
| `statx, NULL path, no AT_EMPTY_PATH: {RP}` | `statx(AT_FDCWD, NULL, 0, 0x7ff, the buffer)` (the mask is `STATX_BASIC_STATS`) | recorded |
| `truncate of /dev/null: {RP}` | `truncate("/dev/null", 0)` | `EINVAL` |
| `truncate of /dev/ptmx: {RP}` | `truncate("/dev/ptmx", 0)` | `EINVAL` |
| `truncate of /proc: {RP}` | `truncate("/proc", 0)` | recorded |

The longest name of an extended attribute is 255 bytes. The kernel reads the flags and the name of a `setxattr` before it looks the
path up, so a missing path does not answer `ENOENT` here. A `truncate` of a file that is not regular opens nothing: a sentry that opens
the file to truncate it makes a terminal pair for `/dev/ptmx`.

### A create on a read-only mount

Setup, with no result checked: `unshare(CLONE_NEWNS)`; `mount(NULL, "/", NULL, MS_REC | MS_PRIVATE, NULL)`; the directories `src` and
`ro` in `base`, and an empty file `f` in `src`; `mount(src, ro, NULL, MS_BIND, NULL)`; `mount(NULL, ro, NULL, MS_BIND | MS_REMOUNT | MS_RDONLY, NULL)`. The flag values: `MS_RDONLY` 1, `MS_REMOUNT` 32, `MS_BIND` 4,096, `MS_REC` 16,384, `MS_PRIVATE` 262,144.

| Line | Call and arguments | Answer |
|---|---|---|
| `ro open O_CREAT\|O_EXCL of a name that exists: {RP}` | `open(ro + "/f", O_CREAT \| O_EXCL \| O_WRONLY)` | `EEXIST` |
| `ro open O_CREAT in a missing directory: {RP}` | `open(ro + "/none/x", O_CREAT \| O_WRONLY)` | `ENOENT` |
| `ro open O_CREAT of an absent last name: {RP}` | `open(ro + "/new", O_CREAT \| O_WRONLY)` | `EROFS` |
| `ro open for writing of a file that exists: {RP}` | `open(ro + "/f", O_WRONLY)` | recorded |
| `ro open for reading: {RP}` | `open(ro + "/f", O_RDONLY)` | recorded |
| `ro open O_CREAT for reading of a name that exists: {RP}` | `open(ro + "/f", O_CREAT \| O_RDONLY)` | recorded |

### A caller who may not write the file

Setup: the program flushes its output. A child (`fork`) drops to an unprivileged identity: `setgroups` of no group, `setgid(65534)`,
`setuid(65534)`. The child prints the three lines and ends; the parent waits for it.

| Line | Call and arguments | Answer |
|---|---|---|
| `truncate of a readable /proc file, len -1: {RP}` | `truncate("/proc/self/status", -1)` | `EINVAL` |
| `truncate of a readable /proc file, len 0: {RP}` | `truncate("/proc/self/status", 0)` | `EACCES` |
| `truncate of a file with no write, len 0: {RP}` | `truncate(now, 0)` | `EACCES` |

`truncate` checks a negative length and the right to write before the limit of the file size, so a caller who may only read gets
`EINVAL` or `EACCES`.

## rw-args-probe

| Field | Value |
|---|---|
| Runs as | uid 1000. No line depends on the user |
| Modes | Native, then sentry |
| Compared by | Output |
| Needs | `python3` in the image with `ctypes`, `pty` and `select`; `/dev/zero`, `/dev/null`, `/dev/full`, `/dev/ptmx` and `/dev/pts`; `mktemp` |
| Written as | A shell script that makes a temporary directory with `mktemp -d`, gives it to one Python program as its argument, prints `rc={D}` with the program's exit status, and removes the directory. The program makes raw calls through the C library's `syscall` and passes each integer argument as a 64-bit `long`; a few rows use Python's own calls, which the row names |

**Purpose.** The probe pins the argument checks of the read and write family: the cut of a transfer at `MAX_RW_COUNT`, a count whose
sign bit is set, an `O_PATH` descriptor and a descriptor of access mode 3 under every I/O call, a vector of no bytes to a datagram
socket, the order of the offset check and the kind check of the vectored calls, the width of `copy_file_range`'s flags, the inputs
and the outputs that `sendfile` and `splice` take, the bytes that `splice` leaves in its input, and `RLIMIT_FSIZE` beside the
refusals of `copy_file_range`. A sentry that copies an input itself and loses what its output did not take fails here; so does a
sentry that serves its own files of `/proc` through a splice that the guest kernel's file does not have.

**Output.** The probe prints no header line. The check lines follow in the order of the tables below, then `rc={D}`: `rc=0` after a
normal end. The probe prints 70 lines: 69 checks and the `rc` line. A line is its label, a colon, one space and its verdict.

**Setup.** `d` is the temporary directory. `B` is a buffer of 64 bytes, and `iov` one `struct iovec` (16 bytes: the base, then the
length) that each row sets. The x86-64 call numbers: `read` 0, `write` 1, `open` 2, `lseek` 8, `pread64` 17, `pwrite64` 18, `writev`
20, `recvfrom` 45, `sendfile` 40, `socketpair` 53, `splice` 275, `timerfd_create` 283, `signalfd4` 289, `eventfd2` 290,
`epoll_create1` 291, `pipe2` 293, `inotify_init1` 294, `preadv` 295, `pwritev` 296, `memfd_create` 319, `copy_file_range` 326,
`preadv2` 327, `pwritev2` 328, `openat` 257. Flag values: `O_PATH` 0x200000, `MSG_DONTWAIT` 0x40, `RWF_HIPRI` 1,
`SPLICE_F_NONBLOCK` 2. `MAX_RW_COUNT` is 0x7FFFF000 (2,147,479,552): `INT_MAX` cut to a page.

### A transfer that the sentry serves itself

`z` is `open("/dev/zero", O_RDWR)`. The guest kernel's checks of a transfer come before the device's own read or write.

| Line | Call and arguments | Answer |
|---|---|---|
| `write of /dev/zero cut at MAX_RW_COUNT: {N}` | `write(z, B, 0x100000000)` | The line reads `write of /dev/zero cut at MAX_RW_COUNT: 2147479552`: the kernel cuts the count at `MAX_RW_COUNT` before the device's write |
| `read of /dev/zero, count sign bit set: {RP}` | `read(z, B, -1)` | `EINVAL`: a count whose sign bit is set is refused before the transfer |
| `read of /dev/zero into an unmapped buffer: {RP}` | `read(z, NULL, 16)` | `EFAULT` |

### Descriptors that read and write nothing

`d/opath` and `d/mode3` are empty files that the program makes with Python's `open(path, "w")`. One `iov` of 1 byte at `B`.

| Line | Call and arguments | Answer |
|---|---|---|
| `O_PATH open: {RP}` | `openat(AT_FDCWD, d/opath, O_PATH)` | `ok` |
| `read of an O_PATH descriptor: {RP}` | `read(pf, B, 1)` | `EBADF` |
| `write of an O_PATH descriptor: {RP}` | `write(pf, B, 1)` | `EBADF` |
| `lseek of an O_PATH descriptor: {RP}` | `lseek(pf, 0, SEEK_SET)` | `EBADF` |
| `pread of an O_PATH descriptor: {RP}` | `pread64(pf, B, 1, 0)` | `EBADF` |
| `preadv of an O_PATH descriptor: {RP}` | `preadv(pf, iov, 1, 0, 0)` | `EBADF` |
| `open with access mode 3: {RP}` | `openat(AT_FDCWD, d/mode3, 3)`: the access mode bits hold 3, neither read nor write | `ok`: the owner may read and write the file, so the open succeeds and the two rows below have a descriptor |
| `read of an access-mode-3 descriptor: {RP}` | `read(f3, B, 1)` | `EBADF` |
| `write of an access-mode-3 descriptor: {RP}` | `write(f3, B, 1)` | `EBADF` |

### A vector of no bytes, and the order of the vectored calls

| Line | Call and arguments | Answer |
|---|---|---|
| `writev of 0 bytes to a datagram socket: {RP}` | `socketpair(AF_UNIX, SOCK_DGRAM, 0)`; `iov` of 0 bytes; `writev(sv[0], iov, 1)` | `ok`: the socket's write returns 0 for no bytes and sends no datagram |
| `the datagram socket peer then reads: {RP}` | `recvfrom(sv[1], B, 16, MSG_DONTWAIT, NULL, NULL)` | `EAGAIN`: no datagram of 0 bytes waits |
| `preadv of a pipe at offset -1: {RP}` | `pipe2` with flags 0; `iov` of 1 byte; `preadv(p[0], iov, 1, 0xFFFFFFFF, 0xFFFFFFFF)`: the low and the high half of the offset -1 | `EINVAL`: the offset check comes before the kind check |
| `preadv of a pipe at offset 0: {RP}` | `preadv(p[0], iov, 1, 0, 0)` | `ESPIPE` |
| `pwritev of a pipe at offset -1: {RP}` | `pwritev(p[1], iov, 1, 0xFFFFFFFF, 0xFFFFFFFF)` | `EINVAL` |
| `pwritev of a pipe at offset 0: {RP}` | `pwritev(p[1], iov, 1, 0, 0)` | `ESPIPE` |
| `preadv2 of a zero total, RWF_HIPRI: {RP}` | `openat(AT_FDCWD, d/v, O_RDWR + O_CREAT + O_TRUNC, 0644)`; `iov` of 0 bytes; `preadv2(fd, iov, 1, 0, 0, RWF_HIPRI)` | `ok` |
| `preadv2 of a zero total, unknown flag: {RP}` | `preadv2(fd, iov, 1, 0, 0, 0x40000000)` | `ok`: a total of 0 returns 0 before the kernel reads the flags |
| `pwritev2 of a zero total, unknown flag: {RP}` | `pwritev2(fd, iov, 1, 0, 0, 0x40000000)` | `ok` |

### The flags of copy_file_range, and lseek

`d/src` holds the 7 bytes `content`; `d/dst` is empty. Both offsets point at a 64-bit 0.

| Line | Call and arguments | Answer |
|---|---|---|
| `copy_file_range with a high-bit flag: {N}` | `copy_file_range(s, &0, t, &0, 7, 0x100000000)` | `7`: the flags are an `unsigned int`, so bit 32 is dropped and the copy runs |
| `copy_file_range with flag bit 1: {RP}` | The offsets set to 0 again; `copy_file_range(s, &0, t, &0, 7, 1)` | `EINVAL`: no flag is defined |
| `lseek of /dev/zero with whence 99: {RP}` | `lseek(z, 0, 99)`, then a close of `z` | `EINVAL`: a whence past `SEEK_MAX` |
| `lseek of a signalfd: {RP}` | `signalfd4(-1, an empty set of 8 bytes, 8, 0)`; `lseek(sfd, 0, SEEK_SET)` | `ok` |
| `lseek of an epoll descriptor: {RP}` | `epoll_create1(0)`; `lseek(epfd, 0, SEEK_SET)` | `ok` |
| `pread of an eventfd: {RP}` | `eventfd2(0, 0)`; `pread64(ev, B, 8, 0)` | `ESPIPE` |
| `pread of a timerfd: {RP}` | `timerfd_create(CLOCK_MONOTONIC, 0)`; `pread64(tf, B, 8, 0)` | `ESPIPE` |
| `pread of an inotify descriptor: {RP}` | `inotify_init1(0)`; `pread64(ino, B, 16, 0)` | `ESPIPE` |

### The inputs of sendfile

Setup: a Unix stream pair from Python's `socket.socketpair`, whose second end sends `abcd`; `/dev/zero` open to read; a terminal
pair from Python's `pty.openpty`, whose master gets `line` and a newline; a pipe whose write end is non-blocking; `d/sendfile-in`
with the 4 bytes `0123`, open to read; `d/sendfile-out`, made with mode 0600 and open to write. Each `sendfile` passes a null offset
and a count of 4. The rows run for the socket's first end, the terminal's slave and `/dev/zero`, each first into the pipe, then into
the file.

| Line | Call and arguments | Answer |
|---|---|---|
| `sendfile of a socket into a pipe: {N}` | `sendfile(pipe, socket, NULL, 4)` | Native: recorded, a count of bytes (the socket holds 4). Sentry: `EINVAL`. A known difference |
| `sendfile of a socket into a file: {RP}` | `sendfile(file, socket, NULL, 4)` | `EINVAL` |
| `sendfile of a terminal into a pipe: {N}` | `sendfile(pipe, slave, NULL, 4)` | Native: recorded, a count of bytes (the slave holds a line of 5 bytes). Sentry: `EINVAL`. A known difference |
| `sendfile of a terminal into a file: {RP}` | `sendfile(file, slave, NULL, 4)` | `EINVAL` |
| `sendfile of /dev/zero into a pipe: {N}` | `sendfile(pipe, zero, NULL, 4)` | Native: recorded, a count of bytes. Sentry: `EINVAL`. A known difference |
| `sendfile of /dev/zero into a file: {RP}` | `sendfile(file, zero, NULL, 4)` | Native: `ok`. Sentry: `EINVAL`. A known difference |
| `sendfile of a regular file into a pipe: {N}` | `sendfile(pipe, d/sendfile-in, NULL, 4)` | `4` |

**The known difference.** The sentry takes a regular file alone as the input of `sendfile`, and answers `EINVAL` for every other
input before it reads a byte. It copies such an input itself, and a byte that it read from a socket or a terminal and that a short or
full pipe did not take could go back nowhere. The guest kernel splices any of these inputs into a pipe, and `/dev/zero`, an input
that seeks, into a file. The four lines match the expression of `rw-args-probe` in
[census/known-differences.tsv](census/known-differences.tsv).

### The bytes that splice leaves in its input

| Line | Call and arguments | Answer |
|---|---|---|
| `splice of a terminal into a full pipe: {RP}` | A new terminal pair, both ends non-blocking. The master writes `abc` and a newline; the program waits up to 5 s for the slave to be readable (`select`). A full pipe: both ends non-blocking, 16 writes of 4,096 bytes `x`. `splice(slave, NULL, pipe_w, NULL, 64, SPLICE_F_NONBLOCK)` | `EAGAIN` |
| `the terminal then reads its line: {kept/lost}` | `read(slave, 64)`; `kept` where it returns exactly `abc` and a newline. The full pipe is closed | `kept`: the line stays for the terminal's next read |
| `splice of a master into a pipe with room for a page: {RP}` | The program reads the master until it is empty (the echo of the line). The slave writes 6,000 bytes `d`; the program waits up to 5 s for the master. A pipe with 15 writes of 4,096 bytes, so one page is free. `splice(master, NULL, pipe_w, NULL, 65536, SPLICE_F_NONBLOCK)` | `ok` |
| `the bytes of the slave after it: {all there/lost}` | The program counts the bytes `d` in the pipe, then reads the master until it holds no more or 5 s pass without data, and counts its bytes `d` too, until the two counts reach 6,000. `all there` where the sum is 6,000 | `all there`: the master gives the pipe what fits and keeps the rest |
| `splice of /dev/null into a pipe: {RP}` | A new pipe. `splice(null, NULL, pipe_w, NULL, 64, SPLICE_F_NONBLOCK)`; `null` is `/dev/null` open to read | `EINVAL`: the file has no splice of its own |
| `splice of /proc/self/mem into a pipe: {RP}` | The same with `/proc/self/mem` open to read | `EINVAL` |
| `splice of a signalfd into a pipe: {RP}` | The program blocks `SIGUSR1` (`pthread_sigmask`), sends it to itself with `kill`, and opens `signalfd4(-1, a set of SIGUSR1 alone, 8, 0)`. The same splice from it | `EINVAL` |
| `the signal of the signalfd after it: {pending/gone}` | `SIGUSR1` in `sigpending()` | `pending`: the refused splice took no signal. The program then takes the signal with `sigtimedwait` and a timeout of 0 |
| `sendfile of /proc/self/mem into a pipe: {RP}` | `sendfile(pipe_w, mem, NULL, 64)` | `EINVAL` |

### The files of /proc as an input and as an output

A new blocking pipe. For each file of the first table, in order, the program opens it to read (a failed open prints
`open <path>: {E}` and the file's rows do not print), makes the two calls with a count of 16, and closes it. The rows of a file
are, in order, `splice of <path> into a pipe: {RP}` (`splice(f, NULL, pipe_w, NULL, 16, SPLICE_F_NONBLOCK)`) and `sendfile of <path> into a pipe: {RP}` (`sendfile(pipe_w, f, NULL, 16)`).

| Path | `splice` | `sendfile` |
|---|---|---|
| `/proc/self/status` | `EINVAL` | `EINVAL`, then the row `sendfile of no bytes of /proc/self/status into a pipe: {N}` (a count of 0), whose answer is `0` |
| `/proc/self/net/dev` | `EINVAL` | `EINVAL` |
| `/proc/swaps` | `EINVAL` | `EINVAL` |
| `/proc/self/mountinfo` | `ok` | `ok` |
| `/proc/version` | `ok` | `ok` |
| `/proc/sys/kernel/hostname` | `ok` | `ok` |

In the guest kernel 6.18 no file of a process's directory of `/proc` gives a splice to read but its mount tables (`mounts`,
`mountinfo`, `mountstats`). Its `net` files, `/proc/swaps`, `/proc/modules` and `/proc/pressure` have none either. `/proc/version`
has one, and so has each setting of `/proc/sys` and of `/sys`. Where the file has none, both calls answer `EINVAL` before any byte.
A count of 0 answers 0 before that check. A sentry that serves these files itself keeps the same list.

| Line | Call and arguments | Answer |
|---|---|---|
| `splice of a pipe into /proc/self/comm: {RP}` | A new pipe, its read end non-blocking, that holds `box`. `/proc/self/comm` open to write. `splice(pipe_r, NULL, comm, NULL, 3, SPLICE_F_NONBLOCK)` | `EINVAL`: no file of `/proc` outside `/proc/sys` takes a splice to write |
| `the pipe's bytes after it: {kept/lost}` | `read(pipe_r, 64)`; `kept` where it returns `box` | `kept` |
| `sendfile of a regular file into /proc/self/comm: {RP}` | `d/sendfile-src`, made with mode 0600, holds the 8 bytes of the 64-bit 1 (little-endian). An offset `at` of 0. `sendfile(comm, src, &at, 8)` | `EINVAL` |
| `sendfile of a regular file into /dev/full: {RP}` | `/dev/full` open to write; `at` set to 0; `sendfile(full, src, &at, 8)` | `EINVAL`: the device takes no splice to write, so the call fails before the device's `ENOSPC` |
| `sendfile of a regular file into an eventfd: {RP}` | `eventfd2(0, O_NONBLOCK)`; `at` set to 0; `sendfile(ev, src, &at, 8)` | `EINVAL` |
| `the eventfd's count after it: {D}` | `read(ev, 8)` as a little-endian count; `0` where it answers `EAGAIN` | `0` |

### The file size limit

The program flushes its output, makes a pipe and forks. The child installs a handler of `SIGXFSZ` that sets a flag, sets
`RLIMIT_FSIZE` to 4,096 bytes (soft and hard), makes the five checks, writes the five lines into the pipe and ends with `_exit(0)`.
The parent reads the pipe to its end, waits for the child and prints the lines. So the child's own output never meets its lowered
limit. A line is `<label>: {RP} {SIGXFSZ/no-signal}`; the flag is cleared before each call.

| Line | Call and arguments | Answer |
|---|---|---|
| `memfd write past RLIMIT_FSIZE: {RP} {SIGXFSZ/no-signal}` | `memfd_create("rlim", 0)`; `pwrite64(mf, B, 1, 4096)` | `EFBIG SIGXFSZ` |
| `empty write at RLIMIT_FSIZE: {RP} {SIGXFSZ/no-signal}` | `pwrite64(mf, B, 0, 4096)` | `ok no-signal`: a write of no bytes checks no limit |
| `copy_file_range across file systems at RLIMIT_FSIZE: {RP} {SIGXFSZ/no-signal}` | `d/lim` made with `O_RDWR + O_CREAT + O_TRUNC`, mode 0644. `copy_file_range(mf, &0, lim, &4096, 1, 0)` | `EXDEV no-signal`: a copy between two file systems is refused before the limit |
| `copy_file_range whose offsets wrap at RLIMIT_FSIZE: {RP} {SIGXFSZ/no-signal}` | `d/lim2` made the same way. `copy_file_range(lim, &1, lim2, &4096, -1, 0)`: a length of 2^64 - 1 | `EOVERFLOW no-signal`: an offset that wraps is refused before the limit |
| `copy_file_range within one file system at RLIMIT_FSIZE: {RP} {SIGXFSZ/no-signal}` | `copy_file_range(lim, &0, lim2, &4096, 1, 0)` | `EFBIG SIGXFSZ`: the limit's own answer |

The workload's temporary directory lies in `/tmp`, a tmpfs, and a memory file lies on the kernel's internal tmpfs: two superblocks,
so the third check is a copy between two file systems.
