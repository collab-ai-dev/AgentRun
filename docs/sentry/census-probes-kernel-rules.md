# Census probes: kernel rules

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The six census workloads `kernel-rules-probe`, `kernel-rules2-probe`, `cred-probe`, `race-probe`, `ptrace-fault-probe` and `cputime-probe`: each check, its call and the guest kernel's answer, for rules of Linux that a user-space kernel must keep in its own code |
| Owner area | sentry |
| Depends on | [sentry/census-probes.md](census-probes.md), [sentry/gates.md](gates.md#the-census), [census/workloads.tsv](census/workloads.tsv), [census/known-differences.tsv](census/known-differences.tsv) |

The sentry answers most calls of a tenant process itself. Where it does, the guest kernel checks nothing, and the sentry
must keep each rule of Linux in its own code. The six workloads of this page pin rules that a C library and a test suite
written for another kernel never ask: a path that reaches a read-only or a masked place through a relative link, a
terminal's end of file, the capability fix-ups of a change of user, the status of a process whose threads end at the
same moment, the signals of process 1 of a PID namespace, the two kinds of futex calls on one word, and the CPU time of
a process while its threads end.

Each probe prints one line for each check. A line holds an answer: an errno's name, a verdict, or a count that the rule
fixes. No line holds a time, an address or a process ID. The census compares the sentry's lines with the native lines of
the same guest ([gates.md](gates.md#the-census)). [census/known-differences.tsv](census/known-differences.tsv) has no
entry for these six workloads: every line must be equal in both runs.

`kernel-rules-probe`, `kernel-rules2-probe`, `cred-probe` and `race-probe` run as root. The census of a tenant with no
root runs no workload of root, so of this page it runs `ptrace-fault-probe` and `cputime-probe` alone. No probe of this
page takes another path for another user.

## Notation

| Sign | Meaning |
|---|---|
| **RP** | `ok` for a result of 0 or more, else the errno's name as glibc's `strerrorname_np` gives it (`EROFS`) |
| **K** | What an open gave: the errno's name, or by `fstat` of the new descriptor `a directory`, `a link` or `a file`; `?` where `fstat` fails |
| **Y** | `yes` or `no` |
| **N** | A decimal number |
| `<x>` | A variable part that the row explains |
| `\|` | In a table cell, the character `\|` of an output line |
| `<tmp>` | The directory that the script makes with `mktemp -d /tmp/<workload>.XXXXXX` |

The column "Answer" holds what the guest kernel (Linux 6.18, x86-64) prints in the variable part of the line. The
sentry must print the same. `recorded` means that no fixed value exists: the native run of the same guest gives the
expected value.

A call that a row names "raw" goes through the C library's `syscall` function, so no wrapper checks or changes an
argument.

## Common form of the C probes

Five of the six workloads are a shell script around a C program. Each script does the following.

1. It makes `<tmp>` and removes it when the script ends.

2. It writes the C source into `<tmp>` and builds it with the image's `gcc -O1`, with `-pthread` where the program
starts threads.

3. Where the build fails, it prints `gcc: <the first 300 bytes of the compiler's messages>` and ends with status 1.
`kernel-rules2-probe` prints the first 400 bytes.

4. It runs the program. The program's exit status is the script's.

A program that forks sets its standard output to line buffering and flushes it before each `fork`. A child's lines then
follow its parent's lines in the order of the checks, and no line prints twice.

## kernel-rules-probe

| Property | Value |
|---|---|
| Runs as | root |
| Modes | native, sentry |
| Compared by | output |
| Needs | `gcc` with glibc 2.32 or later; a `/tmp` that takes a bind mount and a tmpfs; `/etc/passwd`; an `/etc/shadow` that uid 1000 cannot read; `/dev/ptmx` and a mounted `devpts` |
| Written as | A C program with three modes, `tenant <dir>`, `tree <dir>` and `oci <dir>`. The workload runs `tenant` on the new, empty directory `<tmp>/t`. An equivalent in any language is free as long as the lines are the same |

The probe holds nine groups of rules. The tenant makes a read-only bind and a mask itself, with `mount`, and reaches
them through relative symbolic links. A view mount of the sentry is one mount of the guest kernel for each mount that
the tenant sees, so the guest kernel's own check answers each call. A sentry that keeps the tenant's mounts as records
over one mount of the guest kernel, and lets the guest kernel follow a link, changes the files of the read-only place
and shows the masked file. The other groups pin a `..` after a name, the terminal, the set-ID fix-ups, the exits of
threads, and the clocks of `clock_nanosleep`.

The program prints 70 lines in the `tenant` mode, in the order of the tables below, and returns 0.

### The tree and the mounts

`<dir>` is `<tmp>/t`. The program makes this tree first. Each file is made with `open` (`O_CREAT`, `O_WRONLY`,
`O_TRUNC`, mode 0644) and holds the 5 bytes `data` and a newline.

| Name in `<dir>` | Kind |
|---|---|
| `ro` | Directory, mode 0755, with the files `f` and `g` and the directory `d` (0755) |
| `m` | Directory, mode 0755, with the file `secret` |
| `data` | File |
| `l` | Symbolic link with the target `ro` |
| `lm` | Symbolic link with the target `m` |

| Line | Call and arguments | Answer |
|---|---|---|
| `bind ro: RP` | `mount("<dir>/ro", "<dir>/ro", NULL, MS_BIND, NULL)` | `ok` |
| `remount ro read-only: RP` | `mount(NULL, "<dir>/ro", NULL, flags, NULL)` with the flags `MS_BIND`, `MS_REMOUNT`, `MS_RDONLY` | `ok` |
| `mask m: RP` | `mount("none", "<dir>/m", "tmpfs", MS_RDONLY, "mode=0555")` | `ok` |

### Calls through the links

`l/` is the path `<dir>/l/`, which the link leads into the read-only bind. `lm/` is `<dir>/lm/`, which leads into the
mask. The first two rows name the read-only bind with no link.

| Line | Call and arguments | Answer |
|---|---|---|
| `chmod in ro, direct: RP` | `chmod("<dir>/ro/f", 0600)` | `EROFS` |
| `mkdir in ro, direct: RP` | `mkdir("<dir>/ro/x", 0755)` | `EROFS` |
| `open for writing through the link: RP` | `open("l/g", O_WRONLY)` | `EROFS` |
| `chmod through the link: RP` | `chmod("l/f", 0600)` | `EROFS` |
| `chown through the link: RP` | `chown("l/f", 1, 1)` | `EROFS` |
| `utimensat through the link: RP` | `utimensat(AT_FDCWD, "l/f", NULL, 0)` | `EROFS` |
| `truncate through the link: RP` | `truncate("l/g", 0)` | `EROFS` |
| `mkdir through the link: RP` | `mkdir("l/new", 0755)` | `EROFS` |
| `mknod of a fifo through the link: RP` | `mknod("l/fifo", S_IFIFO` with mode 0644`, 0)` | `EROFS` |
| `symlink through the link: RP` | `symlink("x", "l/s")` | `EROFS` |
| `link through the link: RP` | `link("l/f", "l/h")` | `EROFS` |
| `rename through the link: RP` | `rename("l/g", "l/g2")` | `EROFS` |
| `rmdir through the link: RP` | `rmdir("l/d")` | `EROFS` |
| `unlink through the link: RP` | `unlink("l/f")` | `EROFS` |
| `stat of the masked file, direct: RP` | `stat("<dir>/m/secret")` | `ENOENT` |
| `stat of the masked file through a link: RP` | `stat("lm/secret")` | `ENOENT` |
| `open of the masked file through a link: RP` | `open("lm/secret", O_RDONLY)` | `ENOENT` |
| `access of the masked file through a link: RP` | `access("lm/secret", F_OK)` | `ENOENT` |
| `chmod of the masked file through a link: RP` | `chmod("lm/secret", 0600)` | `ENOENT` |
| `unlink of the masked file through a link: RP` | `unlink("lm/secret")` | `EROFS` |

The last row answers `EROFS`, not `ENOENT`: the kernel checks that the mount takes a write before it looks the last
name up.

Four lines then list what the directories hold. A list is the line's label, a colon, and for each name of the
directory in byte order, without `.` and `..`, a space and `<name>(<mode>,<uid>)`. The mode is the low 12 bits of
`st_mode` in octal with no leading zero, and the uid is decimal, both from `lstat`. A name whose `lstat` fails prints
with no parentheses. A directory that `scandir` cannot read prints a space and the errno's name.

| Line | Directory | Answer |
|---|---|---|
| `ro holds:<list>` | `<dir>/ro` | ` d(755,0) f(644,0) g(644,0)` |
| `ro through the link holds:<list>` | `<dir>/l` | ` d(755,0) f(644,0) g(644,0)` |
| `m holds:<list>` | `<dir>/m` | Nothing after the colon: the mask is empty |
| `m through the link holds:<list>` | `<dir>/lm` | Nothing after the colon |

A sentry that lets a call pass the link changes the tree: the first list then holds `fifo`, `g2`, `h`, `new` and `s`.

### A rename between two mounts and a socket's bind

The program makes the directory `<dir>/nx` (0755) with the file `prog`, and the file `<dir>/here`.

| Line | Call and arguments | Answer |
|---|---|---|
| `bind nx: RP` | `mount("<dir>/nx", "<dir>/nx", NULL, MS_BIND, NULL)` | `ok` |
| `remount nx noexec, nosuid: RP` | `mount(NULL, "<dir>/nx", NULL, flags, NULL)` with the flags `MS_BIND`, `MS_REMOUNT`, `MS_NOEXEC`, `MS_NOSUID` | `ok` |
| `rename out of the nx bind: RP` | `rename("<dir>/nx/prog", "<dir>/prog")` | `EXDEV` |
| `rename into the nx bind: RP` | `rename("<dir>/here", "<dir>/nx/here")` | `EXDEV` |
| `rename within the nx bind: RP` | `rename("<dir>/nx/prog", "<dir>/nx/prog2")` | `ok` |
| `bind of a socket in ro: RP` | `bind` of a new `AF_UNIX` `SOCK_STREAM` socket to the path `<dir>/ro/sock`, with the whole `struct sockaddr_un` as the address length. The program keeps at most the first 90 bytes of `<dir>/ro` | `EROFS` |

The program then detaches the three mounts with `umount2(<path>, MNT_DETACH)`, in the order `ro`, `m`, `nx`, and lists
the three directories again. The lists show the files below the mounts: no call changed them.

| Line | Directory | Answer |
|---|---|---|
| `after the unmounts, ro holds:<list>` | `<dir>/ro` | ` d(755,0) f(644,0) g(644,0)` |
| `after the unmounts, m holds:<list>` | `<dir>/m` | ` secret(644,0)` |
| `after the unmounts, nx holds:<list>` | `<dir>/nx` | ` prog2(644,0)` |

The kernel refuses a rename between two mounts before it looks the old name up, also where both mounts show one file
system. A sentry that hands such a rename to a guest kernel that sees one mount lets a file leave a `noexec` or a
read-only mount.

### A `..` after a name

The kernel looks the name before a `..` up as a directory that the caller may search. The program makes the directory
`<dir>/locked` with mode 0700 and `<dir>/locked/in` with mode 0755, and sets the mode of `<dir>` to 0755. A child
then calls `setgid(1000)` and `setuid(1000)` and makes the last two checks. The child ends with status 1 and no line
where a change of ID fails.

| Line | Call and arguments | Answer |
|---|---|---|
| `stat of /etc/passwd/..: RP` | `stat("/etc/passwd/..")` | `ENOTDIR` |
| `stat of /nonexistent/..: RP` | `stat("/nonexistent-dir/..")`: the call names a longer path than the line | `ENOENT` |
| `stat of locked/.. as uid 1000: RP` | `stat("<dir>/locked/..")` as uid 1000 | `EACCES` |
| `stat of locked/in/.. as uid 1000: RP` | `stat("<dir>/locked/in/..")` as uid 1000 | `EACCES` |

`<tmp>` keeps the mode 0700 of root that `mktemp -d` gives it. Uid 1000 therefore cannot search `<tmp>` either, which
is on the path of the last two rows.

### The terminal

The program opens a pseudo-terminal: `posix_openpt` (`O_RDWR`, `O_NOCTTY`), `grantpt`, `unlockpt`, then an open of the
slave's name with the same flags. It clears `ECHO` on the slave. Where a step fails, the group prints the one line
`terminal: <errno's name>`.

After the first row the program installs a handler of `SIGALRM` that does nothing, with no `SA_RESTART`: an alarm ends
a blocked read with `EINTR`. A time is the difference of two reads of `CLOCK_MONOTONIC` in whole milliseconds.

| Line | Scenario | Answer |
|---|---|---|
| `a line with a byte 0xff: N bytes, 0xff kept: Y` | The master writes the 4 bytes `a`, 0xff, `b`, newline. The slave reads into 64 bytes. **Y** is `yes` where the read gives 4 bytes and the second is 0xff | `4`, `yes` |
| `a read of 3 before an end of file: N` | The master writes `abc` and the byte 0x04, the end-of-file character. The slave reads 3 bytes | `3` |
| `the next read: <x>` | `alarm(1)`, a read of 3 bytes, `alarm(0)`. `<x>` is the errno's name, `end of file` for 0, or `bytes` | `EINTR` |
| `a read of 2 before an end of file: N` | The master writes `abc` and 0x04 again. The slave reads 2 bytes | `2` |
| `the next read: N` | A read of 2 bytes; the result prints as a decimal | `1` |
| `VMIN 0, VTIME 0, nothing there: N, <x>` | The slave leaves canonical mode (`ICANON` cleared) with `VMIN` 0 and `VTIME` 0. `alarm(3)`, a read into 64 bytes, `alarm(0)`. `<x>` is `at once` under 100 ms, else `after a wait` | `0`, `at once` |
| `VMIN 0, VTIME 3, nothing there: N, <x>` | `VTIME` 3. The same read under `alarm(3)`. `<x>` is `only at the alarm` from 2,500 ms, `after VTIME` from 200 ms, else `at once` | `0`, `after VTIME` |
| `VMIN 2 with one byte there: N, <x>` | `VMIN` 2 and `VTIME` 0. The master writes the one byte `x`. `alarm(1)`, a read into 64 bytes, `alarm(0)`. `<x>` is `at the alarm` from 500 ms, else `at once` | `1`, `at the alarm` |

The rules behind the rows: a typed byte 0xff is a byte of its line. An end of file is a mark beside the input, never
a byte of it. A read whose room the line fills right before the mark takes the mark too, so the next read waits for a
new line. A read that stops short leaves the mark, and the next read ends there. A read that waits for `VMIN` bytes and
holds a first byte ends at a signal with the bytes that it holds.

### The set-ID fix-ups under `SECBIT_NOROOT`

A child runs the group with no securebit, then a second child runs it with `SECBIT_NOROOT`. `<tag>` is `no securebits`
in the first child and `SECBIT_NOROOT` in the second. The first row prints in the second child alone, so the group
prints 9 lines.

A line of the sets comes from a raw `capget` of version 3 for the caller: `some` where any bit of the set is on, else
`none`. Where `capget` fails the line is `<label>: capget <errno's name>`.

| Line | Call and arguments | Answer |
|---|---|---|
| `SECBIT_NOROOT: set RP` | `prctl(PR_SET_SECUREBITS, SECBIT_NOROOT, 0, 0, 0)` | `ok` |
| `<tag>, before setuid(1000): permitted <x>, effective <x>` | The sets before the change | `some`, `some` |
| `<tag>: setuid(1000) RP` | `setuid(1000)` | `ok` |
| `<tag>, after setuid(1000): permitted <x>, effective <x>` | The sets after the change | `none`, `none` |
| `<tag>: open /etc/shadow as uid 1000: RP` | `open("/etc/shadow", O_RDONLY)` | `EACCES` |

`SECBIT_NOROOT` stops root's capabilities at an `execve`. It does not stop the fix-up of a change of user: a process
that leaves uid 0 in all three IDs drops its permitted and effective sets with the bit as without it. A sentry that
finds no root under the bit lets the process keep its capabilities and read `/etc/shadow`.

### The status of a process whose threads all call `exit`

Each scenario runs in a child of two threads, the leader and one other. Each thread ends with the raw call `exit`,
which ends the calling thread alone. The parent prints the child's exit code, or 128 plus the signal's number.

| Line | Scenario | Answer |
|---|---|---|
| `leader exit(3), then the other thread exit(5): status N` | The leader calls `exit(3)` at once. The other thread sleeps 200 ms, then calls `exit(5)` | `5` |
| `the other thread exit(5), then the leader exit(3): status N` | The other thread calls `exit(5)` at once. The leader sleeps 200 ms, then calls `exit(3)` | `3` |
| `both at once, 100 rounds: <verdict>` | 100 children. In each, the other thread spins on an atomic flag. The leader sleeps 5 ms, sets the flag, and calls `exit(3)` at once; the other thread calls `exit(5)` when it reads the flag | `the code of one of them each time` |

The process takes the code of the last thread that begins its end, not the leader's. The verdict of the third row is
`the code of one of them each time` where each of the 100 statuses is 3 or 5. Else it is
`status 0 x<n0>, other x<n>`, with the count of rounds of status 0 and the count of rounds of any other status. Which
thread ends last is the scheduler's choice, so the line never says how many rounds gave 3. A sentry that marks an exit
and counts the other threads in two steps lets each thread see the other, and ends the process with status 0.

### The clocks of `clock_nanosleep`

Each row is one raw call `clock_nanosleep(clock, flags, &t, NULL)` under `alarm(3)`, with the handler that does
nothing. A relative sleep takes `t` = 200 ms and `flags` = 0. An absolute sleep reads the clock with `clock_gettime`,
adds 200 ms, and takes `flags` = `TIMER_ABSTIME`. Where that read fails, the line is
`absolute sleep on <name>: clock_gettime <errno's name>`.

The line is `<absolute|relative> sleep of 200 ms on <name>: <result>, <how>`. `<result>` is `ok` for 0, else the
errno's name. `<how>` is `ended only by a 3 s alarm` from 2,500 ms, `slept` from 150 ms, else `did not sleep`.

| Line | Clock and kind | Answer |
|---|---|---|
| `absolute sleep of 200 ms on CLOCK_REALTIME: <result>, <how>` | `CLOCK_REALTIME`, absolute | `ok`, `slept` |
| `absolute sleep of 200 ms on CLOCK_MONOTONIC: <result>, <how>` | `CLOCK_MONOTONIC`, absolute | `ok`, `slept` |
| `absolute sleep of 200 ms on CLOCK_BOOTTIME: <result>, <how>` | `CLOCK_BOOTTIME`, absolute | `ok`, `slept` |
| `absolute sleep of 200 ms on CLOCK_TAI: <result>, <how>` | `CLOCK_TAI`, absolute | `ok`, `slept` |
| `relative sleep of 200 ms on CLOCK_THREAD_CPUTIME_ID: <result>, <how>` | `CLOCK_THREAD_CPUTIME_ID`, relative | `EOPNOTSUPP`, `did not sleep` |
| `relative sleep of 200 ms on CLOCK_MONOTONIC_RAW: <result>, <how>` | `CLOCK_MONOTONIC_RAW`, relative | `EOPNOTSUPP`, `did not sleep` |
| `relative sleep of 200 ms on CLOCK_REALTIME_COARSE: <result>, <how>` | `CLOCK_REALTIME_COARSE`, relative | `EOPNOTSUPP`, `did not sleep` |
| `relative sleep of 200 ms on CLOCK_MONOTONIC_COARSE: <result>, <how>` | `CLOCK_MONOTONIC_COARSE`, relative | `EOPNOTSUPP`, `did not sleep` |
| `relative sleep of 200 ms on clock 99: <result>, <how>` | The clock number 99, relative | `EINVAL`, `did not sleep` |
| `relative sleep of 200 ms on the calling thread's CPU clock (-2): <result>, <how>` | The clock number -2, relative | `EINVAL`, `did not sleep` |

The kernel checks the clock before it reads the time. A clock that exists and has no sleep answers `EOPNOTSUPP`, a
clock that does not exist `EINVAL`, and the caller's own CPU clock, which does not move while the caller sleeps,
`EINVAL`. A sentry that takes every absolute end as a monotonic time never ends the sleep on `CLOCK_TAI`: the line
then reads `EINTR, ended only by a 3 s alarm`.

### The modes `tree` and `oci`

The workload runs neither mode. The probe of an OCI container's specification holds the same program and runs both:
`tree <dir>` makes the tree of the first table and prints nothing, and `oci <dir>` runs inside a container whose
specification makes `<dir>/ro` a read-only path and `<dir>/m` a masked path. The `oci` mode prints, in order:

| Line | Call and arguments |
|---|---|
| `fd <n>: access mode <m>` for `<n>` = 0, 1, 2 | `fcntl(<n>, F_GETFL)` masked with `O_ACCMODE`; `-1` where the call fails |
| `data` | The 5 bytes that `sendfile(1, <a read-only descriptor of <dir>/data>, &offset, 5)` writes, with the offset 0 |
| `sendfile to stdout: <ok or the errno's name>` | The result of that call |
| `pwritev2` | The 9 bytes that `pwritev2(1, <one buffer>, 1, -1, 0)` writes |
| `pwritev2 to stdout: <ok or the errno's name>` | The result of that call |
| The 24 lines of "Calls through the links" | The same calls with the same `<dir>` |

## kernel-rules2-probe

| Property | Value |
|---|---|
| Runs as | root |
| Modes | native, sentry |
| Compared by | output |
| Needs | `gcc` with glibc 2.32 or later and the kernel's headers of `openat2`; `/proc`, `/sys`, `/dev` and `/dev/pts` mounted; the right to make a PID namespace |
| Written as | A C program with two modes. `all <dir>` runs every group on the new, empty directory `<tmp>/t`. `show` prints the line `pdeathsig N dumpable Y` of its own process, and is the image that the group of `execve` starts |

The script sets the mode of `<tmp>` and of the program to 0755: one check starts the program again with the effective
uid 1000.

The program prints 90 lines and returns 0. The groups run in this order: `slash`, `signalfd`, `exec`, `futex` with
private words, `futex` with shared words, `proc`, `smaps`, `auxv`, `init`. The group `init` runs last, because its
`unshare(CLONE_NEWPID)` leaves the program with a PID namespace for its children that it is no part of.

### A trailing slash

A trailing slash follows a link at the last name, whatever the call says, and the name before the slash must be a
directory before an open changes anything. A sentry that takes "follow" from `O_NOFOLLOW` alone answers `ENOTDIR` for
`link/`, and one that checks the slash after the open truncates the file first.

Setup in `<dir>`: the directory `d` (0755); the file `f`, made with `O_CREAT`, `O_WRONLY`, mode 0644, with the 5 bytes
`data` and a newline; the symbolic link `link` with the target `d`; the symbolic link `flink` with the target `f`.
Each path below is in `<dir>`. A size is `st_size` of `stat("<dir>/f")`, or -1 where that fails.

| Line | Call and arguments | Answer |
|---|---|---|
| `slash: link, O_DIRECTORY\|O_NOFOLLOW: K` | `open("link", flags)` with `O_RDONLY`, `O_DIRECTORY`, `O_NOFOLLOW` | `ENOTDIR` |
| `slash: link, O_NOFOLLOW: K` | `open("link", flags)` with `O_RDONLY`, `O_NOFOLLOW` | `ELOOP` |
| `slash: link/, O_DIRECTORY\|O_NOFOLLOW: K` | `open("link/", flags)` with `O_RDONLY`, `O_DIRECTORY`, `O_NOFOLLOW` | `a directory` |
| `slash: link/, O_NOFOLLOW: K` | `open("link/", flags)` with `O_RDONLY`, `O_NOFOLLOW` | `a directory` |
| `slash: link/, O_PATH\|O_NOFOLLOW: K` | `open("link/", flags)` with `O_PATH`, `O_NOFOLLOW` | `a directory` |
| `slash: link/, O_DIRECTORY: K` | `open("link/", flags)` with `O_RDONLY`, `O_DIRECTORY` | `a directory` |
| `slash: f/, O_WRONLY\|O_TRUNC: K, size N` | `open("f/", flags)` with `O_WRONLY`, `O_TRUNC`; then the size of `f` | `ENOTDIR`, `5` |
| `slash: f/, O_RDONLY: K` | `open("f/", O_RDONLY)` | `ENOTDIR` |
| `slash: flink/, O_WRONLY\|O_TRUNC: K, size N` | `open("flink/", flags)` with `O_WRONLY`, `O_TRUNC`; then the size of `f` | `ENOTDIR`, `5` |
| `slash: f/, O_CREAT: K` | `open("f/", flags, 0644)` with `O_CREAT`, `O_WRONLY` | `EISDIR` |
| `slash: f/, openat2 O_TRUNC under a scope: K, size N` | Raw `openat2(AT_FDCWD, "f/", &how, sizeof how)` with `how.flags` = `O_WRONLY`, `O_TRUNC` and `how.resolve` = `RESOLVE_NO_MAGICLINKS`; then the size of `f` | `ENOTDIR`, `5` |
| `slash: lchown link/: RP` | `lchown("link/", 1234, 1234)` | `ok` |
| `slash: the directory's owner N, the link's N` | `st_uid` of `stat("d")`, then `st_uid` of `lstat("link")` | `1234`, `0` |
| `slash: utimensat link/ with no follow: RP` | `utimensat(AT_FDCWD, "link/", times, AT_SYMLINK_NOFOLLOW)` with the access time 1,000 s and the modification time 2,000 s | `ok` |
| `slash: the directory's mtime N, the link's changed Y` | `st_mtime` of `stat("d")` in seconds; **Y** is `yes` where `st_mtime` of `lstat("link")` is 2000 | `2000`, `no` |
| `slash: readlink link/: RP` | `readlink("link/", buffer, 64)` | `EINVAL` |
| `slash: readlink flink/: RP` | `readlink("flink/", buffer, 64)` | `ENOTDIR` |
| `slash: access link/ with no follow: RP` | `faccessat(AT_FDCWD, "link/", X_OK, AT_SYMLINK_NOFOLLOW)` | `ok` |
| `slash: chmod flink/: RP` | `chmod("flink/", 0600)` | `ENOTDIR` |

### A signalfd's new mask

A signalfd whose new mask holds a signal that already waits is readable at once. Setup: the program blocks `SIGUSR1`
and `SIGUSR2`, makes a signalfd for `SIGUSR1` alone with `SFD_NONBLOCK`, adds it to a new epoll instance with
`EPOLLIN`, and raises `SIGUSR2`. Each line with `poll` and `epoll` prints the result of `poll` of the descriptor for
`POLLIN` with the timeout 0, then the result of `epoll_wait` for one event with the timeout 0.

| Line | Call and arguments | Answer |
|---|---|---|
| `signalfd: a signal outside the mask: poll N, epoll N` | The two waits | `0`, `0` |
| `signalfd: the mask changes: <ok or failed>` | `signalfd(fd, <mask of SIGUSR2 alone>, 0)`; `ok` where it returns `fd` | `ok` |
| `signalfd: the signal is in the mask: poll N, epoll N` | The two waits | `1`, `1` |
| `signalfd: read: RP, signal USR2 Y` | A read of one `struct signalfd_siginfo`; **Y** is `yes` where the read gives the whole structure and `ssi_signo` is `SIGUSR2` | `ok`, `yes` |
| `signalfd: after the read: poll N, epoll N` | The two waits | `0`, `0` |

The program then closes both descriptors and unblocks both signals.

### An exec's dump flag and parent-death signal

Each of four children prepares itself, sets `prctl(PR_SET_PDEATHSIG, SIGTERM)`, prints the first half of its line, and
starts the program's `show` mode with `execl`, which prints the second half. Both halves hold the signal that
`prctl(PR_GET_PDEATHSIG)` gives and `yes` where `prctl(PR_GET_DUMPABLE)` gives 1. The child prepares before it sets
the signal.

The line is `exec: <what>: before: pdeathsig N dumpable Y; after: pdeathsig N dumpable Y`.

| `<what>` | Preparation | Answer, before | Answer, after |
|---|---|---|---|
| `a plain exec` | None | `15`, `yes` | `15`, `yes` |
| `an effective user that is not the real one` | `setresuid(-1, 1000, -1)` | `15`, `no` | `0`, `no` |
| `root with no capability, which the exec gives back` | A raw `capset` of version 3 with empty effective, permitted and inheritable sets | `15`, `yes` | `0`, `no` |
| `a process that made itself not dumpable` | `prctl(PR_SET_DUMPABLE, 0)` | `15`, `no` | `15`, `yes` |

A child that cannot prepare ends with status 90 (`setresuid`) or 91 (`capset`), and one whose `execl` fails with 92.
For a child that does not end with status 0, the parent prints `child status <the wait status in hexadecimal with 0x>`.

The kernel takes the dump flag of the new image from the IDs that the caller held before the exec. It clears the
parent-death signal where the exec is a secure one, and it clears the dump flag where the exec changes an ID or gains
a capability. A sentry that reads the new IDs, after the exec gives root its sets back, leaves the third child
dumpable.

### Ordinary and PI futex calls on one word

A futex word takes ordinary waiters or PI waiters, never both. The group runs twice and prints 9 lines each time:
first with `<kind>` = `private` and `FUTEX_PRIVATE_FLAG` on every operation, then with `<kind>` = `shared` and no flag.
The answers are the same in both.

Each call is the raw `futex(word, op, val, val2, word2, val3)`, where `val2` takes the place of the timeout. `word` and
`other` are two 32-bit words of the program's static data. `me` is the thread ID of the main thread. A call that a
second thread makes passes the word's current value as `val` and zeros for the rest.

| Step | Line | Call and arguments | Answer |
|---|---|---|---|
| 1 | None | The main thread stores `me` in `word`. Thread A calls `FUTEX_WAIT` on `word` with no timeout. The main thread sleeps 300 ms |  |
| 2 | `futex <kind>: trylock_pi of a word with an ordinary waiter: RP` | Thread B calls `FUTEX_TRYLOCK_PI` on `word`; the main thread joins it | `EINVAL` |
| 3 | `futex <kind>: unlock_pi of it: RP, the word stays: Y` | `futex(word, FUTEX_UNLOCK_PI, 0, 0, NULL, 0)`; **Y** is `yes` where `word` still holds `me` | `EINVAL`, `yes` |
| 4 | `futex <kind>: wake: N` | `futex(word, FUTEX_WAKE, 1, 0, NULL, 0)`, printed as a signed decimal; the main thread then joins thread A | `1` |
| 5 | `futex <kind>: unlock_pi with no waiter: RP, the word is free: Y` | `futex(word, FUTEX_UNLOCK_PI, 0, 0, NULL, 0)`; **Y** is `yes` where `word` holds 0 | `ok`, `yes` |
| 6 | None | The main thread stores `me` in `word`. Thread C calls `FUTEX_LOCK_PI` on `word` with no timeout. The main thread sleeps 300 ms |  |
| 7 | `futex <kind>: wake of a word with a PI waiter: RP` | `futex(word, FUTEX_WAKE, 1, 0, NULL, 0)` | `EINVAL` |
| 8 | `futex <kind>: wake_bitset of it: RP` | `futex(word, FUTEX_WAKE_BITSET, 1, 0, NULL, 2)` | `EINVAL` |
| 9 | `futex <kind>: requeue of it: RP` | `futex(word, FUTEX_REQUEUE, 0, 1, &other, 0)` | `EINVAL` |
| 10 | `futex <kind>: unlock_pi of it: RP` | `futex(word, FUTEX_UNLOCK_PI, 0, 0, NULL, 0)`; the main thread then joins thread C | `ok` |
| 11 | `futex <kind>: the waiter's lock_pi: RP, the word names it: Y` | The result of thread C's call; **Y** is `yes` where `word` masked with `FUTEX_TID_MASK` is thread C's ID. The main thread then stores 0 in `word` | `ok`, `yes` |

### The directories of `/proc` and of the pseudo file systems

The directory of a process or of a thread is immutable, and no directory opens to be written, truncated or made.

For each of three directories the program prints 5 lines, in the order of the rows. `<name>` is `/proc/self`, then
`/proc/thread-self`, then `/proc/self/task/<tid>`. The third name prints with the literal text `<tid>`; the path that
the calls take holds the caller's thread ID. The flags print in octal with a leading zero.

| Line | Call and arguments | Answer |
|---|---|---|
| `proc: <name>: access to read and search RP, to write RP` | `access(path, R_OK` and `X_OK)`, then `access(path, W_OK)` | `ok`, `EPERM` |
| `proc: <name>: open with flags 01: RP` | `open(path, O_WRONLY, 0600)` | `EISDIR` |
| `proc: <name>: open with flags 02: RP` | `open(path, O_RDWR, 0600)` | `EISDIR` |
| `proc: <name>: open with flags 01000: RP` | `open(path, flags, 0600)` with `O_RDONLY`, `O_TRUNC` | `EISDIR` |
| `proc: <name>: open with flags 0100: RP` | `open(path, flags, 0600)` with `O_CREAT`, `O_RDONLY` | `EISDIR` |

Then one line for each of five trees, in this order: `/proc`, `/proc/sys`, `/sys`, `/dev`, `/dev/pts`.

| Line | Call and arguments | Answer |
|---|---|---|
| `proc: <tree>: open to truncate RP, to make RP` | `open(tree, flags)` with `O_RDONLY`, `O_TRUNC`; then `open(tree, flags, 0600)` with `O_CREAT`, `O_RDONLY` | `EISDIR`, `EISDIR` |

Then a child calls `setresgid(1000, 1000, 1000)` and `setresuid(1000, 1000, 1000)`, and ends with status 1 and no line
where either fails. A user with no capability shows that the directory's immutability answers before its mode bits.

| Line | Call and arguments | Answer |
|---|---|---|
| `proc: a user's rename out of /proc/self: RP` | `rename("/proc/self/status", "/proc/version")` | `EPERM` |
| `proc: a user's unlink in /proc/self: RP` | `unlink("/proc/self/status")` | `EPERM` |
| `proc: a user's access to write /proc/self: RP` | `access("/proc/self", W_OK)` | `EPERM` |
| `proc: a user's rmdir in /proc/sys: RP` | `rmdir("/proc/sys/kernel")` | `EACCES` |

### The marks of `MADV_DONTDUMP` and `MADV_DONTFORK` in `smaps`

The program maps 3 pages (private, anonymous, readable and writable). "The first", "the middle" and "the last" are its
pages. A mark **Y** comes from `/proc/self/smaps`: the program finds the mapping whose address range holds the page,
and searches that mapping's `VmFlags:` line for the two letters with a space before and after. The mark is `?` where
the file does not open or no mapping holds the page.

| Line | Call and arguments | Answer |
|---|---|---|
| `smaps: a new mapping: dd Y, dc Y` | The marks `dd` and `dc` of the middle page | `no`, `no` |
| `smaps: MADV_DONTDUMP of its middle page: RP` | `madvise(middle, page size, MADV_DONTDUMP)` | `ok` |
| `smaps: the middle page: dd Y; the first: dd Y; the last: dd Y` | The mark `dd` of the three pages | `yes`, `no`, `no` |
| `smaps: MADV_DONTFORK of it: RP, dc Y, dd Y` | `madvise(middle, page size, MADV_DONTFORK)`, then the marks of the middle page | `ok`, `yes`, `yes` |
| `smaps: a fork's child: the first page dd Y, the middle page dd Y` | The program first calls `madvise(first, page size, MADV_DONTDUMP)`, then forks. The child prints the marks of its own `smaps` | `yes`, `?` |
| `smaps: MADV_DODUMP: RP, dd Y` | `madvise(middle, page size, MADV_DODUMP)`, then the mark | `ok`, `no` |
| `smaps: MADV_DOFORK: RP, dc Y` | `madvise(middle, page size, MADV_DOFORK)`, then the mark | `ok`, `no` |

The child's second mark is `?`: the child has no mapping at the middle page.

### The size of a signal frame in the auxiliary vector

| Line | Call and arguments | Answer |
|---|---|---|
| `auxv: AT_MINSIGSTKSZ N` | `getauxval(AT_MINSIGSTKSZ)`, printed as an unsigned decimal | `recorded` |

The kernel names the size of a signal frame for the processor's extended state. The sentry must hand on the guest
kernel's own value. A sentry whose vector lacks the entry prints 0.

### Process 1 of a PID namespace

Process 1 of a PID namespace keeps a signal that it blocks, and takes no default action of a signal but `SIGKILL`'s
and `SIGSTOP`'s from above. The program makes a pipe, calls `unshare(CLONE_NEWPID)` and forks: the child is process 1
of the new namespace. Where `unshare` fails, the group prints the one line `init: unshare: <errno's name>`.

The child makes the first ten rows, flushes, writes one byte to the pipe, and waits in `pause` for ever. The parent
reads the byte and makes the last two rows.

| Line | Call and arguments | Answer |
|---|---|---|
| `init: kill of itself with a blocked SIGTERM: RP` | The child blocks `SIGTERM`, then `kill(getpid(), SIGTERM)` | `ok` |
| `init: the blocked SIGTERM waits: Y` | `sigpending` holds `SIGTERM` | `yes` |
| `init: sigtimedwait takes signal N` | `sigtimedwait` for `SIGTERM` with a timeout of 0 | `15` |
| `init: lives after a blocked SIGTERM is let through` | A second `kill(getpid(), SIGTERM)`, then the old mask again, with no handler. The line has no variable part: it prints where the process lives | Printed |
| `init: raise of an unhandled SIGTERM: RP` | `raise(SIGTERM)` | `ok` |
| `init: tgkill of an unhandled SIGKILL: RP` | Raw `tgkill(getpid(), getpid(), SIGKILL)` | `ok` |
| `init: write to a closed pipe: RP` | A write of one byte to a new pipe whose reading end the child closed | `EPIPE` |
| `init: lives after an unhandled SIGALRM` | `setitimer(ITIMER_REAL)` of 10 ms with no interval, then a sleep of 100 ms | Printed |
| `init: raise of an unhandled SIGTSTP: RP` | `raise(SIGTSTP)` | `ok` |
| `init: runs after it` | No call | Printed |
| `init: lives after an unhandled SIGTERM from above: Y` | The parent sends `SIGTERM`, sleeps 100 ms, and calls `waitpid` with `WNOHANG`; `yes` where it returns 0 | `yes` |
| `init: SIGKILL from above ends it by signal N` | The parent sends `SIGKILL` and waits; the signal that ended the child, or 0 | `9` |

A sentry that drops a blocked signal at the send prints `no` and `-1` in rows 2 and 3. One that has no rule at the
delivery lets the `SIGPIPE` of row 7 end the process: the output then stops after row 6, and the last row prints 13.

## cred-probe

| Property | Value |
|---|---|
| Runs as | root |
| Modes | native, sentry |
| Compared by | output |
| Needs | `gcc` with glibc 2.32 or later; a `/tmp` whose mount is not `nosuid` |
| Written as | Two C programs. The first has a `show <label>` mode that prints the line of the sets of its own process, and a main mode that takes the path of the second program. The second prints `<label>` and its effective uid |

The probe pins the capability rules beside the set-ID fix-ups: `PR_SET_KEEPCAPS`, `SECBIT_NO_SETUID_FIXUP`, a saved
uid of root, `setfsuid`, the ambient set across `setuid` and `execve`, `no_new_privs` with a set-user-ID program,
`capset` beyond the permitted set, the bounding set at `execve`, and `setgroups` as a user.

The script builds both programs, gives the second the mode 4755, and gives `<tmp>` and the first the mode 0755: uid
1000 starts both. It runs the first with the second's path. The program prints 23 lines and returns 0.

Each case runs in a child of its own, which starts as root with root's sets, and the parent waits for it. Every line
starts with a label padded with spaces to 30 columns, then one space.

| Kind of line | Form after the label | Meaning |
|---|---|---|
| Sets | `uid <real>/<effective> eff <w> prm <w> inh <w> amb <a>` | From a raw `capget` of version 3. For the effective and the permitted set, `<w>` is `none` for an empty set, `full` for a set that holds `CAP_DAC_OVERRIDE`, else `some`. For the inheritable set, `<w>` is `none` or `some`. `<a>` is the result of `prctl(PR_CAP_AMBIENT, PR_CAP_AMBIENT_IS_SET, CAP_NET_BIND_SERVICE, 0, 0)` |
| Result | **RP** | The result of one call |
| Number | **N** | The result of one `prctl` |
| Effective uid | `euid N` | Printed by the second program |

The probe prints a set as a word, never as a mask. Root of the sentry holds the capabilities that the sentry honors
and no other, so a mask differs from the native one, and `full` cannot mean every capability.

"Add to the inheritable set" below is a raw `capget`, the bit of the capability set in the inheritable set, and a raw
`capset` of the result.

| Line: label, then | Calls of the case before the line | Answer |
|---|---|---|
| `setuid`, sets | `setuid(1000)` | `uid 1000/1000 eff none prm none inh none amb 0` |
| `keepcaps setuid`, sets | `prctl(PR_SET_KEEPCAPS, 1)`, `setuid(1000)` | `uid 1000/1000 eff none prm full inh none amb 0` |
| `keepcaps after`, number | `prctl(PR_GET_KEEPCAPS)` in the same case | `1` |
| `no_setuid_fixup setuid`, sets | `prctl(PR_SET_SECUREBITS, SECBIT_NO_SETUID_FIXUP)`, `setuid(1000)` | `uid 1000/1000 eff full prm full inh none amb 0` |
| `seteuid 1000`, sets | `seteuid(1000)` | `uid 0/1000 eff none prm full inh none amb 0` |
| `seteuid back 0`, sets | `seteuid(0)` in the same case | `uid 0/0 eff full prm full inh none amb 0` |
| `setresuid saved 0`, sets | `setresuid(1000, 1000, 0)` | `uid 1000/1000 eff none prm full inh none amb 0` |
| `setresuid back`, result | `setresuid(-1, 0, -1)` in the same case | `ok` |
| `after back`, sets | No further call | `uid 1000/0 eff full prm full inh none amb 0` |
| `setfsuid 1000`, sets | `setfsuid(1000)` | `uid 0/0 eff some prm full inh none amb 0` |
| `setfsuid back 0`, sets | `setfsuid(0)` in the same case | `uid 0/0 eff full prm full inh none amb 0` |
| `ambient raise`, result | Add `CAP_NET_BIND_SERVICE` to the inheritable set; then `prctl(PR_CAP_AMBIENT, PR_CAP_AMBIENT_RAISE, CAP_NET_BIND_SERVICE, 0, 0)` | `ok` |
| `ambient raised`, sets | No further call | `uid 0/0 eff full prm full inh some amb 1` |
| `ambient after setuid`, sets | `prctl(PR_SET_KEEPCAPS, 1)`, `setuid(1000)` in the same case | `uid 1000/1000 eff none prm full inh some amb 0` |
| `user ambient raise`, result | `prctl(PR_SET_KEEPCAPS, 1)`, `setuid(1000)`, add `CAP_NET_BIND_SERVICE` to the inheritable set, then the same raise | `ok` |
| `user exec with ambient`, sets | A child of the same case starts the first program's `show` mode with `execl` | `uid 1000/1000 eff some prm some inh some amb 1` |
| `nnp setuid program`, effective uid | `setgid(1000)`, `setuid(1000)`, `prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0)`; a child starts the second program with `execl` | `euid 1000` |
| `user setuid program`, effective uid | `setgid(1000)`, `setuid(1000)`; a child starts the second program with `execl` | `euid 0` |
| `capset above permitted`, result | `setuid(1000)`; then a raw `capget`, `CAP_SYS_ADMIN` set in the effective set, and a raw `capset` | `EPERM` |
| `capbset drop net_raw`, result | `prctl(PR_CAPBSET_DROP, CAP_NET_RAW, 0, 0, 0)` | `ok` |
| `capbset read net_raw`, number | `prctl(PR_CAPBSET_READ, CAP_NET_RAW, 0, 0, 0)` in the same case | `0` |
| `root exec after bset drop`, sets | A child of the same case starts the `show` mode with `execl` | `uid 0/0 eff full prm full inh none amb 0` |
| `user setgroups`, result | `setuid(1000)`; then `setgroups` with the one group 0 | `EPERM` |

The rules behind the answers:

- A process that leaves uid 0 in all three IDs drops its permitted and effective sets, but with `PR_SET_KEEPCAPS` it
keeps the permitted set. It drops the ambient set in both cases. The keep flag stays until an `execve`.

- A process whose effective uid leaves 0 drops its effective set. One whose effective uid returns to 0 takes its
permitted set as its effective set.

- `SECBIT_NO_SETUID_FIXUP` stops every one of these fix-ups.

- A file system uid that leaves 0 takes the capabilities of files out of the effective set, `CAP_DAC_OVERRIDE` among
them, and a return to 0 gives back those that the permitted set holds.

- An `execve` by a user gives the ambient set as the permitted and the effective set.

- `no_new_privs` gives a set-user-ID program no new effective uid.

## race-probe

| Property | Value |
|---|---|
| Runs as | root. No call of the probe needs root |
| Modes | native, sentry |
| Compared by | output |
| Needs | `gcc` |
| Written as | A C program. With no argument it runs the rounds. As `image a` it returns 41, and as `image` with any other word it returns 42 |

The probe races the ends of a process that its threads make: two `exit_group` calls, an `exit_group` beside a
thread's `exit`, two `execve` calls, and an `execve` beside threads that block in a read. A line says whether every
round kept the rule, never how many rounds gave which code.

**One round.** The parent forks a child and waits for it. The child makes a barrier for three threads and a pipe,
starts two threads, and waits at the barrier itself. Each thread waits at the barrier, then makes its one call. After
the barrier the main thread either starts `image b` with `execl`, or calls `pause`. The round's status is the child's
exit code, or 128 plus the number of the signal that ended it.

| Thread | Its call after the barrier |
|---|---|
| group 3 | Raw `exit_group(3)` |
| group 5 | Raw `exit_group(5)` |
| thread 9 | Raw `exit(9)`, which ends the calling thread alone |
| exec a | `execl` of `image a` |
| reader | A read of one byte from the pipe, which no thread writes |

The program runs 200 iterations. Each iteration makes these four rounds in order.

| Round | The two threads | The main thread | The rule |
|---|---|---|---|
| 1 | group 3, group 5 | `pause` | The status is 3 or 5 |
| 2 | group 3, thread 9 | `pause` | The status is 3 |
| 3 | exec a, reader | Starts `image b` | The status is 41 or 42 |
| 4 | reader, reader | Starts `image b` | The status is 42 |

The program then prints one line for each rule: `yes` where all 200 rounds kept it, else `NO`. The count of spaces
between the label and the verdict is part of the line.

| Line | Spaces before the verdict | Answer |
|---|---|---|
| `two exit_group: one of their codes` then `yes` or `NO` | 3 | `yes` |
| `exit_group beside exit: group's code` then `yes` or `NO` | 2 | `yes` |
| `two execve: one image's status` then `yes` or `NO` | 8 | `yes` |
| `execve beside blocked reads` then `yes` or `NO` | 11 | `yes` |
| `a status outside the rule` then the status as a decimal | 12 | Not printed |

The last line prints where rule 1 or rule 3 failed, with the last status that broke either. The program returns 0 in
every case.

## ptrace-fault-probe

| Property | Value |
|---|---|
| Runs as | uid 1000 |
| Modes | native, sentry |
| Compared by | output |
| Needs | `python3` with `ctypes`; an x86-64 guest |
| Written as | A shell script that prints a header, runs a Python program that calls the C library's `ptrace` through `ctypes`, and prints the program's exit status |

A fault of a traced thread stops it for its tracer before the signal's delivery, as a debugger's breakpoint needs.
The tracer may take the signal away or leave it. A sentry that delivers a fault's signal with no stop ends a tracee at
its first breakpoint.

The script prints `== int3 under a tracer`, then the program's lines, then `rc=N`.

The program runs the scenario twice: first with the resume signal 0, then with 5 (`SIGTRAP`).

1. The parent forks. The child calls `ptrace(PTRACE_TRACEME, 0, NULL, NULL)` and sends itself `SIGSTOP`.

2. The parent waits and prints `first: <status>`.

3. The parent calls `ptrace(PTRACE_CONT, pid, NULL, NULL)`. The child maps 4,096 anonymous bytes that it may read,
write and execute, writes the two bytes 0xCC and 0xC3 (`int3`, then `ret`), calls that address as a function, and
ends with `_exit(7)`.

4. The parent waits and prints `at int3: <status>`.

5. Where that status is a stop, the parent calls `ptrace(PTRACE_CONT, pid, NULL, <resume signal>)` and waits again.

6. The parent prints `resumed with <resume signal>: <status>`, with the last status that it read.

`<status>` is `stopped by N` with the stop's signal, `exited N` with the exit code, or `killed by N` with the signal
that ended the child.

| Line | Answer |
|---|---|
| `== int3 under a tracer` | Fixed |
| `first: <status>` | `stopped by 19` |
| `at int3: <status>` | `stopped by 5` |
| `resumed with 0: <status>` | `exited 7` |
| `first: <status>` | `stopped by 19` |
| `at int3: <status>` | `stopped by 5` |
| `resumed with 5: <status>` | `killed by 5` |
| `rc=N` | `rc=0` |

## cputime-probe

| Property | Value |
|---|---|
| Runs as | uid 1000 |
| Modes | native, sentry |
| Compared by | output |
| Needs | `gcc`; `/proc/self/stat` |
| Written as | A C program of three kinds of threads: one reader, one starter, and short-lived threads that spin |

The CPU time of a process never goes back while its threads come and go. The sentry adds a process's CPU time up
itself, from each live thread and from each thread that ended. A sum that takes a thread's time from two places, or
divides it into user and system time anew at each read, gives a later read less than an earlier one. A program that
subtracts two reads as unsigned numbers then computes a load above 1.

**The threads.** A spinning thread reads `CLOCK_THREAD_CPUTIME_ID` in a loop until its own CPU time grew by its
length, then ends. The starter runs rounds until the reader tells it to stop: it starts a group of spinning threads,
then joins each. `k` counts the starter's rounds from 0, and `i` is the thread's index in its group.

| Phase | Threads in a group | Length of thread `i` in round `k` |
|---|---|---|
| 1 | 2 | Thread 0: 1,000 µs times (1 + `k` mod 3). Thread 1: 1,000 µs times (1 + (`k` + 1) mod 5) |
| 2 | 4 | 50 µs times (1 + (`k` + `i`) mod 5) |

**The reader** is the main thread. A source "went back" where one read gave less than the largest value that any
earlier read of the same source gave.

1. Phase 1 lasts 2 s of `CLOCK_MONOTONIC`. Each pass reads, in this order: `CLOCK_PROCESS_CPUTIME_ID` in nanoseconds;
`ru_utime` and `ru_stime` of `getrusage(RUSAGE_SELF)` in microseconds; `tms_utime` and `tms_stime` of `times` in
clock ticks; in each eighth pass, the fields 14 and 15 of `/proc/self/stat`, read after the last `)` of the line;
and `CLOCK_MONOTONIC` in nanoseconds.

2. The reader switches the starter to phase 2 and takes one read of `CLOCK_PROCESS_CPUTIME_ID` as the first value of
the ninth source.

3. Phase 2 lasts 2 s more. The reader reads `CLOCK_PROCESS_CPUTIME_ID` alone, 64 times in each pass.

4. The reader stops the starter, joins it, and prints one line for each source.

The line is `<source>: never went back` or `<source>: went back`.

| Line | Answer |
|---|---|
| `CLOCK_PROCESS_CPUTIME_ID: <verdict>` | `never went back` |
| `getrusage ru_utime: <verdict>` | `never went back` |
| `getrusage ru_stime: <verdict>` | `never went back` |
| `times tms_utime: <verdict>` | `never went back` |
| `times tms_stime: <verdict>` | `never went back` |
| `/proc/self/stat utime: <verdict>` | `never went back` |
| `/proc/self/stat stime: <verdict>` | `never went back` |
| `CLOCK_MONOTONIC: <verdict>` | `never went back` |
| `CLOCK_PROCESS_CPUTIME_ID alone, while threads of 50 to 250 us end: <verdict>` | `never went back` |

With `CPUTIME_COUNTS=1` in the environment, each line ends with ` (<b> of <n> reads, at most <w>)`: the reads that
gave less, the passes of phase 1 or, for the ninth source, the reads of phase 2, and the largest step back in the
source's unit. The census never sets the variable: the counts differ from run to run. A developer sets it to find how
often and how far a source steps back.

The probe pins the order of the values alone. It does not pin how much CPU time of an ended thread the process keeps.
