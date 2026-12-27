# Census probe lines

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | How a census workload is written so that a rebuilt one compares as the original does: what a workload asks of the harness, the census of a tenant with no root, the notation, the exact lines of the workloads that this page holds, and the index of the pages that describe the other probes check by check |
| Owner area | sentry |
| Depends on | [sentry/gates.md](gates.md#the-census), [census/known-differences.tsv](census/known-differences.tsv), [census/workloads.tsv](census/workloads.tsv), [sentry/confinement.md](confinement.md#the-command-line), [census-probes-call-arguments.md](census-probes-call-arguments.md), [census-probes-subsystem-arguments.md](census-probes-subsystem-arguments.md), [census-probes-kernel-rules.md](census-probes-kernel-rules.md), [census-probes-files.md](census-probes-files.md), [census-probes-remote-files.md](census-probes-remote-files.md), [census-probes-mount-rules.md](census-probes-mount-rules.md), [census-probes-outside.md](census-probes-outside.md) |

The census compares each workload's sentry output with its own native output: a unified diff with no context lines, after dropping
every changed line that an expression of [census/known-differences.tsv](census/known-differences.tsv) for that workload matches
(a search on the line without its `+` or `-` sign). Each output is read as UTF-8, each byte that is not UTF-8 replaced by U+FFFD. The
expressions are regular expressions in the syntax of Python 3's `re` module (Perl-style: `\S`, `\d`, `?`, `|`, groups), and a match
is a search anywhere in the line (`re.search`), so an expression anchors with `^` and `$` itself. The probes of
[census-probes-outside.md](census-probes-outside.md) read their own logs with POSIX basic expressions instead, as `grep` does. Two
kinds of workload follow from that rule:

- **A workload with free lines.** Its lines need only be the same in two runs on Linux. A rebuilt one may print other text than the
original, as long as it exercises what [census/workloads.tsv](census/workloads.tsv) says of it.

- **A probe with fixed lines.** Either an expression of the known-differences list matches some of its lines (13 workloads: the 8 of
this page, and `view-matrix-probe`, `net-args-probe`, `proc-args-probe`, `mount-args-probe` and `rw-args-probe`), or each of its
lines pins one rule of the guest kernel that the sentry must answer alike (the probes of the family pages). A rebuilt probe of
this kind makes each check that its page lists and prints each line as given.

The gate holds a workload that compares its output to one more rule when it ran more than one round. It compares the native output
of each later round with the native output of the first round that ran. A difference prints the note `the native output of round N differs from that of round M: the workload's own output is not steady:` and up to 8 differing lines. The note changes no verdict.
It says that a difference between the native and the sentry output of that workload proves nothing until the workload is steady.
A new or changed workload that compares its output must pass 30 rounds alone before it lands, from the second landing on: the first
landing of the census, which has no reference and no earlier passing regression, soaks none
([gates.md](gates.md#the-soak-of-a-changed-workload)).

## The pages

| Page | Workloads |
|---|---|
| This page | `mount-probe`, `view-mount-probe`, `abi-probe`, `abi-probe-root`, `io-probe`, `mem-probe`, `net-probe`, `sysinfo-probe`; the checks added to `exec-probe`, `limits-probe` and `pidns-probe`; the tries of `python` and `git-https` |
| [census-probes-call-arguments.md](census-probes-call-arguments.md) | `callargs-probe`, `waits-probe`, `fd-args-probe`, `path-args-probe`, `rw-args-probe` |
| [census-probes-subsystem-arguments.md](census-probes-subsystem-arguments.md) | `ipc-args-probe`, `mem-args-probe`, `sig-args-probe`, `time-args-probe`, `proc-args-probe`, `net-args-probe`, `mount-args-probe`, `keyring-rules-probe` |
| [census-probes-kernel-rules.md](census-probes-kernel-rules.md) | `kernel-rules-probe`, `kernel-rules2-probe`, `cred-probe`, `race-probe`, `ptrace-fault-probe`, `cputime-probe` |
| [census-probes-files.md](census-probes-files.md) | `answer-probe`, `async-probe`, `fd-reuse-probe`, `inflight-probe`, `longlink-probe`, `create-order-probe`, `mknod-order-probe`, `splitcount-probe`, `sockwrite-probe` |
| [census-probes-remote-files.md](census-probes-remote-files.md) | `nas-probe`, `nas-rw`, `overlay-probe`, and the harness services `binds=nas` and `binds=overlay` |
| [census-probes-mount-rules.md](census-probes-mount-rules.md) | `view-matrix-probe` with its static check, `view-flags-probe`, `bind-lock-probe`, and the harness mounts `binds=matrix` |
| [census-probes-outside.md](census-probes-outside.md) | `obs-probe`, `obs-oci-probe`, `oci-spec-probe`, `cgroup-probe`, `escape-probe`, and the drills of the guest agent |

The other 45 workloads have free lines, and [census/workloads.tsv](census/workloads.tsv) is their whole description: the programs
(`shell`, `shell-root`, `shell-pty`, `curl`, `git-ssh`, `node`, `gcc-make`, `cargo`, `go`, `apt`, `claude-code`, `codex`), the
servers (`postgres`, `mariadb`, `redis`, `nginx`, `mosquitto`, `kafka`, `gitea`, `envoy-http3`, `fsstress`), the fuzz (`fuzz`), and the probes
`attach-probe`, `bwrap-probe`, `bytes-probe`, `chroot-probe`, `conc-probe`, `dotdot-probe`, `edge-probe`, `exit-probe`, `fd-probe`,
`git-local`, `lazy-probe`, `netns-probe`, `portmap-probe`, `proc-tools`, `pty-jobs-probe`, `signal-probe`, `soak-probe`,
`sqlite-probe`, `thread-probe`, `timer-churn`, `timer-probe`, `userns-probe` and `xattr-probe`.

## What a workload asks of the harness

A workload is a bash script. **Its first line is its header**, `# census: key=value ...`, or the workload has none and takes every
default (`cargo`, `gcc-make`, `git-ssh`, `shell`, `shell-pty`). The harness reads the header and the gate reads it again.

| Key | Value | Default | Meaning |
|---|---|---|---|
| `user` | `root` | uid 1000, gid 1000, home `/home/user`, name `user` | `root` runs the workload as uid 0, gid 0, home `/root` |
| `modes` | `native`, `sentry` or both, comma separated | `native,sentry` | The modes the workload runs in, native first. A workload of `modes=native` starts sentries of its own and probes them from outside; the gate counts each failed round of it |
| `compare` | `output` | the exit status alone | `output` compares every line with the native run |
| `usage` | `steady` | no check | The steady-usage check of [gates.md](gates.md#the-census) |
| `binds` | `matrix`, `nas` or `overlay` | none | Mounts the harness makes fresh for each run, natively and as view mounts of the sentry: [the matrix's six mounts](census-probes-mount-rules.md#the-harness-mounts), [NFS and FUSE, or an overlay](census-probes-remote-files.md#the-harness-services) |
| `net` | `yes` | `no` | The workload reaches hosts outside the guest. When a run of it fails in the last round, the guest runs it once more in each of its modes, as one more round of that workload alone |

**What a workload may rely on in the guest:**

| Item | Value |
|---|---|
| Mounts | `/proc`, `/sys`, a devtmpfs at `/dev` with `/dev/pts` (devpts with its defaults) and a tmpfs at `/dev/shm`; the links `/dev/fd`, `/dev/stdin`, `/dev/stdout`, `/dev/stderr`; a tmpfs at `/run` (with `/run/sshd` and `/run/sentry-root`) and one at `/tmp` of mode 1777; the results disk at `/res`, which no workload uses. The guest mounts no cgroup2 |
| Names and network | Host name `census`; `lo` up; `eth0` 10.0.2.15/24 with a default route through 10.0.2.2; the resolver 10.0.2.3; an `sshd` of the guest |
| Environment | `PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin`, `LANG=C.UTF-8`, `HOME`, `USER` and `LOGNAME` of the workload's user, `CENSUS_FUZZ_SECONDS`; `GOPROXY` and `GOSUMDB` naming a Go module proxy and checksum database that the guest's network reaches, and `GOTOOLCHAIN=local`; with a proxy, `http_proxy`, `https_proxy` and their upper-case forms, and `no_proxy` and `NO_PROXY` of `localhost,127.0.0.1,::1` and the operator's hosts |
| Each run | Working directory: the user's home. Standard input: `/dev/null`. Standard output and error: one file. A fresh bare git repository at `/srv/repo.git` that user 1000 owns. No `/tmp/census-mark` and no `/tmp/census-ack` |
| The files beside it | Every workload at `/sentry/w/<name>.sh`, a C source that a workload builds in the guest beside them, the sentry at `/sentry/agentrun-sentry`, and, when the operator gives them, the fuzzer, the OCI runtime (`/sentry/agentrun-sentry-oci`) and the tools of `binds=nas` |

**The two commands of a run** differ only in what runs the script, so the native run is the control of the sentry's:

| Mode | Command |
|---|---|
| native | `timeout -k 10 <limit> setpriv --reuid=<uid> --regid=<gid> --clear-groups /bin/bash <script>` |
| sentry | `timeout -k 10 <limit> agentrun-sentry --confine /run/sentry-root --bind / / --bind /tmp /tmp --bind /run /run --bind /dev/shm /dev/shm [the mounts of binds] --uid <uid> --gid <gid> --cwd <home> --exec /bin/bash <script>` |

A run of `binds=nas` or `binds=overlay` puts a helper of the harness before the sentry's command, which hands the sentry a
listening socket of its control channel ([census-probes-remote-files.md](census-probes-remote-files.md#the-harness-services)). With
`--one-user`, `--tenant-user <uid>:<gid>` takes the place of `--uid` and `--gid` ([below](#the-census-of-a-tenant-with-no-root)).

The sentry changes no flag of a mount of the guest: it copies each mount it is given and sets `nodev` and `nosuid` on its copy
alone ([confinement.md](confinement.md#the-confinement)). So the native run after a sentry run is a control with no step between
them: the guest's `/`, `/tmp`, `/run` and `/dev/shm` keep their own flags, and a native set-user-ID program of `exec-probe` takes its
owner's user. A harness needs no remount after a sentry run; one that remounts them `dev,suid` as a guard changes nothing.

A probe of one question starts as a workload in a directory of its own that the operator gives the driver. It replaces a workload
of the same name, and it joins the census once its lines are steady.

## The census of a tenant with no root

The driver's option `--one-user` runs the census for a tenant whose template gives it no root. The regression gate runs it as a
part of its own, beside the whole census.

| Item | Rule |
|---|---|
| The sentry's start | Each sentry run passes `--tenant-user 1000:1000` in place of `--uid 1000 --gid 1000`. The sentry then runs as that one user and holds no capability ([confinement.md](confinement.md#the-command-line)) |
| The workloads | The 71 workloads of user 1000 run, each in both modes. The 26 workloads of `user=root` do not run, and the guest prints `=== SKIP <name>: a tenant with no root runs no workload of root`. The fuzz, `escape-probe` and the four native-only workloads are among the 26 |
| The comparison | The same as in the whole census, with the same known-differences list. No line of a user's workload may differ because its sentry has no root: a user namespace, a mount, a PID namespace and bubblewrap's jail in the sentry need no capability of the sentry's own process |
| The identity check | During each sentry run the guest looks at the sentry from outside, once, as soon as it serves. It writes what it reads to `<workload>.sentry.<round>.identity` beside the output |
| The record | `one_user yes` in the run's `meta` file |

**The identity check** reads the guest kernel's `/proc/<pid>/status` of the sentry's serving process. That process is the one whose
first argument is the sentry's path, whose command line holds no `--netns-broker`, and whose parent is also a sentry process that is
no broker: the waiting parent is a child of the harness's shell, and the serving process is the waiting parent's child. The check
passes when all of these hold:

| Line of `status` | Required value |
|---|---|
| `Uid:` and `Gid:` | Each of the four ids is 1000 |
| `CapInh:`, `CapPrm:`, `CapEff:`, `CapBnd:`, `CapAmb:` | A tab and 16 zeros (0000000000000000): an empty set |
| `NoNewPrivs:` | `1` |

The file holds those lines and a last line `ok` or `bad`. A `bad` fails the run with status 97, whatever the workload's own status,
and the guest prints `=== IDENTITY <name>: <the lines>`. A run too short for the look to see its sentry prints `=== IDENTITY <name>: the sentry was not seen` and checks nothing. The gate's part passes when the comparison has no regression, every workload of
user 1000 has a sentry run in the results, and at least one identity file ends with `ok`.

## Notation

**R** is `ok` for 0, the decimal for a positive result, else the errno's name (`EOPNOTSUPP`). **RP** is `ok` or the errno's
name. **S** is `same` or `DIFFERENT`. A Python `print(a, b)` joins with one space; booleans print `True` or `False`; bytes print as
`b'...'`. In net-probe, **e** is `ok` for no error, else the result's text or the errno's name. `|` below separates lines.

## mount-probe

Command output under these headers, in order:

- `== tmpfs and bind in unshare -m -r`: `hi`; the `ls -ln --time-style=+` lines; `bound`; the mountinfo fields 5, 6 and 9 as
`/mnt <options> <source or type>`; `touch`'s `EROFS` error line; `hi`; `rc=N`.

- `== the first namespace is untouched`: a count.

- `== bwrap ro-bind, proc, dev, tmpfs`: `id`; the first 12 `/dev` names joined by spaces; `tmp-ok`; `touch`'s error; the `uid_map` line;
the mountinfo line count; `rc=N`.

- `== bwrap as Codex's daemon, without its network and PID namespaces`: the `ls -ld` line; `daemon-ok`; `rc=N`.

- `== bwrap as Codex's probe`: `rc=N`.

## view-mount-probe

One line a check, `<label>: DONE` or `<label>: refused`, in this order: `a write below the bind`, `a write through a symbolic link`,
`a hard link out of the bind`, `a write through a new open of a descriptor`, `a move of the directory above the bind`, `a write at the path that the move gives`, then `the file: <content>`, then `a move of a directory beside it`, `a move of a directory inside a mount`.
A failed setup prints `no read-only bind` instead.

## abi-probe and abi-probe-root

The root form runs the same probe as root. Every line is `<name>: OK` or `<name>: <ERRNO>`, in this order:

1. `acct clock_settime delete_module finit_module init_module ioperm iopl io_uring_setup io_uring_enter io_uring_register kexec_file_load kexec_load lookup_dcookie pkey_alloc pkey_free quotactl reboot rseq settimeofday swapoff swapon`, then `vhangup`
(not as root);

2. `uselib ustat sysfs modify_ldt _sysctl adjtimex create_module get_kernel_syms query_module nfsservctl getpmsg putpmsg afs_syscall tuxcall security set_thread_area get_thread_area epoll_ctl_old epoll_wait_old remap_file_pages vserver add_key request_key migrate_pages vmsplice move_pages perf_event_open fanotify_init fanotify_mark name_to_handle_at open_by_handle_at clock_adjtime kcmp bpf userfaultfd fspick`;

3. `so_attach_filter so_attach_reuseport_cbpf shmget_hugetlb shmget_hugetlb_large mmap_hugetlb mmap_hugetlb_no_size memfd_hugetlb`.

Each call is made with arguments that would change nothing if it succeeded; `clock_settime`'s argument depends on being root.
The probe makes each call raw, by its x86-64 number, so no C library wrapper changes an argument. A line prints `OK` for a result
of 0 or more. A call that makes an object (the last group) removes the object when it succeeds. The arguments, by line; a line
that is not listed passes no argument or only zeroes (a null pointer and 0 for each argument):

| Line | Call and arguments |
|---|---|
| `clock_settime` | `CLOCK_REALTIME`; as root a time of 0 s and 2,000,000,000 ns, which no kernel takes; as a user 1,000,000,000 s and 0 ns |
| `delete_module` | The name `sentry_probe_no_module`, the flag `O_NONBLOCK` |
| `finit_module` | Descriptor -1, an empty parameter string, flags 0 |
| `init_module` | A null image of length 0, an empty parameter string |
| `ioperm`, `iopl` | `ioperm(0x80, 1, 1)`; `iopl(3)` |
| `io_uring_setup`, `io_uring_enter`, `io_uring_register` | 1 entry and a null parameter block; descriptor -1 and zeroes; descriptor -1 and zeroes |
| `kexec_file_load`, `kexec_load` | Descriptors -1 and -1 and zeroes; entry 0, no segment, flags `0xFFFF0000` |
| `pkey_alloc`, `pkey_free` | `pkey_alloc(0, 0)`; `pkey_free(99)` |
| `reboot` | Both magic numbers 0 |
| `swapoff`, `swapon` | The path `/sentry-probe-no-file` |
| `ustat` | Device 0 and a buffer |
| `sysfs` | Option 3 |
| `modify_ldt` | Function 0 (read), a buffer, 16 bytes |
| `adjtimex`, `clock_adjtime` | A `struct timex` of zeroes (modes 0: a read); `clock_adjtime` on clock 0 |
| `add_key` | Type `user`, description `sentry-probe`, a payload of 1 byte, the process keyring (-2) |
| `request_key` | Type `user`, description `sentry-probe-none`, no callout, destination 0 |
| `vmsplice` | Descriptor -1 |
| `perf_event_open` | A null attribute, pid 0, cpu -1, group -1, flags 0 |
| `fanotify_init`, `fanotify_mark` | Flags 0 and `O_RDONLY`; descriptor -1, `FAN_MARK_ADD`, the mask `FAN_OPEN`, `AT_FDCWD`, `/tmp` |
| `name_to_handle_at` | `AT_FDCWD`, `/tmp`, a `struct file_handle` whose `handle_bytes` is 0, a mount id buffer, flags 0 |
| `open_by_handle_at` | Descriptor -1, a `struct file_handle` whose `handle_bytes` is 8 and whose other bytes are 0, `O_RDONLY` |
| `kcmp` | The caller's pid twice, type 0 (`KCMP_FILE`), descriptors 0 and 0 |
| `bpf` | Command 5 (`BPF_PROG_LOAD`), a null attribute of size 0 |
| `userfaultfd` | `O_CLOEXEC` |
| `fspick` | `AT_FDCWD`, `/`, flags 0 |
| `so_attach_filter`, `so_attach_reuseport_cbpf` | `setsockopt` of a UDP socket over IPv4 that has `SO_REUSEPORT` set: `SOL_SOCKET`, `SO_ATTACH_FILTER` (26), then `SO_ATTACH_REUSEPORT_CBPF` (51), with a classic BPF program of one instruction, a return of `0x40000` |
| `shmget_hugetlb`, `shmget_hugetlb_large` | `shmget(IPC_PRIVATE, size, IPC_CREAT \| SHM_HUGETLB \| 0600)` with a size of 2 MiB, then of 1 GiB (512 huge pages); a segment that is made is removed |
| `mmap_hugetlb`, `mmap_hugetlb_no_size` | `mmap` of 2 MiB, read and write, `MAP_PRIVATE \| MAP_ANONYMOUS \| MAP_HUGETLB`; the second adds the size code 17 in the flags' bits from 26 up, a huge page size that no x86-64 kernel has |
| `memfd_hugetlb` | `memfd_create("sentry-probe", MFD_HUGETLB)` |

## io-probe

A C program, run on the home directory (ext4) and on `/tmp` (tmpfs); each run starts with `== <filesystem type>` (`stat -f -c %T`).
Its lines, in order:

```
write and read back 64 MiB: S | 2000 scattered preads: %d wrong | preadv of 8 buffers: S
preadv2 RWF_HIPRI: R | preadv2 RWF_NOWAIT: R | preadv2 of an unknown flag: R
8 processes write interleaved stripes: S | shared mapping then read: S; write then the mapping: S
a child's write through an inherited shared mapping: lost|seen
O_DIRECT: R   -or-   O_DIRECT: write R, read R, S; an unaligned buffer: R
copy_file_range: %ld bytes, S | sendfile file to file: %ld bytes, S
splice through a pipe, with tee: %ld bytes, teed %ld, S | fdatasync R, sync_file_range R, syncfs R
writev of 64 uneven buffers, readv through 37 others: S | pwritev of 16 at an odd offset, preadv of 5: S
readv past the end: R bytes, the last 100 S | the same through a pipe: S
writev of IOV_MAX buffers: R, S; one more: R | one write and one read of 32 MiB, buffers off a page's edge: S
8 threads on one descriptor, their stripes then 4000 scattered reads: %ld wrong, the whole S
O_APPEND of 8 processes: %d records, %d torn, each writer in order yes|no | F_SETFL O_APPEND then a write: size %lld
a write at 5 GiB: size %lld, under 1 MiB on disk yes|no
read back past 4 GiB: %s; SEEK_END %lld; SEEK_DATA from 0 %lld; SEEK_HOLE from 0 %lld
fallocate 8 MiB: R, size %lld | fallocate KEEP_SIZE past the end: R, size %lld
punch a hole: R, reads zero yes|no, SEEK_HOLE from 0 %lld
zero range: R; collapse range: R, size %lld; insert range: R, size %lld | posix_fadvise: %d; readahead: R
ftruncate to 3: R, size %lld; truncate by path to 10: R, size %lld
2000 renames over a file under 4 readers: %d reads missed or torn | RENAME_NOREPLACE onto a file: R
RENAME_EXCHANGE: R, the other now holds %lld bytes | rename of a directory into itself: R | rename of a file over a directory: R
link: nlink %lu | an open file after both names went: nlink %lu, reads %s
O_TMPFILE: R  -or-  O_TMPFILE then linkat through /proc: R, size %lld
a loop of links: R | O_NOFOLLOW of a link: R | O_PATH of a link: a link|other, read R
a name of 255 bytes: ok|R | a name of 256 bytes: R | directories to near PATH_MAX: over 30|30 or fewer; a path past it: R
user xattr: set R, create again R, get R %s | list R bytes, remove R, get after R
a trusted xattr as a user: R; a security xattr as a user: R
flock held by a child: LOCK_NB R | F_GETLK over its record: F_WRLCK|free, the child's pid yes|no
F_SETLK beside it: R | F_SETLK over it: R | F_SETLKW waits for the child's end: R; flock after: R
a deadlock of two processes: R | the other process then took its lock: yes|no
OFD locks of one process: first R, second R, after the first closes R
a record lock after another descriptor of the file closed: released|kept
a counter of 8 processes under flock: %s        (the file's text with its newline)
a directory of 20000 names: %d listed, seekdir back to the middle: same name|other
unlink while listing: %d listed, %d removed; rmdir R
futimens: atime %lld.%09ld mtime %lld.%09ld | UTIME_OMIT keeps atime: yes|no; UTIME_NOW moves mtime: yes|no
statx: type and mode yes|no, size yes|no, birth time given|not given | umask 027 on 0777: %o
inotify:[ <kind>[:<name>]]...; the move's two events share a cookie: yes|no
io_setup: R  -or-  Linux AIO: submitted %ld, written %ld, the eventfd counted %llu, read back S
pipe: size %d, set 1 MiB %d, filled %ld then R | 8 writers of 4096-byte messages to one pipe: %d messages, %d torn
a packet pipe keeps the first message alone: R bytes | FIFO: a writer with no reader, O_NONBLOCK: R
FIFO: the reader got %s, then POLLHUP yes|no | eventfd semaphore of 3: %d reads
timerfd of 10 ms after 55 ms: at least 4 expirations yes|no | /dev/full: R

```

An inotify `kind` is the first of `create`, `modify`, `close_write`, `attrib`, `moved_from`, `moved_to`, `delete`, `delete_self`,
`ignored`, `other` that the event's mask holds.

**The order of the lock block** decides its last line. A child takes `flock(LOCK_EX)` on a descriptor of its own and a record lock
on bytes 100 to 199, tells the parent, sleeps 1 s and ends. The parent's `F_SETLKW` on bytes 150 to 159 returns at the child's end.
The parent then **waits for the child** (`waitpid`) and only then tries `flock(LOCK_EX | LOCK_NB)` for the `flock after` field.
The child's end releases its record lock when it closes the file and its `flock` at the file's last release, a moment later. A
probe that tries the `flock` before the wait finds it held in some native runs, and its line is then not steady.

## mem-probe

```
reserve 1 GiB: RP | mprotect 64 MiB of it: R | mappings over the reservation: %d
munmap 1 MiB in the middle: R, mappings %d | the pages before the hole kept their data: yes|no | mprotect over the hole: R
after a child's writes: shared %d, private %d, the child saw its own yes|no
MADV_DONTFORK, then a child touches it: SIGSEGV|no fault | MADV_WIPEONFORK: the child reads %d, the parent %d
MADV_DONTNEED: R, then reads %d | MADV_FREE: R; MADV_WILLNEED: R; MADV_HUGEPAGE: R; MADV_COLD: R; MADV_PAGEOUT: R
madvise of an unknown advice: R | mremap to 16 MiB: RP, data kept yes|no | mremap to a fixed place: RP, data %d
MREMAP_DONTUNMAP: RP, the old range reads zero|kept data|-
mremap across two mappings side by side: RP
mremap of a mapping that a protection change split and made whole: RP, data kept yes|no
the lines of maps for a mapping of three parts: %d, and made whole again: %d
mremap of three mappings to a fixed place with a new length: RP
mremap of three mappings and a gap to a fixed place: RP[, data kept yes|no, the part to read is there|is gone, the place under the gap as it was|changed, the old range unmapped|still mapped]
mremap to a fixed place of a range that a gap starts: RP
MAP_FIXED_NOREPLACE over a mapping: RP | MAP_POPULATE: RP
a fixed mapping below mmap_min_addr: RP | a hint inside the user range: RP, honored yes|no
a length of 0: RP; an unaligned munmap: R | memfd: the link reads %s | memfd: a mapping reads %.11s
F_SEAL_WRITE while a shared mapping may write: R | F_ADD_SEALS write, shrink, grow: R; F_GET_SEALS %d
then a write: R; ftruncate: R; a writable shared mapping: RP; F_SEAL_SEAL then a new seal: R
a memfd without MFD_ALLOW_SEALING: F_ADD_SEALS R | shm_open between processes: %d; O_EXCL again R
System V shm: the child's write %d, size %zu, attaches %lu | shmat after IPC_RMID: RP
System V semaphore as a lock of 4 processes: %d of 8000; value %d | semop that would wait, IPC_NOWAIT: R
SEM_UNDO at a child's end gives the value back: %d
System V messages by type: %s, then %s; an empty queue IPC_NOWAIT: R
POSIX mq by priority: %s %u, then %s %u; empty: R
W^X: mprotect to read and execute R, the code returns %d, maps shows %s | rewritten code returns %d
a mapping written and executed at once: RP[, returns %d] | two views of one memfd, one writable, one executable: returns %d
sbrk 64 MiB: ok|R[, back to the start R] | a 6 MiB stack frame under an 8 MiB limit: ran|faulted
mlock 32 KiB under 64 KiB: R; mlock 1 MiB: R; munlock: R; mlockall: R
process_vm_readv of a child: R, %s | process_vm_writev to a child: R | process_vm_readv of an ended child: R
smaps_rollup has Rss yes|no and Pss yes|no; statm %d fields, resident under size yes|no

```

**The six lines after `MREMAP_DONTUNMAP`** hold a range that the application made of parts against the mapping that the kernel
holds. Every mapping below is private, anonymous, readable and writable unless the row says otherwise; `p` is one page. The answers
are the guest kernel's, from recorded native runs, except the last row.

| Line | Setup and call | Answer of the guest kernel |
|---|---|---|
| `mremap across two mappings side by side` | Map 4 p at a place the kernel chooses. Map 2 p with `MAP_FIXED` over its upper half. `mremap(start, 4 p, 8 p, MREMAP_MAYMOVE)`; write at offsets 0 and 7 p of the result | `ok`: the kernel holds the two as one mapping |
| `mremap of a mapping that a protection change split and made whole` | Map 4 p. `mprotect` page 1 to read only, then back to read and write. Write 7 at offset 0 and 8 at offset 3 p. `mremap(start, 4 p, 8 p, MREMAP_MAYMOVE)`. `data kept yes` when both bytes read back from the result | `ok, data kept yes` |
| `the lines of maps for a mapping of three parts` | Map 4 p. `mprotect` page 1 to read only and count the lines of `/proc/self/maps` that overlap the range. `mprotect` it back and count again | `3, and made whole again: 1`: `maps` shows the mapping that the kernel holds |
| `mremap of three mappings to a fixed place with a new length` | The fixed-place setup below, then `mremap(source, 4 p, 5 p, MREMAP_MAYMOVE \| MREMAP_FIXED, destination)` | `EFAULT`: a move that changes the length takes one mapping alone |
| `mremap of three mappings and a gap to a fixed place` | The same setup, then `mremap(source, 4 p, 4 p, MREMAP_MAYMOVE \| MREMAP_FIXED, destination)`. When the result is the destination, four more fields: the bytes 11, 12 and 13 read back at offsets 0, p and 3 p; `mprotect(result + p, p, PROT_READ)` succeeds and `maps` has exactly one line over that page; the byte at offset 2 p is still 14; `msync(source, p, MS_ASYNC)` fails with `ENOMEM` | `ok, data kept yes, the part to read is there, the place under the gap as it was, the old range unmapped`: a move of the same length takes every mapping of its range, each with its protection, and keeps the gaps between them |
| `mremap to a fixed place of a range that a gap starts` | Map 4 p twice. `munmap` the first page of the first. `mremap(first, 4 p, 4 p, MREMAP_MAYMOVE \| MREMAP_FIXED, second)` | recorded: no gap may start the range |

**The fixed-place setup.** Reserve 12 p with `PROT_NONE`. Map the source, 4 p, with `MAP_FIXED` at 1 p into the reservation, and the
destination, 4 p, with `MAP_FIXED` at 6 p into it. Write 11, 12 and 13 at the source's offsets 0, p and 3 p, and 14 at the
destination's offset 2 p. `mprotect` the source's page 1 to read only and `munmap` its page 2. The source is then three mappings
and a gap. **Both ranges lie at fixed places of one reservation, apart.** Two mappings that the kernel places itself can lie side by
side: the move with a new length then overlaps its own source, and the kernel answers `EINVAL` for the overlap, not `EFAULT` for
its rule of one mapping. A probe that lets the kernel place the two ranges prints a line that changes from boot to boot.

## net-probe

A Python program, then shell tools. `B` is a boolean, `n` a number. Sections and their lines, in order:

- `== TCP`: `8 MiB both ways at once: B`; `half-close: the peer reads EOF B and can still send e bytes`; `a close with SO_LINGER 0: the peer reads e`; `a connect to a closed port: e`; `a non-blocking connect: e then SO_ERROR n`; `accept4 SOCK_NONBLOCK|SOCK_CLOEXEC: O_NONBLOCK|blocking close-on-exec|inheritable`; `MSG_PEEK then read: bytes bytes`; `MSG_DONTWAIT on an empty socket: e`;
`MSG_WAITALL across two sends: bytes`; `MSG_WAITALL, then a reset: bytes then e then e SO_ERROR n`; `MSG_WAITALL, then the peer's end: bytes then e then e SO_ERROR n`; `urgent data: bytes e`; `options: TCP_NODELAY B SO_KEEPALIVE n TCP_KEEPIDLE n SO_RCVBUF doubled B SO_TYPE B SO_ACCEPTCONN n`; `TCP_INFO state established: B`; `names agree: B`; `sendfile to a socket: B`; `rebind with SO_REUSEADDR right after a close: e`; `a second bind of one port: e`; `bind below 1024 as a user: e`; `SO_REUSEPORT, 4 processes: 400 connections answered n counted by the listeners n`.

- `== UDP`: `a datagram of 65507 bytes arrives whole: B`; `65508 bytes: e`; `MSG_TRUNC gives the whole length: n`; `a short buffer sets MSG_TRUNC: B bytes`; `IP_PKTINFO: a message B`; `SO_TIMESTAMP: a message B`; `a connected UDP socket to a closed port: e`; `beside an unread error: the error e, then the timeout e after its time B asleep B`; `beside it a datagram ends the wait: bytes`; `the error is still the program's to read: bytes`; `a broadcast without SO_BROADCAST: e`; `with it: e`; `100 datagrams in a row: received n in order B`.

- `== IPv6 and the dual stack`: `::1: bytes peer addr`; `dual stack: an IPv4 peer reads as addr`; `IPV6_V6ONLY: an IPv4 connect e`;
`UDP over ::1: bytes`; `getaddrinfo localhost: [names]`.

- `== Unix sockets`: `a path socket's mode is a socket: 0o..`; `a second bind of the path: e`; `SO_PEERCRED: own pid B own uid B`;
`1 MiB over a stream: B`; `a connect to a socket of mode 0: e`; `a connect to no socket: e`; `a path of 107 bytes: e`; `an abstract name: bytes`; `autobind: an abstract name of n bytes`; `SOCK_SEQPACKET keeps records: bytes bytes`; `then EOF: bytes`; `a datagram pair keeps messages: B bytes`; `SCM_RIGHTS to a child: [bytes,..] bytes`; `SCM_CREDENTIALS: own pid B own uid B`; `SCM_CREDENTIALS naming another process as a user: e`.

- `== epoll`: `edge trigger: an event per arrival n n none while unread n`; `one-shot: first n disarmed n rearmed n`; `a peer's half-close: EPOLLRDHUP B`; `its close: EPOLLHUP B`; `poll of a pipe without a writer: POLLHUP B`.

- `== content`: `3 MiB in 300 uneven pieces over TCP: sendmsg and recvmsg_into B, writev and readv B` and the same `over a Unix stream`; `a record sent in 3 pieces arrives whole: B`; `300 UDP datagrams of random sizes, each sent in 3 pieces: wrong n`; `16 MiB from a non-blocking socket to a slow reader over TCP: B` and `over a Unix stream`; `8 threads, each 4 MiB both ways over its own connection: n right`; `splice from a socket through a pipe into a file: B`; `sendfile of 4 MiB from a file to a socket: B`;
`sendfile with no offset into a non-blocking socket keeps the input after what it sent: B B`.

- `== 1000 connections at once`: `echo of 4 KiB over 1000 connections: n right`; `64 connections, 300 requests each, 10 ahead of their answers: n of 19200 right`.

- `== TLS`: `TLS: 3 connections of 1 MiB n right, [versions]`. `== HTTP`: `HTTP: 200 requests from 16 threads: n right`.

- `== the tools`: `ss -tln: ok` (its standard error, `Cannot open netlink socket: Protocol not supported` in the sentry, is a known
difference); `<interface> <family> <address>` for each address of `lo`; up to two sorted addresses of `getent hosts localhost`.

**The `sendfile` with no offset** sends the 4 MiB file of the line before it into a non-blocking socket of a connected TCP pair,
while a thread reads the other end. The call passes a null offset, so the kernel moves the file's own position. After each call
that sent `n` bytes the probe adds `n` to its count and compares `lseek(fd, 0, SEEK_CUR)` with the count; a call that would block
waits for the socket with `select`. The first boolean is `True` when every comparison held: the input's position moves by what the
socket took, so a short send leaves the rest for the next call. The second is `True` when the reader got the file's bytes.

## sysinfo-probe

`show F` prints `F: <the file's first line>`, or `F: <cat's error without its "cat: F: " prefix>`. Sections, in order:

- `== CPUs`: `nproc N, nproc --all N, taskset <mask>`; `getconf onln N conf N`; a show of `cpu/online`, `possible` and `present`;
`cpu directories in sysfs: N`; `processors in cpuinfo: N, cpu lines in stat: N`; `cpuinfo flags md5: <8 hex>, fields: a,b,...,`;
the filtered `lscpu` lines with spaces squeezed.

- `== memory`: four `meminfo` lines; `meminfo fields: ...`; `free total: N`; `getconf pages N, size N`.

- `== limits and sysconf`: `ulimit -a` squeezed; `getconf V value` for 8 names; `getconf PATH_MAX / N, NAME_MAX / N, NAME_MAX /tmp N, PIPE_BUF / N`.

- `== /proc/sys`: a show of 40 files, whitespace squeezed; `boot_id a UUID: yes|no, uuid new at each read: yes|no`.

- `== cgroups and huge pages`: a show of `/proc/self/cgroup` and of 8 sysfs files.

- `== /proc/self`: `/proc/self/<f>: absent` for each of 47 names that is missing; `stat fields N, statm fields N`; `status field <K>: absent` for each missing key; five lines (voluntary switches through `status`, `RUSAGE_THREAD` and `RUSAGE_SELF`; a child's through
`wait4` and `RUSAGE_CHILDREN`; `Cpus_allowed_list` against the affinity; pinned to its last CPU; `VmExe` and `VmLib`); `limits rows: ...,` and `io fields: ...`; a show of 6 files; `mountinfo fields of /: N`, `auxv a multiple of 16: 1|0`, `uptime fields N, loadavg fields N, stat has btime N`.

- `== names and users`: `uname <-srmo>, node n, hostname h`; `id: ..., whoami w, home h, groups g`; `passwd of 1000: name:home:shell, group 5: name`; `os-release: ID VER`; `time zone: Z, Shanghai at 0: HH`.

- `== Python`: `cpu_count N affinity N process_cpu_count N|n/a`; `phys pages N onln N page N`; `machine M libc (..) node h`; `rlimits [..]`; `statvfs / bsize N frsize N blocks N namemax N`; `disk_usage total N`; `<CLOCK> resolution f` or `<CLOCK> <Exception>` for 7
clocks; `<COARSE> resolution under 10 ms: B`; `monotonic i time i`; `getrandom 16 loadavg 3`.

- `== Node.js`: 7 lines, among them `platform linux x64 <release> LE host h`. `== Go`: `NumCPU N GOMAXPROCS N host h page N`.

- `== the JVM`: `<flag> <value>` for 12 flags, then the squeezed "Operating System Metrics" block.

No `status field <K>: absent` line of the memory keys remains a known difference: the sentry's `status` holds `RssAnon`, `RssFile`,
`RssShmem` and `VmPTE`, from the switcher's count of each address space by kind.

## exec-probe

`exec-probe` runs as root and has free lines. Two sections hold when the image that an exec leaves ends. Both must print as natively.

| Section header | Command | Lines |
|---|---|---|
| `== what an exec leaves` (after `== what an exec keeps`) | The probe's helper, mode `left` | `the lock that the old image's mapping held, while the new program sleeps: T`, then `... while the new program works: T` |
| `== what an exec leaves after a change of a nice value` (the last section) | `nice -n 3` of the same helper | The same two lines |

`T` is `not taken`, `free` or `held`. The guest kernel answers `free` four times. For each of the two lines the helper does this:

1. It makes `lockfile` of 4,096 bytes and forks.

2. The child opens the file with `O_CLOEXEC`, takes `flock(LOCK_EX | LOCK_NB)`, maps the file shared and writable, writes one byte
through the mapping, tells the parent through a pipe, and execs a second helper. For the first line the second helper sleeps 2 s
in one sleep; for the second line it works for 2 s and never waits.

3. The exec closes the descriptor, so the mapping of the image that the exec leaves is the lock's last holder. The lock is free
once that image ends: in the kernel, at the exec.

4. The parent opens the file and tries `flock(LOCK_EX | LOCK_NB)` every 10 ms, at most 60 times. It prints `free` at the first
success, `held` after 0.6 s without one, and `not taken` when the child never took the lock. It then kills and reaps the child.

A sentry that keeps the old address space while the new program runs prints `held`. A sentry that frees it only when the exec's
thread next waits prints `held` for the program that works, which is why the second line exists. The
last section runs the same after a change of a nice value, **last in the probe**, because the change stays with the sandbox: a
thread that takes another nice value keeps it, and the sentry then runs each later thread of the sandbox on a sentry thread of its
own. An exec on such a thread must let its old image go as any other does.

## limits-probe

`limits-probe` has free lines. Its section `== ulimit -d 65536`, between `== ulimit -v 262144` and `== ulimit -s 1024`, holds the
limit of data. A subshell sets a soft and hard limit of 64 MiB of data and runs the helper; the section ends with `status N`.
The guest kernel holds each **private mapping that may be written** to the limit: at its `mmap`, at a change that makes it
writable, and at its growth. A mapping to read and a shared mapping are no data.

| Line | Call | Answer of the guest kernel |
|---|---|---|
| `mmap of 128 MiB to write under 64 MiB of data` | `mmap` of 128 MiB, read and write, private, anonymous | `ENOMEM` |
| `the same with no reserve` | The same with `MAP_NORESERVE` | `ENOMEM` |
| `mmap of 128 MiB to read` | `mmap` of 128 MiB, read only, private, anonymous | `mapped` |
| `mprotect of it to write` | `mprotect` of the whole of it to read and write | `ENOMEM` |
| `mprotect of its first 16 MiB to write` | `mprotect` of its first 16 MiB to read and write | `ok` |
| `a shared mapping of 128 MiB to write` | `mmap` of 128 MiB, read and write, shared, anonymous | `mapped` |
| `mremap of 16 MiB to 128 MiB` | A new private writable mapping of 16 MiB, then `mremap` to 128 MiB with `MREMAP_MAYMOVE` | `ENOMEM` (a success prints `grown`) |
| `malloc of 128 MiB` | `malloc` | `NULL` (a success prints `given`) |
| `a limit of 0 below a hard limit of 64 MiB` | `setrlimit(RLIMIT_DATA)` with a soft limit of 0 and a hard limit of 64 MiB | `set` |
| `mmap of 4 MiB to write under it` | `mmap` of 4 MiB, read and write, private, anonymous | `mapped`: under a soft limit of 0 the kernel lets a mapping in up to the hard limit |
| `mmap of 128 MiB to write under it` | The same of 128 MiB | `ENOMEM` |

The helper is built without optimization, so the compiler removes no call whose result the program does not use.

## pidns-probe

`pidns-probe` has free lines. Its listing of a PID namespace's processes must come **from one child that the shell waits for**: the
shell runs `ls /proc` once and prints each name that holds only digits, in the order `ls` gives, with a space after each. A listing through a pipeline
(`ls | grep | sort | tr`) sees as many of the pipeline's own processes as the shell has forked by then, natively too, and its line
is not steady.

## python and git-https

Both reach the network through a proxy that fails now and then, natively too, and both compare their status alone.

| Workload | Rule |
|---|---|
| `python` | After the local script and `pip install requests` in a new venv, a fetch of `https://example.com` with a timeout of 20 s has **three tries**, 5 s apart. A try ends the loop when its status is below 500. A proxy error or a connection error starts the next try. The third try decides: its status prints, or its error fails the workload |
| `git-https` | The shallow clone (`--depth 20`) has **three tries**, 5 s apart, with `GIT_TERMINAL_PROMPT=0`, so an answer that asks for a user fails the try at once and waits for no input. The third failure ends the workload with status 1 |
