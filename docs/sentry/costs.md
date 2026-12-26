# Sentry costs and parameters

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | What the sentry costs on its hot paths and what it may cost: the cost rules, the call path's measured state at switcher revision 30, the rules of a measurement, density, every tuned parameter of the sentry with the measurement that chose it, and what was measured and not taken, so a rebuild starts from the same numbers and re-measures only what no measurement chose |
| Owner area | sentry |
| Depends on | [sentry/README.md](README.md), [sentry/platform.md](platform.md), [sentry/switcher.md](switcher.md), [sentry/architecture.md](architecture.md), [sentry/bench-cases.toml](bench-cases.toml), [implementation/benchmarks.md](../implementation/benchmarks.md#sentry-performance-comparison), [provenance.md](../provenance.md#measurements) |

Every number here is a historical sandbox-lab measurement with its M-ID, or "design goal, not measured". How to measure again is in
[implementation/benchmarks.md](../implementation/benchmarks.md#sentry-performance-comparison); the cases are in
[bench-cases.toml](bench-cases.toml); the decisions behind each cost are in [decisions/sentry.md](../decisions/sentry.md).

Evidence (sandbox-lab): historical measurement. The rows ran in QEMU guests on one lab host, which is itself a KVM guest and which
other work shared at times: a guest of 4 vCPUs and 8 GiB unless the M-row names another size. The M-row of each number names the
host's load. The host of the revision-30 runs: an Intel Xeon Platinum 8582C of 2 sockets with 60 cores each and SMT on, the
`performance` governor, idle states `POLL` and `C1` only, host kernel 7.0, QEMU 10.2.1, the guest kernel 6.18 with the switcher; its
host command line turns the Spectre v2 and store-bypass mitigations off, and the guest reports its Spectre v2 mitigation as
enhanced IBRS (M-265). Every ratio of this page is of that host.

## Cost rules on the hot path

A call that exits to the sentry costs one round trip: about 500 ns more than the same call costs natively, whatever the call is
(M-223). The rules below keep calls off the round trip, or keep work off a call that takes it.

| Path | Rule |
|---|---|
| A thread nobody traces | Pays nothing for tracing: the trace bits share the word of its seccomp mode |
| A thread's look at its signals at each return | Reads atomics only, when it is not traced, has no attention flag, no stop pending and nothing deliverable; a process's state lock is taken only for a signal, a stop, an exit or an exec |
| A call on a recent descriptor | Takes no shared lock while the descriptor's stripe counts no change |
| `getpid`, `gettid`, `sched_yield`, an uncontended private `FUTEX_WAKE` | Answered by the switcher without leaving to the sentry, after each thread's first call ([switcher.md](switcher.md#answered-calls)) |
| `read`, `write`, `pread64`, `pwrite64`, `readv`, `writev`, `recvfrom` and `sendto` (no address), `lseek`, `fstat` (and `newfstatat` with an empty path), `getrandom`, `mincore`, `getdents64`, a `read` or `write` of an eventfd and a `read` of a timerfd | Carried by the enter itself: no exit when they succeed ([platform.md](platform.md#carried-calls)) |
| A blocking `write` of one range to a socket | Carried by the enter as a `sendto` that does not block, with the whole length as its least count. A shorter count comes back to the sentry, which goes on from the bytes that moved. A pipe, a netlink socket and a Unix socket of sequenced packets are not carried this way |
| `read`, `pread64`, `lseek`, `fstat` on a regular file; `write` to the sentry's null device | Answered by the switcher from the address space's pages of numbers: no exit at all ([platform.md](platform.md#the-pages-of-numbers)). A regular file has its slot from its open once its process's table has taken its pages. A file the table did not name at its open asks for a slot at its 8th such call |
| The file systems of those answers | ext4, tmpfs, XFS, Btrfs, NFS and overlay always; FUSE only for a file that seeks. Every other file system takes the round trip. An answer that a restart code or `EINTR` ends (a kick ended the file system's wait) exits to the sentry, which makes the call itself: the application never sees an interrupted call with no signal |
| A pointer argument the copy table names | Read from the switcher's copy at the call's exit: no request ([platform.md](platform.md#argument-copies)). A pointer argument the table does not name costs one request that reads the application's memory, about 300 ns (M-142) |
| The answer that a handler writes as its last step, where the call has nothing to undo (the stat calls, `readlink`, the sets of `select`, `getsockopt`, `getsockname`, `getpeername`, `capget`, `getrusage` and the like) | Written at the thread's next enter, not by a request: up to 4 results in 2,048 bytes of the thread's page ([platform.md](platform.md#results-that-land-at-the-enter)) |
| A `poll` or a `select` of more than 4 descriptors | Looks its files up together: one lock of the descriptor table for each 256, and no slot of the thread's descriptor cache |
| A `sendfile` of a real regular file or memfd into a real file, pipe or socket | Is the guest kernel's own `sendfile` on the two descriptors, 1 MiB at a time: no byte passes through the sentry. A netlink socket, a Unix socket whose peer asks for the sender's identity, and an output under a file-size limit keep the sentry's copy |
| Data | Moves once, between the application's pages and the file ([platform.md](platform.md#io-that-moves-once)) |
| An open and a close of a path | Write no cache line that every thread of the sandbox shares where they need not: the open reads the descriptor limit with no lock and no umask where it makes no file, a file that takes a free number counts no change of the table, and the last close of a regular file asks its file system nothing |
| An open of a real file | Asks the guest kernel for the type and the inode alone, so a network file system revalidates nothing for it; an exec asks for every attribute |
| A call relative to a directory | Copies no path: the anchor shares the directory's path |
| A call that can raise a signal of asynchronous I/O | Looks for one only where the kinds of files it touches meet the kinds that armed the signal, and the look takes no lock |
| An exec | Leaves the teardown of its old address space off its own path: the thread keeps it until its first wait, its end or 10 ms after the exec. An exec whose thread still keeps an earlier one ends its own old address space on its path. A `vfork` child keeps nothing (its old address space is its parent's), and neither does a process's first image (its old address space is the empty one it was made with) ([Processes and memory](#processes-and-memory)) |
| The sentry's own descriptor table | Never grows on a call's path below 1,024 descriptors: the sentry takes that room before its first thread starts, or the largest half of it that its limit of open files allows |
| Call counting | A thread-local count, added once every 256 calls |
| Observability | 14 user instructions on each call: the enter count in the progress word 4, the test of the metrics switch about 2, the rest code placement. Accepted by the owner as the price of the watchdog in production; a build that drops it was refused |
| Robustness checks on the round trip | 3 user instructions a call for the end of a thread that a kick cannot wake, read only by a kicked thread (M-147); 4 for the interrupted mark after each enter (M-252); one store and two compares for the placeholder (not timed) |
| A timed wait | Costs one store of a flag more where its end has not passed. Where its end passed before any sleep timed it, and its end plus the thread's timer slack has not, the thread sleeps once in the guest kernel for 1 ns, which the guest kernel stretches by the slack, as Linux's own timer of that wait fires at the end plus the slack ([architecture.md](architecture.md#waiting-waking-and-interruption)) |
| A tenant filter that always allows a call | Runs no filter for that call (a 512-bit mask) |
| An idle sandbox | One sentry process (and its waiter and broker), threads only for tenant threads and the pool's idle waiters (none after 2 s). No timer is armed while no exec's address space is kept. The memory watch is one blocked thread |

**What may not regress**: the round trip of a call, the carried and answered calls, `fork` and `exec`, path walks, a sandbox's start,
and the idle footprint. A change that adds work on these paths shows its cost first ([Measurement rules](#measurement-rules)).

## The call path

A call that exits to the sentry pays two kernel entries, two address-space switches (CR3 writes), the FPU swap and the sentry's dispatch;
about half of it cannot be removed. Each stage of the switcher's history removed one measured part
([decisions/sentry.md](../decisions/sentry.md#switcher-revisions)).

### The measured state at revision 30

One full run of the comparison gives the state (2026-11-27, 54 minutes): 320 cases of every group, three rounds after a warmup,
1,296 results of 1,296 and no failed run, the sentry with every change of this page on the kernel of switcher revision 30. The host
was 0.0 % busy at the run's start and 0.4 % at its end; 19 of its 611 load samples were above 5 % (another session's build, up to
12.3 %, in the first round; 21.6 and 32.5 % in two samples of the third), and the last round against the first two reads 1.001 over
181 cases and 1.003 over the 139 calls, so the medians hold. The sentry's arm is of that run, but for the three sleeps of zero time
(`call_nanosleep_0`, `call_clock_nanosleep_0`, `gv_sleep_0`): a later run of these three with the sentry that sleeps a timer slack
([The timed waits](#the-timed-waits)) gives their rows (M-267). The native and gVisor arms are the kept baseline
([Measurement rules](#measurement-rules)).

**The calibration cases** (M-220, M-266). The kept native is of another boot; `native_now` is the same four cases run natively in
the sentry's own boot:

| Case | Sentry over the kept native | Sentry over the same boot's native (`native_now`) | gVisor (systrap) over the kept native | `native_now` over the kept native |
|---|---|---|---|---|
| `null_call` | 6.91 (0.58 us against 0.084 us) | 6.88 | 16.73 | 1.00 |
| `stat` | 3.68 | 3.38 | 6.53 | 1.09 |
| `open_close` | 4.58 | 4.39 | 8.07 | 1.04 |
| `fork_exec` | 1.16 | 1.19 | 6.66 | 0.97 |

That boot's native `stat` is 9 % slower than the kept native's, so its ratios of path calls over the kept native are high by up to
that much. The column of the same boot holds no such error, and it is the base of the cost exit's first rule. The two control cases
read 0.99 and 1.00 times native.

**Group means** (geometric means of slowdowns against the kept native; M-221, and M-267 for `gv_sleep_0`). These are the
references of [the cost exit](README.md#the-cost-exit):

| Group | n | Sentry | gVisor (systrap) | gVisor over sentry |
|---|---|---|---|---|
| micro | 27 | 1.82 | 6.44 | 3.5 |
| file | 7 | 1.02 | 1.79 | 1.8 |
| server | 9 | 1.13 | 2.20 | 1.9 |
| workload | 21 | 1.57 | 3.88 | 2.5 |
| concurrency | 13 | 2.16 | 10.28 | 4.8 |
| oversubscribe | 28 | 2.02 | 12.93 | 6.4 |
| nas | 16 | 1.03 | 1.30 | 1.3 |
| overlay | 5 | 1.40 | 7.09 | 5.1 |
| start | 2 | 1.58 | 9.91 | 6.3 |
| idle (memory) | 2 | 3.46 | 15.06 | 4.4 |
| gVisor's own programs | 46 | 1.80 | 7.36 | 4.1 |
| calls | 137 | 4.38 | 19.85 | 4.5 |

**The case set of a mean.** A group's mean is over every case of the group in [bench-cases.toml](bench-cases.toml), less the cases
that it marks `geomean = false` (the two controls of `micro`, the two direct-I/O cases of `file`, the two sleeps of zero time of
`calls`), and less `tcp_bandwidth` of `micro`, which the kept gVisor arm failed. A run that measures no gVisor arm still averages this
set. The metric of `idle` is the cgroup's memory of one instance after the settle time, in MiB, lower better; its CPU, wakeups and
threads are figures beside it. The mean of `gVisor's own programs` takes `gv_sleep_0` from the later run; the run of every other row
gave 1.63 with the row of a sentry that answered the sleep at once.

The mean of the group `calls` is a ratio of short calls: it says how short the native calls are. Read that group by the time past
native ([What one call costs past native](#what-one-call-costs-past-native)), not by its mean.

**Rows of the same run** (M-222):

| Area | Sentry | gVisor (systrap) |
|---|---|---|
| Path calls | `find_stat` 3.17, `du_tree` 3.15, `ripgrep_1thread` 2.11 times native | 9.11, 9.17, 7.78 |
| Processes | `fork_exit` 0.87, `fork_exec` 1.16, `shell_loop` 1.11 times native | 8.28, 6.66, 6.61 |
| Files and disks | fio's reads within 5 % of native; `fio_randwrite_4k` 1.28; `fio_write_4k_fdatasync` 1.09; `fio_seqwrite_1m` 0.78; NFS and FUSE 1.00 to 1.10; overlay reads 1.01 | `fio_randread_4k_4jobs` 11.14; overlay reads 3.67 and 10.97 |
| Servers | Redis 0.97, its 99th percentile 0.199 ms against 0.191 natively; nginx with kept connections 1.67 (99th percentile 3.89 ms against 2.64); with 1,000 connections 1.76 (99th percentile 11.3 ms against 7.83, no timeout, a maximum of 67 to 360 ms against 13) | Redis 1.81; nginx 6.99 and 7.27, with 1,000 connections a 99th percentile of 923 ms and 71 timeouts |
| Many workers in one sandbox | `null_call_32proc` 6.85, `ripgrep_32procs` 1.92, `shell_loop_32jobs` 1.31, `futex_16threads` 4.34 | 90.27, 13.75, 11.42, 24.22 |
| Start | 2.22 ms over native for one sandbox (4.84 ms, 1.85 times native); 9.38 ms over native for 20 at once | 25.1 ms and 218 ms |
| Idle | 1.91 MiB and 4 threads for one idle sandbox, no wakeup | 11.4 MiB, 33 threads, 1.43 wakeups a second |

gVisor is faster than the sentry in a few rows: `pipe_bandwidth`, its own `epoll_all_events_1024` and `getdents` (answered from its
own cache), the direct-I/O rows and `copyfile_64m` (served from its page cache), the uncached NFS `find` and `rg`, the mixed reads and
writes of NFS, and `call_mkdir_rmdir`. That run looked for no cause (M-222).

### What one call costs past native

The group `calls` runs 139 common calls, one or a small pair a case ([bench-cases.toml](bench-cases.toml)). Its measure is the time of
one turn past the native time, in ns (M-223, M-265). **[calls-past-native.tsv](calls-past-native.tsv) holds every case**: its native
time, its time in the sentry, its time past native and its band. The bands are by the time past native of that table:

| Band (name in the table) | Range | Cases | What is in it |
|---|---|---|---|
| The switcher's answers (`switcher`) | Below 100 ns | 6 | The calls the switcher answers: `sched_yield`, a `read` of a regular file (two cases), an `lseek` and an `fstat` of one, a `write` to the null device: -18 to 30 ns |
| A long native path (`long-native`) | 100 to below 460 ns | 3 | A `readlink` of `/proc/self/exe` 351 ns, a `waitid` and a `wait4` with no child 418 and 437 ns |
| **The round-trip floor** (`floor`) | 460 to below 760 ns | 58 | A call the sentry answers itself with one round trip and little else: `getuid` 505 ns, `umask` 530 ns. **The median of the 58 is 549 ns** |
| One question more (`one-question`) | 760 to below 1,000 ns | 34 | One round trip and one question of the guest kernel, or a path that the sentry resolves: a `poll` of one descriptor, a `stat` of a path, an `epoll_ctl` |
| Work of the call (`work`) | 1,000 ns and above | 36 | Pairs and triples of calls, which pay two or three round trips, and calls with work of their own. The largest: `call_create_unlink` 5,022 ns, `call_rename_pair` 4,797, `call_mkdir_rmdir` 4,795, `call_sock_sendmmsg_recvmmsg` 3,322, `call_socketpair_close` 3,238, `call_getxattr_acl` 3,011, `call_pipe2_close` 2,987, `call_sock_sendmsg_recvmsg` 2,973 |
| A sleep of zero time (`sleep`) | Read by its ratio | 2 | `call_nanosleep_0` and `call_clock_nanosleep_0`: 1.01 times native, about 54 us for 53 us, since both sleep the thread's timer slack (M-267) |
| gVisor |  |  | About 3,500 to 4,300 ns past native for most calls of the group |

**The floor cases are a fixed list**: the 58 cases that the table marks `floor`. A later run reads its median over these cases, by
name, whatever their times in that run: a list that each run chose by its own times would drop a case that got slower. The band's
edges are those of the sweep of single calls that first measured the round trip (M-261), which counted 54 cases in it of 134.

A case far above the round-trip floor has work of its own to look at. The steps that took calls back to that floor are in
[Arguments and waits](#arguments-and-waits). A sleep of zero time lasts the thread's timer slack natively, so its ratio says
whether the sentry sleeps as Linux does, and its time past native says nothing of a call's cost: its two cases stay out of the
group's mean.

### The timed waits

Linux arms the timer of a sleep, a futex wait, a semaphore operation, and of a poll, a signal wait or an `io_getevents` whose
timeout is not zero, with a range: the end the program asks for, then the end plus the thread's timer slack (50 us by default). So
such a wait whose end has already passed still sleeps about the slack, and gives its CPU up. The sentry follows that rule
([architecture.md](architecture.md#waiting-waking-and-interruption)). Evidence (sandbox-lab): historical measurement (M-268). A loop of
`nanosleep(0)`, an absolute `clock_nanosleep` to now (Python's `time.sleep(0)`), a futex wait of 0 or a condition wait of 100 ns
ahead (a JVM's `parkNanos(100)`) takes 52.7 to 53.4 us a call natively, 6 to 7 % of one CPU, and leaves a busy thread on the same CPU
0.89 to 0.90 of it. The sentry that ended such a wait at its first look took 0.75 to 1.7 us, the whole CPU, and left the busy thread
0.51. The built form takes 54.1 to 55.8 us, 8 to 11 % of the CPU, and leaves 0.76 to 0.89: a futex waiter looked for its wake for
3 us before it slept (5 us since). A zero timeout that arms no timer, an epoll wait, an end past the slack and a slack of 1 ns keep their
answers.

**Which calls weigh in everyday work** (an estimate: each call's native count times its time past native; M-260). Of 3,314,923 calls
of 16 everyday workloads, `openat` is 28.5 % of the extra time, `readlink` 26.1 %, the three stat calls 8.1 %, the memory calls 5.4 %,
a process's start and end 5.0 %, `close` 4.1 %. A read of a file is 0.3 %: the switcher answers it. The calls that the argument copies
shortened are 0.035 % of the calls, so their gain shows in servers and event loops, not in these workloads.

### Known distances

- A call bound by its round trip stays about 7 times a native null call. No change removes the two address-space switches.

- Path calls stay 3 to 5 times native: `stat` 3.68, an open with its close 4.58, walks of a tree 3.2. A walk's calls cost 0.85 to
1.20 us more than natively, about half of it the round trip (M-245).

- `fio_randwrite_4k` reads 1.28 times native, and the kept native of that case spread from 150,362 to 86,877 IOPS between its rounds
(M-224).

- The maximum latency of nginx with 1,000 connections is 67 to 360 ms against 13 ms natively. It is not explained (M-222).

### How the path got here

| Step | Value | Evidence |
|---|---|---|
| Null call through the stages | 1,198 ns at the first page-free revision to 697 ns; a fault a handler takes 5,168 to 2,782 ns; `getpid`, `gettid`, `sched_yield` and an uncontended futex wake 80 to 89 % cheaper once answered | M-19 |
| A tenant filter | A Docker-like profile cost a null call 1,308 ns before the always-allow cache and 652 ns after (626 with no filter) | M-110 |
| The indirect branch barrier | About 3.1 us an IBPB; a null call 7.38 us with it (switcher revision 11; not measured at the current revision) | M-39 |
| Mapping placement | `lat_mmap` 11.5 times native before the kernel's huge-page placement, 1.03 times after | M-36 |
| Thread reuse on the giver's CPU; the file answers of the file table that revisions 21 to 29 held | Four shell loops at once 1.74 to 1.35 times native in one run of the loop test and 1.69 to 1.36 in a second; random 4 KiB reads 1.73 to 1.03 times native | M-41, M-108 |
| Revision 24 | Null call 0.584 us, 6.96 times native; group means micro 1.95, workload 1.62, start 1.49 | M-111, M-116 |
| Revision 26: the null device's sink | `write_1b` 0.600 us to 0.0887 us (native 0.0974) | M-147 |
| Revision 27: a blocking socket write carried | `messaging_threads` 16.0 % less time, `messaging_processes` 9.5 %, measured with a lab build of the same send that lacked the least count; the built revision was not measured apart | M-148 |
| The copies of arguments and the lookup of many descriptors | A `select` that does not wait 1,756 to 1,057 ns, a `poll` of 1,024 ready descriptors 105.9 to 61.2 us, `capget` 2,481 to 691 ns | M-142, M-143 |
| Revision 29: the enter through the page only | `null_call` 0.604 us to 0.582 us in eight pairs of guests; `open_close` 2 % less | M-135 |
| Revision 30: the pages of numbers | `ripgrep_1thread` 2.445 to 2.027 times native, `tar_create` 1.841 to 1.589, `ripgrep_16threads` 2.199 to 1.942 | M-136 |
| The descriptor table's room | A sandbox that runs `/bin/true`: 19.6 ms to 4.83 ms, 7.5 to 1.85 times native | M-139 |
| Full runs | Revision 29: start 3.59, workload 1.64. The newest run takes 0.967 of the time of the first run of revision 30 over the 181 cases of both | M-224 |

## Measurement rules

The owner of sandbox-lab set these rules. A rebuild keeps them. The procedure is in
[implementation/benchmarks.md](../implementation/benchmarks.md#sentry-performance-comparison).

1. **Native and gVisor are measured once and kept.** A change of the sentry moves neither arm. A run measures the newest sentry alone,
and never an older sentry beside it. A run measures a baseline arm only for a case the kept baseline lacks, or whose definition changed
(every field of a case is part of its key but `calibration`, `geomean`, `more` and `client_timeouts`). A kept baseline answers only for
its inputs: the kernel, the image, the bench's own version, the guest's size and command line, the disk of `/work`, the rounds,
and the host with its CPU model, kernel and QEMU. A change of any of them measures every arm, and needs the owner's approval
first. A rebuild has no kept baseline: its first run measures every arm in one boot, and that run's native and gVisor arms
become its kept baseline. The approval applies from then on.

2. **A failed case stays as that arm's answer.** A case that ran every round in a baseline arm and failed in at least one of them is
not measured again: gVisor's `tcp_bandwidth` fails on a short write of its own network path, and the kept baseline keeps that failure.
A person who wants it measured again deletes the failure from the kept baseline.

3. **The kept arms are of another boot.** 156 cases were measured on the kernel of switcher revision 20; the cases added since were
measured on the kernel of the run that added them and saved under the same key. A run on a newer kernel names the baseline's
kernel and takes the kept baseline as on its own. The kept baseline holds 320 native cases and 319 of gVisor, with gVisor's `tcp_bandwidth` kept
as its failure (M-254).

4. **`native_now` says how far this boot is from the baseline's.** It is the four calibration cases run natively in this boot, about
12 s. Its column is this boot's native over the kept native: 1.00 where the two boots agree. It is no baseline run. Every report
explains it first. Where it is off by more than 3 %, the ratios of that run are off by as much: the record names the column beside
them, and a run of every arm in place of the kept baseline needs the owner's approval.

5. **The two control cases must read within 3 % of native**, else the host or the guest disturbed the run, and the run is repeated.

6. **A full run finds a change of a group, not of a case.** One binary spreads by 5.7 % and 9 % between boots (M-104). A ratio of a
few per cent against an earlier run is no finding.

7. **A question about two builds is an A/B in one boot.** Both builds run as two arms of one guest. The rounds are even in number and
each arm runs first in half of them: the arm that runs first differs by 1 to 2 % (M-104, M-251). Sixteen rounds, eight in each
order, hold an A/A within 1 %; 48 rounds resolve about 0.3 % (M-251).

8. **Both builds come from one directory**, so no path and no symbol hash differs but for the change. Each tree has a target
directory of its own: the build tool takes a crate as built while none of its sources is newer than the build, whatever tree the
build was of, so a shared directory handed one tree another tree's crates (M-251).

9. **Code placement alone moves a case.** Two builds that differ only in code a case never runs moved `stat` by 1.6 %, and a loop of
execs by 0.3 to 0.4 % (M-240, M-227). A difference of time of that size with no difference of instructions is no finding. The
control is a build that holds the new code and never runs it, or a kernel with dead bytes that put each function at its old
address (M-249).

10. **Count instructions where time cannot tell.** The user instructions of one call are the count of a run of 2N calls less that of
a run of N, over N: the start and the end of the program fall out. They do not move with the host's load or with the boot. The
kernel's count moves by 1 to 4 % between runs of one build (M-240).

11. **Two revisions of the switcher cannot share a guest.** A sentry refuses a kernel of another revision. The comparison is then two
guests that alternate (A, B, A, B), each with its own native arm (M-135, M-136).

12. **A call is measured by its nanoseconds past native, never by its ratio.** The **round-trip floor** is one round trip, about 500 ns. A call at
the round-trip floor has nothing of its own to remove. A call far above it is counted: what one turn asks of the guest kernel
([What one call costs past native](#what-one-call-costs-past-native)).

13. **A result of a shared host is an upper bound.** Only ratios of one guest compare. A baseline is saved only from a host at most
20 % busy at the run's start and end. A run beside another load is a first look, not a measurement of record, and its
instruction counts are the measurement.

14. **The steps of a series do not multiply.** A step's own A/B shows its sign at best; the whole series against its base is the
measurement (M-247).

15. **What a gain must show.** A change of the sentry alone that keeps the sandbox safe and robust is worth building from about 3 %
of a case that matters. A change that adds to the switcher needs a gain that a measurement shows. Padding of one field goes in
only where a measurement shows its gain. A cost the owner accepted once is no threshold for the next change.

## Density

| Item | Cost |
|---|---|
| An idle sandbox | 1.91 MiB of its cgroup's memory and 4 threads, no wakeup, against 0.246 MiB natively (M-222, M-255). gVisor: 11.4 MiB and 33 threads |
| 20 idle sandboxes of `python3` | 4.57 MiB each against 2.97 MiB natively; gVisor 14.5 MiB (first run of revision 30; M-255) |
| A sentry that went idle after a burst | 4,908 to 4,924 KiB of anonymous memory, 1.7 MiB above what it holds where every freed page goes back at once. The allocator gives a freed page back at a later allocation of the same arena. Accepted: the memory is small (M-244) |
| The peak of a short command | 3.3 to 3.6 MiB of the cgroup's peak for lmbench's cases of one call (`null_call`, `read_1b`, `write_1b`, `stat`, `fstat`, `open_close`), against 1.0 to 1.1 MiB natively and 13.1 to 15.1 MiB in gVisor (first run of revision 30; M-255) |
| The descriptor table's room | 8.6 KiB of kernel memory a sandbox: one object of 8 KiB and the maps (M-139) |
| The release of an exec's old address space | One timer descriptor and one event descriptor a sandbox, and one address space descriptor less: under 1 KiB of kernel memory (design goal, not measured). 44 descriptors and 2 threads for a sandbox that sleeps (M-227) |
| The pages of numbers | One page of kernel memory (4 KiB, charged to the sandbox) and one mapping of the sentry for each process that takes its pages; one more page and mapping for each later page of 512 numbers it uses, under one page of pointers that the first later page makes. A number at or above 262,144 has no slot. A command that stays below the threshold of [Descriptors and files](#descriptors-and-files) takes none |
| A fork's parent whose child execs | Holds its pages twice only for what it writes within 10 ms of the exec: 319 MiB at most for a parent of 300 MiB that writes at once, where the form before held 601 MiB for the thread's life (M-140) |
| A pod in sentry-oci | A keeper 1,592 KiB of PSS; `/pause` in a sentry 2,810 KiB; an application container 3,830 KiB (M-21) |
| A network namespace a process made | 60 to 64 KiB for the broker and each helper; 1.1 to 1.6 ms to make; 12 to 24 us more a socket (M-37) |
| Per sentry thread | A 512 KiB stack (virtual); two shared pages (8 KiB of kernel memory, not measured) |
| Per thread context | A 4-slot descriptor cache; the epoll scratch, kept up to 1,024 events |
| Per address space | One futex waiter page (4 KiB) when futexes are used; the pages of numbers above |
| The memory watch | One blocked thread with a 128 KiB stack and four descriptors of the cgroup's files; no CPU while the cgroup is below its soft limit (design goal, not measured) |
| The zeroed allocations of the guest kernel (`init_on_alloc=1`) | No more written memory of a restored guest than without it, within a spread of 6.6 MiB: 162,352 KiB against 162,965 KiB after a workload (M-166) |

## Parameters and the measurement that chose each

A rebuild starts from these values. "Not measured" means the value was chosen without a measurement: a candidate for tuning, never a
reason to change it without one.

### Threads, pool and allocator

| Parameter | Value | Chosen by |
|---|---|---|
| Worker pool: idle threads kept | 32 | Partly measured: 8 against 32 only, with the CPU-matched pick (M-108); no other size tried |
| Worker pool: idle wait | 2 s | Not measured: "an idle sandbox keeps none past two seconds" |
| Hand a job to the waiter on the giver's CPU | Rule | Measured (M-108) |
| Sentry thread stack | 512 KiB | Not measured |
| jemalloc | 16 arenas; thread caches up to 4 KiB (forced at build: `narenas:16,tcache_max:4096`); decay and background threads at jemalloc's defaults | Measured: 1, 2 and per-CPU arenas and 8-slot caches each lost a row. No release at idle, and no background thread ([Measured and not taken](#measured-and-not-taken)) |
| Padding to cache lines | The shards of the record-lock table and of the futex queues (128 bytes each), and the view's table of moves; three per-call objects of the Linux half aligned to 128 bytes: the thread's page state, the space's record and its handle ([architecture.md](architecture.md#cache-lines)) | A pad of one more field needs a measured gain. Two pads of the view measured none and came out (M-151, M-247). The three per-call objects measured one: `null_call` 1.016 to 0.997 and `null_call_4proc` 1.019 to 1.005 of sandbox-lab's (issue 0216). The futex shards at 128 bytes rather than 64: `messaging_threads` about 6 % faster, `perf bench futex hash` about 1 % slower (issue 0214) |
| Record-lock shards | 32, each of 16,384 ranges | Not measured |
| Futex queue shards | 64 | Not measured |

### The round trip and the switcher

| Parameter | Value | Chosen by |
|---|---|---|
| The way into an application | The calling thread's page only; no enter by `ioctl` | Taken to have one way in. Measured after: a round trip 22 ns shorter, since the exit no longer zeroes and guards a frame of 160 bytes (M-135) |
| Futex look before sleeping | 5 us on a sentry of more than one CPU; none on one CPU, where the waker cannot run meanwhile | Measured, 0, 3 and 30 us: a token passed between two threads 9,230, 178 and 184 ns; an 8-thread mutex 631, 572 and 602 ns (M-112). Then 3 against 5 us in one guest (issue 0213, D-66): at 3 us 6.5 to 11.2 % of `gv_futex_roundtrip`'s round trips slept, at 5 us 0.03 %; 5 us over 3 us 0.964 (floor 1.000); the longer look costs `nginx_keepalive` 2.3 points and `context_switch` 1.3, where a looking waiter holds a CPU a waker wants |
| Futex waiter table | 1,024 counts, one page | Not measured; a collision only costs an exit |
| Futex look's clock read | Every 8 looks of the 5 us spin | Not measured |
| Held numbers a thread | 2: the two descriptors it named last, so a loop that reads one descriptor, or reads one and writes another, takes each hold once and writes no count that other threads of the descriptor share | Not measured: set by the calls' shape |
| Answer slots | 8 a thread | Not measured: set by the answered kinds in use |
| Kick loop | No backoff; a yield every 64 tries; one log line at 100,000 tries; tries until the kick lands, the thread leaves or ends | Not measured. A bounded loop that gave up left a signal unseen while the application made no call (revision 24) |
| The wait for a thread a kick cannot wake | At most 1 ms after the kicks, looked at every 20 us; an exec looks again from 10 ms apart, doubling to 1 s | Not measured. The check that reads a thread's end costs 3 user instructions a call; two earlier forms cost 12 and 4 (M-147, M-240) |
| The check of a map request against the sentry's mappings | Walks under RCU between two reads of the writers' count; takes the lock only where a writer is at work | Measured: a map and unmap from 8 processes at once 3,856 to 3,466 ns, from 4 processes 3,638 to 3,431, from one 3,392 to 3,390 (M-121) |
| A blocking socket write | Carried with a least count | Measured with a lab build: `messaging_threads` 3.831 s to 3.218 s, its kernel instructions a fifth fewer; `tcp_latency` and `unix_latency` do not move (M-148) |
| I/O request bound | 1 MiB, 64 ranges | Not measured (the switcher's bound) |
| Socket copy piece | 8 MiB | Not measured |
| `sendfile` piece | 1 MiB | The form is measured: a server that sends a file of 1 MiB serves 14,521 requests a second where the copy through the sentry served 9,763 (native 14,188), with 0.93 CPUs busy for 2.29; a copy of 64 MiB takes 0.579 s for 0.615 (M-195). The size is not measured |

### Descriptors and files

| Parameter | Value | Chosen by |
|---|---|---|
| The sentry's descriptor table room | 1,024 numbers, taken by a duplicate to number 1,023 that is closed at once, after the last fork and before the first thread; halved while the limit of open files refuses it | Measured. The guest kernel waits one RCU grace period, 5.5 to 27.8 ms (M-186), each time a table that threads share doubles. A sandbox that runs one command: 19.6 ms to 4.83 ms; 20 at once 22 % less; `ripgrep_16procs` 10 % less, `shell_loop_16jobs` 8 %; `open_close` 0.6 % slower and no other case. 3,000 files kept open: six waits to two. Room for 256 costs 2.1 KiB and waits again once the sentry passes 256 descriptors (M-139, M-162) |
| Thread descriptor cache | 4 slots | Measured, 1 against 4: a pipe's write and read 1,463 to 1,245 user instructions, 5.7 % less time (M-113) |
| Dense descriptor numbers | Below 4,096 | The change measured; the bound not |
| A regular file's slot in the pages of numbers | At its open | Measured against the 8th call: `ripgrep_1thread` 15 % less time, `ripgrep_16threads` 10 to 12 %, `tar_create` 13 %; an open with its close alone 2 to 3 % more (M-229) |
| When a table takes its pages | After 64 units: an open of a regular file counts 2, a call that asks for a slot counts 3. So 32 opens, or 22 such calls | Measured. Pages at the first open cost each process a mapping, about 13 us: `fork_exec_4proc` 6.5 % slower and `shell_loop_16jobs` 10 %. With the threshold both read even. Without the count of calls, 1,600 commands that each write ten lines to the null device take 2.2 % more time and 4.2 % more cycles (M-138, M-230) |
| A slot for a file its table did not name at its open | At the 8th call of the file, or the 8th write of a sink | Measured at the file table that revisions 21 to 29 held, 1 against 8: at 1, `rg -j4` put 25,800 files in the table and ran slower; at 8, fewer than 200 entries (M-114). No other value measured |
| File systems of the file answers | ext4, tmpfs, XFS, Btrfs, NFS, overlay; FUSE where the file seeks | Measured: a read of 4 KiB of cached NFS takes 0.71 of the time before; on an overlay fio's random reads go from 1.70 to 1.03 times native and `dd`'s reads from 2.07 to 1.07. Uncached NFS, FUSE through a daemon, walks and searches do not move (M-145, M-237) |
| The null device's sink | A `write` answered with its count, no byte read | Measured: 0.600 us to 0.0887 us (M-147) |
| An open's question of the opened file | Type and inode only (`STATX_TYPE` and `STATX_INO`: a mask of every basic attribute makes NFS revalidate and flush the file); an exec asks every attribute for its set-id bits and owner | Measured on uncached NFS: `rg` sends 25,442 requests for 26,734 (native 24,899); `nas_find_uncached` 0.894 and `nas_rg_uncached` 0.916 of the time before; 50 user instructions less an open. A `readlink` of a mount's root then answers `EINVAL` with no question, since a mount's root is a directory: `rg` sends 24,903 (M-190, M-191, M-238) |
| `epoll` interest table | A hash map; a wait writes each event once | Measured: a wait of 1,000 ready events 246,643 to 98,424 user instructions; gVisor's benchmark of 1,024 events 0.765 of the time before (M-199) |
| `epoll` buffer | 1,024 events, kept a thread | Measured (a 1,024-event wait cheaper); 1,024 is libuv's request |
| The look for asynchronous-I/O signals | No lock; only where the call's kinds of file meet the armed kinds | Measured in three steps on nginx, which arms the signal on its workers' channels: +9.9 % and +13.9 % requests with 32 and 1,000 kept connections, then +8.1 % and +7.5 %, then +1.3 % and +1.8 % (M-149) |

### Paths

| Parameter | Value | Chosen by |
|---|---|---|
| Top links | 4 names of 8 bytes, compared as one word under a mask | The form measured: 87 to 98 user instructions less an open from the root than the scan before it, and no time a run shows (M-252) |
| First read of a path string the switcher did not copy | 256 bytes, then the rest of each page | Measured with three other steps together |
| The anchor of a relative call | Shares the directory's path | Measured: user instructions 6.7 % fewer in `find_stat`, 7.1 % in `du_tree`, 3.8 % in `find_names`; time 0.7 to 1.0 % less, as much as code placement moves (M-192) |
| Shared lines of the path calls | Six steps: no question of the file system at the last close of a regular file; no umask where an open makes no file; the descriptor limit read with no lock; no change count for a file into a free number; the last close borrows the kernel's host; an open's descriptor keeps the host through a handle of the opening thread | Measured as a series: `rg -j4` 2.7 % and 2.4 % less time on two sets of host CPUs (24 and 20 of 24 rounds faster), `rg -j1` 0.6 % and 0.3 % (M-146) |
| A `readlink`'s first buffer | 256 bytes of the stack; a target that fills them is asked again with 4,096 bytes | Measured: 108 user instructions of 2,753 fewer for a name that is no link, 1,307 ns for 1,327. Most names asked are no link: 86.8 % of the 895,595 `readlink` calls of one build answer `EINVAL`. No other size tried (M-144, M-264) |
| The check before a `..` | No request where a lookup of the same walk passed the directory | Counted, not timed: a compiler's path with three `..` takes 2 requests where the check alone took 5. 458 of 594,860 calls of the workloads walk a `..` (M-193, M-253) |
| The list of a file's attribute names | Held in 256 bytes of the stack where it fits | Not measured |

### Arguments and waits

| Parameter | Value | Chosen by |
|---|---|---|
| Argument copies: `poll` and buffers | The first 8 entries of a `poll` or `ppoll` array (64 bytes) and the timeout of `ppoll` (16); the first 4 entries of an array of buffers of `readv`, `writev`, `preadv`, `pwritev` (64 bytes) | Counted (requests removed); not timed |
| Argument copies: `select` | For `select` and `pselect6`, the read set, 128 bytes (`FD_SETSIZE` bits), and the timeout, 16 bytes; the sets are written at the thread's return | Measured: a `select` that does not wait 1,756 ns to 1,057 ns, two read requests to none. A longer set and the two other sets stay requests (M-142) |
| Argument copies: messages | The header of `sendmsg` and `recvmsg`, 56 bytes; the first header of `sendmmsg` and `recvmmsg`, and the timeout of `recvmmsg` (16 bytes). The array of buffers that a header points at stays a request | Measured: a `sendmsg` with its `recvmsg` 3,025 ns to 2,652 ns; `sendmmsg` with `recvmmsg` 4,621 to 4,134 (M-142, M-143) |
| Argument copies: small values | The length of `getsockopt`, `getsockname` and `getpeername` (4 bytes); the set and timeout of `rt_sigtimedwait` (8 and 16); the header of `capget` (8) | Measured: `capget` 2,481 ns to 691 ns; `getsockopt` 1,653 to 1,023; `getsockname` 1,608 to 977; `rt_sigtimedwait` with no wait 1,337 to 839 (M-143) |
| `getrusage` of a thread | One read of the caller's usage, no other thread's | Measured: 1,782 ns to 1,320 ns (M-143) |
| The lookup of many descriptors | More than 4 (the size of the thread's cache), in runs of 256 a lock | Measured: a `poll` of 1,024 ready descriptors 105.9 us to 61.2 us; a `select` of 512, 55.4 us to 35.0 us. A `poll` of one descriptor keeps its path: 2,521 user instructions for 2,517. Neither 4 nor 256 was swept (M-142, M-200) |
| A timed wait whose end has passed | One sleep of 1 ns in the guest kernel, which the guest kernel stretches by the thread's timer slack, where no sleep timed the wait yet and the end plus the slack has not passed: a sleep, a futex wait (not a PI lock), a semaphore operation, and a poll, a signal wait or an `io_getevents` whose timeout is not zero. An epoll wait, a message queue, a PI lock and a zero timeout end at once | Measured: each such row takes 54.1 to 55.8 us for 52.7 to 53.4 us natively and leaves a busy thread on its CPU 0.76 to 0.89 of it for 0.89 to 0.90; the sentry before took 0.75 to 1.7 us and left 0.51 (M-268). `call_nanosleep_0`, `call_clock_nanosleep_0` and `gv_sleep_0` read 1.01 times native (M-267) |
| Metrics switch re-read | Every 256 calls | The batch form measured (fewer instructions a call); 256 not |
| Copy routine tiers | Up to 64 bytes in loads; up to 512 bytes by 64 | Measured as a whole; tiers not swept |

### Processes and memory

| Parameter | Value | Chosen by |
|---|---|---|
| The release of an exec's old address space | A thread that execs lets its old address space go at the first of: its first sleep in a wait of the new program; its end; 10 ms after the exec | Measured, 100, 10 and 1 ms. A parent of 300 MiB that writes at once after a fork whose child execs keeps 60 %, 6 % and 1 % of the copy. No A/B of 16 or 48 rounds tells the three apart in time (M-172) |
| The sweep of old address spaces | Runs on the end-wait thread; drops each old-space slot that let go by itself; sets the timer for the oldest slot that stays, no sooner than 1 ms after itself | The form is measured: about 600 user instructions more a fork, exec and wait, 0.05 %; no case slower by an interval that excludes 1 but `shell_loop`, 0.5 %, of which 0.3 to 0.4 % comes with builds that behave as before. A first form that set the timer for each exec's own time ran four shell loops 4.1 % slower. The 1 ms is not measured (M-140, M-227) |
| The mapping of a thread's shared pages | Through the spare space for every thread, whether a later thread reuses it or not | Measured where no thread is reused (a nice value was set): the parent above peaks at 321 to 323 MiB for 601 MiB, and a lock of a file the old image mapped is free 20 ms after the exec in 100 of 100 rounds. Its A/B of time on a quiet host is owed (M-141) |
| Memory watch: the soft limit | The hard limit less a sixteenth | Design goal, not measured |
| Memory watch: the wall | Memory that reclaim cannot drop within a sixty-fourth of the limit, at most 16 MiB | Design goal, not measured |
| Memory watch: a churn | In one second at least 1,024 file pages fault back in, and at least a quarter of the cgroup's file pages; for 3 looks in a row | Design goal, not measured |
| Memory watch: its pace | A look at most once a second for the churn; 50 ms after a look that ended nothing; 20 ms while an ended process frees its memory; 2 s between two ends unless the memory is below the wall or a charge reached the hard limit; a look more than 3 s after the one before gives no rate | Design goals, not measured. Drilled: four allocators at a limit of 128 MiB end within 300 ms with no charge at the hard limit and no kill by the kernel (M-170) |
| The sentry's code before its cgroup holds it | The launcher asks for read-ahead of the binary's loaded segments | Drilled: without it and without the early look after an end, the kernel ended the sentry in each run of the four-allocator drill (M-170) |

### The guest kernel and the build

| Parameter | Value | Chosen by |
|---|---|---|
| Build profile | Fat LTO, `opt-level` 3 | Within the spread; kept by the owner's choice |
| BPF JIT in the guest recipes | On | Measured: 3 to 10 % of each row |
| Guest mitigations | Off by default (a template option) | The cost of `auto` measured (a null call +0.6 %, fork and exec +6 to 10 %); decided by the owner |
| Indirect branch barrier | A template option, off | M-39; decided by the owner |
| Zeroed stack variables (`CONFIG_INIT_STACK_ALL_ZERO`) | Compiled into every recipe | Measured: 3.2 % of the micro calls in the sentry, 2.8 % natively; the cheapest of the three (M-165) |
| A random offset of the kernel stack (`randomize_kstack_offset=on`) | A template option, off | Measured: 6.3 % of the micro calls in the sentry, about 30 ns at each kernel entry, and a call of the sentry enters twice (M-165) |
| Zeroed allocations (`init_on_alloc=1`) | A template option, off | Measured: 4.8 % of the micro calls in the sentry; a fork and exec 1.20 and 1.09 in two cycles; no more written memory of a restored guest (M-165, M-241, M-166) |
| vDSO place | A random page in 2^27 above the mapping area, off the sentry's code | Correctness: the older random place failed starts |

### Observability and the rest

| Parameter | Value | Chosen by |
|---|---|---|
| Watchdog | 180 s in the OCI runtime, checked every quarter of the bound (45 s) by a thread of its own, which exists only where the launcher asks for a watchdog. A node's sentry has no such thread: it checks at each health request, which the agent sends only while a diagnostics lease samples | Not measured ("as gVisor's"). An idle sentry of a node so has no thread that wakes by itself |
| Log | 1,024 bytes a line; burst 20, refill 1 a second | Not measured |
| Agent's log ring | 64 KiB | Design goal, not measured |
| Network helper round trip | Design goal 20 us | Measured 12 to 24 us (M-37) |

## Measured and not taken

Each row was measured, or bounded, and left out. A rebuild does not measure it again without a new reason.

| Idea | What the measurement showed | Why it is out | Evidence |
|---|---|---|---|
| Give an idle sentry's freed pages back after 10 s | 1.2 to 1.5 MiB less anonymous memory, a quarter to a third; the next burst 717 to 718 ms for 719 to 741 ms | Built, then reversed by the owner: the memory is small against a thread that stays 10 s more and about 400 page faults at the next burst | M-244 |
| jemalloc's background thread; `dirty_decay_ms:0` | With the background thread the sentry does not start: its start needs one thread. Decay of 0 gives the floor, 3,156 to 3,172 KiB | A second thread at the start; a system call at every free | M-244 |
| Descriptor room of 256; room of 256 and a thread that grows the table ahead once it is three quarters full | 2.1 KiB a sandbox, and a wait again once the sentry passes 256 descriptors; the thread was not prototyped | The owner chose 1,024: 8.6 KiB a sandbox, and no wait below 1,024 descriptors | M-139 |
| End the old address space on the exec's own path | A loop of one shell 6.1 % slower, a fork and exec 1.3 % | The teardown of a large copy is long | M-226 |
| Let an ending thread's address space go on its own path before its process's end is heard | A loop of one shell 3.5 to 3.8 % slower, a fork and exec 0.8 to 2.4 % | Not built. The address space outlives the end by a moment, and a lock of a file it mapped with it. Left to the owner | M-226 |
| End it on another thread woken at each exec | A loop of one shell 3.4 to 4.0 % faster, but four shell loops at once 9.4 % slower; the same thread at nice 19 makes 16 loops 10.8 % slower. The wake alone, by an eventfd or by a channel, costs 0.5 % of one loop and 1 % of 16 | With as many loops as CPUs the thread has no idle CPU: its wake at each exec takes one from an application. It also costs a thread a sandbox | M-226 |
| A sweep time of 100 ms or of 1 ms | 100 ms leaves 181 MiB of a 300 MiB copy and the parent's writes 39 % slower; 10 ms leaves 19 MiB and writes 6 % slower; 1 ms leaves 3 MiB and no slower write. No A/B of 16 or 48 rounds tells the three apart in time | The owner chose 10 ms: it bounds the copy at what a parent writes in 10 ms, with one wake in 10 ms under a run of execs | M-172 |
| A sweep that the watchdog's thread, or a thread started at each exec that keeps an address space, triggers every 2 s | The kept copy goes 2 to 4 s after the exec (45 to 90 s on the watchdog); a thread started at each such exec made 20 starts at once 0.9 % slower | The watchdog has a thread only where the launcher asks for one, and a node's sentry has none; the timer on a thread that exists costs no thread | M-226 |
| A timer set for each exec's own time | `shell_loop_4jobs` 4.1 % slower, `shell_loop_16jobs` 1.6 %, `fork_exec` 0.9 % | The sweeping thread woke at the rate of the execs | M-227 |
| A file's entry at its open by the sentry alone, with two requests | `ripgrep_1thread` 8 % faster, `tar_create` 6 %; `ripgrep_16threads` 11 % slower, an open with its close 29 % slower: 0.88 us a file under the table's lock | Many threads lose. The pages of numbers do it with no request | M-137 |
| The pages of numbers at a table's first open | `fork_exec_4proc` 6.5 % slower, `shell_loop_16jobs` 10 % | A mapping for every process, under a lock all processes share | M-230 |
| The requests of the file table of revisions 21 to 29 through the page | `ripgrep_4threads` 1.007 of the time, user instructions 1.0003 | No gain: few files reached the table. Measured twice, dropped twice | M-250 |
| A pad for the view's lock; a pad for the view's link words | `rg -j4` 1.008 and 1.002 with the first pad, 10 of 24 rounds faster; 1.001 with the second | No gain | M-151, M-247 |
| A handle allocation for every descriptor, not only an open's | A pipe and a socket paid a second allocation of 32 bytes (read in the code); with it removed `rg -j4` reads 0.997 | Reversed for the descriptors that no open makes | M-247 |
| A thread's own copy of the view's mounts | Failed three tests: it holds mounts past their unmount | Not kept | M-247 |
| A lookup of a real directory with no lock and no count of the mount's root | The lock and the count are 1.5 % of the cycles of `rg -j4` | The risk is in the unmount | M-247 |
| Shards of a process's descriptor table | The table's functions are 2.6 to 3.1 % of the cycles of `rg -j4`; its waits 0.5 % | The lowest free number is one record every open and close writes | M-247 |
| A close that takes the open file whole | 1.1 % more user instructions in `rg` | The landed form adds none (0.9994) | M-252 |
| A directory in the pages of numbers; a `stat` of one name answered by the switcher | Calls of a directory are 20 % of the calls of `find_names`; `stat` calls 39 % of `find_stat`'s. Not prototyped: gains of 4 to 7 % and about 25 % are design goals, not measured | The second lets the guest kernel resolve a tenant's name with no check of the sentry | M-245 |
| Four small costs of the switcher's hot path (6 to 25 instructions each) | A first form: `null_call` 1.1 % less, a `write` to the sink 1.9 % more. A last form: no difference outside the spread of one kernel's guests | Below what the harness shows, about 1 % of a round trip; 39 lines and two more kernel internals | M-249 |
| Drop the rule that a call's own asynchronous-I/O signal is pending at its return | nginx +4.9 %, +6.4 % and +8.1 % requests | The look by kinds took most of that and kept the rule | M-248 |
| Keep "no link" and "no such name" answers of `readlink` | A lab build that never drops an answer: 794 ns for 1,321; a build of redis 1.4 to 1.6 % faster. Under one count of name changes in the guest kernel: 88.3 % of a build's calls for a bound of 89.3 % | A writer outside the sentry changes names. One count at the kernel's hooks is not exact, and a change that passes no hook is a wrong answer that nothing reports | M-234 |
| `getxattr` of a path through the attribute list first | A `getxattr` of a path costs about 3,000 ns past native as built | It would answer "no data" where Linux refuses. The safe form is a path request of the switcher, about 1.2 us for 3.3 us (design goal, not measured) | M-223 |
| Copy rows for the length of `accept` and `recvfrom`, the third argument of `ioctl`; fewer calls for `chdir`, `statfs`, `chmod` | 1,480 to 2,003 ns past native for the three path calls | Linux reads the length of an address after the wait, so a copy from before it is a read a program could tell; most `ioctl` requests write through their third argument or take a number; each call of the three path calls does what its answer needs | M-223 |
| A thread's descriptor cache that holds a strong reference until a close clears every thread's cache | The file lookup is 4.8 % of `messaging_threads`, where 400 threads share open files. The gain is about 3 % of that case and under 1 % of the walks (design goal, not measured) | A reference kept past a close keeps the file open: a pipe's end of file, a lock and an unmount wait for it | M-245 |
| A message left to the enter; an `epoll_wait` answered by the switcher; stack buffers for a short `poll` | A `sendto` pair is 1.28 us less than a message pair; `epoll_wait` with no wait is 8.8 times native; the stack buffers bound at 130 ns of 1,160 | The header would be read again from memory another thread can change; the others change the patch or were not prototyped | M-232 |
| The lookup of many chosen inline | 36 user instructions more for a `poll` of one descriptor | A function of its own keeps the short path | M-232 |
| The stack offset and the zeroed allocations as defaults | 6.3 % and 4.8 % of the micro calls; all three hardenings 8.2 % of micro and 4.2 % of the workloads | Left as template options | M-165 |
| The check of a thread's end around each enter; the same with its slow path inlined | 12 user instructions a call and `null_call` 1.015; 4 instructions and 380.7 cycles for 366.7 | Only a kicked thread reads its end; the slow path stays out of line | M-240 |
| The opened file's attributes returned by value | 108 user instructions more an open and close | Converted in place: 50 fewer | M-238 |
| A `write` of NFS or FUSE answered by the switcher | Its exit is about 0.5 us: 2 % of a FUSE write or less; fio's writes run at 0.98 to 0.99 of native's rate | Nothing to gain | M-237 |
| A read of the thread's CPU clock at its end | One host call of 199 ns, 0.2 % of `fork_exit` | Not taken; the process's CPU time stays short by the ended threads' last slices | M-240 |
| A cache of paths in the sentry | No form built. A hit would make a stat about 1.5 us where it costs 3.3 us (design goal, not measured); the bound of a kept `readlink` answer is in the row above | Set aside: every form holds state that a writer outside the sentry (the guest's agent's uploads, the node's later mounts) makes stale, and a form that checks the rights itself would carry the kernel's rules of rights | M-234 |
| AMX tile data for tenants (`ARCH_REQ_XCOMP_PERM` stays refused, as before Linux 5.16) | About 8 KiB more for each thread that uses it, and a signal frame that grows (design goal, not measured) | A cost in density and in a switch's time that no tenant workload asks for; gVisor hides AMX too; it needs a new switcher revision | Not measured |
| A lock of the sentry's code in memory | Nothing measured | The launcher's read-ahead was chosen first; a locked page cannot be dropped under the host's pressure | M-170 |
| A timed wait whose end has passed ends with a yield of the CPU and no sleep, as gVisor's scheduler ends it; or it ends at once, a difference recorded | gVisor's form takes 0.28 of native's time for a sleep of zero (14.8 us for 53.3 us) and keeps 1.8 to 1.9 CPUs busy; the sentry that ended at once took 0.01 of native's time and a whole CPU | A program that sleeps zero time, or a few nanoseconds, to give its CPU away expects the slack: the owner chose Linux's form | M-267, M-268 |

## Owed measurements

| Owed | Why |
|---|---|
| The indirect branch barrier at the current revision | Last measured at revision 11 |
| The pool size, idle wait and stack; the 1 ms gap of the sweep; the 1 ms wait for a thread in a killable sleep; every pace of the memory watch | Chosen without a measurement of other values |
| Kernel memory of the shared pages | Not measured |
| The A/B of time of the shared-page mapping where no thread is reused | Its readings on a loaded host disagree in sign (M-228) |
| The sweep's time against a build: 1 ms and 100 ms | Only 10 ms ran, five rounds: wall time 1.000 (M-226) |
| The descriptor room in a node's own start | Its sentry has other binds and a control channel, so its table first grows at another descriptor (M-139) |
| Read requests by call over the census | Each costs about 300 ns; nobody counted which calls still make them (M-142) |
| The exits of an nginx request at revision 30 | Counted at revision 29 only: 3 a request (M-248) |
| The rows that got faster between the two full runs of revision 30 and that no change explains | No A/B was made (M-224) |
| `stat` 1 % slower at revision 30 | It runs no line that the revision changed; not explained. An open with its close is 3 % slower too, explained: the question of the file's file system, the slot's store and its clearing (M-136) |
| Tail latency of servers in the sentry | The maximum of nginx with 1,000 connections: 67 to 360 ms against 13 ms natively (M-222) |
| A quiet host | Every row ran in a KVM guest of a shared lab host; a run on a quiet hardware node is owed |
| The sentry with snapshot and restore, many guests, a CPU quota, a cold page cache, a non-root user | Never measured |
| CPUs with BHI or Retbleed mitigations | Not measured |
