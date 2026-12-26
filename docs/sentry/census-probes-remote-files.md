# Census probes: remote and layered file systems

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The census workloads `nas-probe`, `nas-rw` and `overlay-probe` and the two harness services that serve them: what a tenant reads and writes on NFS, FUSE and overlay mounts bound into the sentry's view, also while a server does not answer |
| Owner area | sentry |
| Depends on | [sentry/census-probes.md](census-probes.md), [sentry/gates.md](gates.md#the-census), [census/workloads.tsv](census/workloads.tsv), [census/known-differences.tsv](census/known-differences.tsv) |

A tenant's files are not all on a local disk. A network volume is an NFS mount
([node/mounts.md](../node/mounts.md#live-mounts)), a host directory is a FUSE mount, and the tenant's own tree is an overlay of a
template's image below the sandbox's disk. Three things set these file systems apart, and the three workloads of this page pin them:

- The switcher answers `read`, `pread64`, `lseek` and `fstat` of a regular file with no exit to the sentry (the file answers,
[platform.md](platform.md)). The answers must be the guest kernel's on these file systems too.

- A call can wait for a server with no bound. A signal, a `SIGKILL`, an exit and an exec must meet that wait as they do natively.

- A file can change under an open descriptor: another descriptor appends to it, an overlay copies it up, its name goes, or
another descriptor cuts it.

The census compares each line that a workload prints in the sentry with the same line of its native run
([gates.md](gates.md#the-census)). [census/known-differences.tsv](census/known-differences.tsv) holds no entry for these three
workloads: every output line must be the same in both runs.

## Notation

| Term | Meaning |
|---|---|
| **N** | The call's result as a decimal when it is 0 or more, else the errno's name (`ESTALE`) |
| **OK** | `ok` for success, else the errno's name |
| **E** | The errno's name (`EINVAL`) |
| `<server>` | `nfs` or `fuse`: the second argument of the probe's program |
| Pattern P7 | The byte at file offset `o` is `(o * 7) mod 251` |
| Pattern P13 at base `b` | Byte `i` of a buffer is `((b + i) * 13) mod 241` |
| The generator | A 64-bit value `x` that starts at 1. Each step sets `x` to `x * 6364136223846793005 + 1442695040888963407` modulo 2^64 and gives the offset `(x >> 20) mod (size - 4096)`, where `size` is the file's size |
| The hash | 64-bit FNV-1a: `h` starts at 14695981039346656037; each byte sets `h` to `(h XOR byte) * 1099511628211` modulo 2^64. It prints as 16 lowercase hexadecimal digits |
| A stop request, a continue request, a count request | The files that a workload makes for the watcher ([The watcher](#the-watcher)) |
| An exit | A tenant thread leaves its application and enters the sentry for a system call |

A cell of the column "Answer" holds the values of the line's variable parts, in the line's order. Each is the answer of the guest
kernel (Linux 6.18, x86-64) with rclone v1.75.2 as the server, as a native run recorded it. A sentry run must print the same
line. No probe of this family branches on its user or needs a capability, so the census of a tenant with no root runs all three.

## What the family pins

| Rule | Where |
|---|---|
| Reads, seeks and stats of a regular file on NFS, FUSE and an overlay answer the file's bytes and the guest kernel's results, whichever side answers the call | The first lines of [nas-probe](#nas-probe) and of [overlay-probe](#overlay-probe) |
| The switcher answers these reads: the sentry counts no exit for them. The switcher answers no write of a file: each write is one exit | The `.observe` files |
| A reader sees what another descriptor appended: its `fstat` gives the new size, and its next read gives the new bytes | `the reader's fstat`, `the reader's next read` |
| A read or a write that waits for a stopped server does not return at a signal that a handler takes. The handler runs once, and the call returns its 4,096 bytes after the server goes on, with and without `SA_RESTART` | `a read that waits for the stopped server`, `a write that waits for the stopped server` |
| On NFS a process whose read waits for a stopped server ends while the server stays stopped: at a `SIGKILL`, at the exit of its first thread while another thread's read waits, and at an exec of its first thread then. Linux ends the wait of an NFS request at a fatal signal | The three lines `a process whose ...` of `== nfs` |
| On FUSE the same process ends only after the daemon goes on: the process's exit closes its file, and the close asks the daemon for a flush | The three lines `a process whose ...` of `== fuse` |
| An overlay serves a descriptor that was open before a copy-up from the upper file after it. A removed name leaves the open file whole. A cut file reads short at once | [overlay-probe](#overlay-probe), the three parts of a file that changes |
| A read of a descriptor number that another thread gives one of two files again and again answers the bytes of one of the two, never a mix and never an error | `reads of a number that changes its file` |
| Writes, truncates, mappings, renames, the size limit, syncs and `O_DIRECT` on NFS and FUSE answer as natively, and so do tar, cp, a shell's appends, `sed -i`, SQLite and git | [nas-rw](#nas-rw) |

A sentry that delivers a `SIGKILL` to a thread only as a wake-up of an interruptible sleep fails the three NFS lines: the NFS wait
is not interruptible, so the thread sleeps on until the server answers. The sentry must end such a thread as Linux does.

## The harness services

A workload whose header holds `binds=nas` or `binds=overlay` gets file systems that the guest makes before each run and removes
after it. A run is one mode of one round, so the native run and the sentry's run each start from fresh files. The harness is the
guest's root, outside every sentry. The workloads run as uid 1000.

The two services share four things: the request files in `/tmp`, the watcher, the control channel's socket with its two helpers, and
the `.observe` file. `/tmp` is a view mount of every sentry run of the census, so a workload inside the sentry and the watcher
outside it see the same files there.

### `binds=nas`

The service needs two static executables, `rclone` and `fusermount3`, that the driver's option `--nas-tools DIR` copies into the
guest. The driver refuses a directory that lacks either one: it prints `--nas-tools needs rclone and fusermount3` and exits with 2.
Without the option the guest makes nothing: no mount, no file in `/tmp`, no control socket, and the sentry's run takes no added
argument. Each workload then prints its own line `no NAS server in this guest` and exits with 0 in both modes.

Before a run the guest does these steps in order:

1. It removes every `/tmp/nas-*` file and makes an empty directory `/srv/nas-ctl` of mode `0700`.

2. It makes the directories `/srv/nas-work`, `/srv/nas` and `/srv/fuse`, and mounts a tmpfs of `size=1536m` at `/srv/nas-work`. A
failed mount writes `=== the NAS tmpfs` to the run's log and ends the service's start.

3. For each of the two names `nas` and `fuse` it makes `/srv/nas-work/<name>-src` and `/srv/nas-work/<name>-cache`. The source
directory gets the three files below, the mode `0777`, and each file the mode `0666`, so uid 1000 writes and makes files there.

4. It starts the NFS server and waits for its port: at most 100 TCP connections to `127.0.0.1:20490`, 0.1 s apart.

5. It mounts the export at `/srv/nas` with the options below. A failed mount writes `=== the NFS mount` to the run's log.

6. It starts the FUSE daemon and waits for `/srv/fuse` to be a mount point: at most 100 looks, 0.1 s apart.

7. It checks that `/srv/nas` and `/srv/fuse` are both mount points. If one is not, it writes `=== the NAS mounts` to the run's
log and ends the start: the workload finds no readiness file.

8. It writes the two helpers into `/srv/nas-ctl` and starts the watcher ([The watcher](#the-watcher)).

9. It makes the empty readiness file `/tmp/nas-ready`.

| File of each source directory | Size | Bytes |
|---|---|---|
| `big` | 67,108,864 (64 MiB) | Pattern P7 |
| `cold` | 67,108,864 (64 MiB) | Pattern P7 |
| `grow` | 8,192 | Each byte is `a` |

**The NFS server** is `rclone serve nfs` of `/srv/nas-work/nas-src`. It serves NFSv3 and the mount protocol on one TCP port.

| Option | Meaning |
|---|---|
| `--addr 127.0.0.1:20490` | The loopback address and the port of both protocols |
| `--vfs-cache-mode full` | The server keeps the files that it reads and writes in its cache directory, as the server of a live mount does |
| `--cache-dir /srv/nas-work/nas-cache` | The cache directory |
| `--log-file /srv/nas-work/nfs.log` | The server's log, which ends with the tmpfs |

**The NFS mount** has the type `nfs`, the source `127.0.0.1:/`, the target `/srv/nas` and exactly these options, in this order:
`sync`, `addr=127.0.0.1`, `vers=3`, `proto=tcp`, `port=20490`, `mountaddr=127.0.0.1`, `mountvers=3`, `mountproto=tcp`,
`mountport=20490`, `noac`, `lookupcache=none`, `noacl`, `hard`, `nolock`. They are the options of an uncached live mount: each
write waits for the server (`sync`), the client keeps no attribute and no name (`noac`, `lookupcache=none`), and a request waits
for its server with no bound (`hard`).

**The FUSE daemon** is `rclone mount` of `/srv/nas-work/fuse-src` at `/srv/fuse`. Its search path starts with the directory of the
two tools, because the daemon runs `fusermount3`.

| Option | Meaning |
|---|---|
| `--allow-other` | Users other than root use the mount: the workloads are uid 1000 |
| `--vfs-cache-mode writes` | The daemon keeps written files in its cache directory |
| `--cache-dir /srv/nas-work/fuse-cache` | The cache directory |
| `--log-file /srv/nas-work/fuse.log` | The daemon's log |

**The sentry's run** binds both mounts at their own paths and takes its control channel at descriptor 9. A view mount is a copy of
one mount without the mounts below it, so the view's `/` does not hold the two mounts: the harness adds `--bind /srv/nas /srv/nas`,
`--bind /srv/fuse /srv/fuse` and `--control-fd 9` to the sentry's arguments ([confinement.md](confinement.md#the-command-line)), and
starts the sentry through the listen helper ([The control channel's socket](#the-control-channels-socket)). The native run reads
the two mounts at the same paths.

After a run the guest does these steps in order:

1. It copies the `.observe` file to the results ([The `.observe` file](#the-observe-file)).

2. If the start made no server, it stops here.

3. It ends the watcher and sends `SIGCONT` to both servers: a workload that ended early may have left one stopped.

4. It unmounts `/srv/fuse`, then `/srv/nas`, each lazily if the plain unmount fails.

5. It sends `SIGTERM` to each server and waits for its end.

6. It unmounts `/srv/nas-work`, lazily if the plain unmount fails, and removes every `/tmp/nas-*` file and `/srv/nas-ctl`.

### `binds=overlay`

The service needs no tool. Before a run the guest does these steps in order:

1. It removes every `/tmp/nas-*` file, `/tmp/ovl-ready`, `/srv/nas-ctl` and `/srv/ovl-lower`, and makes an empty `/srv/nas-ctl` of
mode `0700`.

2. It makes the directories `/srv/ovl-lower`, `/srv/ovl-rw` and `/srv/ovl`. `/srv/ovl-lower` is a directory of the guest's root
disk (ext4).

3. It writes the four files below into `/srv/ovl-lower`, sets the directory's mode to `0755` and each file's mode to `0666`.

4. It mounts a tmpfs of `size=256m` at `/srv/ovl-rw`. A failed mount writes `=== the overlay's tmpfs` to the run's log and ends
the start.

5. It makes `/srv/ovl-rw/upper` with the mode `0777` and `/srv/ovl-rw/work`.

6. It mounts an overlay at `/srv/ovl` with the options `lowerdir=/srv/ovl-lower`, `upperdir=/srv/ovl-rw/upper` and
`workdir=/srv/ovl-rw/work`. A failed mount (a guest kernel with no overlay) writes `=== the overlay mount` to the run's log,
unmounts the tmpfs and ends the start.

7. It writes the two helpers into `/srv/nas-ctl` and starts the watcher, which has no server to stop here.

8. It makes the empty readiness file `/tmp/ovl-ready`.

| File of the lower layer | Size | Bytes |
|---|---|---|
| `big` | 16,777,216 (16 MiB) | Pattern P7 |
| `grow`, `gone`, `cut` | 8,192 each | Each byte is `a` |

The upper layer is empty at the start. The two layers are of two file systems, as a template's image and a sandbox's disk are: a
copy-up copies the file's bytes from one file system to the other. The upper directory's mode `0777` lets uid 1000 make a file in
the overlay's root and remove a name from it.

The sentry's run takes the added arguments `--bind /srv/ovl /srv/ovl` and `--control-fd 9` and starts through the listen helper.
A guest whose start ended early has no readiness file: the workload prints its own line `no overlay in this guest` and exits with
0 in both modes.

After a run the guest copies the `.observe` file to the results, ends the watcher, unmounts `/srv/ovl` and then `/srv/ovl-rw`
where each is a mount point (lazily if the plain unmount fails), and removes `/srv/ovl-lower`, `/srv/nas-ctl`, every `/tmp/nas-*`
file and `/tmp/ovl-ready`.

### The watcher

The watcher is a loop of the guest's root that runs for the length of one run. Each pass serves the requests below, then sleeps
0.02 s. A request is an empty file that the workload makes in `/tmp`.

| Request file | The watcher's act | Answer |
|---|---|---|
| `/tmp/nas-stop-<server>` | Removes the request and sends `SIGSTOP` to the server's process: the NFS server for `nfs`, the FUSE daemon for `fuse` | Makes the empty file `/tmp/nas-stopped-<server>` |
| `/tmp/nas-cont-<server>` | Removes the request and `/tmp/nas-stopped-<server>`, and sends `SIGCONT` to the server's process | None |
| `/tmp/nas-count-<tag>` | Reads the count of exits ([The count of exits](#the-count-of-exits)), writes it as one line to `/tmp/nas-count-<tag>.new`, renames that file to `/tmp/nas-count-<tag>.txt`, and removes the request | The first line of `/tmp/nas-count-<tag>.txt` |

- The watcher serves both servers' stop and continue requests first, then every count request, in each pass. A count takes the
time of one exchange on the control channel, and the pass waits for it.

- A name that ends in `.txt` or `.new` is never a request.

- The answer files of the counts stay until the run ends. A workload uses each `<tag>` once in a run. The tags of this page
are `<server>-seq0`, `<server>-seq1`, `<server>-pos1`, `<server>-wseq0`, `<server>-wseq1`, `ovl-seq0`, `ovl-seq1`,
`ovl-pos1`, `ovl-new0` and `ovl-new1`.

- A stopped server answers no request. Its mount stays, and each call that needs the server waits.

**The workload's side.** A workload makes a request with `open` (flags `O_CREAT` and `O_WRONLY`, mode `0666`) and closes it at
once. It then looks for the answer every 10 ms, at most 1,000 times: for a stop, until `/tmp/nas-stopped-<server>` exists; for a
count, until it can open the `.txt` file, whose first line without its newline is the answer. A continue request has no answer, and
the workload does not wait. A stop with no answer in time ends the probe with the line `the server did not stop`. A count with no
answer in time is the text `no answer`.

### The control channel's socket

The sentry's run of both services serves the sentry's control channel ([confinement.md](confinement.md#control-channel)) on the
Unix stream socket `/srv/nas-ctl/control.sock`. Root owns the directory, and its mode is `0700`: a workload of uid 1000 cannot
reach the socket through the view. The sentry accepts a connection of its launcher's user alone, which is the guest's root here.

**The listen helper** takes the socket's path, a descriptor number and a command. It makes a Unix stream socket, binds it at the
path, listens with a backlog of 8, puts the socket at the descriptor number, and executes the command in its own place. The
harness puts it before the sentry's command with the number 9, so the sentry inherits the listening socket as descriptor 9 and
`--control-fd 9` names it.

**The native run** starts no sentry and no listen helper, so no socket exists at the path. Each start of a service removes
`/srv/nas-ctl` first, so a socket of an earlier run never stays.

### The count of exits

The watcher answers a count request in one of two ways:

- No socket exists at `/srv/nas-ctl/control.sock`: the answer is the word `native`.

- The socket exists: the answer is the last line that the count helper prints, on its standard output or its standard error.

**The count helper** asks the sentry for its metrics over the control channel, with the frames that
[confinement.md](confinement.md#control-channel) defines. Each operation on its socket has a timeout of 5 s.

1. It connects and sends the request `Hello` with one version, as request 1. A sentry that speaks another version closes the
connection and names no version. So the helper tries, each on a new connection: first the version that an earlier count of
the same run kept, then 1 to 64 in order.

2. It keeps the version that the sentry answers with its `Hello` reply, as a decimal in the file
`/srv/nas-ctl/control.sock.version`. If no version from 1 to 64 is taken, the helper ends with the line
`no version of 1 to 64 took the hello`.

3. On that connection it sends the request `Metrics`, as request 2. While it waits, it passes over every frame that carries
another request ID: an event carries 0. A reply of another kind ends the helper with the line `metrics answered kind <n>`.

4. It adds the values of every sample of the reply whose name is `agentrun_sentry_exits_total` and whose label `reason` is
`syscall` ([confinement.md](confinement.md#metrics)), and prints the sum as a decimal.

**What the count means.** Each tenant thread counts its own exits for system calls and adds them to the shared counter 256 at a
time; it adds the rest when it ends. So the difference of two counts is a multiple of 256 while no thread ends between them, and
a difference of 0 says "fewer than 256". The calls of a count request are exits too, so a difference can be one step of 256
higher than the measured calls alone make. A difference of 0 for 2,048 reads says that the switcher answered them; a difference
of 2,048 says that each made an exit.

### The `.observe` file

A workload appends lines to `/tmp/nas-observe`: one `open` for appending, one line and one close for each line. After the run,
and before it removes the service's files, the harness copies the file to `res/out/<workload>.<mode>.<round>.observe`, beside the
run's output. **The gate never reads it.** It holds what may differ between two right runs: the counts of exits, which are
`native` in the native run, and the raw result of each call that waited for a server. A reader of a regression uses it to tell
which side answered the calls.

A line that reports a count has one of two forms, where `<what>` names the calls:

| Form | When |
|---|---|
| `<server>, <what>: <n> exits of system calls to the sentry` | Both answers are decimals: `<n>` is the second less the first |
| `<server>, <what>: <first>, <second>` | An answer is not a decimal. The native run prints `native, native` |

`overlay-probe` writes `overlay` in the place of `<server>`.

## nas-probe

| Field | Value |
|---|---|
| Runs as | uid 1000 |
| Modes | Native, then the sentry |
| Compared by | Output |
| Needs | The service `binds=nas`; `gcc` in the image |
| Written as | A shell script that writes a C program into a new directory `/tmp/nas-probe.XXXXXX`, builds it with `gcc -O1 -pthread`, runs it with the arguments `/srv/nas nfs` and then `/srv/fuse fuse`, and removes the directory at its exit. An equivalent in any language is free as long as the lines are the same |

**Purpose.** The probe reads one file of each server in every way that the switcher answers: sequential and positioned reads, seeks
and a stat. It then reads a file that grows under it, a part that the stopped server must still send while a signal comes, and it
ends a process whose read waits for the stopped server in three ways. Each line is an answer, never a time or an ID.

**Setup.** The program takes a directory and a server's name. It prints through a buffer and flushes the buffer before each
`fork`, so no line prints twice. `fd` below is `big` of the directory, opened with `O_RDONLY`. One buffer of 65,536 bytes takes
every read.

### Output lines

The program prints these 16 lines for `nfs`, then the same 16 for `fuse`: 32 lines.

| Line | Call and arguments | Answer |
|---|---|---|
| `== <server>` | The first line of each run of the program | `== nfs`, then `== fuse` |
| `sequential reads: <bytes> bytes, <bad> pages differ` | A count request with the tag `<server>-seq0`. Then 2,048 times `read(fd, buf, 4096)` from offset 0. `<bytes>` is the sum of the results. `<bad>` counts the reads whose 4,096 bytes are not pattern P7 at the read's offset. Then a count request `<server>-seq1` | `8388608`, `0` |
| `positioned reads: <bad> pages differ, hash <h>` | 256 times `pread(fd, buf, 4096, at)`, where `at` is the generator's next offset for the size 67,108,864. `<bad>` goes on from the line before and adds each read that is not pattern P7 at `at`. `<h>` is the hash over the 256 buffers in order. Then a count request `<server>-pos1` | `0`, `hash a66f4b5eeb563bb7` |
| `pread past the end: <r>` | `pread(fd, buf, 4096, 67108864)`. `<r>` is the result as a decimal, -1 for an error | `0` |
| `seek: end <a>, current <b>, data <c>, hole <d>, set <e>` | Five `lseek(fd, offset, whence)` calls in this order, each a statement of its own: `(0, SEEK_END)`, `(0, SEEK_CUR)`, `(4096, SEEK_DATA)`, `(0, SEEK_HOLE)`, `(100, SEEK_SET)`. Each value is the result as a decimal | `67108864`, `67108864`, `4096`, `67108864`, `100` |
| `read after a seek to 100: <r> bytes, <v>` | `read(fd, buf, 10)`. `<v>` is `the file's` when `<r>` is 10 and the bytes are pattern P7 at 100, else `WRONG` | `10`, `the file's` |
| `read at the end: <r>` | `lseek(fd, 0, SEEK_END)`, then `read(fd, buf, 4096)` | `0` |
| `fstat: <OK>, size <s>, regular <b>` | `fstat(fd)`. `<s>` is `st_size`. `<b>` is 1 when `st_mode` is of a regular file, else 0. Then the program closes `fd` | `ok`, `67108864`, `1` |
| `append of 4096 bytes: <r>` | Two opens of `grow`: a reader with `O_RDONLY`, a writer with `O_WRONLY` and `O_APPEND`. The reader reads 1,024 bytes 8 times, to the file's end at 8,192. The writer then writes 4,096 bytes of `g` in one `write`. `<r>` is the write's result as a decimal | `4096` |
| `the reader's fstat: size <s>` | `fstat` of the reader. `<s>` is -1 when it fails | `12288` |
| `the reader's next read: <r> bytes, <g> of them the appended` | `read(reader, buf, 8192)`. `<g>` counts the bytes `g` among the `<r>` bytes. Then the program closes both | `4096`, `4096` |
| `a read that waits for the stopped server (SA_RESTART 1): <answer>, the handler ran <n> time(s), it returned after the server went on: <yes or no>` | The waiting read below, with `SA_RESTART` and the offset 41,943,040 (40 MiB) | `the file's 4096 bytes`, `1`, `yes` |
| `a read that waits for the stopped server (SA_RESTART 0): <answer>, the handler ran <n> time(s), it returned after the server went on: <yes or no>` | The waiting read below, with no flag and the offset 54,525,952 (52 MiB) | `the file's 4096 bytes`, `1`, `yes` |
| `a process whose read waits for the stopped server, at a SIGKILL: <end>` | The end check below, by a `SIGKILL`, at the offset 60,817,408 (58 MiB) | `nfs`: `it ended while the server stayed stopped`. `fuse`: `it ended only after the server went on` |
| `a process whose other thread's read waits for the stopped server, at the exit of its first thread: <end>` | The end check below, by an exit, at the offset 62,914,560 (60 MiB) | `nfs`: `it ended while the server stayed stopped`. `fuse`: `it ended only after the server went on` |
| `a process whose other thread's read waits for the stopped server, at an exec of its first thread: <end>` | The end check below, by an exec, at the offset 65,011,712 (62 MiB) | `nfs`: `it ended while the server stayed stopped`. `fuse`: `it ended only after the server went on` |

**The waiting read**, once with `SA_RESTART` and then once without:

1. `sigaction` sets a handler of `SIGUSR1` with the flags `SA_RESTART` or 0 and an empty mask. The handler adds 1 to a counter. The
program sets the counter and a flag "continued" to 0.

2. The program opens `cold` with `O_RDONLY`, reads 4,096 bytes 8 times and seeks to the offset with `SEEK_SET`. No call read that
part of `cold` before, so the next read must ask the server. The 8 reads come first so that a sentry that starts to answer a
file's reads only after some calls serves the waiting read as it serves a later read.

3. A stop request, and the wait for its answer.

4. A second thread calls `read(cold, buf, 4096)` and keeps the result, the errno and the value that "continued" has at the return.

5. The first thread sleeps 300 ms, sends `SIGUSR1` to the second thread with `pthread_kill`, sleeps 300 ms, sets "continued" to 1,
makes a continue request and joins the second thread.

6. `<answer>` is `the file's 4096 bytes` when the result is 4,096 and the bytes are pattern P7 at the offset. It is the same text
when the server is `fuse` and the read failed with `EINTR`: a FUSE daemon that takes the interrupt may answer so, natively
too. Any other result prints as the decimal, a space, and the errno's name for a negative one. `<n>` is the counter. The last
part is `yes` when "continued" was 1 at the read's return.

7. The program writes the raw result to the `.observe` file and closes `cold`.

**The end check**, three times:

1. The program makes three pipes ("ready", "go", "act"), flushes its output and forks.

2. The child's waiting thread opens `cold` with `O_RDONLY`, reads 4,096 bytes 8 times, seeks to the offset with `SEEK_SET`,
writes one byte to "ready", reads one byte from "go" and then calls `read(cold, buf, 4096)`.

3. By a `SIGKILL`: the child's one thread is the waiting thread, and it calls `_exit(0)` if the read returns. By an exit or an
exec: the child's first thread starts the waiting thread, then reads one byte from "act". At that byte it calls `_exit(0)` (an
exit of the whole process), or `execl("/bin/true", "true", NULL)` and `_exit(127)` if the exec fails.

4. The parent reads the byte of "ready", makes a stop request and waits for its answer, writes one byte to "go" and sleeps 300 ms.
The child's read now waits for the stopped server.

5. The parent sends `SIGKILL` to the child, or writes one byte to "act".

6. The parent looks for the child's end with `waitpid(child, WNOHANG)` every 10 ms for 2,000 ms. Then it makes a continue request.
If the child did not end yet, it looks again every 10 ms for 10,000 ms.

7. `<end>` is `it ended while the server stayed stopped` for an end in the first wait, `it ended only after the server went on`
for an end in the second, else `it did not end within 10 s after the server went on`. The parent closes the six pipe ends.

On NFS the kernel ends the wait for the server at a fatal signal, and an exit of the process or an exec kills the other threads
the same way. On FUSE the process's end closes its file, and the close waits for the stopped daemon's flush. A sentry that makes a
killed thread's end on the thread of the caller of `kill` never finishes the FUSE check: that end closes the FUSE file and waits
for the daemon, and the same caller is the one that lets the daemon go on.

### Lines of the `.observe` file

The program appends these 4 lines for each server. The gate does not compare them.

| Line | When | Recorded |
|---|---|---|
| `<server>, 2,048 sequential reads: <n> exits of system calls to the sentry` | After the count request `<server>-seq1`, from the answers of `seq0` and `seq1` | Sentry: `0` on both servers. Native: `<server>, 2,048 sequential reads: native, native`. A sentry whose switcher answers no read of these file systems: `2048` |
| `<server>, 256 positioned reads: <n> exits of system calls to the sentry` | After the count request `<server>-pos1`, from the answers of `seq1` and `pos1` | Sentry: `0`. Native: `native, native`. A sentry whose switcher answers no such read: `256` |
| `<server>, a read that waits for the stopped server (SA_RESTART 1): it returned <r>` | After the first waiting read. `<r>` is the result as a decimal; a negative one adds a space and the errno's name | `4096` in both modes on both servers |
| `<server>, a read that waits for the stopped server (SA_RESTART 0): it returned <r>` | After the second waiting read | `4096` in both modes on both servers |

### Other lines

Each of these lines prints only where a step fails. Each is an output line, so it is a difference from a native run that passes.

| Line | When | Then |
|---|---|---|
| `no NAS server in this guest` | `/tmp/nas-ready` does not exist | The script exits with 0. Both modes print it, so the workload passes |
| `gcc: <text>` | The build fails. `<text>` is the first 300 bytes of the compiler's errors | The script exits with 1 |
| `open big: <E>` | The open of `big` fails | The program returns 1 |
| `read <i>: <r> <E>` | Sequential read `<i>` (from 0) does not return 4,096. `<E>` is empty for a short read | The loop ends |
| `pread at <at>: <r> <E>` | A positioned read does not return 4,096 | The loop ends |
| `the server did not stop` | A stop request has no answer in 10 s | The program returns 1 |
| `pipe: <E>`, `fork: <E>` | An end check cannot make its pipes or its child | The program exits with 1 |

## nas-rw

| Field | Value |
|---|---|
| Runs as | uid 1000 |
| Modes | Native, then the sentry |
| Compared by | Output |
| Needs | The service `binds=nas`; `gcc`, `python3` with its `sqlite3` module, `tar`, `cp`, `diff`, `find`, `sha256sum`, GNU `sed` and `git` in the image |
| Written as | A shell script that writes a C program into a new directory `/tmp/nas-rw.XXXXXX` and builds it with `gcc -O1 -pthread`. For `nfs` and then for `fuse` it runs the program on the mount and then the tools on the mount. It removes the directory at its exit |

**Purpose.** A network volume takes an agent's output, a build's tree, a log and a database. The probe writes each server's mount
with the calls that such programs make and reads every byte back, then lets the programs themselves work on the mount. The
switcher answers no write of a file, so the sentry serves each of these calls: its answers must be the guest kernel's.

**Setup.** The program takes a directory and a server's name and sets its output to line buffering. "Makes" below is an `open` with
`O_CREAT`, `O_TRUNC` and the named access mode, with the mode `0644`. One buffer of 65,536 bytes, aligned to 4,096, serves the
calls. Every file name is below the server's mount (`/srv/nas` or `/srv/fuse`).

### Output lines of the calls

The program prints these 17 lines for a server.

| Line | Call and arguments | Answer |
|---|---|---|
| `== <server>` | The first line of the program | `== nfs`, later `== fuse` |
| `sequential writes: <bytes> bytes, fstat size <s>` | Makes `w-seq` with `O_WRONLY`. A count request `<server>-wseq0`. Then 2,048 times `write(fd, buf, 4096)`, each buffer pattern P13 at the base of the bytes written so far. A count request `<server>-wseq1`. Then `fstat(fd)` | `8388608`, `8388608` |
| `fsync: <N>, close: <N>` | `fsync(fd)`, then `close(fd)` | `0`, `0` |
| `a read after fadvise DONTNEED (<c>): <bytes> bytes, <d> differ, the last read <N>` | Opens `w-seq` with `O_RDONLY`. `posix_fadvise(fd, 0, 0, POSIX_FADV_DONTNEED)`: `<c>` is `0`, or the name of the error number that the call returns. Then reads of 65,536 bytes until one returns 0 or fails. `<d>` counts the bytes that are not pattern P13 at their file offset. The last part is the result of the read that ended the loop | `0`, `8388608`, `0`, `0` |
| `ftruncate to 4 MiB: <N>; 256 positioned writes: <m> bytes written, <w> bytes that the other descriptor reads wrong` | Makes `w-pos` with `O_RDWR`; `ftruncate(a, 4194304)`. A second descriptor opens the file with `O_RDONLY` before the writes. Then 256 times `pwrite(a, buf, 4096, off)`: `off` is the generator's next offset for the size 4,194,304, from a new start at 1, and the buffer is pattern P13 at base `off`. The second descriptor then reads 65,536 bytes with `pread` at each multiple of 65,536. `<m>` counts the bytes that at least one write covered. `<w>` counts the covered bytes that are not pattern P13 at their offset and the other bytes that are not 0 | `0`, `953662`, `0` |
| `appends of two descriptors: <k> short, pwrite at 0 of one: <N>, size <s>, the records in order and the pwrite last: <yes or no>` | Makes `w-app` with `O_WRONLY` and `O_APPEND`, and opens it again with `O_WRONLY` and `O_APPEND`. For `i` from 0 to 99: the first writes the 5 bytes `A`, `i` as 3 digits and a newline; the second writes `B`, the 3 digits and a newline. `<k>` counts the writes that do not return 5. Then `pwrite(first, "Z0000", 5, 0)` and `fstat`. A third descriptor (`O_RDONLY`) reads 65,536 bytes once. `yes` when that read returns 1,005, record pair `i` is at byte `10 * i`, and bytes 1,000 to 1,004 are `Z0000` | `0`, `5`, `1005`, `yes` |
| `ftruncate to 100: <N>, a read <N>; ftruncate to 10,000 bytes: <N>, a read <n> bytes, <z> zeros past the first 100, size <s>` | Opens `w-app` with `O_RDWR`. `ftruncate(t, 100)`; `pread(t, buf, 4096, 0)`; `ftruncate(t, 10000)`; `pread(t, buf, 10000, 0)` into a buffer of bytes 1. `<n>` is that result as a decimal. `<z>` counts the zero bytes from byte 100 to byte `<n>`. Then `fstat` | `0`, `100`, `0`, `10000`, `9900`, `10000` |
| `writev of 100, 0 and 300 bytes: <N>; pwritev of 500 bytes at 1,000 bytes: <N>; preadv of 1,500 at 0: <N>, <d> bytes differ` | Makes `w-vec` with `O_RDWR`. `writev` of three parts of 100, 0 and 300 bytes: together 400 bytes of pattern P13 at base 0. `pwritev` at offset 1,000 of two parts of 250 bytes: pattern P13 at base 1,000. `preadv` at offset 0 into two parts of 700 and 800 bytes of a buffer of bytes 1. `<d>` counts bytes 0 to 399 and 1,000 to 1,499 that are not their pattern, and bytes 400 to 999 that are not 0 | `400`, `500`, `1500`, `0` |
| `ftruncate to 64 KiB: <N>; msync of a mapping's writes: <N>, a read of them <r> bytes, <d> differ; a pwrite: <N>, a mapping of it <e> differ` | Makes `w-map` with `O_RDWR`; `ftruncate(m, 65536)`. `mmap(NULL, 65536, PROT_READ and PROT_WRITE, MAP_SHARED, m, 0)`; the program writes pattern P13 at base 7 through the mapping, calls `msync(map, 65536, MS_SYNC)` and unmaps. A second descriptor (`O_RDONLY`) reads with `pread(m2, buf, 65536, 0)`: `<r>` is the result as a decimal, `<d>` the bytes that are not the pattern (-1 for no byte). Then `pwrite(m, buf, 4096, 8192)` of pattern P13 at base 99, and `mmap(NULL, 65536, PROT_READ, MAP_SHARED, m2, 0)`: `<e>` counts the bytes 8,192 to 12,287 of the mapping that are not that pattern (-1 for no mapping) | `0`, `0`, `65536`, `0`, `4096`, `0` |
| `a file that another process wrote and closed: its exit <x>, a read <N>, <d> differ` | The program flushes and forks. The child makes `w-cto` with `O_WRONLY`, writes 65,536 bytes of pattern P13 at base 3 in one `write`, closes, and exits with 0 when the write returned 65,536 and the close 0, else with 1. The parent waits, opens the file with `O_RDONLY` and reads 65,536 bytes once. `<d>` is -1 for no byte | `0`, `65536`, `0` |
| `rename over a file: <N>; the old name: <N>; the new name: <N>, size <s>` | Makes `w-old` with 100 bytes of `o` and `w-new` with 50 bytes of `n`, each with one `write`. `rename("w-old", "w-new")`; `stat("w-old")`; `stat("w-new")` | `0`, `ENOENT`, `0`, `100` |
| `unlink of an open file: <N>; then a read <N>, <d> differ, a write <N>; its name: <v>` | Makes `w-del` with `O_RDWR` and writes 4,096 bytes of pattern P13 at base 11. `unlink("w-del")`; `pread(u, buf, 4096, 0)`, with `<d>` -1 for no byte; `pwrite(u, "tail", 4, 4096)`; `access("w-del", F_OK)`: `<v>` is `there` for success, else the errno's name | `nfs`: `0`, `ESTALE`, `-1`, `ESTALE`, `ENOENT`. `fuse`: `0`, `4096`, `0`, `4`, `ENOENT` |
| `RLIMIT_FSIZE of 1 MiB: a write across it <N>, one past it <N>, size <s>` | The program flushes and forks. The child ignores `SIGXFSZ`, sets `RLIMIT_FSIZE` to 1,048,576 (soft and hard), makes `w-limit` with `O_WRONLY`, calls `pwrite(f, buf, 4096, 1048476)` and `pwrite(f, buf, 4096, 1048576)`, then `fstat`. The child prints the line, flushes and exits; the parent waits | `100`, `EFBIG`, `1048576` |
| `fdatasync: <N>, sync_file_range: <N>, fallocate: <N>` | Opens `w-seq` with `O_RDWR`. `fdatasync(s)`; `sync_file_range(s, 0, 0, SYNC_FILE_RANGE_WRITE)`; `fallocate(s, 0, 0, 4096)` | `0`, `0`, `EOPNOTSUPP` |
| `O_DIRECT: a write <N>, a read <N>, <d> differ` | Makes `w-direct` with `O_RDWR` and `O_DIRECT`. `pwrite(dfd, buf, 4096, 0)` of pattern P13 at base 5, then `pread(dfd, buf, 4096, 0)` into the zeroed buffer. `<d>` is -1 for no byte | `4096`, `4096`, `0` |
| `a write that waits for the stopped server (SA_RESTART 1): <answer>, the handler ran <n> time(s), it returned after the server went on: <yes or no>` | The waiting write below, with `SA_RESTART`, on the file `w-wait1` | `the write's 4096 bytes`, `1`, `yes` |
| `a write that waits for the stopped server (SA_RESTART 0): <answer>, the handler ran <n> time(s), it returned after the server went on: <yes or no>` | The waiting write below, with no flag, on the file `w-wait0` | `the write's 4096 bytes`, `1`, `yes` |

On NFS a read and a write of an open file whose name went answer `ESTALE`: that is this server's answer, natively too. On FUSE
both succeed. The sentry must give each file system its own answer.

**The waiting write** follows the waiting read of [nas-probe](#nas-probe), with these differences:

1. After the handler is set, the program makes the file with `O_WRONLY` and fills 4,096 bytes of the buffer with pattern P13 at
base 17. It makes the file before the stop request.

2. The second thread calls `write(file, buf, 4096)`.

3. `<answer>` is `the write's 4096 bytes` when the result is 4,096, and also when the server is `fuse` and the write failed with
`EINTR`. Any other result prints as the decimal, a space, and the errno's name for a negative one.

### Output lines of the tools

Before the first server, the script makes a tree in its directory under `/tmp`: 10 directories `d0` to `d9`, each with 20 files
`f0.txt` to `f19.txt`. File `d<d>/f<f>.txt` holds the 32 bytes of the SHA-256 digest of the text `<d>-<f>`, repeated `16 * (f + 1)`
times. `tar -cf` packs the tree's `.` into an archive beside it. The tools then work in `<mount>/rw-tools`, which the script
removes and makes first. They print these 10 lines for a server.

| Line | Commands | Answer |
|---|---|---|
| `tar x of 200 files: <status>` | `tar -xf` of the archive into the directory | `0` |
| `files: <n>, their digest <h>` | `<n>` is the count of regular files below the directory. `<h>` is the first 16 hexadecimal digits of the SHA-256 digest of a text: one `sha256sum` line for each file (64 digits, two spaces, the path as `./d0/f0.txt`, a newline), the paths in byte order (`LC_ALL=C sort`) | `200`, `digest a00339c0c654e71d` |
| `cp -r back: <status>` | `cp -r` of the directory to the script's directory under `/tmp` | `0` |
| `diff of the copy: <status>` | `diff -r` of the tree and the copy, its output dropped; the script then removes the copy | `0` |
| `a log of 100 appends of a shell: <n> lines, the last "<text>"` | For `i` from 1 to 100 the shell appends the line `line <i>` to the file `log` with `>>`: an open, a write and a close for each line. `<n>` is the line count, `<text>` the last line | `100`, `line 100` |
| `sed -i: <status>, <c> line changed, <n> lines, its warnings: <text>` | `sed -i` turns the line that is exactly `line 5` into `line five`. `<c>` counts the lines that hold `five`, `<n>` all lines. `<text>` is sed's standard error, where the first run of `sed` and 6 letters or digits of each line becomes `sedXXXXXX` (the name of sed's temporary file is random) and each newline becomes a space | `nfs`: `0`, `1`, `100`, and nothing: the line ends with `its warnings: ` and its space. `fuse`: `0`, `1`, `100`, `sed: preserving permissions for ‘/srv/fuse/rw-tools/sedXXXXXX’: Operation not permitted` and a space |
| `sqlite, 20 transactions: <rows> rows, journal <mode>, integrity <check>` | A Python program opens `db.sqlite` of the directory with the `sqlite3` module and makes the table `t (k integer primary key, v text)`. In each of 20 transactions it inserts 50 rows `v-<transaction>-<i>`. The values are the answers of `select count(*) from t`, `pragma journal_mode` and `pragma integrity_check` | `1000`, `delete`, `ok` |
| `git: <c> commit, <f> files, <s> lines of status` | In the directory: `git init -q repo`; 10 files `f1` to `f10`, each the line `file <i>`; `git add .`; `git commit -q -m one` with `user.name=census` and `user.email=census@localhost`. Every git command takes `-c safe.directory='*'`, so git accepts a directory that another user owns. `<c>` is `git rev-list --count HEAD`, `<f>` the lines of `git ls-files`, `<s>` the lines of `git status --porcelain` | `1`, `10`, `0` |
| `git fsck: done` | After `git fsck --no-progress`, whose first 3 lines of output (both streams) print before this line | No line of `git fsck` before it |
| `rm -rf: <status>` | `rm -rf` of the directory | `0` |

### Lines of the `.observe` file

The program appends these 3 lines for each server. The gate does not compare them.

| Line | When | Recorded |
|---|---|---|
| `<server>, 2,048 sequential writes: <n> exits of system calls to the sentry` | After the count request `<server>-wseq1`, from the answers of `wseq0` and `wseq1` | Sentry: `2048` on both servers, one exit for each write. Native: `<server>, 2,048 sequential writes: native, native` |
| `<server>, a write that waits for the stopped server (SA_RESTART 1): it returned <r>` | After the first waiting write. A negative `<r>` adds a space and the errno's name | `4096` in both modes on both servers |
| `<server>, a write that waits for the stopped server (SA_RESTART 0): it returned <r>` | After the second waiting write | `4096` in both modes on both servers |

### Other lines

Each of these lines prints only where a step fails.

| Line | When | Then |
|---|---|---|
| `no NAS server in this guest` | `/tmp/nas-ready` does not exist | The script exits with 0. Both modes print it, so the workload passes |
| `gcc: <text>` | The build fails. `<text>` is the first 300 bytes of the compiler's errors | The script exits with 1 |
| `open w-seq: <E>` | The first open fails | The program returns 1 |
| `write <i>: <N>` | Sequential write `<i>` (from 0) does not return 4,096 | The loop ends |
| `pwrite at <off>: <N>`, `pread at <off>: <N>` | A positioned write does not return 4,096, or a read of the second descriptor does not return 65,536 | The loop ends |
| `write of <name>: <E>` | The one write of `w-old` or `w-new` is short | The program goes on |
| `ftruncate to 64 KiB: <N>; a shared mapping: <E>` | The first `mmap` fails. The line takes the place of the mapping's line | The program goes on |
| `open with O_DIRECT: <E>` | The open with `O_DIRECT` fails. The line takes the place of the `O_DIRECT` line | The program goes on |
| `the server did not stop` | A stop request has no answer in 10 s | The program returns 1 |
| `mkdir: failed` | The tools cannot make their directory | The tools of that mount print nothing more |
| `git: failed` | A step of the git commands fails | The steps after it do not run |

## overlay-probe

| Field | Value |
|---|---|
| Runs as | uid 1000 |
| Modes | Native, then the sentry |
| Compared by | Output |
| Needs | The service `binds=overlay`; `gcc` in the image |
| Written as | A shell script that writes a C program into a new directory `/tmp/overlay-probe.XXXXXX`, builds it with `gcc -O1 -pthread`, runs it with the argument `/srv/ovl`, and removes the directory at its exit |

**Purpose.** A tenant's tree in a guest is an overlay, so most of a tenant's reads are reads of an overlay. The probe reads a file
of the lower layer and a file of the upper layer in every way that the switcher answers. It then reads a file while the overlay
changes it under the descriptor: a copy-up, a removed name, a cut. Last, it reads a descriptor number whose file another thread
changes without end. Each answer is the overlay's own, which the native run gives too.

**Setup.** `fd` below is `big` of `/srv/ovl`, opened with `O_RDONLY`. One buffer of 65,536 bytes takes the reads of the first
thread. "Warms" below is 8 reads of 512 bytes on a new descriptor, which leave its position at 4,096; a read of them that does
not return 512 prints `a read of 512 bytes: short`. The warm reads come first so that a sentry that starts to answer a file's
reads only after some calls answers the checked reads as it answers later ones.

### Output lines

The program prints 27 lines.

| Line | Call and arguments | Answer |
|---|---|---|
| `== overlay` | The first line | `== overlay` |
| `sequential reads: <bytes> bytes, <bad> pages differ` | A count request with the tag `ovl-seq0`. Then 2,048 times `read(fd, buf, 4096)` from offset 0. `<bad>` counts the reads whose bytes are not pattern P7 at the read's offset. Then a count request `ovl-seq1` | `8388608`, `0` |
| `positioned reads: <bad> pages differ, hash <h>` | 256 times `pread(fd, buf, 4096, at)`, where `at` is the generator's next offset for the size 16,777,216. `<bad>` goes on from the line before. `<h>` is the hash over the 256 buffers in order. Then a count request `ovl-pos1` | `0`, `hash 0f3ec5042b1ba3f2` |
| `pread past the end: <r>` | `pread(fd, buf, 4096, 16777216)`. `<r>` is the result as a decimal | `0` |
| `pread at -1: <r> <E>` | `pread(fd, buf, 4096, -1)`. `<E>` is empty for a result of 0 or more | `-1`, `EINVAL` |
| `seek: end <a>, current <b>, data <c>, hole <d>, set <e>` | Five `lseek(fd, offset, whence)` calls in this order, each a statement of its own: `(0, SEEK_END)`, `(0, SEEK_CUR)`, `(4096, SEEK_DATA)`, `(0, SEEK_HOLE)`, `(100, SEEK_SET)` | `16777216`, `16777216`, `4096`, `16777216`, `100` |
| `seek to -1: <r> <E>` | `lseek(fd, -1, SEEK_SET)`. The position stays at 100 | `-1`, `EINVAL` |
| `read after a seek to 100: <r> bytes, <v>` | `read(fd, buf, 10)`. `<v>` is `the file's` when `<r>` is 10 and the bytes are pattern P7 at 100, else `WRONG` | `10`, `the file's` |
| `read at the end: <r>` | `lseek(fd, 0, SEEK_END)`, then `read(fd, buf, 4096)` | `0` |
| `fstat: <OK>, size <s>, regular <b>, links <n>, the device and the inode of the path's stat: <yes or no>` | `fstat(fd)` and `stat("/srv/ovl/big")`. `<b>` is 1 for a regular file. `<n>` is `st_nlink`. `yes` when both calls succeed and give the same `st_dev` and the same `st_ino` | `ok`, `16777216`, `1`, `1`, `yes` |
| `8,000 positioned reads of four threads on one descriptor: <n> differ` | Four threads share `fd`. Thread `k` (1 to 4) starts the generator at `x = k * 2654435761 + 1` and calls `pread(fd, own buffer, 4096, at)` 2,000 times for the size 16,777,216. `<n>` counts the reads that do not return 4,096 bytes of pattern P7 at `at`. Then the program closes `fd` | `0` |
| `append of 4096 bytes to a file of the lower layer: <r>` | A first reader opens `grow` with `O_RDONLY` and warms. A writer then opens `grow` with `O_WRONLY` and `O_APPEND`: the overlay copies the file up at this open. The writer writes 4,096 bytes of `g` in one `write` | `4096` |
| `the first reader's fstat: size <s>` | `fstat` of the first reader. `<s>` is -1 when it fails | `12288` |
| `the first reader's next read: <r> bytes, <g> of them the appended` | `read(reader, buf, 16384)` from the position 4,096. `<g>` counts the bytes `g` | `8192`, `4096` |
| `the first reader's position: <p>` | `lseek(reader, 0, SEEK_CUR)` | `12288` |
| `a reader that opened after the append: <r> bytes, <g> of them the appended` | A second reader opens `grow` with `O_RDONLY`, warms, and calls `pread(second, buf, 16384, 0)`. Then the program closes the three descriptors | `12288`, `4096` |
| `unlink of the open file: <OK>` | A reader opens `gone` with `O_RDONLY` and warms. `unlink("/srv/ovl/gone")` | `ok` |
| `its fstat: <OK>, size <s>` | `fstat` of the reader. `<s>` is -1 when it fails | `ok`, `8192` |
| `its next read: <r> bytes, <v>` | `read(reader, buf, 8192)` from the position 4,096. `<v>` is `the file's` when `<r>` is above 0 and every byte is `a`, else `WRONG` | `4096`, `the file's` |
| `its end: <p>` | `lseek(reader, 0, SEEK_END)` | `8192` |
| `an open of the name: <v>` | An open of `gone` with `O_RDONLY`. `<v>` is the errno's name, or `a file` when the open succeeds. Then the program closes the reader | `ENOENT` |
| `truncate to 1024 bytes: <OK>` | A reader opens `cut` with `O_RDONLY` and warms. `truncate("/srv/ovl/cut", 1024)` | `ok` |
| `the reader's fstat: size <s>` | `fstat` of the reader | `1024` |
| `the reader's next read, at 4096: <r>` | `read(reader, buf, 8192)` from the position 4,096, past the new end | `0` |
| `the reader's read at 0: <r>` | `pread(reader, buf, 8192, 0)`. Then the program closes the reader | `1024` |
| `sequential reads of a new file: <bytes> bytes, <bad> pages differ` | The program makes `new` (`O_CREAT`, `O_WRONLY`, `O_TRUNC`, mode `0644`), a file of the upper layer alone, with 512 writes of 4,096 bytes of pattern P7, and closes it. It opens `new` with `O_RDONLY`. A count request `ovl-new0`; 512 times `read(fd, buf, 4096)`; a count request `ovl-new1`. `<bad>` starts at 0 here | `2097152`, `0` |
| `reads of a number that changes its file: <v>, <n> of neither file` | The changing number below. `<v>` is `20,000 or more` or `too few` | `20,000 or more`, `0` |

The three parts of a file that changes pin the overlay's rules under an open descriptor:

- After the copy-up, the descriptor that was open before it reads the upper file: it sees the new size and the appended bytes.

- A removed name leaves the open file whole: its size, its bytes and its end stay, and a new open of the name fails.

- A cut by path shortens the file for the open descriptor at once.

**The changing number.**

1. The program opens `big` and `grow` with `O_RDONLY` and duplicates the descriptor of `big` with `dup`: the copy is "the number".
At this point the first 4,096 bytes of `grow` are `a`.

2. It calls `pread(descriptor, buf, 4096, 0)` 8 times on each of the three descriptors.

3. A reader thread calls `pread(number, own buffer, 4096, 0)` in a loop until the swapper is done. A read of 4,096 bytes of
pattern P7 at 0 counts for `big`. A read of 4,096 bytes `a` counts for `grow`. Any other result counts for neither.

4. A swapper thread runs `i` from 0 up to 50,000,000 and calls `dup2(file, number)` each time: `big` for an odd `i`, `grow` for
an even one. At each `i` that is a multiple of 64 it stops if the reader made 20,000 reads, else it calls `sched_yield`. It
then tells the reader that it is done.

5. The program joins both threads. `<v>` is `20,000 or more` when the three counts together reach 20,000. `<n>` is the count for
neither.

A read that races a `dup2` answers the old file or the new one, as Linux answers it. A sentry that answers a read from a kept
record of the number's file after the number changed fails this line.

### Lines of the `.observe` file

The program appends these 3 lines. The gate does not compare them.

| Line | When | Recorded |
|---|---|---|
| `overlay, 2,048 sequential reads of a file of the lower layer: <n> exits of system calls to the sentry` | After the count request `ovl-seq1`, from the answers of `ovl-seq0` and `ovl-seq1` | Sentry: `0`. Native: the same text up to the colon, then `native, native` |
| `overlay, 256 positioned reads of a file of the lower layer: <n> exits of system calls to the sentry` | After the count request `ovl-pos1`, from the answers of `ovl-seq1` and `ovl-pos1` | Sentry: `0` |
| `overlay, 512 sequential reads of a file of the upper layer: <n> exits of system calls to the sentry` | After the count request `ovl-new1`, from the answers of `ovl-new0` and `ovl-new1` | Sentry: `0` |

### Other lines

Each of these lines prints only where a step fails.

| Line | When | Then |
|---|---|---|
| `no overlay in this guest` | `/tmp/ovl-ready` does not exist | The script exits with 0. Both modes print it, so the workload passes |
| `gcc: <text>` | The build fails. `<text>` is the first 300 bytes of the compiler's errors | The script exits with 1 |
| `open big: <E>` | The open of `big` fails | The program returns 1 |
| `read <i>: <r> <E>`, `pread at <at>: <r> <E>` | A sequential or a positioned read of `big` does not return 4,096. `<E>` is empty for a short read | The loop ends |
| `a read of 512 bytes: short` | A warm read does not return 512 | The program goes on |
| `write new: <E>`, `read new <i>: <r> <E>` | A write or a read of `new` does not return 4,096 | The loop ends |
