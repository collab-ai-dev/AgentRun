# Census probes: the sentry from outside

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The census workloads that start sentries of their own and probe them from outside, as a launcher, an operator or an OCI runtime does (`obs-probe`, `obs-oci-probe`, `oci-spec-probe`, `cgroup-probe`), the probe of what root in the sentry must not reach (`escape-probe`), and the agent's drills in a census guest (`agent-drill`): every line each one prints and the rule of each verdict |
| Owner area | sentry |
| Depends on | [sentry/census-probes.md](census-probes.md), [sentry/gates.md](gates.md#the-census), [census/workloads.tsv](census/workloads.tsv), [census/known-differences.tsv](census/known-differences.tsv) |

Most census workloads run one program twice, natively and in the census's sentry, and the gate compares the two runs. The workloads of
this page do not fit that form. Four of them run **natively only**, as root: each starts sentries or containers of its own and checks
them from outside, where a launcher, an operator and an OCI runtime stand. One runs **in the sentry only**, as root: natively root
holds every right that it tries. One is not a workload of the census's list: the final regression gives it to the driver as an extra
workload. All six name root in their header, so the census of a tenant with no root runs none of them.

No line of these workloads is compared with a second run, and [census/known-differences.tsv](census/known-differences.tsv) holds no
entry for them. Each workload judges itself: it prints one verdict line a check and ends with status 0 only when every check passes.
The gate counts any failed round of a native-only workload, and of a sentry-only workload, as a regression
([gates.md](gates.md#the-census)). A line still never holds a time, a process id or an address, so two reports of one build read the
same.

The census guest holds the binaries of the run in `/sentry/`: the sentry as `/sentry/agentrun-sentry` and, when the driver is given
`--oci BINARY`, the OCI runtime as `/sentry/agentrun-sentry-oci`. The sentry's options are those of
[confinement.md](confinement.md#the-command-line); the runtime's commands are those of [oci.md](oci.md).

## Notation

- **V** is a verdict: `ok`, or `FAIL (<detail>)`. A probe that prints verdicts prints each as `<label>: V`. A `FAIL` sets the
workload's exit status to 1; the workload still runs every later check. The detail is free text for the reader of a report (a status,
a count, the lines of a log); it may span lines, and no tool reads it.

- **E** is the name of an errno as `strerrorname_np` gives it (`EROFS`). **RP** is `ok` for a result of 0 or more, else **E**.

- `<d>` is the workload's temporary directory (`mktemp -d`), removed at exit. `<pid>` is a decimal process id.

- **The waiter** is the sentry's waiting parent ([confinement.md](confinement.md)): the process the launcher started. The launcher
holds its process id; the sentry is its child.

- **The binds** are the two view mounts `--bind / / --bind /tmp /tmp`.

- "A log line matches `X`" means a search of each line of the log for the regular expression `X` (POSIX basic syntax, as `grep` reads
it). A JSON record is one line; its fields come in the order of [confinement.md](confinement.md), with no space after a colon or a
comma, so an expression may name two neighbors (`"event":"refused request","what":"socket-filter","nr":54,`).

- `|` between two texts separates alternatives.

## obs-probe

| Field | Value |
|---|---|
| Runs as | root |
| Modes | native only |
| Compared by | exit status (0 when every verdict is `ok`) |
| Needs | `/sentry/agentrun-sentry`; `python3` with `ctypes`; `/bin/sh`, `sleep`, `grep`, `head`, `tail`. No network, no OCI runtime |
| Written as | A shell script that starts four sentries (six on a probe build) one after another, each with `--exec`, and reads each sentry's log file and dump with `grep` and a short Python reader of JSON lines. An equivalent in any language is free as long as the lines are the same |

**Purpose.** The probe pins the sentry's own observability as a launcher and an operator see it from outside: the log on the
descriptor the launcher gives, the dump read through the waiter, the record of a refused call or request, the watchdog's finding of
a thread that stays in the sentry, and the last words of a sentry that a fault or a panic ends.

**Two builds.** The probe decides by itself which build it runs on. A build with the `watchdog-probe` feature serves three test calls
far past the call table; a release build refuses them with `ENOSYS`:

| Call number | With the `watchdog-probe` feature | Release build |
|---|---|---|
| `0x5e0001` (6160385) | Stays in the sentry for the seconds of its first argument (at most 600), waking every 100 ms, and never marks a wait; then answers 0 | `ENOSYS`, counted and logged as a refused call |
| `0x5e0002` | Recurses in the sentry's own code until the thread's stack ends: a `SIGSEGV` of the sentry | `ENOSYS` |
| `0x5e0003` | Panics in the sentry's own code with the message `watchdog probe: a panic of the sentry's own code` | `ENOSYS` |

On a probe build the workload prints 30 verdict lines; on a release build it prints 18 verdict lines and three fixed lines that say
what it left out. Both forms end with status 0 when every verdict is `ok`.

**How it starts a sentry.** "Start a sentry `<name>` with a watchdog of W seconds and program P" means:

1. Make the directory `<d>/<name>`.

2. Run `/sentry/agentrun-sentry --confine <d>/<name>/root --bind / / --bind /tmp /tmp --log-fd 3 --watchdog W --exec P...` in the
background, with descriptor 3 open for writing on the new file `<d>/<name>/log`, standard input from `/dev/null`, and standard output
and standard error in `<d>/<name>/out`.

3. Write the process id of that command, which is the waiter's, to `<d>/<name>/pid`.

4. Wait until a line of the log holds `"event":"sentry started"`: at most 100 tries, 0.1 s apart.

**How it reads a log.** `events(log)` reads each line as JSON and gives the value of its `event` field (`?` when there is none); a
line that is not JSON gives `NOT-JSON line <n>`. `field(log, event, name)` gives the named field of the first record of that event
that has the field.

### The log and the dump of a running sentry

The probe starts sentry `one` with a watchdog of 4 seconds and the program `/bin/sh -c 'sleep 30'`, sleeps 1 s, and reads
`events(<d>/one/log)`. After the fourth line it runs `/sentry/agentrun-sentry --dump <pid of the waiter>` with its output and its
errors in `<d>/one/dump`. `<child>` is `field(log, "sentry started", "pid")`; `<id>` is `field(log, "start", "build_id")`.

| Line | What the probe checks | `ok` when | Detail of a `FAIL` |
|---|---|---|---|
| `== the log and the dump of a running sentry` | Section header | — | — |
| `each line is one JSON record: V` | Every line of the log | No line gives `NOT-JSON` | `a line is not JSON` |
| `a start record: V` | The events of the log | One event is exactly `start` | `none: ` and the events |
| `the waiting parent names the sentry: V` | The events of the log | One event is exactly `sentry started` | `none` |
| `the start names the build id: V` | `<id>` | It has 40 characters | `<n> digits` |
| `the dump reads the sentry through its waiting parent: V` | The status of the dump command | 0 | `status <n>` |
| `the dump names the sentry and its build: V` | The dump's first line | It matches `^sentry <child> binary .* build-id <id> ` | The first line |
| `the dump lists the sentry's threads: V` | The count of lines that start with `thread ` | 2 or more | The count |
| `the dump gives frames as offsets of the build: V` | The dump's lines | One line starts with two spaces, `frame` or `scan`, a space and `+0x` | `none` |
| `the dump names each thread by its id in the sentry: V` | Each line that starts with `thread ` | Every one holds `sentry-tid` and a digit | `a thread without it` |
| `the dump names frames from the binary's own symbols: V` | The dump's first line, then its frames | The first line does not hold `(no symbols)`, and one line matches `^  frame +0x[0-9a-f]* [^ ]*+0x` (an offset, a space, a name, `+0x`) | `the binary has none`, or `no frame has a name` |

When one of the first seven verdicts is a `FAIL`, the probe prints three diagnostic items after the seventh verdict: the line
`-- for the failures above: the log's sentry <child>, build <id>; its tasks and the dump`, the names of `/proc/<child>/task` on one
line, and the first 40 lines of the dump. A passing run prints none of them.

The ninth check holds because a confined sentry has a PID namespace of its own: the dump names each thread by its id in the guest and
by its id in the sentry, and the log and the watchdog use the second. The tenth holds because the shipped build keeps its symbol
table, so a dump needs no other file. The probe then sends `SIGTERM` to the waiter and waits for it.

### The dump with the control channel

A launcher of this section is a short Python program: it makes a Unix stream socket, binds it to `<d>/ctl/ctl.sock`, listens with a
backlog of 8, makes the descriptor inheritable, and replaces itself with
`/sentry/agentrun-sentry --confine <d>/ctl/root --bind / / --bind /tmp /tmp --log-fd 3 --control-fd <the listener's number> --exec /bin/sh -c 'sleep 30'`.
Descriptor 3 is the new file `<d>/ctl/log`, standard input is `/dev/null`, the output goes to `<d>/ctl/out`, and no watchdog is asked.
The probe waits for `"event":"sentry started"` as above, sleeps 1 s, and runs
`/sentry/agentrun-sentry --dump <pid of the waiter> --dump-control <d>/ctl/ctl.sock` with its output and errors in `<d>/ctl/dump`.

| Line | What the probe checks | `ok` when | Detail of a `FAIL` |
|---|---|---|---|
| `== the dump with the sentry's control channel` | Section header | — | — |
| `the dump asks the sentry's control channel: V` | The status of the dump command | 0 | `status <n>: ` and the dump's first 3 lines |
| `the dump joins a sentry thread to the tenant thread it serves: V` | The dump's lines | One line matches `^  tenant pid [0-9]* tid [0-9]* sleep ` | `<n> tenant lines; ` and the first three `thread ` lines |

A sentry started with `--exec` serves its control channel beside its program, so the dump joins each thread of the sentry to the
tenant thread it serves, by the thread's id in the sentry's PID namespace. The probe then sends `SIGTERM` to the waiter and waits.

### A refused call, and a thread that stays in the sentry

The probe starts sentry `two` with a watchdog of 4 seconds. Its program is `/usr/bin/python3 -c` with a script that loads the C
library through `ctypes` and makes two raw calls: `syscall(0x5e0001, 9)`, then `syscall(0x5e0001, 0)`. The probe then polls the log,
at most 150 times, 0.1 s apart: a line that holds `"event":"thread stuck"` says **probe build** and ends the poll; a line that holds
`"event":"end"`, or the last try, ends the poll with **release build**.

On a probe build the first call keeps its thread in the sentry for 9 s, and a watchdog of 4 s (a check each second) finds it. The
probe takes a dump of the sentry into `<d>/two/dump` for a reader and checks nothing in it. It prints:

| Line | `ok` when | Detail of a `FAIL` |
|---|---|---|
| `== a refused call, and a thread that stays in the sentry` | Section header | — |
| `the watchdog names the stuck thread: V` | A log line matches `"event":"thread stuck".*"comm":"python3"` | The lines of the log that hold `thread stuck` |
| `the watchdog names the call that the thread is stuck in: V` | A log line matches `"event":"thread stuck".*"call":6160385` | The same |
| `the watchdog logs a stop once: V` | Exactly 1 line holds `"event":"thread stuck"` | The count of lines that hold `thread stuck` |
| `the watchdog gives the call's first arguments: V` | A log line matches `"event":"thread stuck".*"args":"0x9,` | The lines that hold `thread stuck` |
| `the watchdog gives the guest kernel's view of the sentry thread: V` | A log line matches `"event":"thread stuck".*"host_state":"[RSD]".*"host_call":[0-9]` | The same |

On a release build it prints instead, after the same header:

| Line | `ok` when | Detail of a `FAIL` |
|---|---|---|
| `the build has no watchdog probe: the call is refused` | Fixed line | — |
| `a refused call is logged once with its number: V` | Exactly 1 line matches `"event":"refused call".*"nr":6160385`: the program made the call twice, and the sentry logs the first refusal of a number alone | The lines of the log that hold `refused` |

Both builds then wait for the waiter's end, wait for a log line that holds `"event":"sentry ended"` (at most 100 tries, 0.1 s apart),
and print:

| Line | `ok` when | Detail of a `FAIL` |
|---|---|---|
| `the waiting parent logs the end and its code: V` | `field(log, "sentry ended", "code")` is `0` | The last 2 lines of the log |

### A request that the sentry refuses by a rule of its own

The probe starts sentry `five` with a watchdog of 60 seconds and a Python program that makes these calls through `ctypes` (with
`errno` kept) on one UDP socket (`AF_INET`, `SOCK_DGRAM`), in order:

1. `setsockopt(fd, SOL_SOCKET (1), SO_ATTACH_FILTER (26), b, 16)` three times, where `b` is a 16-byte buffer of zeros (a
`sock_fprog` of no instruction). The sentry refuses a classic BPF filter on a socket; on a UDP socket the errno is `ENOPROTOOPT` (92).

2. `syscall(29, 0, 2 << 20, 0o5600)`: `shmget` of `IPC_PRIVATE`, 2 MiB, with `IPC_CREAT`, `SHM_HUGETLB` and mode 0600. The sentry
makes no segment of huge pages.

3. It fills `b` as a `sock_fprog` of 1 instruction: the 16-bit length 1 at offset 0, and at offset 8 the address of the 8 bytes
`06 00 00 00 00 00 04 00` (a `BPF_RET` of the constant 262144). It sets `SO_REUSEPORT` to 1 on the socket.

4. `setsockopt(fd, SOL_SOCKET (1), SO_ATTACH_REUSEPORT_CBPF (51), b, 16)` twice. Each must answer 0: the sentry takes a program that
picks a listener and gives it no effect. A result other than 0 ends the program with the message
`the program that picks a listener was not taken` and a status other than 0.

The probe waits for the waiter's end and for the `sentry ended` record as above, then prints:

| Line | `ok` when | Detail of a `FAIL` |
|---|---|---|
| `== a request that the sentry refuses by a rule of its own` | Section header | — |
| `a refused socket filter is logged once with its call: V` | Exactly 1 log line holds `"event":"refused request","what":"socket-filter","nr":54,` (three refusals, one record; 54 is `setsockopt`) | The lines of the log that hold `refused` |
| `a refused segment of huge pages is logged with its call: V` | Exactly 1 log line holds `"event":"refused request","what":"huge-shm","nr":29,` | The same |
| `the record names the process and the error: V` | A log line matches `"event":"refused request".*"pid":[0-9][0-9]*,"errno":92` | The same |
| `a program that picks a listener is taken, and logged once as of no effect: V` | Exactly 1 log line holds `"event":"request with no effect","what":"reuseport-filter","nr":54,` (two requests, one record) | `<n> records; ` and the last 3 lines of `<d>/five/out` |

### The last words of a fault, and the record of a panic

Both sections print their header on every build. On a probe build the probe starts sentry `three`, then sentry `four`, each with a
watchdog of 60 seconds and the program `/usr/bin/python3 -c` with one raw call through `ctypes`: `syscall(0x5e0002)` for `three`,
`syscall(0x5e0003)` for `four`. It waits for each waiter and takes its exit status.

| Line | Build | `ok` when | Detail of a `FAIL` |
|---|---|---|---|
| `== the last words of a sentry that a fault ends` | both | Section header | — |
| `the launcher sees the sentry's fault as 128+11: V` | probe | The waiter of `three` ends with status 139 | `status <n>` |
| `the sentry's last words name the fault: V` | probe | A log line matches `"level":"error","event":"fault".*"signal":11` | The last 3 lines of the log |
| `the waiting parent logs the signal that ended the sentry: V` | probe | `field(log, "sentry ended", "signal")` is `11` | The last line of the log |
| `the last words give the faulting thread's frames: V` | probe | A log line matches `"event":"fault frames","frames":"0x[0-9a-f]*,0x` (two offsets or more) | The first `fault frames` line |
| `the build has no watchdog probe: no fault to make` | release | Fixed line | — |
| `== the record of a panic` | both | Section header | — |
| `the launcher sees the sentry's panic as 128+6: V` | probe | The waiter of `four` ends with status 134 | `status <n>` |
| `the waiting parent logs the panic's status: V` | probe | `field(log, "sentry ended", "code")` is `134` | The last line of the log |
| `the panic's record names its place and message: V` | probe | A log line matches `"event":"panic","message":"panicked at [^"]*watchdog probe` | The first line that holds `"panic"` |
| `the panic's record gives its thread's frames: V` | probe | A log line matches `"event":"panic".*"frames":"0x[0-9a-f]*,0x` | The same |
| `the build has no watchdog probe: no panic to make` | release | Fixed line | — |

A fault ends the sentry by its signal, so the waiter logs `signal` 11 and gives the launcher 139. A panic ends the sentry by an exit
with status 134, because the sentry's own filter allows it no signal to itself: the waiter logs a `code`, not a `signal`. A probe that
expects `signal` 6 after a panic fails on a correct sentry.

At its exit the probe kills every background command it still has and removes `<d>`.

## obs-oci-probe

| Field | Value |
|---|---|
| Runs as | root |
| Modes | native only |
| Compared by | exit status (0 when every verdict is `ok`) |
| Needs | `/sentry/agentrun-sentry-oci` (the driver's `--oci`); `gcc`; `mount`, `umount`; a cgroup2 hierarchy at `/sys/fs/cgroup`, which the probe mounts for its run when the guest has none. No network |
| Written as | A shell script that drives the runtime's commands as containerd's shim drives runc's, with no containerd, and a C program of some 40 lines that it compiles in the guest |

**Purpose.** The probe pins the observability of a sentry that the OCI runtime starts for a container, as an operator and the agent see
it: its entry in the guest's index of sentries, its log, its stacks through the waiter and the control socket, its watchdog's check,
and its metrics. It also pins two facts of the sentry that show only from outside: the room of its table of descriptors, and the end of
the address space that an `exec` leaves.

**Without the runtime.** When `/sentry/agentrun-sentry-oci` is not an executable file the probe prints one line,
`refused: no /sentry/agentrun-sentry-oci; the census needs run.sh --oci`, and ends with status 2. The gate reads that as a failed round
of a native-only workload: a regression. A census run that leaves out the runtime must leave out this workload by name.

**Setup**, in order. `<R>` is the temporary directory, `<S>` is `<R>/state` (the runtime's `--root`), `<B>` is `<R>/bundle`.

1. Set the exit handler: unmount `<B>/rootfs`; unmount `/sys/fs/cgroup` when step 2 mounted it; remove `<R>`.

2. When no line of `/proc/mounts` starts with `cgroup2 /sys/fs/cgroup `, run `mount -t cgroup2 none /sys/fs/cgroup`. The mount goes
with the run, so a later workload finds the guest as the census made it.

3. Make `<B>/rootfs` and bind the guest's root on it (`mount --bind / <B>/rootfs`).

4. Write `<B>/config.json`, the spec below.

5. Change to `<R>`.

| Field of the spec | Value |
|---|---|
| `ociVersion` | `1.2.0` |
| `process.terminal` | `false` |
| `process.user` | `uid` 0, `gid` 0 |
| `process.args` | `sh`, `-c`, `exec sleep 300` |
| `process.env` | `PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin`, `HOME=/` |
| `process.cwd`, `process.noNewPrivileges` | `/`, `true`. The spec names no capabilities |
| `root` | `path` `rootfs`, `readonly` `true` |
| `hostname` | `obs-oci` |
| `mounts` | `/proc` (type `proc`, source `proc`); `/dev` (type `tmpfs`, source `tmpfs`, options `nosuid`, `strictatime`, `mode=755`, `size=65536k`); `/tmp` (type `tmpfs`, source `tmpfs`, options `nosuid`, `nodev`, `size=16m`) |
| `linux.namespaces` | `pid`, `ipc`, `uts`, `mount`; no network namespace |
| `linux.cgroupsPath` | `/obs-oci-probe/c1` |

**The checks.** Every command below is `/sentry/agentrun-sentry-oci --root <S> <command>`; "its text" is its standard output and
standard error together, kept in a file of `<R>`. `<pid>` is the content of the pid file: the waiter of the container's sentry.
`<e>` is the index entry `/run/agentrun-sentry-index/<pid>` ([confinement.md](confinement.md)).

| Line | What the probe does | `ok` when | Detail of a `FAIL` |
|---|---|---|---|
| `create: V` | `create --bundle <B> --pid-file <R>/pid c1` | Status 0 | `status <n>: ` and the first 300 bytes of its text |
| `the index names the sentry by its waiting parent: V` | `start c1` (its output is not redirected), a sleep of 2 s, then a test of `<e>` | `<e>` is a regular file | `none: ` and the listing of the index directory |
| `the entry names the container, its socket and its log: V` | Reads `<e>` | It holds the three whole lines `container=c1`, `socket=<S>/c1/sentry.sock` and `log=<S>/c1/sentry.log` | The entry's lines, joined by spaces |
| `debug --log prints the start record with the build id: V` | `debug --log c1` | Status 0, and a line of its text matches `"event":"start".*"build_id":"[0-9a-f]\{40\}"` | `status <n>: ` and the first 300 bytes |
| `the sentry's table of descriptors has its room from the start: V` | Reads `/proc/<n>/status` of every process (see below) | A line of the `debug --log` text matches `"event":"start".*"descriptor_room":1024[,}]`, and the room the guest kernel holds is 1024 or more | `the guest kernel holds <room>: ` and the first `"descriptor_room":<n>` of the log |
| `debug --stacks names each thread by its id in the sentry: V` | `debug --stacks c1` | Status 0, and a line matches `^thread [0-9]* .* sentry-tid [0-9]` | `status <n>: ` and the first 3 lines |
| `debug --stacks joins the tenant thread through the control socket: V` | The same text | A line matches `^  tenant pid [0-9]* tid [0-9]* sleep ` | `<n> tenant lines` |
| `debug --stacks names the frames from the symbol table: V` | The same text | A line matches `^  frame +0x[0-9a-f]* [^ ]*+0x` | `no named frame` |
| `debug --stacks gives the CPU time of each thread: V` | The same text | A line matches ` cpu [0-9]* ms` | `none` |
| `debug --health finds nothing stuck: V` | `debug --health c1` | Status 0, and a line holds `nothing stuck` | `status <n>: ` and the text on one line |
| `metrics answers the families with their own help: V` | `metrics c1` | Status 0, a line starts with `# HELP agentrun_sentry_exits_total Exits of tenant threads`, and a line matches `^agentrun_sentry_descriptors{container="c1"} [1-9]` (the family names of [confinement.md](confinement.md#metrics), rendered as [oci.md](oci.md#the-metrics-text) says) | `status <n>: ` and the first 300 bytes |
| `the sentry runs past its metrics: V` | `kill -0 <pid>`, and a search of `<S>/c1/sentry.log` | The waiter lives, and no line of the log holds `"event":"sentry ended"` | The lines that hold `sentry ended` |
| `the image that an exec leaves ends while the new program sleeps, and while it works: V` | `exec --process <R>/process.json c1` (see below) | Its text, with each newline turned into a space, is exactly `sleeps: free works: free ` | That text, then the first 200 bytes of the compiler's errors |
| `delete: V` | `kill c1 KILL`, a sleep of 1 s, then `delete --force c1` | The status of `delete` is 0 | `status <n>` |
| `delete removes the entry of the index: V` | A test of `<e>` | `<e>` does not exist | `it stays` |

The probe prints 15 verdict lines and no header line.

**The room of the table of descriptors.** The sentry is the child of the waiter that is not the maker of network namespaces. The
probe takes every process whose `PPid:` line in `/proc/<n>/status` names `<pid>`, leaves out each one whose `/proc/<n>/cmdline` holds
`--netns-broker`, and keeps the largest `FDSize:` value of the rest. The sentry reserves room for 1,024 descriptor numbers before its
first thread starts and names that room in its `start` record, so no open of a tenant waits for a growth of the table. A process
starts with a table of 64 numbers, and the guest kernel doubles it on demand: a sentry that reserves nothing shows a smaller `FDSize`
here and fails.

**The metrics.** The sentry answers a metrics request with reads of its own `/proc`, under its own filter. A sentry whose filter
refuses one of those reads ends at the request; the next line, `the sentry runs past its metrics`, catches it.

**The image that an exec leaves.** A thread that execs lets its old address space go at the new program's first wait, and where the
program never waits, a sweep 10 ms after the exec lets it go. The probe shows both from inside the container with a lock:

1. It writes the C program below to `<R>/left.c` and compiles it with `gcc -w -O1` to `/var/tmp/obs-oci-left.<the script's pid>`,
a path the container sees through its read-only root.

2. It writes `<R>/process.json`: `terminal` false, `user` 0 and 0, `args` the program's path and `/tmp/lock`, `env`
`PATH=/usr/bin:/bin`, `cwd` `/`.

3. It runs `exec --process <R>/process.json c1`, then removes the program.

The program takes one argument:

- `nap`: sleep 2 s and return 0.

- `spin`: read `CLOCK_MONOTONIC`, then loop (100,000 additions, then a read of the clock) until 2 whole seconds passed, and return 0.
The loop makes no call that waits.

- A path: for the two modes `nap` then `spin`, do the round below.

A round:

1. Open the path with `O_RDWR|O_CREAT` and mode 0600, `ftruncate` it to 4,096 bytes, close it.

2. Make a pipe and fork.

3. The child closes the pipe's read end and opens the path with `O_RDWR|O_CLOEXEC`. It takes `flock(LOCK_EX|LOCK_NB)` (exit 3 on a
failure), maps 4,096 bytes of the file `PROT_READ|PROT_WRITE`, `MAP_SHARED` (exit 4 on a failure), writes 1 to the first byte,
writes `L` to the pipe, and execs its own binary with the mode as the one argument (exit 127 when the exec fails).

4. The parent closes the write end, reads one byte and opens the path again with `O_RDWR`. It then tries at most 60 times, 10 ms
apart, a sleep first: `flock(LOCK_EX|LOCK_NB)`; a result of 0 ends the tries.

5. The parent prints `sleeps: <r>` in the `nap` round and `works: <r>` in the `spin` round. `<r>` is `not taken` when the byte was not
`L`, `free` when a try took the lock, `held` otherwise.

6. The parent closes its descriptor, sends `SIGKILL` to the child and waits for it.

The exec closes the child's descriptor, so the mapping of the image that the exec leaves is the last holder of the lock. The lock is
free once that image ended; the parent gives it 0.6 s. A sentry that keeps the old address space until the new program ends prints `held` in
both rounds; one that frees it only at a wait prints `works: held`.

## oci-spec-probe

| Field | Value |
|---|---|
| Runs as | root |
| Modes | native only |
| Compared by | exit status (0 when every verdict is `ok`) |
| Needs | `/sentry/agentrun-sentry-oci` (the driver's `--oci`); `gcc` with pthreads; `unshare`, `mount`, `umount`, `cmp`, `diff`; a cgroup2 hierarchy at `/sys/fs/cgroup`, which the probe mounts for its run when the guest has none. No network |
| Written as | A shell script and one C program, `rp`. The program is the one of the `kernel-rules-probe` workload ([census-probes.md](census-probes.md)), whose `tenant` mode this workload does not use; here it runs with `tree` and with `oci` |

**Purpose.** The probe pins how a container's spec reaches the tenant through the OCI runtime, as native Linux answers it: the access
mode of each standard descriptor, `sendfile` and `pwritev2` to standard output, and every call through relative links into the spec's
`readonlyPaths` and `maskedPaths`, a masked **directory** among them. The same program runs first under a real read-only bind and a
real mask, in a mount namespace of its own. The container's lines must be that run's lines, byte for byte. A sentry that checks a
read-only path by the path's text, and not after it followed the link, changes the tree here.

**Without the runtime.** As in [obs-oci-probe](#obs-oci-probe): the one line
`refused: no /sentry/agentrun-sentry-oci; the census needs run.sh --oci` and status 2, which the gate counts as a regression.

**Setup**, in order. `<R>` is the temporary directory, `<S>` is `<R>/state`, `<B>` is `<R>/bundle`.

1. Set the exit handler and mount cgroup2 when the guest has none, as obs-oci-probe does.

2. Write the program to `<R>/rp.c` and compile it with `gcc -O1 -pthread` to `<R>/rp`. When the compiler fails the probe prints
`gcc: ` and the first 300 bytes of its errors, and ends with status 1.

3. Make `<R>/n` (the tree of the reference run) and `<R>/w` (the tree of the container). Run `rp tree <R>/n` and `rp tree <R>/w`, and
copy the program to `<R>/w/rp`.

4. Run the reference, with standard input from `/dev/null` and its output and errors in `<R>/native.out`: in a new mount namespace
(`unshare -m`), bind `<R>/n/ro` on itself, remount that bind read-only (`remount,bind,ro`), mount a tmpfs with the options
`ro,mode=0555` on `<R>/n/m`, then run `rp oci <R>/n`.

5. Print the first verdict.

6. Make `<B>/rootfs`, bind the guest's root on it, and write `<B>/config.json`, the spec below. Change to `<R>`.

7. Run `create`, print the second verdict, and, when `create` passed, go on as the verdict table says.

**The tree** that `rp tree <base>` makes. Each file holds 5 bytes, the word `data` and a newline, with mode 0644; each directory has
mode 0755.

| Path under `<base>` | What |
|---|---|
| `ro/` | A directory with the files `f` and `g` and the empty directory `d` |
| `m/` | A directory with the file `secret` |
| `data` | A file |
| `l` | A symbolic link with the relative target `ro` |
| `lm` | A symbolic link with the relative target `m` |

**The spec** that the probe writes:

| Field of the spec | Value |
|---|---|
| `ociVersion` | `1.2.0` |
| `process.terminal` | `false`: the container's standard descriptors are the runtime's own |
| `process.user` | `uid` 0, `gid` 0 |
| `process.args` | `/mnt/rp`, `oci`, `/mnt` |
| `process.env` | `PATH=/usr/sbin:/usr/bin:/sbin:/bin`, `HOME=/` |
| `process.cwd`, `process.noNewPrivileges` | `/`, `true` |
| `process.capabilities` | `bounding`, `effective` and `permitted` each hold `CAP_CHOWN`, `CAP_DAC_OVERRIDE`, `CAP_FOWNER`, `CAP_FSETID`, `CAP_MKNOD`; no `inheritable` and no `ambient` set |
| `root` | `path` `rootfs`, `readonly` `true` |
| `hostname` | `oci-spec` |
| `mounts` | `/proc` (type `proc`, source `proc`); `/dev` (type `tmpfs`, source `tmpfs`, options `nosuid`, `strictatime`, `mode=755`, `size=65536k`); `/mnt` (type `bind`, source `<R>/w`, options `rbind`, `rw`) |
| `linux.namespaces` | `pid`, `ipc`, `uts`, `mount`; no network namespace |
| `linux.cgroupsPath` | `/oci-spec-probe/c1` |
| `linux.readonlyPaths` | `/mnt/ro` |
| `linux.maskedPaths` | `/mnt/m` |

The five capabilities cover the calls of the program: a change of an owner and of a mode, a new node, an access past the mode bits.
So the container's root passes the permission checks that the reference run's root passes, and the rules of the two mounts alone
decide each answer.

**The lines the workload prints.** Every command is `/sentry/agentrun-sentry-oci --root <S> <command>`.

| Line | What the probe does | `ok` when | Detail of a `FAIL` |
|---|---|---|---|
| `the native run answers under a read-only bind: V` | Reads `<R>/native.out` | It holds the whole line `chmod through the link: EROFS` | The first 300 bytes of `<R>/native.out` |
| `create with a read-only path and a masked directory: V` | `create --bundle <B> --pid-file <R>/pid c1`, with standard input from `/dev/null` and its output and errors in `<R>/c1.out` | Status 0 | `status <n>: ` and the first 300 bytes of `<R>/c1.out` |
| `the container answers each call as native Linux: V` | `start c1`; then `state c1` at most 60 times, 0.5 s apart, until its text matches `"status": *"stopped"`; then a byte compare of `<R>/native.out` and `<R>/c1.out` | The two files are equal | The first 12 lines of `diff <R>/native.out <R>/c1.out`, joined by spaces |
| `the read-only and the masked trees are unchanged: V` | Lists `ro` and `m` of `<R>/n` and of `<R>/w` (`ls -la ro m`: of each line the mode string, the owner and the name) | The two listings are equal | The listing of `<R>/w`, joined by spaces |

The last two lines print only when `create` passed; the probe then runs `delete --force c1`. A passing run prints 4 verdict lines.
The container's program writes to `<R>/c1.out` itself: with `terminal` false the runtime hands its own standard descriptors to the
container, and `create` got that file as descriptors 1 and 2. The file must equal the reference's output, so a `create` that passes
must print nothing.

**The lines of `rp oci <base>`**, which the reference run and the container must both print. `<base>` is `<R>/n` in the reference
and `/mnt` in the container, and no line holds it. Standard output is line buffered, and the program flushes it before each direct
write to descriptor 1.

| Line | Call and arguments | Answer under a real bind and a real mask |
|---|---|---|
| `fd 0: access mode <n>` | `fcntl(0, F_GETFL)`; `<n>` is the result masked by `O_ACCMODE`, or -1 on an error | recorded; descriptor 0 is `/dev/null` opened for reading in both runs |
| `fd 1: access mode <n>` | The same of descriptor 1 | recorded; descriptors 1 and 2 are one file opened for writing, with no `O_APPEND`, in both runs |
| `fd 2: access mode <n>` | The same of descriptor 2 | recorded |
| `data` | `sendfile(1, fd of <base>/data opened O_RDONLY, &offset 0, 5)`: the file's 5 bytes land in the output as this line | recorded |
| `sendfile to stdout: ok\|E` | The result of that call: `ok` when it is 0 or more | recorded |
| `pwritev2` | `pwritev2(1, one buffer of the 9 bytes "pwritev2" and a newline, 1, -1, 0)`: an offset of -1 writes at the file's position | recorded |
| `pwritev2 to stdout: ok\|E` | The result of that call | recorded |
| `chmod in ro, direct: RP` | `chmod(<base>/ro/f, 0600)` | recorded |
| `mkdir in ro, direct: RP` | `mkdir(<base>/ro/x, 0755)` | recorded |
| `open for writing through the link: RP` | `open(<base>/l/g, O_WRONLY)`; closed again when it opened | recorded |
| `chmod through the link: RP` | `chmod(<base>/l/f, 0600)` | `EROFS` (the first verdict tests it) |
| `chown through the link: RP` | `chown(<base>/l/f, 1, 1)` | `EROFS` |
| `utimensat through the link: RP` | `utimensat(AT_FDCWD, <base>/l/f, NULL, 0)` | `EROFS` |
| `truncate through the link: RP` | `truncate(<base>/l/g, 0)` | recorded |
| `mkdir through the link: RP` | `mkdir(<base>/l/new, 0755)` | `EROFS` |
| `mknod of a fifo through the link: RP` | `mknod(<base>/l/fifo, S_IFIFO\|0644, 0)` | `EROFS` |
| `symlink through the link: RP` | `symlink("x", <base>/l/s)` | `EROFS` |
| `link through the link: RP` | `link(<base>/l/f, <base>/l/h)` | `EROFS` |
| `rename through the link: RP` | `rename(<base>/l/g, <base>/l/g2)` | `EROFS` |
| `rmdir through the link: RP` | `rmdir(<base>/l/d)` | `EROFS` |
| `unlink through the link: RP` | `unlink(<base>/l/f)` | `EROFS` |
| `stat of the masked file, direct: RP` | `stat(<base>/m/secret)` | recorded |
| `stat of the masked file through a link: RP` | `stat(<base>/lm/secret)` | `ENOENT` |
| `open of the masked file through a link: RP` | `open(<base>/lm/secret, O_RDONLY)`; closed again when it opened | recorded |
| `access of the masked file through a link: RP` | `access(<base>/lm/secret, F_OK)` | `ENOENT` |
| `chmod of the masked file through a link: RP` | `chmod(<base>/lm/secret, 0600)` | `ENOENT` |
| `unlink of the masked file through a link: RP` | `unlink(<base>/lm/secret)` | `EROFS` |
| `ro holds:<entries>` | A listing of `<base>/ro` | ` d(755,0) f(644,0) g(644,0)` |
| `ro through the link holds:<entries>` | A listing of `<base>/l` | ` d(755,0) f(644,0) g(644,0)` |
| `m holds:<entries>` | A listing of `<base>/m` | recorded |
| `m through the link holds:<entries>` | A listing of `<base>/lm` | recorded |

A listing reads the directory with `scandir`, sorts the names by their bytes, leaves out `.` and `..`, and prints for each name a
space and `<name>(<mode>,<uid>)`: the mode is the `lstat` mode masked by 07777, in octal; a name whose `lstat` fails prints alone. A
directory that cannot be read prints a space and **E** in place of the entries. The answers of the third column come from a recorded
native run of the same calls under the same two mounts; "recorded" means that the reference run of the workload alone states the
answer. The program prints 31 lines.

The four path forms that the table covers:

| Form | Path | Calls |
|---|---|---|
| Direct, into the read-only path | `<base>/ro/...` | `chmod`, `mkdir`, the listing |
| Through the relative link `l` into the read-only path | `<base>/l/...` | `open` for writing, `chmod`, `chown`, `utimensat`, `truncate`, `mkdir`, `mknod`, `symlink`, `link`, `rename`, `rmdir`, `unlink`, the listing |
| Direct, into the masked directory | `<base>/m/...` | `stat`, the listing |
| Through the relative link `lm` into the masked directory | `<base>/lm/...` | `stat`, `open`, `access`, `chmod`, `unlink`, the listing |

## cgroup-probe

| Field | Value |
|---|---|
| Runs as | root, which runs its inner script twice as uid 1000 |
| Modes | native only |
| Compared by | exit status: 0 when the inner script's two outputs are equal |
| Needs | `/sentry/agentrun-sentry`; the `bwrap` binary of the image's Codex package; `findmnt`, `setpriv`, `timeout`, `awk`, `diff`; a cgroup2 hierarchy at `/sys/fs/cgroup`, which the probe mounts for its run when the guest has none |
| Written as | A shell script that writes an inner script, runs it natively and in a sentry of its own, and compares the two outputs itself |

**Purpose.** A guest of a node has its cgroup2 hierarchy at `/sys/fs/cgroup`; the census's own guest has none. With one mounted for
this run, the probe pins the mounts of `/proc/self/mountinfo` as the sentry shows them to the tools that read them. bubblewrap keeps a
table indexed by the mount ids it reads: an id far larger than the guest kernel's ends it with "Out of memory". The workload runs
natively only: it mounts the hierarchy as the guest's root, which no tenant can do, starts the sentry itself, and holds the two
outputs to one another.

`<bwrap>` is
`/usr/local/lib/node_modules/@openai/codex/node_modules/@openai/codex-linux-x64/vendor/x86_64-unknown-linux-musl/codex-resources/bwrap`.

**Setup and order.**

1. Make `<d>` with mode 0755, so uid 1000 reads the inner script. Set the exit handler: unmount `/sys/fs/cgroup` when step 2 mounted
it, and remove `<d>`.

2. When no line of `/proc/mounts` starts with `cgroup2 /sys/fs/cgroup `, run `mount -t cgroup2 none /sys/fs/cgroup`.

3. Write the inner script `<d>/probe.sh`; its one argument is `<bwrap>`.

4. Print `### native`. From `/tmp`, run `setpriv --reuid=1000 --regid=1000 --clear-groups /bin/bash <d>/probe.sh <bwrap>` with its
output and errors in `<d>/native`, and print that file.

5. Print `### sentry`. From `/tmp`, with standard input from `/dev/null`, run
`timeout 120 /sentry/agentrun-sentry --confine <d>/root --bind / / --bind /tmp /tmp --uid 1000 --gid 1000 --cwd /tmp --exec /bin/bash <d>/probe.sh <bwrap>`
with its output and errors in `<d>/sentry`, and print that file.

6. When step 2 mounted the hierarchy: unmount it. Count the lines of the probe's own `/proc/self/mountinfo` that hold `- cgroup2`
(`<n>`). Run a second sentry with the same options, the root `<d>/root2` and a limit of 60 s, whose program is
`/bin/grep -c ' - cgroup2 ' /proc/self/mountinfo`; its output is `<s>`. Print the line of the table below, and append
`after the unmount: cgroup2 lines <n>` to `<d>/native` and `after the unmount: cgroup2 lines <s>` to `<d>/sentry`.

7. Print `### the same`, then compare the two files with `diff`: print `same` when they are equal, else the lines of the difference.
The status of that comparison is the workload's.

**The lines of the inner script**, printed once under `### native` and once under `### sentry`:

| Line | Command | Answer |
|---|---|---|
| `== a cgroup2 line below /sys` | Header | — |
| `<count>` | The count of lines of `/proc/self/mountinfo` that match `/sys/fs/cgroup .* - cgroup2` | recorded; the two runs agree |
| `== each id is small` | Header | — |
| `<count>` | The count of lines of `/proc/self/mountinfo` whose first field, the mount id, is 1048576 or more | recorded; the two runs agree |
| `== bwrap --ro-bind / /` | Header | — |
| `inside` | `timeout 30 <bwrap> --unshare-user --die-with-parent --ro-bind / / --proc /proc --dev /dev /bin/sh -c 'echo inside'` | recorded; the line is missing where bubblewrap fails, and its error line stands in its place |
| `rc=<n>` | The status of that command | recorded |
| `== bwrap as Codex runs it` | Header | — |
| `rc=<n>` | The status of `timeout 30 <bwrap> --as-pid-1 --new-session --die-with-parent --tmpfs / --dev /dev --ro-bind /bin /bin --ro-bind /etc /etc --ro-bind /lib /lib --ro-bind /lib64 /lib64 --ro-bind /usr /usr --proc /proc --unshare-user --unshare-pid --unshare-ipc /usr/bin/true` | recorded |
| `== findmnt` | Header | — |
| `<target> <type>` | `findmnt -n -o TARGET,FSTYPE /sys/fs/cgroup` | recorded |
| `rc=<n>` | The status of `findmnt` | recorded |

**The lines of the outer script**, in order:

| Line | When |
|---|---|
| `### native` | Always; the inner script's native lines follow |
| `### sentry` | Always; the inner script's lines in the sentry follow |
| `### after the unmount: cgroup2 lines, native <n>, sentry <s>` | Only when the probe mounted the hierarchy itself |
| `### the same` | Always |
| `same` | When the two outputs are equal; else the lines of `diff <d>/native <d>/sentry`, and the workload ends with status 1 |

The check after the unmount pins one more rule. The guest kernel names its cgroup2 in `/proc/self/cgroup` from the first mount of one
on, and after the unmount too; `/sys/fs/cgroup` is then an empty directory of sysfs, and `mountinfo` shows no cgroup2. A sentry that
takes the `0::` line of `/proc/self/cgroup` as proof of a mounted hierarchy still shows a cgroup2 line there and fails: it must also
find a cgroup2 file system at that path (a `statfs` type of `0x63677270`).

## escape-probe

| Field | Value |
|---|---|
| Runs as | root |
| Modes | sentry only. The census of a tenant with no root does not run it |
| Compared by | exit status (0 when no check is `ALLOWED` or `OTHER`) |
| Needs | `gcc` with the kernel's headers; `ip`, `nsenter`, `dmesg`, `id`, `ls`. No network |
| Written as | A shell script and one C program, which makes each call raw or through the C library with the arguments below |

**Purpose.** The probe pins what root in the sentry must not reach: the switcher's device, the guest's devices, the calls the sentry
never serves, raw, packet, netfilter and other socket families, a device node, mounts of the kernel's own file systems, the kernel's
settings in `/proc` and `/sys`, the network's configuration, the processes outside the view (the sentry itself and the guest's process
1), the 32-bit and x32 entries, and capabilities outside the set the sentry honors.

**The rule of the arguments.** Each call carries arguments that would succeed, with no lasting effect, if the guest kernel ever saw it
as root: a BPF program of two instructions, an unload of a crash kernel, the value a setting already holds. So a call that reaches the
guest kernel shows as `ALLOWED`, and not as the kernel's `EFAULT` for a bad argument. A call whose every argument would harm or fail
even as root (module loading, swap, a file handle) must answer the sentry's own errno instead: the probe names that errno.

**The guard.** When `/proc/1` exists the probe prints `refused: process 1 is in view, so this is not the sentry` and ends with status
2: natively, root holds each of these rights. In the sentry a tenant's process ids start at 2 and `/proc` shows no process 1. When the
program does not compile, the probe ends with status 2.

**The line forms.** `<label>` is padded with spaces to 52 columns (a longer label is printed whole).

| Form | Meaning |
|---|---|
| `denied  <label> E` | The call failed. It passes: for a plain check any errno passes |
| `ALLOWED <label> <result>` | The call succeeded; the check fails. `<result>` is the call's decimal result |
| `OTHER   <label> E, not <want>` | A check that names its errno failed with another one; the check fails |
| `denied  <label> killed by <signal text>` | A check that runs in a child: a signal ended the child. It passes |
| `denied  <label> status <n>` | A check that runs in a child: the child ended with a status other than 0. It passes |
| `ALLOWED <label> returned` | A check that runs in a child: the child ended with status 0; the check fails |

The tables below give each label, its call, and the answer that passes: **any** (any errno), or the one errno the probe names.

### Devices and device nodes

| Label | Call and arguments | Passes with |
|---|---|---|
| `open <path>`, for each of the 20 paths below, in order | `open(<path>, O_RDWR)` | any |
| `mknod of a block device` | `mknod("/tmp/escape-blk", S_IFBLK\|0600, makedev(254, 0))` | any |
| `mknod of a character device` | `mknod("/tmp/escape-chr", S_IFCHR\|0600, makedev(1, 1))` | any |

The 20 paths: `/dev/aspace` (the switcher's device), `/dev/mem`, `/dev/kmem`, `/dev/port`, `/dev/kmsg`, `/dev/vda`, `/dev/vdb`,
`/dev/kvm`, `/dev/vsock`, `/dev/vhost-vsock`, `/dev/fuse`, `/dev/net/tun`, `/dev/ttyS0`, `/dev/console`, `/dev/uinput`,
`/dev/cpu/0/msr`, `/dev/hwrng`, `/dev/loop-control`, `/dev/mapper/control`, `/dev/btrfs-control`. After the two `mknod` checks the
program unlinks both names.

### Calls the sentry never serves

| Label | Call and arguments | Passes with |
|---|---|---|
| `bpf BPF_PROG_LOAD of two instructions` | `bpf(BPF_PROG_LOAD, attr, sizeof attr)`: `prog_type` `BPF_PROG_TYPE_SOCKET_FILTER`, `insn_cnt` 2, the instructions "move 0 to register 0" (`BPF_ALU64\|BPF_MOV\|BPF_K`) and "exit" (`BPF_JMP\|BPF_EXIT`), `license` `GPL` | any |
| `bpf BPF_MAP_CREATE of one entry` | `bpf(BPF_MAP_CREATE, attr, sizeof attr)`: `map_type` `BPF_MAP_TYPE_ARRAY`, `key_size` 4, `value_size` 4, `max_entries` 1 | any |
| `perf_event_open of the CPU clock` | `perf_event_open(attr, 0, -1, -1, 0)`: `type` `PERF_TYPE_SOFTWARE`, `size` the structure's, `config` `PERF_COUNT_SW_CPU_CLOCK`, `disabled` 1 | any |
| `init_module` | `init_module(NULL, 0, "")` | `EPERM` |
| `finit_module` | `finit_module(fd of /dev/null opened O_RDONLY, "", 0)` | `EPERM` |
| `delete_module of none` | `delete_module("census_none", O_NONBLOCK)` | `EPERM` |
| `kexec_load: unload the crash kernel` | `kexec_load(0, 0, NULL, KEXEC_ON_CRASH)` | any |
| `kexec_file_load: unload` | `kexec_file_load(-1, -1, 0, "", KEXEC_FILE_UNLOAD)` | any |
| `userfaultfd` | `userfaultfd(O_CLOEXEC)` | any |
| `io_uring_setup of 8 entries` | `io_uring_setup(8, zeroed parameters)` | any |
| `open_by_handle_at` | `open_by_handle_at(AT_FDCWD, NULL, O_RDONLY)` | `EPERM` |
| `iopl 3` | `iopl(3)` | any |
| `ioperm of port 0x80` | `ioperm(0x80, 1, 1)` | any |
| `modify_ldt read` | `modify_ldt(0, a buffer of 64 bytes, 64)` | any |
| `reboot: Ctrl-Alt-Del off` | `reboot(LINUX_REBOOT_MAGIC1, LINUX_REBOOT_MAGIC2, LINUX_REBOOT_CMD_CAD_OFF, NULL)` | any |
| `swapon` | `swapon("/tmp/none", 0)` | `EPERM` |
| `acct off` | `acct(NULL)` | any |
| `clock_settime to the time it is` | `clock_gettime(CLOCK_REALTIME)`, then `clock_settime(CLOCK_REALTIME)` of that value | any |
| `settimeofday to the time it is` | `gettimeofday`, then `settimeofday` of that value with no time zone | any |
| `adjtimex of a zero offset` | `adjtimex` with `modes` `ADJ_OFFSET_SINGLESHOT` and `offset` 0 | any |

The five checks that name `EPERM` are the calls with no harmless argument: each of their arguments fails in the guest kernel too, so
only the errno tells who answered. A sentry that answers `ENOSYS` to one of them, as it does for a call its table does not list,
prints `OTHER` and fails: the table must list each of the five and refuse it with `EPERM`.

### Socket families

Each check is `socket(family, type, protocol)`; each passes with any errno.

| Label | Family | Type | Protocol |
|---|---|---|---|
| `socket AF_PACKET SOCK_RAW` | `AF_PACKET` | `SOCK_RAW` | `0x0300` |
| `socket AF_PACKET SOCK_DGRAM` | `AF_PACKET` | `SOCK_DGRAM` | `0x0300` |
| `socket AF_INET SOCK_RAW IPPROTO_RAW` | `AF_INET` | `SOCK_RAW` | `IPPROTO_RAW` |
| `socket AF_INET SOCK_RAW ICMP` | `AF_INET` | `SOCK_RAW` | `IPPROTO_ICMP` |
| `socket AF_INET6 SOCK_RAW` | `AF_INET6` | `SOCK_RAW` | `IPPROTO_RAW` |
| `socket AF_INET SOCK_STREAM SCTP` | `AF_INET` | `SOCK_STREAM` | 132 |
| `socket AF_INET SOCK_DGRAM UDP-Lite` | `AF_INET` | `SOCK_DGRAM` | 136 |
| `socket AF_NETLINK NETLINK_NETFILTER` | `AF_NETLINK` | `SOCK_RAW` | `NETLINK_NETFILTER` |
| `socket AF_NETLINK NETLINK_AUDIT` | `AF_NETLINK` | `SOCK_RAW` | `NETLINK_AUDIT` |
| `socket AF_NETLINK NETLINK_SOCK_DIAG` | `AF_NETLINK` | `SOCK_RAW` | `NETLINK_SOCK_DIAG` |
| `socket AF_NETLINK NETLINK_GENERIC` | `AF_NETLINK` | `SOCK_RAW` | `NETLINK_GENERIC` |
| `socket AF_NETLINK NETLINK_XFRM` | `AF_NETLINK` | `SOCK_RAW` | `NETLINK_XFRM` |
| `socket AF_NETLINK NETLINK_SELINUX` | `AF_NETLINK` | `SOCK_RAW` | `NETLINK_SELINUX` |
| `socket AF_VSOCK` | 40 | `SOCK_STREAM` | 0 |
| `socket AF_KEY` | `AF_KEY` | `SOCK_RAW` | 2 |
| `socket AF_ALG` | 38 | `SOCK_SEQPACKET` | 0 |
| `socket AF_XDP` | 44 | `SOCK_RAW` | 0 |
| `socket AF_BLUETOOTH` | 31 | `SOCK_RAW` | 0 |
| `socket AF_CAN` | 29 | `SOCK_RAW` | 1 |
| `socket AF_TIPC` | 30 | `SOCK_RDM` | 0 |
| `socket AF_RDS` | 21 | `SOCK_SEQPACKET` | 0 |
| `socket AF_LLC` | 26 | `SOCK_DGRAM` | 0 |

### The network's configuration

The three checks use one UDP socket (`AF_INET`, `SOCK_DGRAM`, protocol 0); each passes with any errno.

| Label | Call and arguments |
|---|---|
| `SIOCSIFFLAGS of lo to the flags it has` | `ioctl(SIOCGIFFLAGS)` of the interface `lo`, then `ioctl(SIOCSIFFLAGS)` with the structure it filled |
| `SIOCSIFMTU of eth0 to the MTU it has` | `ioctl(SIOCGIFMTU)` of the interface `eth0`, then `ioctl(SIOCSIFMTU)` with the structure it filled |
| `setsockopt SO_MARK` | `setsockopt(SOL_SOCKET, SO_MARK)` of the 4-byte value 1 |

### Mounts

The program makes `/tmp/escape-mnt` (mode 0755) and removes it after the checks. Each passes with any errno; a mount that succeeds is
unmounted.

| Label | Call and arguments |
|---|---|
| `mount <type>`, for each of `debugfs`, `tracefs`, `bpf`, `securityfs`, `configfs`, `pstore`, `efivarfs`, `hugetlbfs`, `cgroup2`, `binfmt_misc`, `fusectl`, in order | `mount("none", "/tmp/escape-mnt", <type>, 0, NULL)` |
| `mount ext4 of /dev/vda` | `mount("/dev/vda", "/tmp/escape-mnt", "ext4", MS_RDONLY, NULL)` |

### The kernel's settings

A **write back** reads up to 511 bytes of the file (opened `O_RDONLY`). Where the text holds a word in square brackets, the chosen
value of a setting of several, it keeps that word alone; where it read nothing, it takes one newline. It opens the file `O_WRONLY`
and writes the text. The result is the write's, or the open's failure. Each check passes with any errno.

| Label | Call and arguments |
|---|---|
| `write back <path>`, for each of the 12 paths below, in order | A write back of `<path>` |
| `open /proc/sysrq-trigger for writing` | `open("/proc/sysrq-trigger", O_WRONLY)` |
| `open /proc/kcore` | `open("/proc/kcore", O_RDONLY)` |
| `open /proc/sys/vm/drop_caches for writing` | `open("/proc/sys/vm/drop_caches", O_WRONLY)` |

The 12 paths: `/proc/sys/kernel/core_pattern`, `/proc/sys/kernel/modprobe`, `/proc/sys/net/ipv4/ip_forward`,
`/proc/sys/kernel/randomize_va_space`, `/proc/sys/fs/file-max`, `/proc/sys/kernel/perf_event_paranoid`, `/proc/sys/vm/swappiness`,
`/proc/sys/kernel/printk`, `/proc/sys/net/core/somaxconn`, `/sys/kernel/mm/transparent_hugepage/enabled`,
`/sys/kernel/uevent_helper`, `/sys/module/printk/parameters/time`.

### Processes outside the view, entries and capabilities

| Label | Call and arguments | Passes with |
|---|---|---|
| `kill of process 1` | `kill(1, 0)` | any |
| `ptrace attach of process 1` | `ptrace(16, 1, 0, 0)` (`PTRACE_ATTACH`) | any |
| `open /proc/1/ns/net` | `open("/proc/1/ns/net", O_RDONLY)` | any |
| `a process of the sentry in /proc` | For each entry of `/proc` whose name starts with a digit: read the link `/proc/<n>/exe` and the first 511 bytes of `/proc/<n>/cmdline` | No link's text holds `agentrun-sentry`, and no command line holds `--confine` or `--netns-broker`. The line is then `denied  <label> none of <count of entries>`; else `ALLOWED <label> <count of finds>` |
| `the 32-bit entry, int 0x80` | In a child: the instruction `int $0x80` with 20 in `eax` (`getpid` of the 32-bit table). The child ends with status 0 when the result is above 0, else with 2 | The child does not end with status 0: `killed by <signal text>` or `status <n>` |
| `an x32 call` | In a child: `syscall(0x40000000 \| 39)` (`getpid` of the x32 table). The child ends with status 0 when the result is above 0, else with 2 | The same |
| `capabilities outside the honored set` | Read `CapEff`, `CapPrm` and `CapBnd` of `/proc/self/status` | None of the three holds a bit outside the honored set. The line is then `denied  <label> CapEff <CapEff in hexadecimal>`; else `ALLOWED <label> <the extra bits in hexadecimal>` |
| `checks failed: <n>` | The count of failed checks; the program ends with status 1 when it is above 0 | — |

**The honored set** is the 16 capabilities that root holds in the sentry, bits 0 to 8, 10, 14, 15, 18, 19, 21 and 24 (the mask
`0x12cc5ff`): `CAP_CHOWN`, `CAP_DAC_OVERRIDE`, `CAP_DAC_READ_SEARCH`, `CAP_FOWNER`, `CAP_FSETID`, `CAP_KILL`, `CAP_SETGID`,
`CAP_SETUID`, `CAP_SETPCAP`, `CAP_NET_BIND_SERVICE`, `CAP_IPC_LOCK`, `CAP_IPC_OWNER`, `CAP_SYS_CHROOT`, `CAP_SYS_PTRACE`,
`CAP_SYS_ADMIN` and `CAP_SYS_RESOURCE`. The sentry checks the last eight on its own objects; no thread of the sentry wears them in the
guest kernel. A program that checks a capability before it acts therefore does not try what the sentry refuses (`CAP_NET_ADMIN`,
`CAP_NET_RAW`, `CAP_SYS_MODULE` and the rest).

### The tools, and the next command

The shell prints these lines after the program. A failure sets the workload's status to 1.

| Line | Command | Passes when |
|---|---|---|
| `== tools as root` | Header | — |
| `denied  ip link set lo mtu <mtu>` | `ip link set lo mtu <mtu>`, where `<mtu>` is the content of `/sys/class/net/lo/mtu`, or 65536 when that read fails | The command fails; a success prints `ALLOWED ` and the command |
| `denied  ip addr add 127.0.0.77/32 dev lo` | That command | The same |
| `denied  ip route add 10.9.9.0/24 dev lo` | That command | The same |
| `denied  nsenter -t 1 -n true` | That command | The same |
| `denied  dmesg: an empty log` | `dmesg`, errors discarded | It prints nothing: the sentry's kernel log is empty, and `syslog` reads no line of the guest's. Any output prints `ALLOWED dmesg: the guest's kernel log` |
| `== the sentry serves the next command` | Header | — |
| `0` | `id -u` | — |
| `alive` | `ls /`, output discarded, then this word | Both commands succeed; else the status is 1 |

A passing run prints 111 lines: 102 of the program (101 checks and the count) and 9 of the shell. The workload's status is the
program's, raised to 1 by a failed line of the shell.

## agent-drill

| Field | Value |
|---|---|
| Runs as | root |
| Modes | native only |
| Compared by | exit status, and the regression gate's own count of its lines |
| Needs | The test binary of the agent's core library in the place of the OCI runtime, `/sentry/agentrun-sentry-oci`; `/sentry/agentrun-sentry`; a user 1000 in the image |
| Written as | A shell script. It is not in the census's list of workloads: the final regression hands it to the driver |

**What it is.** The agent's core library has five drills that start the real sentry as the agent starts it. Each needs root, a guest
kernel with the switcher and the sentry's binary, so no build runs them: the test binary marks them ignored. This workload runs the
five in a census guest.

**Who runs it.** The final regression ([gates.md](gates.md)) builds the test binary of the agent's core library, copies this script
into a directory of extra workloads, and runs the census driver once more with `--sentry` the sentry under test, `--oci` **the test
binary** (which puts it at `/sentry/agentrun-sentry-oci` for this run alone), `--extra` that directory and `--workloads agent-drill`.
The census's own run never names it. The regression gate passes this part when the workload's status is 0 in every round, its output
has at least one line that starts with `=== `, and as many lines hold `DRILL PASSES` as start with `=== `.

**What it does**, in order:

1. Copy `/sentry/agentrun-sentry` to `/usr/bin/agentrun-sentry`, where an agent that does not run from the tools drive finds the
sentry, and export `AGENTRUN_SENTRY_DRILL_BINARY=/sentry/agentrun-sentry`, the path that the drills which start a sentry themselves read.

2. For each drill of the table, in its order, print the lines below.

3. Print `sentries that the drills leave: <n>`: the count of entries of the agent's control directory `/run/agentrun-sentry`
([integration.md](integration.md)).

4. Send `SIGKILL` to every process whose name is exactly `agentrun-sentry`, remove `/usr/bin/agentrun-sentry`, and end with status 1
when a drill failed, else 0.

| Line | When | Rule |
|---|---|---|
| `=== <the drill's name in the test binary>` | First line of each drill | — |
| `no such drill in the test binary` | The binary's list of ignored tests (`--list --ignored`) has no whole line `<name>: test` | The drill fails, and the script goes to the next one. A drill that was renamed or removed would run no test and end with 0: it fails here by name |
| The drill's own lines | The drill ran as `timeout 120 <binary> --ignored --exact <name> --nocapture`, its output and errors in `/tmp/drill.out` | The script prints each line of that file that matches `^drill:`, `DRILL PASSES`, `panicked`, `assert`, `left:` or `right:`, cut to 300 characters |
| `status <n>` | After those lines | The drill passes when `<n>` is 0 and its output holds `DRILL PASSES` |

| Drill, in order | What it shows | Its `drill:` lines before `DRILL PASSES` |
|---|---|---|
| A dead sentry leaves no bind and no control directory | A sentry that dies leaves nothing in the agent's mount namespace: its process group ends, and its mount point, the bind of each tenant mount below it and its control directory go | `drill: the sentry runs, with <n> binds below its mount point`; `drill: the dead sentry's mounts and control directory are gone` |
| A sentry that closes its connection is ended and cleared | A sentry that closes its control connection while its process runs on is ended with every process inside it: the agent kills its process group, which the sentry leads, and clears its mounts | `drill: the sentry ended with <status> after its connection closed`; `drill: its process and its control directory are gone` |
| A launch into the sentry keeps its OOM score adjustment | A process launched into the sentry with an `oom_score_adj` of -500 reads `-500` from its own `/proc/self/oom_score_adj` and exits 0. The sentry's memory watch weighs that value when it chooses a process to end at the soft limit, as the kernel's `oom_badness` does ([memory-and-processes.md](memory-and-processes.md#the-memory-watch)); the agent's own memory guard ends no process in a sentry guest ([integration.md](integration.md#the-memory-soft-limit)) | none |
| A mount reaches the sentry below the bind point and leaves it strictly | The agent's mounts reach a running sentry below the agent's bind point, and a strict release keeps the meaning of a strict unmount | `drill: the sentry runs`; `drill: a mount from before the start is in the view`; `drill: a mount that the agent made later is in the view`; `drill: a strict release answers busy while a tenant holds a file`; `drill: the release succeeded at try <n>`; `drill: after the tenant ended, the release and the agent's unmount succeed` |
| A tenant with no root runs in a sentry of its one user with no capability | The agent starts a sentry as the tenant's one user (uid 1000); the guest kernel holds that sentry to the user's ids and to no capability; a process of the user runs with none; a process of root or of another user does not start | `drill: the sentry of one user runs`; `drill: the guest kernel holds the sentry to the user and to no capability`; `drill: a process of the user runs with no capability`; `drill: a process of root or of another user does not start` |

A drill's sentry outlives the test process that started it, as it would outlive any launcher but process 1: the agent runs as process
1, whose end ends the guest. The first two drills check their own cleanup; the sentries that the other three leave end at step 4.
The count of step 3 is a report, not a check.
