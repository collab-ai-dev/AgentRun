# Census probes: subsystem arguments

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The eight census workloads that hold the argument checks of the IPC, memory, signal, wait and time, process, socket, mount and keyring calls to the guest kernel's answers (`ipc-args-probe`, `mem-args-probe`, `sig-args-probe`, `time-args-probe`, `proc-args-probe`, `net-args-probe`, `mount-args-probe`, `keyring-rules-probe`): every line each one prints, the call behind the line and its answer |
| Owner area | sentry |
| Depends on | [sentry/census-probes.md](census-probes.md), [sentry/gates.md](gates.md#the-census), [census/workloads.tsv](census/workloads.tsv), [census/known-differences.tsv](census/known-differences.tsv) |

A program can give a call an argument that no correct program gives: a count whose upper half is set, a flag that the call does not
know, a size past a bound, a bad pointer beside a bad length. The guest kernel fixes an answer for each one: an errno, the order of
two checks, the width at which it reads a register. A program that tests for that answer fails on a sentry that answers otherwise,
and a bound that the sentry lacks can reach state.

The eight workloads of this page hold those answers for the calls outside the file and path families. Each check makes one call
with one refused or edge argument and prints one line. All eight compare their output, so a line holds a verdict, an errno's name
or a fixed count, and never an address, a process id or a time. [census-probes.md](census-probes.md) states how the census runs a
workload and how the gate compares two runs ([gates.md](gates.md#the-census)).

The rule that decides an answer: a check that the guest kernel makes is the sentry's, with the kernel's errno and in the kernel's
order. Six lines of three workloads differ by design. Each has an entry of
[census/known-differences.tsv](census/known-differences.tsv), and its section gives both answers and the reason.

## Notation

- **E** is the name of an errno (`EINVAL`), as Python's `errno.errorcode` gives it.

- **RP** is `ok` for a result that is not negative, else **E**.

- **N** is the decimal result where it is not negative, else **E**.

- **B** is `True` or `False`, a Python boolean.

- **A line** is its label, a colon, one space and its verdict. The Line column gives the label with its colon and the form of the
verdict. A workload prints its lines in the order of its tables and flushes each one.

- **The Answer column** gives what the guest kernel (Linux 6.18, x86-64) answers to the workload's user, and so what both runs
print. Where the sentry answers otherwise by design, the cell gives both answers.

- **A raw call** goes through the C library's `syscall` function with the call's x86-64 number. Each integer argument is a 64-bit
value, and a byte string is a pointer to its bytes with a NUL after them. No wrapper of the C library changes an argument, so the
kernel reads each register at its own width. Every call of this page is a raw call unless its row names the C library's wrapper.

- **A child** is a process that the probe forks for one check. The probe flushes its output, forks, and waits; the child makes the
check, flushes, and ends with `_exit(0)`. A check that changes a namespace, a capability or a filter runs in a child, so the next
check starts from the state before it.

- `2^32` is 4,294,967,296. An argument of `2^32 + n` sets bit 32 of the register beside the value `n`. A page is 4,096 bytes.

- Flag lists use `+` between flags. `NULL` is a pointer argument of 0. A mode is octal.

- `<pid>` is the probe's process id in decimal.

Each workload is a shell script that gives a Python 3 program to `python3` on its standard input. The program loads the C library
with `ctypes` and reads `errno` after each call. An equivalent program in any language is free as long as the lines are the same.

## ipc-args-probe

| Field | Value |
|---|---|
| Runs as | uid 1000 |
| Modes | native, then sentry |
| Compared by | every output line |
| Needs | `python3` with `ctypes`. No network, no second mount |
| Written as | A Python program of raw calls. It prints no header line and no `rc=` line |

**Purpose.** The probe pins the argument checks of System V IPC and of the POSIX message queue calls: the type of a copying
receive, the width and the bound of `semop`'s count, the width and the bound of a message's priority, an attach address that rounds
to 0, the names of a queue, the bits of an index that count, and the order of the size check and the access check of an existing key.

**Setup.** The program keeps a buffer `B` of 512 bytes for every answer that a call writes. Each group below makes its own object
and removes it. Where the call that makes the object fails, the group prints no line, unless its row says otherwise.

### The checks

| Line | Call and arguments | Answer |
|---|---|---|
| `msgrcv MSG_COPY type -1:` RP | `msgget(IPC_PRIVATE, IPC_CREAT + 0600)`. `msgsnd(q, m, 8, IPC_NOWAIT)`: `m` is a buffer of 64 zero bytes whose first 8 bytes hold the type 1. Then `msgrcv(q, B, 64, -1, MSG_COPY + IPC_NOWAIT)`, then `msgctl(q, IPC_RMID)`. Where `msgget` fails, the line holds its errno | `ENOMSG`. With `MSG_COPY` the type is the index of a message, and no message has index -1. A sentry that copies message 0 prints `ok` |
| `semop nsops 100000:` RP | `semget(IPC_PRIVATE, 2, IPC_CREAT + 0600)`, then `semop(s, NULL, 100000)` | `E2BIG`. The count passes `SEMOPM` (500), and the kernel checks it before it reads the pointer |
| `semop nsops 2^32:` RP | `semop(s, NULL, 2^32)`, then `semctl(s, 0, IPC_RMID)` | `EINVAL`. The count is an `unsigned int`: its low half is 0, a count below 1. A sentry that reads 64 bits prints `E2BIG` |
| `mq_timedsend prio 2^32:` RP | `mq_open("/sentry-ipargs-<pid>", O_CREAT + O_RDWR, 0600, attr)`: `attr` is a buffer of 64 zero bytes with `mq_maxmsg` 10 (the 8 bytes at offset 8) and `mq_msgsize` 64 (at offset 16). Where the open fails, the line holds the open's errno and the next two lines do not print. Else `mq_timedsend(q, msg, 1, 2^32, NULL)`: `msg` is a buffer of 8 bytes that starts with `x` | `EACCES`, the open's errno: see "The queue names" below. Where the queue opens: `ok`, since the priority is an `unsigned int` and its low half is 0 |
| `mq_timedsend prio 32768:` RP | `mq_timedsend(q, msg, 1, 32768, NULL)` | Not printed: see below. Where the queue opens: `EINVAL`, since 32,768 is `MQ_PRIO_MAX`, the first priority that the kernel refuses |
| `mq_timedsend prio 5:` RP | `mq_timedsend(q, msg, 1, 5, NULL)`, then a close of `q` and `mq_unlink` of the name | Not printed: see below. Where the queue opens: `ok` |
| `mq_open maxmsg 0:` RP | `mq_open("/sentry-ipargs-bad-<pid>", O_CREAT + O_RDWR, 0600, zero)`: `zero` is a buffer of 64 zero bytes, so `mq_maxmsg` is 0. A queue that opens is closed and unlinked | `EACCES`: see below. With a name of no slash: `EINVAL`, before the kernel makes a queue |
| `mq_unlink missing:` RP | `mq_unlink("/sentry-ipargs-none-<pid>")` | `EACCES`: see below. With a name of no slash: `ENOENT` |
| `mq_unlink empty:` RP | `mq_unlink("")` | `ENOENT`. The kernel refuses an empty name before any lookup |
| `mq_open empty:` RP | `mq_open("", O_RDWR, 0, NULL)` | `ENOENT` |
| `shmat SHM_RND addr 0x10:` RP | `shmget(IPC_PRIVATE, 4096, IPC_CREAT + 0600)`, then `shmat(id, 0x10, SHM_RND)`. An attach that succeeds is detached with `shmdt`. Then `shmctl(id, IPC_RMID)` | `EPERM`. The address rounds down to 0 and stays a fixed address, and the guest kernel refuses this user a fixed mapping at 0. A sentry that picks an address for a rounded 0 prints `ok` |
| `SHM_STAT index:` `ok` or **E** | `t = shmget(IPC_PRIVATE, 4096, IPC_CREAT + 0600)`, then `shmctl(t & 0x7FFF, SHM_STAT, B)`. The verdict is `ok` where the result equals `t`, else the errno's name (`0` where the call answers another id) | `ok`. The low 15 bits of an id are its index |
| `SHM_STAT index +2^15:` `same` or **E** | `shmctl((t & 0x7FFF) + 0x8000, SHM_STAT, B)`, then `shmctl(t, IPC_RMID)`. The verdict is `same` where the result equals `t`, else as the row above | `same`. The kernel masks an index to its low 15 bits. A sentry that refuses the upper bit prints `EINVAL` |
| `shmget larger size, no access:` RP | The key is `0x5E000000` with the low 16 bits of the probe's pid in its low 16 bits. The probe first removes a segment of that key that an earlier run left (`shmget(key, 1, 0)`, then `IPC_RMID`). `shmget(key, 4096, IPC_CREAT + 0000)` makes a segment of mode 0. Then `shmget(key, 8192, 0600)` | `EINVAL`. The size check of an existing key runs before its access check |
| `shmget right size, no access:` RP | `shmget(key, 4096, 0600)`, then `shmctl(id, IPC_RMID)` | `EACCES`. The owner of a segment of mode 0 has no access without `CAP_IPC_OWNER` |
| `semget more nsems, no access:` RP | The key is `0x5E100000` with the low 16 bits of the pid, cleaned first in the same way (`semget(key, 1, 0)`, then `semctl(id, 0, IPC_RMID)`). `semget(key, 2, IPC_CREAT + 0000)`, then `semget(key, 5, 0600)` | `EINVAL`. The count check of an existing key runs before its access check |
| `semget right nsems, no access:` RP | `semget(key, 2, 0600)`, then `semctl(id, 0, IPC_RMID)` | `EACCES` |

Flag values: `IPC_CREAT` is 01000, `IPC_NOWAIT` 04000, `MSG_COPY` 040000 and `SHM_RND` 020000 (octal); `IPC_RMID` is 0 and `SHM_STAT` 13.

### The queue names

The probe gives each queue name to the raw call **with** its leading `/`. The C library's `mq_open` and `mq_unlink` remove that
slash before the call; a raw call does not. The kernel looks the name up as one name of the queue directory, and that lookup refuses
a name that holds a `/` with `EACCES`, before the kernel reads the attributes. Three effects follow:

1. The open of the first queue fails. The probe prints `mq_timedsend prio 2^32: EACCES`, and the lines `mq_timedsend prio 32768` and
`mq_timedsend prio 5` do not print. The workload prints 15 lines.

2. `mq_open maxmsg 0` prints `EACCES`, not the `EINVAL` of its attribute.

3. `mq_unlink missing` prints `EACCES`, not `ENOENT`.

So these five rows hold the name check of a queue, and the sentry must make that check before the attribute check and before the
lookup. They do not hold the priority's width or its bound: a unit test of the sentry must hold those. An equivalent probe must pass
the slash, or five of its lines differ from the lines of this page.

### What the user decides

The probe has no branch on its user. Four answers are those of a caller with no capability: the `EPERM` of the attach at 0, and
the `EACCES` of the two keys of mode 0. The census runs the probe as uid 1000 in both of its forms.

## mem-args-probe

| Field | Value |
|---|---|
| Runs as | uid 1000 |
| Modes | native, then sentry |
| Compared by | every output line |
| Needs | `python3` with `ctypes`, `mktemp`, `/dev/zero`, `/proc/self/maps`. No network, no second mount |
| Written as | A Python program of raw calls, which takes the workload's temporary directory as its one argument. The script then prints `rc=` and the program's exit status |

**Purpose.** The probe pins the argument checks of the address-space calls: a mapping that grows down on a file or as a shared
mapping, the bits of the mapping type, a shared mapping of a file that is open for reading alone, the order of `madvise`'s checks,
the two special protection bits, a protection key with no length, the width of three flag arguments, and a node count whose
rounding wraps. No line prints the address of a mapping.

**Setup.**

1. The script makes a directory `<d>` with `mktemp -d` and removes it at its exit.

2. The program maps a scratch range `a` of 16 pages: `mmap(NULL, 16 pages, PROT_READ + PROT_WRITE, MAP_PRIVATE + MAP_ANONYMOUS, -1, 0)`.

3. It opens `<d>/file` with `openat(AT_FDCWD, path, O_RDWR + O_CREAT + O_TRUNC, 0644)` and writes one page of zero bytes to it.

A row marked **M** prints `ok` where `mmap` does not answer -1, else the errno's name, and unmaps one page of a mapping that
succeeded.

### The checks

| Line | Call and arguments | Answer |
|---|---|---|
| `mmap MAP_GROWSDOWN of a file:` M | `mmap(NULL, 1 page, PROT_READ, MAP_PRIVATE + MAP_GROWSDOWN, fd, 0)` on the file of step 3 | `EINVAL` |
| `mmap MAP_GROWSDOWN shared anonymous:` M | `mmap(NULL, 1 page, PROT_READ + PROT_WRITE, MAP_SHARED + MAP_ANONYMOUS + MAP_GROWSDOWN, -1, 0)` | `EINVAL` |
| `mmap with bad MAP_TYPE bits:` M | `mmap(NULL, 1 page, PROT_READ, MAP_ANONYMOUS + 0x4, -1, 0)`: the type bits are 0x4, neither shared nor private | `EINVAL`. Every bit of the type counts |
| `mmap of read-only /dev/zero then mprotect PROT_WRITE:` RP | `openat(AT_FDCWD, "/dev/zero", O_RDONLY)`, then `m = mmap(NULL, 1 page, PROT_READ, MAP_SHARED, zf, 0)`. Where the mapping fails, the line holds its errno. Else `mprotect(m, 1 page, PROT_READ + PROT_WRITE)`, then `munmap`. The probe then closes `zf` | `EACCES`. A shared mapping of a file that is not open for writing can never gain write. A sentry that takes `/dev/zero` as anonymous memory and skips the file's checks prints `ok` |
| `madvise of a zero length with a bad advice:` RP | `madvise(a, 0, 9999)` | `EINVAL`. The kernel checks the advice before it returns 0 for no length |
| `madvise MADV_HWPOISON without privilege:` RP | `madvise(a, 1 page, 100)` (`MADV_HWPOISON`) | `EINVAL`. The guest kernel is built without memory failure handling, so it does not know the advice. `EPERM` is the answer of a kernel that has it |
| `madvise MADV_HWPOISON of a zero length:` RP | `madvise(a, 0, 100)` | `EINVAL`, for the same reason |
| `mprotect PROT_GROWSDOWN on the stack:` RP | The probe reads `/proc/self/maps` for the first line that ends with `[stack]` and takes its end address. `mprotect(end - 1 page, 1 page, PROT_READ + PROT_WRITE + PROT_GROWSDOWN)`: the top page of the stack, with the protection it has. With no such line the probe prints `mprotect PROT_GROWSDOWN on the stack: no-stack` | `ok`. The flag takes the change down to the start of the stack's mapping |
| `mprotect PROT_SEM:` RP | `mprotect(a, 1 page, PROT_READ + PROT_WRITE + PROT_SEM)`; `PROT_SEM` is 0x8 | `ok`. The bit means nothing on x86-64 and the kernel takes it |
| `pkey_mprotect of a zero length, unallocated key:` RP | `pkey_mprotect(a, 0, PROT_READ, 5)`: key 5 is not allocated | `ok`. The kernel returns 0 for no length before it reads the key |
| `msync MS_SYNC with a high bit in flags:` RP | `msync(a, 1 page, MS_SYNC + 2^32)`; `MS_SYNC` is 4 | `ok`. The flags are an `int`: the upper half is dropped and `MS_SYNC` stands |
| `msync with an invalid flag:` RP | `msync(a, 1 page, 0x8)` | `EINVAL` |
| `mlock2 with an invalid flag:` RP | `mlock2(a, 1 page, 0x8)` | `EINVAL` |
| `mlockall with an invalid flag:` RP | `mlockall(0x8)` | `EINVAL` |
| `get_mempolicy with an overflowing maxnode:` RP | `get_mempolicy(&policy, mask, -1, 0, 0)`: `policy` is an `int`, `mask` a buffer of 64 bytes, and the count of nodes is the register's greatest value | `ok`. The kernel rounds the count up to whole words; the rounding wraps to no word, so the kernel writes no byte of the mask. A sentry that refuses the count prints `EINVAL`, and one that sizes a buffer from it must not wrap |

After the last check the probe unmaps `a` and closes the file. The script's last line is `rc=0`.

Flag values: `PROT_GROWSDOWN` is 0x01000000, `MAP_GROWSDOWN` 0x0100, `MAP_SHARED` 1, `MAP_PRIVATE` 2, `MAP_ANONYMOUS` 0x20.

### What the user decides

The probe has no branch on its user, and no row needs a capability: the guest kernel answers `EINVAL` to the poison advice before it
looks at the caller. The census runs the probe as uid 1000 in both of its forms.

## sig-args-probe

| Field | Value |
|---|---|
| Runs as | uid 1000 |
| Modes | native, then sentry |
| Compared by | every output line |
| Needs | `python3` with `ctypes` and threads. No network, no second mount |
| Written as | A Python program of raw calls with unbuffered output, under a shell that ends at the first failed command. It holds the call numbers of x86-64 and of aarch64; on another machine it prints `unsupported arch <machine>` and ends with status 0. It prints no `rc=` line |

**Purpose.** The probe pins the checks of the signal, futex and robust-list calls that have one fixed answer: an action that
ignores a signal drops the signal from the pending set; `sigaltstack` takes `SS_ONSTACK` as a mode and keeps `SS_AUTODISARM`; a
futex call refuses an unaligned address, an empty bitset and a clock flag on a wake; `rt_sigqueueinfo` compares the id of the calling
**thread**; `rt_sigpending` refuses a set larger than the kernel's; `get_robust_list` reports the size of a list head. Another
workload of the census holds the delivery of signals and the frame of a handler, which depend on timing.

**Setup.** None. The first section blocks `SIGUSR1` and sets its action to ignore, and both stay so for the rest of the run: the
fourth section relies on them, so that a signal the probe queues to itself is discarded.

### `== an action that ignores a signal drops it`

The probe prints the header, then makes these calls in order: `rt_sigprocmask(SIG_BLOCK, set, NULL, 8)` with a set of 8 bytes that
holds `SIGUSR1` alone; `kill(own pid, SIGUSR1)` through the C library; `rt_sigpending(p, 8)`; `rt_sigaction(SIGUSR1, act, NULL, 8)`,
where `act` is 32 bytes of four 64-bit words: the handler 1 (`SIG_IGN`), then flags 0, restorer 0 and mask 0; `rt_sigpending(p, 8)`.

| Line | Call and arguments | Answer |
|---|---|---|
| `pending after send:` B `after SIG_IGN:` B | The first **B** is the bit of `SIGUSR1` in the first `rt_sigpending` answer, the second the same bit in the second answer. One line, its parts joined by one space | `pending after send: True after SIG_IGN: False`. The kernel takes an ignored signal out of every queue when the action is set. A sentry that leaves it pending prints `True` twice |

### `== sigaltstack modes`

A `stack_t` is 24 bytes: the address (8 bytes), the flags (4 bytes, then 4 of padding) and the size (8 bytes). `mem` is a buffer of
65,536 bytes.

| Line | Call and arguments | Answer |
|---|---|---|
| `SS_ONSTACK accepted:` RP | `sigaltstack({mem, SS_ONSTACK, 65536}, NULL)`; `SS_ONSTACK` is 1 | `ok`. The kernel takes the flag as a mode on input |
| `SS_AUTODISARM read back:` B | `sigaltstack({mem, SS_AUTODISARM, 65536}, NULL)`, then `sigaltstack(NULL, old)`. **B** is the bit `SS_AUTODISARM` (0x80000000) of the flags in `old`. Then `sigaltstack({NULL, SS_DISABLE, 0}, NULL)` | `True` |

### `== futex argument checks`

`w` is the address of a buffer of 8 bytes. Each call has six arguments; the last three are 0.

| Line | Call and arguments | Answer |
|---|---|---|
| `futex unaligned address:` RP | `futex(w + 1, FUTEX_WAKE, 1, 0, 0, 0)`; `FUTEX_WAKE` is 1 | `EINVAL` |
| `futex WAKE_BITSET bitset 0:` RP | `futex(w, FUTEX_WAKE_BITSET, 1, 0, 0, 0)`; `FUTEX_WAKE_BITSET` is 10, and the bitset, the sixth argument, is 0 | `EINVAL` |
| `futex CLOCK_REALTIME on FUTEX_WAKE:` RP | `futex(w, FUTEX_WAKE + FUTEX_CLOCK_REALTIME, 1, 0, 0, 0)`; `FUTEX_CLOCK_REALTIME` is 256 | `ENOSYS`. The clock flag belongs to the waits with a bitset alone |

### `== rt_sigqueueinfo compares the caller thread`

The `siginfo` is 128 zero bytes with three `int`s at its start: the signal `SIGUSR1`, an errno of 0 and the code 0 (`SI_USER`, a code
that the kernel sets).

| Line | Call and arguments | Answer |
|---|---|---|
| `rt_sigqueueinfo from the leader, si_code 0:` RP | `rt_sigqueueinfo(own pid, SIGUSR1, info)` from the first thread | `ok`. The caller names its own id, so it may give a kernel code; the blocked and ignored signal is discarded |
| `rt_sigqueueinfo from a non-leader thread, si_code 0:` RP | The same call from a second thread, which the probe starts and joins | `EPERM`. The kernel compares the pid argument with the id of the calling thread, not of its process. A sentry that compares the process id prints `ok`, and so lets a thread forge a kernel code against its own process |

### `== rt_sigpending and get_robust_list sizes`

| Line | Call and arguments | Answer |
|---|---|---|
| `rt_sigpending sigsetsize 16:` RP | `rt_sigpending(buf, 16)`; `buf` is 16 bytes | `EINVAL`. A size above 8 is refused |
| `rt_sigpending sigsetsize 8:` RP | `rt_sigpending(buf, 8)` | `ok` |
| `get_robust_list length:` N | `get_robust_list(0, &head, &len)` for the calling thread. The verdict is the value of `len`, or the errno's name | `24`, the size of a robust list head |

### What the user decides

The probe has no branch on its user and no row needs a capability. The census runs it as uid 1000 in both of its forms.

## time-args-probe

| Field | Value |
|---|---|
| Runs as | uid 1000 |
| Modes | native, then sentry |
| Compared by | every output line |
| Needs | `python3` with `ctypes`, `/dev/null`. No network, no second mount |
| Written as | A Python program of raw calls. It prints no header line and no `rc=` line |

**Purpose.** The probe pins the argument checks of the wait, scheduling, timer and asynchronous I/O calls: the width of the counts of
`select`, `pselect6` and `poll`, the width and the rule of the sizes of `sched_getaffinity` and `sched_getattr`, the priority bounds
of `SCHED_EXT`, an invalid interval of `setitimer`, a clock that `clock_nanosleep` does not have, an invalid time of `timer_settime`,
a priority class that `io_submit` refuses, and the bits that `EPOLLEXCLUSIVE` excludes.

**Setup.** None. A time below is a pair of 64-bit words `{seconds, fraction}`.

### The checks

| Line | Call and arguments | Answer |
|---|---|---|
| `select nfds 2^21:` N | `select(2^21, NULL, NULL, NULL, &tv)` with `tv` `{0, 0}` | `0`. The kernel cuts a count past the caller's descriptor table to the table's size and reads no set. The sentry must cut the count in the same way before any bound of its own; a sentry that refuses the count prints `EINVAL` |
| `pselect6 nfds 2^21:` N | `pselect6(2^21, NULL, NULL, NULL, &ts, NULL)` with `ts` `{0, 0}` | `0` |
| `poll nfds 2^32:` N | `poll(NULL, 2^32, 0)` | `0`. The count is an `unsigned int`: its low half is 0. A sentry that reads 64 bits prints `EINVAL` |
| `sched_getaffinity len 1025 bad pid:` RP | `sched_getaffinity(999999, 1025, mask)`; `mask` is a buffer of 256 bytes | `EINVAL`. A size that is no multiple of 8 is refused before the lookup of the thread, which would answer `ESRCH` |
| `sched_getaffinity len 2^32\|1025:` RP | `sched_getaffinity(0, 2^32 + 1025, mask)` | `EINVAL` |
| `sched_getaffinity len 128:` RP | `sched_getaffinity(0, 128, mask)` | `ok` |
| `sched_getattr size 48:` RP | `sched_getattr(0, attr, 48, 0)`; `attr` is a buffer of 256 bytes. 48 is the size of the first version of the structure | `ok` |
| `sched_getattr size 2^32\|48:` RP | `sched_getattr(0, attr, 2^32 + 48, 0)` | `ok`. The size is an `unsigned int`. A sentry that reads 64 bits prints `EINVAL` or `E2BIG` |
| `sched_getattr size 0:` RP | `sched_getattr(0, attr, 0, 0)` | `EINVAL`. A size below the first version is refused |
| `sched_get_priority_max(7):` N | `sched_get_priority_max(7)`; 7 is `SCHED_EXT` | `0`. A kernel from 6.12 on knows the policy |
| `sched_get_priority_min(7):` N | `sched_get_priority_min(7)` | `0` |
| `setitimer interval {-1,0}:` RP | `setitimer(ITIMER_REAL, &v, NULL)` with the interval `{-1, 0}` and the value `{0, 0}` | `EINVAL`. The kernel checks both times first, also where the call arms no timer |
| `setitimer interval usec 1e6:` RP | `setitimer(ITIMER_REAL, &v, NULL)` with the interval `{0, 1000000}` and the value `{0, 0}` | `EINVAL`. A fraction of 1,000,000 microseconds is out of range |
| `clock_nanosleep clock -1:` RP | `clock_nanosleep(-1, 0, &t, NULL)` with `t` `{0, 0}` | `EINVAL`. The clock is checked, and the sleep of no time does not answer first |
| `clock_nanosleep clock 42:` RP | `clock_nanosleep(42, 0, &t, NULL)` | `EINVAL` |
| `timer_settime nsec 1e9:` RP | `timer_create(CLOCK_MONOTONIC, NULL, &id)`. Where it fails, the line holds its errno and the next line does not print. Else `timer_settime(id, 0, &spec, NULL)` with the interval `{0, 0}` and the value `{0, 1,000,000,000}` | `EINVAL`. A fraction of a whole second is out of range, and the kernel checks the time before anything else |
| `timer_settime sec -1:` RP | `timer_settime(id, 0, &spec, NULL)` with the interval `{0, 0}` and the value `{-1, 0}`, then `timer_delete(id)` | `EINVAL` |
| `io_submit bad aio_reqprio:` `submitted` or **E** | `io_setup(1, &ctx)`. Where it fails, the line holds its errno. Else the probe opens `/dev/null` for reading and fills a request of 64 zero bytes: `aio_lio_opcode` 0 (a read, 2 bytes at offset 16), `aio_reqprio` 0x8000 (2 bytes at offset 18), `aio_fildes` (4 bytes at offset 20), `aio_buf` the address of 8 bytes (offset 24), `aio_nbytes` 1 (offset 32) and `aio_flags` 2, `IOCB_FLAG_IOPRIO` (4 bytes at offset 56). `io_submit(ctx, 1, &pointer)`, then a close and `io_destroy(ctx)`. The verdict is `submitted` where the result is not negative | `EINVAL`. With the flag, `aio_reqprio` is an I/O priority; its class, the top 3 bits, is 4, and the kernel has no such class |
| `epoll_ctl EXCLUSIVE\|ONESHOT add:` RP | `epoll_create1(0)` and a pipe. Where `epoll_create1` fails, this line and the next do not print. `epoll_ctl(ep, EPOLL_CTL_ADD, r, &ev)`: `r` is the pipe's read end and `ev` a packed event of 12 bytes whose events are `EPOLLEXCLUSIVE + EPOLLONESHOT` (bits 28 and 30) | `EINVAL`. An exclusive interest takes only its own set of bits, on any kind of file |
| `epoll_ctl EXCLUSIVE mod:` RP | `epoll_ctl(ep, EPOLL_CTL_ADD, r, &ev)` with events `EPOLLIN`, which succeeds; then `epoll_ctl(ep, EPOLL_CTL_MOD, r, &ev)` with events `EPOLLEXCLUSIVE + EPOLLIN`. The probe then closes `ep` and the pipe | `EINVAL`. A change cannot make an interest exclusive |

The labels of four lines hold a `|` character: `sched_getaffinity len 2^32|1025`, `sched_getattr size 2^32|48`,
`epoll_ctl EXCLUSIVE|ONESHOT add`. The table escapes it.

### What the user decides

The probe has no branch on its user and no row needs a capability. The census runs it as uid 1000 in both of its forms.
[census/known-differences.tsv](census/known-differences.tsv) holds no entry for it: the sentry's own bound of a `select` count, 2^20
descriptors, applies after the cut to the table, so no table that a default guest allows reaches it.

## proc-args-probe

| Field | Value |
|---|---|
| Runs as | uid 1000. Five answers are those of a caller with no capability |
| Modes | native, then sentry |
| Compared by | every output line |
| Needs | `python3` with `ctypes`; a guest kernel that lets a user make a user namespace. No network, no second mount |
| Written as | A Python program of raw calls, given to `python3` on its standard input. It prints no header line and no `rc=` line |

**Purpose.** The probe pins the argument checks of the process and identity calls: the capability bits past the last one, the order
of `setgroups`'s checks, the bytes past `clone3`'s structure and its size, two of `clone`'s flags, the secure bits, the width of three
arguments (`pidfd_getfd`'s flags, `seccomp`'s operation, `sethostname`'s length), the order of `seccomp`'s and `syslog`'s checks, the
bytes of a host name, the bits that `personality` keeps, and the depth of nested user namespaces.

**Setup.** A buffer `BUF` of 16,384 bytes, zeroed where a row says so, and a word `W` of 8 bytes. The x86-64 call numbers: `clone`
56, `uname` 63, `syslog` 103, `setgroups` 116, `capget` 125, `capset` 126, `personality` 135, `prctl` 157, `sethostname` 170,
`unshare` 272, `seccomp` 317, `pidfd_open` 434, `clone3` 435, `pidfd_getfd` 438. A seccomp program is a `struct sock_fprog` of 16
bytes (a 16-bit count, then a pointer at offset 8) over instructions of 8 bytes; **ALLOW** is the one instruction `BPF_RET + BPF_K`
(0x06) with `k` 0x7FFF0000 (`SECCOMP_RET_ALLOW`).

| Line | Call and arguments | Answer |
|---|---|---|
| `capset unknown bits:` RP | In a child. `capget` with the header `{0x20080522, 0}` (version 3, pid 0) into 24 bytes of data; then bit 31 of each high word (offsets 12, 16 and 20: the effective, permitted and inheritable sets of capability 63) set; then `capset` with the same header and data | `ok`. The kernel masks the bits past the last capability and takes the call |
| `setgroups bad size unpriv:` RP | `setgroups(0x7FFFFFFF, W)` | `EPERM`. The right to set groups is checked before the size and the list |
| `setgroups null list unpriv:` RP | `setgroups(1, NULL)` | `EPERM` |
| `clone3 trailing nonzero:` RP | `BUF` zeroed; `exit_signal` (offset 32) is `SIGCHLD` (17); the byte at offset 88, past the 88 bytes of `struct clone_args`, is 1. `clone3(BUF, 96)` | `E2BIG`. A byte past the structure that the kernel knows must be 0 |
| `clone3 over a page:` RP | The byte at offset 88 set to 0 again. `clone3(BUF, 8192)` | `E2BIG`. A size past a page is refused |
| `clone3 pidfd==parent_tid:` RP | `BUF` zeroed; `flags` (offset 0) `CLONE_PIDFD + CLONE_PARENT_SETTID` (0x1000 + 0x100000); `pidfd` (offset 8) and `parent_tid` (offset 24) both the address of `W`. `clone3(BUF, 88)` | `EINVAL`. The kernel refuses one address for both answers |
| `clone CLONE_PTRACE:` RP | The program flushes its output. `clone(CLONE_PTRACE + SIGCHLD, 0, 0, 0, 0)`. The child ends at once with `_exit(0)`; the parent waits for it with `__WALL` (0x40000000) and prints `ok`, or the errno where the call fails | `ok` |
| `clone exit signal 100:` RP | The same with flags 100: an exit signal past the last signal, 64 | Native: `ok`. Sentry: `EINVAL`. A known difference, below |
| `prctl securebits unknown bit:` RP | `prctl(PR_SET_SECUREBITS (28), 1 << 16, 0, 0, 0)` | `EINVAL`. An unknown bit is refused before the capability check |
| `prctl securebits valid bit unpriv:` RP | `prctl(PR_SET_SECUREBITS, 1, 0, 0, 0)`: `SECBIT_NOROOT` | `EPERM`. The caller lacks `CAP_SETPCAP` |
| `pidfd_getfd high flags:` RP | `pidfd_open(<pid>, 0)`, then `pidfd_getfd(pidfd, 0, 1 << 32)`. A descriptor that the call gives is closed, then the pidfd. Where `pidfd_open` fails, the line holds its errno | `ok`. The flags are an `unsigned int`, so bit 32 is dropped and the call duplicates descriptor 0 |
| `seccomp wait_killable no listener:` RP | `seccomp(SECCOMP_SET_MODE_FILTER (1), SECCOMP_FILTER_FLAG_WAIT_KILLABLE_RECV (1 << 5), NULL)` | `EINVAL`. The flag without `SECCOMP_FILTER_FLAG_NEW_LISTENER` is refused before the check of `no_new_privs`, so a plain caller sees it |
| `seccomp shift ge 32:` RP | In a child. `prctl(PR_SET_NO_NEW_PRIVS (38), 1, 0, 0, 0)`. A program of two instructions: `BPF_ALU + BPF_LSH + BPF_K` (0x64) with `k` 32, then ALLOW. `seccomp(SECCOMP_SET_MODE_FILTER, 0, program)` | `EINVAL`. The checker of classic programs refuses a shift of 32 or more |
| `seccomp null program:` RP | In a child. `no_new_privs` set, then `seccomp(SECCOMP_SET_MODE_FILTER, 0, NULL)` | `EFAULT`. The kernel copies the program's header first |
| `seccomp op high bits:` RP | In a child. `no_new_privs` set, then `seccomp((1 << 32) + SECCOMP_SET_MODE_FILTER, 0, a program of ALLOW alone)` | `ok`. The operation is an `unsigned int` |
| `syslog unknown action:` RP | `syslog(99, NULL, 0)` | `EPERM`. The permission check comes before the action's |
| `sethostname high length:` RP | In a child. `unshare(CLONE_NEWUSER + CLONE_NEWUTS)` (0x10000000 + 0x04000000); where it fails, the line holds its errno and the next three lines do not print. Then `sethostname("sentryprobe", (1 << 32) + 4)` | `ok`. The length is an `int`: the call sets the 4 bytes `sent` |
| `sethostname of bytes that are no text:` RP | `sethostname` of the 6 bytes 0x61 0xFF 0xFE 0x62 0x00 0x63, length 6 | `ok` |
| `uname's node name after it:` the hexadecimal text of 8 bytes | `uname` into 390 bytes (6 fields of 65); the bytes at offset 65 to 72, the start of the node name, as lower-case hexadecimal | The line reads `uname's node name after it: 61fffe6200630000`. A name is its caller's bytes: a byte that is no UTF-8 and a NUL come back as they went in |
| `/proc/sys/kernel/hostname after it:` the hexadecimal text of the file | Python reads the whole file in binary; a failed open prints the errno's name | The line reads `/proc/sys/kernel/hostname after it: 61fffe620a`. The file reads the name up to its first NUL, then a newline |
| `personality unknown bit kept:` `yes` or `no` | `personality(0xFFFFFFFF)` reads the old persona; `personality(0x10000000)` sets an undefined bit; `personality(0xFFFFFFFF)` reads it back; `personality(old)` puts the old one back. `yes` where the read-back holds the bit | `yes`. The kernel keeps a bit that it does not act on |
| `userns nesting: depth=`D` stop=`E | In a child, up to 40 times: `unshare(CLONE_NEWUSER)`; then, through Python's `open`, `deny` into `/proc/self/setgroups`, `<uid> <uid> 1` into `uid_map` and `<gid> <gid> 1` into `gid_map`, with the caller's own ids. `stop` is the errno's name of the first `unshare` that fails, `map E` for a failed write, or `none` | Native: `depth=33 stop=ENOSPC`. Sentry: `depth=32 stop=ENOSPC`. A known difference, below |

**Each level maps the caller's own ids.** A user namespace whose owner its parent does not map makes no child: a probe that maps
nothing stops at the first level with `EPERM` in both runs and measures no depth.

**The known differences.** Two lines match entries of `proc-args-probe` in
[census/known-differences.tsv](census/known-differences.tsv):

- `clone exit signal 100`: the sentry refuses an exit signal past the last signal with `EINVAL`, as gVisor does. The guest kernel
takes any value of the low byte, a signal that no wait for the child sees.

- `userns nesting`: the sentry nests user namespaces 32 deep, as gVisor does; the guest kernel takes one level more. Both answer
`ENOSPC` past their last level.

### What the user decides

The answers of `setgroups`, `PR_SET_SECUREBITS` and `syslog` are those of a caller with no capability; root would pass the first
checks and meet the next ones. The census runs the probe as uid 1000 in both of its forms, and a census of a tenant with no root runs
it as well.

## net-args-probe

| Field | Value |
|---|---|
| Runs as | uid 1000. The `EPERM` of `TCP_REPAIR` is that of a caller without `CAP_NET_ADMIN` |
| Modes | native, then sentry |
| Compared by | every output line |
| Needs | `python3` with `ctypes`, `socket` and `struct`; a guest kernel built with urgent data of Unix sockets. No network outside the guest |
| Written as | A Python program run with unbuffered output. It calls the C library's wrappers (`socketpair`, `socket`, `bind`, `recvmsg`, `sendmmsg`, `recvmmsg`, `setsockopt`) and one raw call; Python's own socket objects make the pairs and the plain sockets |

**Purpose.** The probe pins the argument checks of the socket calls: unknown type flags and families, the range of a type and of a
protocol, the bound of an address length, a negative name length, the descriptor and the width of a vector count, a flag of the
compat layer, `TCP_REPAIR` on each kind of socket, the family of a route netlink bind and its last group, and urgent data on a Unix
socket.

**Output.** Five section header lines, each before its rows, then the check lines. The probe prints 26 lines and no `rc=` line.

| Line | Call and arguments | Answer |
|---|---|---|
| `== socket and socketpair argument checks` | A header |  |
| `socketpair unknown type flag bits:` RP | `socketpair(AF_UNIX, SOCK_STREAM + 0x10000000, 0, sv)` | `EINVAL` |
| `socketpair unknown family:` RP | `socketpair(411, SOCK_STREAM, 0, sv)` | `EAFNOSUPPORT` |
| `socket AF_INET type 11:` RP | `socket(AF_INET, 11, 0)` | `EINVAL`: a type at or past `SOCK_MAX` (11) |
| `socket AF_INET type 15:` RP | `socket(AF_INET, 15, 0)` | `EINVAL` |
| `socket AF_INET protocol -1:` RP | `socket(AF_INET, SOCK_STREAM, -1)` | `EINVAL`: a protocol below 0 |
| `socket AF_INET protocol 256:` RP | `socket(AF_INET, SOCK_STREAM, 256)` | `EPROTONOSUPPORT`: 256 is below `IPPROTO_MAX` (263) and names no protocol of the family. A sentry that bounds the protocol at 256 prints `EINVAL` |
| `bind bad pointer, length 200:` RP | A TCP socket over IPv4; `bind(s, 1, 200)` | `EINVAL`: a length past 128, the size of `struct sockaddr_storage`, is refused before the pointer is read |
| `== message calls` | A header. A Unix stream pair `a`, `b`; one `iovec` of 16 bytes; a name buffer of 64 bytes |  |
| `recvmsg negative msg_namelen:` RP | `recvmsg(a, m, MSG_DONTWAIT)`; `m` names the 64-byte buffer with `msg_namelen` 0xFFFFFFFF | `EINVAL`, before the receive |
| `recvmsg MSG_CMSG_COMPAT:` RP | `recvmsg(a, m2, MSG_CMSG_COMPAT + MSG_DONTWAIT)` (0x80000000 + 0x40); `m2` has no name | `EINVAL` |
| `sendmmsg bad fd, vlen 0:` RP | `sendmmsg(-1, NULL, 0, 0)` | `EBADF`: the descriptor is checked when `vlen` is 0 too |
| `recvmmsg bad fd, vlen 0:` RP | `recvmmsg(-1, NULL, 0, 0, NULL)` | `EBADF` |
| `recvmmsg vlen high bits only:` N | Raw `recvmmsg` (299) on `a` with one `mmsghdr`, `vlen` 0x100000000, flags `MSG_DONTWAIT`, no timeout | `0`. `vlen` is an `unsigned int`; its low half is 0, so the call reads no message |
| `== TCP_REPAIR on each kind of socket` | A header. The option value is the 4-byte integer 1 |  |
| `TCP_REPAIR on TCP, optlen 0:` RP | A TCP socket; `setsockopt(t, IPPROTO_TCP, TCP_REPAIR (19), value, 0)` | `EINVAL`: the length check comes before the privilege check |
| `TCP_REPAIR on TCP, optlen 4:` RP | The same with length 4 | `EPERM` |
| `TCP_REPAIR on UDP:` RP | A UDP socket over IPv4; the same call with length 4 | recorded |
| `TCP_REPAIR on Unix:` RP | A Unix stream socket; the same call | recorded |
| `== route netlink` | A header |  |
| `route netlink bind wrong family:` RP | `socket(AF_NETLINK, SOCK_RAW, NETLINK_ROUTE)`; where it fails, this line holds its errno and the two lines after it do not print. `bind(nl, a, 12)`: a `struct sockaddr_nl` of 12 bytes whose family is `AF_INET` | `EINVAL` |
| `route netlink add membership group 39:` RP | `setsockopt(nl, SOL_NETLINK (270), NETLINK_ADD_MEMBERSHIP (1), 39, 4)` | Native: `ok`. Sentry: `EPERM`. A known difference, below |
| `route netlink add membership group 40:` RP | The same with group 40 | `EINVAL` in both runs: 40 names no group |
| `== MSG_OOB on a Unix socket` | A header. A Unix stream pair from Python's `socket.socketpair` |  |
| `MSG_OOB send on a Unix stream:` RP | Python's `send(b"!", MSG_OOB)` on the first end | Native: `ok`. Sentry: `EOPNOTSUPP`. A known difference |
| `MSG_OOB recv on a Unix stream:` RP | Python's `recv(1, MSG_OOB)` on the second end | Native: `ok`. Sentry: `EOPNOTSUPP`. A known difference |

**The known differences.** Three lines match entries of `net-args-probe` in
[census/known-differences.tsv](census/known-differences.tsv):

- Group 39 is `RTNLGRP_IPV6_ACADDR`, the last route group of the guest kernel 6.18. A route socket of the sentry joins only the
groups of route events that the sentry lists, the five that gVisor serves, and answers `EPERM` for another group that the guest
kernel has. A group past the guest kernel's last answers `EINVAL` from the sentry itself, so no later kernel's group is joined.

- A Unix socket of the sentry has no urgent data and answers `EOPNOTSUPP` to both calls, as gVisor and a kernel built without
urgent data of Unix sockets do. The guest kernel has it, and its urgent data of Unix sockets stays out of every tenant's reach.

## mount-args-probe

| Field | Value |
|---|---|
| Runs as | root (`user=root`). A census of a tenant with no root does not run it |
| Modes | native, then sentry |
| Compared by | every output line |
| Needs | `python3` with `ctypes` and `tempfile`; the right to make a user and a mount namespace; `/tmp` writable |
| Written as | A Python program of raw calls, given to `python3` on its standard input. It prints no header line and no `rc=` line |

**Purpose.** The probe pins the argument checks of the mount, namespace and `/proc` write calls: the capability that `fsconfig`'s
create asks, the sort of a group list, the user namespace that a forced unmount asks the capability over, a mount that refuses to
follow links, a move of a directory onto a file, an expiry of a path that is no mount point, `unshare` of the flags of a lone
thread, `setns` of an `O_PATH` descriptor, a field of an id map with a sign, and the writes of `comm` and `oom_score_adj`.

**Setup.** The x86-64 call numbers: `setgroups` 116, `getgroups` 115, `capget` 125, `capset` 126, `mount` 165, `umount2` 166,
`unshare` 272, `setns` 308, `fsopen` 430, `fsconfig` 431. Each check that changes a namespace or a capability runs in a child.
**A new namespace** is `unshare(CLONE_NEWUSER + CLONE_NEWNS)` (0x10000000 + 0x20000), then `mount(NULL, "/", NULL, MS_REC + MS_PRIVATE, NULL)`; the probe writes no id map. Where the `unshare` fails, the check prints `<label>: unshare E` and ends. A
directory or a file of a check is a new one in `/tmp` (`tempfile.mkdtemp`, `tempfile.mkstemp`).

| Line | Call and arguments | Answer |
|---|---|---|
| `fsconfig create no cap:` RP | In a child. `fsopen("tmpfs", 0)`; a failure prints `fsconfig create no cap: fsopen E`. Then the child clears `CAP_SYS_ADMIN` (21) from its effective set (`capget` and `capset` of version 3), and calls `fsconfig(fd, FSCONFIG_CMD_CREATE (6), NULL, NULL, 0)` | `EPERM`. The create asks `CAP_SYS_ADMIN` over the context's user namespace at the call, not at the open |
| `setgroups sorted:` the groups, space separated | In a child. `setgroups(5, [5, 3, 1, 4, 2])`; a failure prints the errno's name. Then `getgroups(64, buffer)` | `1 2 3 4 5`. The kernel keeps the list sorted |
| `umount MNT_FORCE of its own tmpfs:` RP | In a child. A new namespace. `mount("none", dir, "tmpfs", 0, NULL)`; a failure prints `umount MNT_FORCE in userns: mount failed`. `umount2(dir, MNT_FORCE (1))` | `ok`. A tmpfs that the new user namespace mounted belongs to it, so its root holds `CAP_SYS_ADMIN` over the superblock's namespace |
| `umount plain after it:` RP | `umount2(dir, 0)` | recorded: the forced unmount removed the mount |
| `umount MNT_FORCE of a bind:` RP | A second new directory `src`; `mount(src, dir, NULL, MS_BIND, NULL)`; a failure prints `umount MNT_FORCE of a bind: mount failed`. `umount2(dir, MNT_FORCE)` | `EPERM`. The bind's superblock is the first namespace's file system, over whose namespace the caller holds no capability |
| `umount plain of the bind:` RP | `umount2(dir, 0)` | `ok` |
| `mount MS_NOSYMFOLLOW:` RP | In a child. A new namespace. `mount("none", dir, "tmpfs", MS_NOSYMFOLLOW (256), NULL)`; a mount that succeeds is unmounted | Native: `ok`. Sentry: `EINVAL`. A known difference, below |
| `mount MS_MOVE dir onto file:` RP | In a child. A new namespace. A tmpfs at a new directory; a new file `dst`; `mount(src, dst, NULL, MS_MOVE (8192), NULL)` | `EINVAL`. A mount whose root is a directory does not move onto a file |
| `umount MNT_EXPIRE non-mount:` RP | In a child. A new namespace. `umount2(dir, MNT_EXPIRE (4))` of a new directory that is no mount point | `EINVAL` |
| `unshare CLONE_THREAD lone:` RP | In a child of one thread: `unshare(CLONE_THREAD (0x10000))` | `ok`. A lone thread shares nothing, and the call is a no-op |
| `unshare CLONE_SIGHAND lone:` RP | `unshare(CLONE_SIGHAND (0x800))` | `ok` |
| `unshare CLONE_VM lone:` RP | `unshare(CLONE_VM (0x100))` | `ok` |
| `setns O_PATH uts:` RP | In a child. `open("/proc/self/ns/uts", O_PATH)`, then `setns(fd, 0)` | `EBADF` |
| `uid_map +5:` RP | In a child. `unshare(CLONE_NEWUSER)`; a failure prints `uid_map +5: unshare E`. Python's `os.open("/proc/self/uid_map", O_WRONLY)` (a failure prints `uid_map +5: open E`), then a write of `0 +5 1` | `EINVAL`. A field of a map is a number with no sign |
| `comm after NUL:` the name | In a child. A write of the 5 bytes `ab`, NUL, `cd` to `/proc/self/comm`, then a read of it, stripped | `ab`. The write stops at the NUL |
| `oom_score_adj overflow:` RP | A write of the 20 digits 99999999999999999999 to `/proc/self/oom_score_adj` (a new open for each row; a failed open prints `oom_score_adj <label>: open E`) | `ERANGE`: the value does not fit an `int` |
| `oom_score_adj sign -+5:` RP | A write of `-+5` | recorded: a refusal of the doubled sign |
| `oom_score_adj hex sign 0x-5:` RP | A write of `0x-5` | recorded: a refusal of the sign after the prefix |

**The known difference.** The sentry's walk keeps no rule of following no link on a mount. A mount or a remount that asks for
`MS_NOSYMFOLLOW` answers `EINVAL`, as the sentry's `fsmount` refuses `MOUNT_ATTR_NOSYMFOLLOW`; the guest kernel mounts with it. The
line matches the entry of `mount-args-probe` in [census/known-differences.tsv](census/known-differences.tsv).

`FSCONFIG_CMD_RECONFIGURE` is not probed: it needs a context of `fspick`, which the sentry does not serve.

## keyring-rules-probe

| Field | Value |
|---|---|
| Runs as | uid 1000 |
| Modes | native, then sentry |
| Compared by | every output line |
| Needs | `python3` with `ctypes`; a guest kernel with keys. No network, no second mount |
| Written as | A shell script that prints the header, gives a Python program of raw `keyctl` calls (250) to `python3` on its standard input, and prints `rc=` and the program's exit status |

**Purpose.** The probe pins the rules of possession of a session keyring and the widths of two arguments of `keyctl`. The special id
of the session keyring is possessed whatever its rights. Its own id is possessed where any class of the caller (possessor, owner,
group, other) may search the keyring. An id below 1 that is no special id, and the group's special id, answer `EINVAL`. The command
is an `int` and a description's size an `unsigned int`: their upper halves count for nothing.

**Setup.** `SESSION` is the special id -3. The commands: `KEYCTL_GET_KEYRING_ID` 0, `KEYCTL_JOIN_SESSION_KEYRING` 1,
`KEYCTL_SETPERM` 5, `KEYCTL_DESCRIBE` 6. The rights: `KEY_POS_VIEW` 0x01000000, `KEY_POS_SETATTR` 0x20000000, `KEY_USR_SEARCH`
0x00080000. A verdict RP is `ok` for a result of 0 or more, else the errno's name. The output is 15 lines.

| Line | Call and arguments | Answer |
|---|---|---|
| `== the session keyring's rules` | A header |  |
| `join:` RP | `keyctl(KEYCTL_JOIN_SESSION_KEYRING, NULL)`: a new session keyring of no name. Its id is `sid` | `ok` |
| `setperm, the possessor's view and setattr:` RP | `keyctl(KEYCTL_SETPERM, SESSION, KEY_POS_VIEW + KEY_POS_SETATTR)` | `ok` |
| `describe by the special id:` RP | `keyctl(KEYCTL_DESCRIBE, SESSION, NULL, 0)` | `ok`: the special id is possessed, and the possessor may view |
| `describe by the id:` RP | `keyctl(KEYCTL_DESCRIBE, sid, NULL, 0)` | recorded: a refusal. No class of the caller may search the keyring, so its id is not possessed, and the owner's class holds no right to view |
| `setperm, and the owner's search:` RP | `keyctl(KEYCTL_SETPERM, SESSION, KEY_POS_VIEW + KEY_POS_SETATTR + KEY_USR_SEARCH)` | `ok` |
| `describe by the id:` RP | `keyctl(KEYCTL_DESCRIBE, sid, NULL, 0)` | `ok`: the owner may search the keyring, so its id is possessed |
| `the command's upper half:` `True` or `False` | `keyctl(KEYCTL_GET_KEYRING_ID + (1 << 32), SESSION)`; `True` where it answers `sid` | `True` |
| `the size's upper half:` RP ` buffer kept:` `True` or `False` | A buffer of 64 bytes 0xAA; `keyctl(KEYCTL_DESCRIBE, sid, buffer, 1 << 32)`. `buffer kept` is `True` where the 64 bytes are unchanged | `ok buffer kept: True`: the size is 0, so the call copies nothing and gives the length |
| `a size of 64:` RP ` buffer kept:` `True` or `False` | The same call with a size of 64 | `ok buffer kept: False` |
| `describe of 0:` RP | `keyctl(KEYCTL_DESCRIBE, 0, NULL, 0)` | `EINVAL` |
| `describe of the group's:` RP | The same with -6, the group's special id | `EINVAL` |
| `describe of -9:` RP | The same with -9 | `EINVAL` |
| `describe of INT_MIN:` RP | The same with -2^31 | `EINVAL` |
| `rc=`D | The program's exit status | `rc=0` |

Python's `print` joins its arguments with one space, so a line of two verdicts reads `the size's upper half: ok buffer kept: True`.
