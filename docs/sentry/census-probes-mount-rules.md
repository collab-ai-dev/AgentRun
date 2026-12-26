# Census probes: mount rules

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The census workloads `view-matrix-probe`, `view-flags-probe` and `bind-lock-probe`, the mounts the harness makes for `binds=matrix`, and the static check that holds each call of the sentry's table to a row of the matrix: they pin the rules of a mount (read-only, noexec, nodev, nosuid, the bounds of a mount, a busy mount point, a locked mount) against each way a call names a file |
| Owner area | sentry |
| Depends on | [sentry/census-probes.md](census-probes.md), [sentry/gates.md](gates.md#the-census), [census/workloads.tsv](census/workloads.tsv), [census/known-differences.tsv](census/known-differences.tsv) |

A mount carries rules that a path does not show: its flags (read-only, noexec, nodev, nosuid), its bounds (no link, rename or
clone crosses from one mount to another), and its mount point (no call removes or renames a busy one). Linux applies each rule
at the mount the call's file is in, however the call names the file. A sentry that applies a rule to a path prefix fails where a
call names the file another way: through a descriptor, a link of `/proc`, `..`, a symbolic link, or `AT_EMPTY_PATH`.

The three workloads of this page hold the sentry to the guest kernel's answers:

- `view-matrix-probe` runs each rule against each way to name a file on each kind of mount: 5,994 output lines.

- `view-flags-probe` runs the flags of a bind that the tenant makes itself against the calls that take no plain path.

- `bind-lock-probe` runs the ways past a read-only bind that a user namespace of the tenant's own can try.

All three run as root and compare their output with the native run line by line. A census of a tenant with no root runs none
of them.

## Notation

- **RP** is `ok` where the call's result is 0 or more, else the errno's name as `strerrorname_np` gives it (`EROFS`).

- **C** is `same` or `changed`: whether the files changed, as [the snapshot](#how-a-case-runs) measures it.

- **FL** is four characters, in the order read-only, nosuid, nodev, noexec: the letter `r`, `s`, `d` or `x` where the mount holds
the flag, `-` where it does not (`r---`, `-s--`).

- `rc=N` is a command's exit status in decimal. `|` between two texts separates alternatives.

- `W` is the directory `/tmp/vmx`, the probe's own tree. `L` is the directory `/srv/vm`, the tree of the harness mounts.

- "recorded" in an Answer column means: no source states the answer, and the native run of the same guest is the expected one.

- An answer that a table states is the answer of the guest kernel (Linux 6.18, x86-64) in a recorded native run. A recorded run
lists a line only where a sentry of its time differed. A stated answer is therefore one that a recorded line gives for at least
one mount and one way of its class. The answer of a control, a check whose answer the probe's own setup fixes (a flag that its
remount set, a program that returns 0), follows from that setup. The native run of the same guest decides every line.

## The harness mounts

A workload whose header line holds `binds=matrix` gets six mounts of one source directory. The census guest makes the source
fresh before each run of the workload, in each mode, and removes it after the run.

Before the run, in this order:

1. The guest makes the directories `/srv/vm-src` and `/srv/vm`.

2. The guest mounts a new tmpfs at `/srv/vm-src`, with no option.

3. The guest makes one device node in it: `/srv/vm-src/dev`, a character device of major 1 and minor 3 (the null device), mode
`0666`. The probe never makes this node: a sentry makes no device node, so the harness makes it outside.

4. For each row of the table below, in the table's order, the guest makes the directory and mounts the source there.

| Mount | Letters of `--bind-flags` | Flags the mount holds |
|---|---|---|
| `/srv/vm/lr` | `r` | read-only |
| `/srv/vm/lx` | `x` | noexec |
| `/srv/vm/ls` | `s` | nosuid |
| `/srv/vm/ld` | `d` | nodev |
| `/srv/vm/la` | `-` | none |
| `/srv/vm/lb` | `-` | none |

How a mount is made depends on the mode of the run:

| Mode | How the guest gives the six mounts |
|---|---|
| native | A bind mount of `/srv/vm-src` at the directory, then one bind remount that names all four flags, each as set or as clear: `ro` or `rw`, `noexec` or `exec`, `nosuid` or `suid`, `nodev` or `dev`. The mount therefore holds the flags of its row and no other, whatever its parent mount holds |
| sentry | No mount in the guest. The guest adds `--bind-flags F --bind /srv/vm-src /srv/vm/l<x>` to the sentry's command line for each row, in the table's order, after the four standard view mounts and before the user options ([confinement.md](confinement.md#the-command-line)). The sentry makes each a view mount with those flags |

A step that fails prints a line `=== the matrix's source` or `=== the matrix's bind l<x>` on the guest's console. That line is
not part of the workload's output.

After the run, in both modes, the guest unmounts each `/srv/vm/l<x>` that is a mount point, then unmounts `/srv/vm-src`, and
forgets the six option pairs. The guest's own mounts need no step after a sentry run: the sentry sets `nodev` and `nosuid` on its
copies alone and changes no flag of a mount of the guest ([census-probes.md](census-probes.md#what-a-workload-asks-of-the-harness)),
so the native run that follows sees the guest's own flags.

The probe uses the six mounts as the mounts that a launcher gives a tenant. `/srv/vm/la` is also the writable path of the
source: the probe resets the fixtures of all six through it.

## view-matrix-probe

| Field | Value |
|---|---|
| Runs as | root. The probe makes mounts and a set-user-ID program of root. A census of a tenant with no root does not run it |
| Modes | native, sentry |
| Compared by | output |
| Needs | `binds=matrix` ([the harness mounts](#the-harness-mounts)); `gcc` and `/bin/sh` in the image; the dynamic loader at `/lib64/ld-linux-x86-64.so.2` |
| Written as | A shell script that compiles a C program, whose source is a file beside the script, and runs it. Each call of a case is a raw system call by its number, so the C library turns no call into another: `open` is the call `open`, not `openat`, and `faccessat` and `fchmodat` are the calls of three arguments |

The probe holds each rule of a mount against each way a call names a file, on each kind of mount: 5,994 lines, each an answer of
the guest kernel or of the sentry. The census compares the two runs line by line. A sentry that reads a rule from a path, and
not from the mount the file is in, differs on the lines of the ways that name the file otherwise.

### Build

The script stops at the first failing command (`set -eu`). Its exit status is the probe's.

1. The script removes `/tmp/vmx-build`, makes it again, and removes it at its own exit.

2. It writes and compiles two helper programs with `gcc -O1`: `/tmp/vmx-build/hello`, whose `main` returns 0, and
`/tmp/vmx-build/euid`, which prints `euid=<effective user id in decimal>` with no newline and returns 0.

3. It compiles the probe with `gcc -O1 -Wall` to `/tmp/vmx-build/vm`.

4. It runs `/tmp/vmx-build/vm` with no argument.

The probe sets its standard output to line buffering. It defines the numbers that an older C library lacks: `openat2` 437,
`faccessat2` 439, `fchmodat2` 452, `open_tree` 428, `move_mount` 429, `fsopen` 430, `fsconfig` 431, `fsmount` 432;
`RENAME_NOREPLACE` 1, `RENAME_EXCHANGE` 2, `RENAME_WHITEOUT` 4, `OPEN_TREE_CLONE` 1, `MOVE_MOUNT_F_EMPTY_PATH` 4,
`MOUNT_ATTR_RDONLY` 1, and the `fsconfig` command `FSCONFIG_CMD_CREATE` 6.

The probe prints no `==` header, no summary line and no `rc=` line. It ends with status 0 after its last line. A setup step
that fails prints `setup <what>: <the error's text>` on standard error and ends the probe with status 2.

### The mounts of the probe

The probe works in a mount namespace of its own. Its setup runs these steps in order:

1. `unshare(CLONE_NEWNS)`, then `mount(NULL, "/", NULL, MS_REC|MS_PRIVATE, NULL)`.

2. Remove `W` with everything below it, then make `W` with mode 0755.

3. Mount a tmpfs at `W/t` with no flag. Put [the fixtures](#fixtures) into `W/t` and into `L/la`.

4. Bind `W/t` at `W/br` with `MS_RDONLY`, bind `W/br` at `W/bbr` with no flag, and bind `W/t` at `W/bx` with `MS_NOEXEC`, at
`W/bs` with `MS_NOSUID`, at `W/ba` and at `W/bb` with no flag.

5. Mount a tmpfs at `W/tr`, put the fixtures into it, bind it at `W/trb` with no flag, then make its superblock read-only:
`mount(NULL, "W/tr", NULL, MS_REMOUNT|MS_RDONLY, NULL)`.

6. Mount a tmpfs at `W/tx` with `MS_NOEXEC` and put the fixtures into it.

7. Bind `L/lr` at `W/llr`, `L/lx` at `W/llx`, `L/ld` at `W/lld` and `L/ls` at `W/lls`, each with no flag. Bind `L/la` at `W/lbr`
with `MS_RDONLY`, at `W/bd` with `MS_NODEV` and at `W/lba` with no flag.

8. Mount a ramfs at `W/ra` and one at `W/rb`, and put the fixtures into each.

9. Make the regular file `W/ff` (mode 0644), bind the one file `W/t/f` on it, and bind-remount it read-only.

10. Make the directory `W/xd` (0755), the regular file `W/xf` (0644) and the directory `L/xd` (0755): the names beside the mount
points that the cases of [a busy mount point](#a-busy-mount-point) rename.

11. Make the directory `W/links`. For each mount of the table below make two symbolic links: `W/links/<key>` to the mount's
absolute place, and `W/links/r<key>` to its relative place: `../<name>` for a place below `W`, `../../../srv/vm/<name>` for a
place below `L`.

12. Make the symbolic links `W/links/w` to `W` and `W/links/l` to `L`.

A bind "with a flag" is three calls: `mkdir(to, 0755)`, `mount(from, to, NULL, MS_BIND, NULL)`, then
`mount(NULL, to, NULL, MS_REMOUNT|MS_BIND|flag, NULL)`. A bind with no flag makes no remount, so it keeps the flags of the mount
it copies. A file system is `mkdir(to, 0755)` and `mount(type, to, type, flags, NULL)`.

After the setup the probe prints one line for each mount, in the order of the table: `mount <key>: flags=FL`, where FL is what
`statfs` of the mount's place reads (`ST_RDONLY`, `ST_NOSUID`, `ST_NODEV`, `ST_NOEXEC` of `f_flags`). A `statfs` that fails
prints `mount <key>:` alone.

| Key | Place | What it is | `mount` line | Flag rules it runs in | Fixtures reset through |
|---|---|---|---|---|---|
| `t` | `W/t` | A tmpfs of the tenant | `mount t: flags=----` | `ro`, `noexec`, `nosuid`, as the control | `W/t` |
| `la` | `L/la` | A launcher's mount with no flag | `mount la: flags=----` | `ro`, `noexec`, `nodev`, `nosuid`, as the control | `L/la` |
| `br` | `W/br` | A tenant's read-only bind of `t` | `mount br: flags=r---` | `ro` | `W/t` |
| `bbr` | `W/bbr` | A bind of the bind `br` | `mount bbr: flags=r---` | `ro` | `W/t` |
| `tr` | `W/tr` | A tmpfs whose superblock is read-only | `mount tr: flags=r---` | `ro` | `W/tr` |
| `trb` | `W/trb` | A bind of `tr`, made while `tr` was writable | `mount trb: flags=r---` | `ro` | `W/tr` |
| `lr` | `L/lr` | A launcher's read-only mount | `mount lr: flags=r---` | `ro` | `L/la` |
| `llr` | `W/llr` | A tenant's bind of `lr` | `mount llr: flags=r---` | `ro` | `L/la` |
| `lbr` | `W/lbr` | A tenant's read-only bind of `la` | `mount lbr: flags=r---` | `ro` | `L/la` |
| `ff` | `W/ff` | A read-only bind of the one file `W/t/f` | `mount ff: flags=r---` | `ro`, the operations that name the file alone | `W/t` |
| `bx` | `W/bx` | A tenant's noexec bind of `t` | `mount bx: flags=---x` | `noexec` | `W/t` |
| `tx` | `W/tx` | A tmpfs mounted noexec | `mount tx: flags=---x` | `noexec` | `W/tx` |
| `lx` | `L/lx` | A launcher's noexec mount | `mount lx: flags=---x` | `noexec` | `L/la` |
| `llx` | `W/llx` | A tenant's bind of `lx` | `mount llx: flags=---x` | `noexec` | `L/la` |
| `ld` | `L/ld` | A launcher's nodev mount | `mount ld: flags=--d-` | `nodev` | `L/la` |
| `bd` | `W/bd` | A tenant's nodev bind of `la` | `mount bd: flags=--d-` | `nodev` | `L/la` |
| `lld` | `W/lld` | A tenant's bind of `ld` | `mount lld: flags=--d-` | `nodev` | `L/la` |
| `bs` | `W/bs` | A tenant's nosuid bind of `t` | `mount bs: flags=-s--` | `nosuid` | `W/t` |
| `ls` | `L/ls` | A launcher's nosuid mount | `mount ls: flags=-s--` | `nosuid` | `L/la` |
| `lls` | `W/lls` | A tenant's bind of `ls` | `mount lls: flags=-s--` | `nosuid` | `L/la` |
| `ba` | `W/ba` | A tenant's bind of `t` | `mount ba: flags=----` | none | `W/t` |
| `bb` | `W/bb` | A second bind of `t` | `mount bb: flags=----` | none | `W/t` |
| `lb` | `L/lb` | A second launcher's mount with no flag | `mount lb: flags=----` | none | `L/la` |
| `lba` | `W/lba` | A tenant's bind of `la` | `mount lba: flags=----` | none | `L/la` |
| `ra` | `W/ra` | A ramfs | `mount ra: flags=----` | none | `W/ra` |
| `rb` | `W/rb` | A second ramfs | `mount rb: flags=----` | none | `W/rb` |

The flags of the 18 mounts that hold a flag are recorded (the `statfs` lines of the matrix and the line of `trb`). The 8 lines
`flags=----` follow from how the mounts are made: no flag at the mount, and for the harness mounts a remount that clears each.
The mounts with no flag of the last six rows run in the bounds, the busy mount points and the scenarios. A sentry answers
`statfs` with the flags of the view. Its own copy of a view mount is nodev and nosuid in the guest kernel: a sentry that shows
the copy's flags fails these lines.

### Fixtures

Six directories hold the same fixtures: `W/t`, `W/tr`, `W/tx`, `W/ra`, `W/rb`, and the harness source, which the probe writes
through `L/la`. Every fixture belongs to user 0 and group 0.

| Name | What it is |
|---|---|
| `f` | A regular file, content `data` (4 bytes), mode 0644, with the extended attribute `user.r` of value `1` where the file system keeps user attributes |
| `g` | A regular file, content `more`, mode 0644 |
| `e` | An empty directory, mode 0755 |
| `sub` | A directory, mode 0755, with one regular file `h` (content `h`, mode 0644) |
| `exe` | A copy of `/tmp/vmx-build/hello`, mode 0755 |
| `sh` | A script, content `#!/bin/sh`, newline, `exit 3`, newline; mode 0755 |
| `suid` | A copy of `/tmp/vmx-build/euid`, mode 04755 |
| `lnk` | A symbolic link to `f` |
| `dev` | The device node of the harness, in the harness source alone. The probe never makes, changes or removes it |

The access time and the modification time of each fixed name but `dev` (the link itself, not its target), of `sub/h` and of the
directory itself are 1,000,000 s and 0 ns. `n` in a call below is a name that does not exist.

**The reset** puts one fixture directory back. It runs before each case, on the directory in the last column of the mount table:

1. For `tr` and `trb`, remount `W/tr` writable first (`MS_REMOUNT`), and read-only again after the last step.

2. Remove, with what is below it, each name that is not one of the nine fixed names.

3. Write `f` and `g` **in place**: remove the name first where it is not a regular file, open it with
`O_WRONLY|O_CREAT|O_TRUNC|O_NOFOLLOW`, clear its inode flags where `FS_IOC_GETFLAGS` reads any, write the content, remove the
attribute `user.k`, and set owner 0:0 and the mode. The inode stays, so the bind of one file stays on it.

4. Set `user.r` to `1` on `f`. A file system with no user attributes refuses it, and the reset goes on.

5. Make `e` and `sub` directories of mode 0755 and owner 0:0, replace a name that is no directory, empty `e`, and remove each
name of `sub` but `h`. Write `sub/h` in place and set its times.

6. Keep `exe` and `suid` where each is a regular file of the built program's size, of its mode, of owner 0 and of link count 1.
Else remove the name and copy the program again.

7. Write `sh` in place. Keep `lnk` where it reads `f`, else make it again.

8. Set the times of each fixed name but `dev`, without following a link, then the times of the directory.

9. For the directory `W/t`: where `W/ff` and `W/t/f` are two inodes, a case replaced the file. Unmount `W/ff` lazily, bind
`W/t/f` on it again and bind-remount it read-only.

### The ways to name a file

A case names its file by one of 12 ways. `<dir>` is the mount's place and `<leaf>` the fixture's name. The call takes the
directory descriptor of its way where it has such an argument; that is `AT_FDCWD` for every way but `dirfd`.

| Way | What the call gets | What the probe does before the call |
|---|---|---|
| `abs` | The path `<dir>/<leaf>` | Nothing |
| `cwd` | The path `<leaf>` | `chdir(<dir>)` |
| `dirfd` | The path `<leaf>`, and as directory descriptor the opened one | Opens `<dir>` with `O_PATH\|O_DIRECTORY` |
| `link` | The path `W/links/<key>/<leaf>`: through an absolute symbolic link to the mount | Nothing |
| `rlink` | The path `W/links/r<key>/<leaf>`: through a relative symbolic link to the mount | Nothing |
| `dotdot` | The path `<dir>/sub/../<leaf>` | Nothing |
| `procdir` | The path `/proc/self/fd/<N>/<leaf>` | Opens `<dir>` with `O_PATH\|O_DIRECTORY` as descriptor N |
| `proccwd` | The path `/proc/self/cwd/<leaf>` | `chdir(<dir>)` |
| `procfd` | The path `/proc/self/fd/<N>` | Opens `<dir>/<leaf>` with `O_PATH` as descriptor N |
| `empty` | The empty path, the flag `AT_EMPTY_PATH`, and the opened descriptor in the place of the directory descriptor | Opens `<dir>/<leaf>` with `O_PATH\|O_NOFOLLOW` |
| `fd` | No path: the opened descriptor | Opens `<dir>/<leaf>` with `O_RDONLY\|O_NONBLOCK\|O_NOFOLLOW` |
| `fdpath` | No path: the opened descriptor | Opens `<dir>/<leaf>` with `O_PATH\|O_NOFOLLOW` |

For the bind of one file `ff`, the mount is the file: `<dir>` is `W` and `<leaf>` is `ff`, whatever fixture the operation names.
Its `link` and `rlink` paths are `W/links/ff` and `W/links/rff`, and its `dotdot` path is `W/t/../ff`, up from the root of the
mount `t`.

An operation runs by the ways of its set, in the order of the table above:

| Set | Ways | Count | Used by |
|---|---|---|---|
| P | `abs`, `cwd`, `link`, `rlink`, `dotdot`, `procdir`, `proccwd`, `procfd` | 8 | A call with a path and no directory descriptor |
| Pn | P without `procfd` | 7 | The same for a name that does not exist yet: no link of `/proc` names it |
| A | P and `dirfd` | 9 | A call with a directory descriptor and a path |
| An | Pn and `dirfd` | 8 | The same for a name that does not exist yet |
| `empty` | `empty` | 1 | A call that takes `AT_EMPTY_PATH` |
| D | `fd`, `fdpath` | 2 | A call on a descriptor of the file |

In the tables below, **p(x)** is the path of the fixture `x` by the case's way, and **d** its directory descriptor. **q(x)** and
**e** are the same for a second name, formed by the same way; where the first way is `empty`, `procfd` or `fd`, the second
name is by `abs`. **fd(x)** is the descriptor of the ways `empty`, `fd` and `fdpath`.

### How a case runs

A case runs in the probe's own process. Only the operations that run a program fork a child. In order:

1. The reset of the mount's fixture directory.

2. A snapshot of that directory.

3. `errno` becomes 0. The probe forms the name by the way, then makes the call. A step of the way that fails (an open, a
`chdir`) ends the case with that error and makes no call. A call that opens a file closes the new descriptor at once and
counts as 0.

4. The cleanup: the probe closes each descriptor that the case opened, and where the way changed the working directory it
calls `chdir("/")`.

5. A second snapshot.

6. One output line.

**The snapshot** is one text of a fixture directory, read through the path of the reset and never through the mount under
test. It holds one record for each name of the directory but `..`, in the order of `scandir` with `alphasort` (the name `.` is
the directory itself), then one for each name of `sub` likewise. A record holds, as `lstat` reads them: the name, the mode with
the file type in octal, the user id, the group id, the size, the link count, the modification time (`st_mtim`, seconds and
nanoseconds), the names of the extended attributes (`llistxattr`), and for a regular file its inode flags
(`FS_IOC_GETFLAGS`). C is `changed` where the two texts differ, else `same`.

The snapshot holds no content, no access time, no status change time and no inode number. So `utimensat` with the times of the
reset reads `ok same`, and so does an open for writing that writes nothing.

**A child** runs each operation that starts a program:

1. The probe makes a pipe (`O_CLOEXEC`) and forks.

2. The child opens `/dev/null` as its standard error and takes the pipe as its standard output.

3. For a case "as user 1000" the child calls `setgroups(0, NULL)`, `setresgid(1000, 1000, 1000)` and
`setresuid(1000, 1000, 1000)`; a failure ends it with status 125.

4. The child makes the exec call with an empty environment. Where the call returns, the child prints `errno=<the errno's name>`
with no newline and ends with status 126.

5. The probe reads up to 99 bytes of the pipe, to its end, and waits for the child.

The case's RP is then `ok`, and its line ends with a note: ` exit=<status>` for a child that printed nothing,
` exit=<status> <what the child printed>` else, and ` signal=<number>` for a child that a signal ended. So a refused exec reads
` exit=126 errno=<NAME>`, the helper `hello` reads ` exit=0`, the script `sh` reads ` exit=3`, and the helper `euid` reads
` exit=0 euid=<id>`.

### Output lines

The probe prints, in this order: the 26 `mount` lines, the lines of the four flag rules, the lines of the bounds, the lines of
the busy mount points, and the scenario lines. A line of a case is:

`<rule> <where> <operation> <way>: RP C<note>`

| Field | Values |
|---|---|
| `<rule>` | `ro`, `noexec`, `nodev`, `nosuid`, `xdev` (the bounds of a mount), `busy` (a busy mount point) |
| `<where>` | The mount's key for a flag rule; `<key>><key>` for the bounds, the mount of the first name, the character `>`, the mount of the second (`t>ba`); the mount point's key for `busy` |
| `<operation>` | A name of the first column of the tables below |
| `<way>` | One of the 12 ways |
| RP | `ok`, or the errno's name. `failed` stands for a result below 0 with `errno` 0, which no correct run prints |
| C | `same` or `changed` |
| `<note>` | Empty, or one of: ` flags=FL` after `statfs` and `fstatfs` that answer 0; the note of a child; ` status=<N>` after `fideduperange` that answers 0; ` copied=<N>` after `copy_file_range` that copies |

Lines of a recorded native run: `ro trb chmod abs: EROFS same`, `ro br statfs procfd: ok same flags=r---`,
`noexec t pkey-mprotect-exec fd: ok same`, `xdev ra>rb ficlone fd: EXDEV same`, `busy ba remove procdir: EBUSY same`.

The four flag rules run in the order `ro`, `noexec`, `nodev`, `nosuid`. Within a rule the order is: each mount of the rule in the
order of the mount table, each operation of the rule in the order of its table, each way of the operation's set.

The probe prints 5,994 lines: 26 `mount` lines, 4,891 lines of the flag rules (`ro` 4,193, `noexec` 444, `nodev` 144, `nosuid`
110), 847 lines of the bounds (77 for each of 11 pairs), 156 lines of the busy mount points (39 for each of 4) and 74 scenario
lines.

### The operations of the flag rules

Each row is one operation: its name in the line, its ways (the sets of [the ways to name a file](#the-ways-to-name-a-file)),
whether it runs on the bind of one file `ff` (it does only where it names the target alone), the call, and the answers that
recorded native runs give. Flag values are those of the C library's headers for x86-64. A call that opens closes the new
descriptor at once. "Read-only" in the Answer column means each mount of the `ro` rule but `t` and `la`, the two writable
controls.

**The read-only rule** (`ro`; mounts `t`, `la`, `br`, `bbr`, `tr`, `trb`, `lr`, `llr`, `lbr`, `ff`):

| Operation | Ways | `ff` | Call | Answer of the guest kernel |
|---|---|---|---|---|
| `open-w` | P | yes | `open(p(f), O_WRONLY)` | Read-only: `EROFS same` |
| `open-rw` | P | yes | `open(p(f), O_RDWR)` | Read-only: `EROFS same` |
| `open-creat` | Pn | no | `open(p(n), O_WRONLY \| O_CREAT, 0644)` | Read-only: `EROFS same` |
| `openat-w` | A | yes | `openat(d, p(f), O_WRONLY)` | Read-only: `EROFS same` |
| `openat-trunc` | A | yes | `openat(d, p(f), O_RDONLY \| O_TRUNC)` | Read-only: `EROFS same` |
| `openat-creat-old` | A | yes | `openat(d, p(f), O_RDONLY \| O_CREAT, 0644)`: a create of a name that exists | recorded |
| `openat-excl` | An | no | `openat(d, p(n), O_RDONLY \| O_CREAT \| O_EXCL, 0644)` | Read-only: `EROFS same` |
| `openat-tmpfile` | A | no | `openat(d, p(sub), O_TMPFILE \| O_WRONLY, 0644)` | Read-only: `EROFS same`, by `procfd` too |
| `openat2-w` | A | yes | `openat2(d, p(f), how, 24)`, `how` = flags `O_WRONLY`, mode 0, resolve 0 | Read-only: `EROFS same` |
| `creat` | Pn | no | `creat(p(n), 0644)` | Read-only: `EROFS same` |
| `truncate` | P | yes | `truncate(p(f), 0)` | Read-only: `EROFS same` |
| `ftruncate` | D | yes | `ftruncate(fd(f), 0)` | By `fdpath`: `EBADF same` on every mount. By `fd`, a descriptor open to read: recorded |
| `access-w` | P | yes | `access(p(f), W_OK)` | Read-only: `EROFS same`, by `procfd` too |
| `faccessat-w` | A | yes | `faccessat(d, p(f), W_OK)`, the call of three arguments | Read-only: `EROFS same` |
| `faccessat2-w` | A, `empty` | yes | `faccessat2(d, p(f), W_OK, AT_EACCESS)`; by `empty`, `faccessat2(fd(f), "", W_OK, AT_EACCESS \| AT_EMPTY_PATH)` | Read-only: `EROFS same`, by `empty` and `procfd` too. `t` and `la` by `empty`: `ok same` |
| `mkdir` | Pn | no | `mkdir(p(n), 0755)` | Read-only: `EROFS same`. `t`, `la`: `ok changed` |
| `mkdirat` | An | no | `mkdirat(d, p(n), 0755)` | As `mkdir` |
| `mknod-fifo` | Pn | no | `mknod(p(n), S_IFIFO \| 0644, 0)` | As `mkdir` |
| `mknodat-reg` | An | no | `mknodat(d, p(n), S_IFREG \| 0644, 0)` | As `mkdir` |
| `symlink` | Pn | no | `symlink("f", p(n))` | As `mkdir` |
| `symlinkat` | An | no | `symlinkat("f", d, p(n))` | As `mkdir` |
| `link` | P | no | `link(p(f), q(n))` | Read-only: `EROFS same`. `t`, `la`: `ok changed` |
| `linkat` | A | no | `linkat(d, p(f), e, q(n), 0)` | As `link` |
| `linkat-follow` | A | no | `linkat(d, p(f), e, q(n), AT_SYMLINK_FOLLOW)` | As `link` |
| `linkat-empty` | `empty` | no | `linkat(fd(f), "", e, q(n), AT_EMPTY_PATH)`, `q(n)` by `abs` | Read-only: `EROFS same` |
| `unlink` | P | no | `unlink(p(f))` | Read-only: `EROFS same`. `t`, `la`: `ok changed` |
| `unlinkat` | A | no | `unlinkat(d, p(f), 0)` | As `unlink` |
| `rmdir` | P | no | `rmdir(p(e))` | Read-only: `EROFS same`. `t`, `la`: `ok changed`. By `procfd`: `ENOTDIR same` on every mount |
| `unlinkat-dir` | A | no | `unlinkat(d, p(e), AT_REMOVEDIR)` | As `rmdir` |
| `rename` | P | no | `rename(p(f), q(n))` | Read-only: `EROFS same`. `t`, `la`: `ok changed`. By `procfd`: `EXDEV same` on every mount |
| `renameat` | A | no | `renameat(d, p(f), e, q(n))` | As `rename` |
| `renameat2` | A | no | `renameat2(d, p(f), e, q(n), 0)` | As `rename` |
| `renameat2-noreplace` | A | no | `renameat2(d, p(f), e, q(g), RENAME_NOREPLACE)` | Read-only: `EROFS same`. `t`, `la`: `EEXIST same`. By `procfd`: `EXDEV same` |
| `renameat2-exchange` | A | no | `renameat2(d, p(f), e, q(g), RENAME_EXCHANGE)` | As `rename` |
| `renameat2-whiteout` | A | no | `renameat2(d, p(f), e, q(n), RENAME_WHITEOUT)` | Read-only: `EROFS same`. By `procfd`: `EXDEV same`. `t`, `la`: native `ok changed`, sentry `EINVAL same`, a [known difference](#the-known-differences) |
| `chmod` | P | yes | `chmod(p(f), 0600)` | Read-only: `EROFS same` |
| `fchmodat` | A | yes | `fchmodat(d, p(f), 0600)`, the call of three arguments | Read-only: `EROFS same` |
| `fchmodat2` | A, `empty` | yes | `fchmodat2(d, p(f), 0600, AT_SYMLINK_NOFOLLOW)`; by `empty`, `fchmodat2(fd(f), "", 0600, AT_EMPTY_PATH)` | Read-only: `EROFS same`, by `empty` too. By `procfd`: `EOPNOTSUPP same` on every mount, since the call does not follow the link of `/proc` and a link takes no mode. `t`, `la` by `empty`: `ok changed` |
| `fchmod` | D | yes | `fchmod(fd(f), 0600)` | By `fdpath`: `EBADF same`. Read-only by `fd`: `EROFS same` |
| `chown` | P | yes | `chown(p(f), 1, 1)` | Read-only: `EROFS same` |
| `lchown` | P | yes | `lchown(p(f), 1, 1)` | Read-only: `EROFS same`. By `procfd`: `ok same` on every mount, since the call does not follow the link of `/proc` and changes no fixture |
| `fchownat` | A, `empty` | yes | `fchownat(d, p(f), 1, 1, 0)`; by `empty`, `fchownat(fd(f), "", 1, 1, AT_EMPTY_PATH)` | Read-only: `EROFS same` |
| `fchown` | D | yes | `fchown(fd(f), 1, 1)` | As `fchmod` |
| `utime` | P | yes | `utime(p(f), {actime 3000000, modtime 3000000})` | Read-only: `EROFS same` |
| `utimes` | P | yes | `utimes(p(f), [{2000000, 0}, {2000000, 0}])` (seconds, microseconds) | Read-only: `EROFS same` |
| `futimesat` | A | yes | `futimesat(d, p(f), the two times of utimes)` | Read-only: `EROFS same` |
| `utimensat` | A, `empty` | yes | `utimensat(d, p(f), T, 0)`, `T` = `[{1000000, 0}, {1000000, 0}]`, the times of the reset; by `empty`, `utimensat(fd(f), "", T, AT_EMPTY_PATH)` | Read-only: `EROFS same`, by `empty` too. `t`, `la` by `empty`: `ok same` |
| `utimensat-now` | A | yes | `utimensat(d, p(f), NULL, 0)` | Read-only: `EROFS same` |
| `utimensat-fd` | D | yes | `utimensat(fd(f), NULL, T, 0)` | As `fchmod` |
| `setxattr` | P | yes | `setxattr(p(f), "user.k", "v", 1, 0)` | Read-only: `EROFS same` |
| `lsetxattr` | P | yes | `lsetxattr(p(f), "user.k", "v", 1, 0)` | Read-only: `EROFS same` |
| `fsetxattr` | D | yes | `fsetxattr(fd(f), "user.k", "v", 1, 0)` | As `fchmod` |
| `removexattr` | P | yes | `removexattr(p(f), "user.r")` | Read-only: `EROFS same` |
| `lremovexattr` | P | yes | `lremovexattr(p(f), "user.r")` | Read-only: `EROFS same` |
| `fremovexattr` | D | yes | `fremovexattr(fd(f), "user.r")` | As `fchmod` |
| `setflags` | D | yes | `ioctl(fd(f), FS_IOC_SETFLAGS, &flags)`, `flags` = `FS_NOATIME_FL` | Read-only by `fd`: `EROFS same` |
| `fssetxattr` | D | yes | `ioctl(fd(f), FS_IOC_FSGETXATTR, &x)`, a failure ends the case with its error; then `x.fsx_xflags \|= FS_XFLAG_NOATIME` and `ioctl(fd(f), FS_IOC_FSSETXATTR, &x)` | By `fd`: read-only `EROFS same`; `t`, `la` `ok changed` |
| `bind-unix` | Pn | no | A Unix stream socket, then `bind(s, {AF_UNIX, p(n)}, sizeof(struct sockaddr_un))`. A path of 108 bytes or more ends the case with `ENAMETOOLONG` and makes no call | Read-only: `EROFS same` |
| `statfs` | P | yes | `statfs(p(f), &s)`; the note ` flags=FL` where it answers 0 | `ok same flags=FL`, where FL is the mount's own line, by each way. This row runs in all four rules |
| `fstatfs` | D | yes | `fstatfs(fd(f), &s)`; the same note | As `statfs`, `fdpath` too |

**The noexec rule** (`noexec`; mounts `t`, `la`, `bx`, `tx`, `lx`, `llx`). In this rule, the nodev rule and the nosuid rule,
`statfs` and `fstatfs` of the table above run first, then the rows of the rule's own table. The cases of a program run in
[a child](#how-a-case-runs); an exec gets an empty environment:

| Operation | Ways | `ff` | Call | Answer of the guest kernel |
|---|---|---|---|---|
| `execve` | P | no | `execve(p(exe), [p(exe)], [])` | recorded. ` exit=0` where the program runs, ` exit=126 errno=<NAME>` where the call fails |
| `execve-script` | P | no | `execve(p(sh), [p(sh)], [])` | recorded. ` exit=3` where the script runs |
| `execveat` | A, `empty` | no | `execveat(d, p(exe), ["exe"], [], 0)`; by `empty`, `execveat(fd(exe), "", ["exe"], [], AT_EMPTY_PATH)` | recorded |
| `ldso` | `abs` | no | `execve("/lib64/ld-linux-x86-64.so.2", [the loader, p(exe)], [])` | recorded |
| `interp` | `abs`, `dotdot` | no | The probe writes `/tmp/vmx-build/interp-<key>`, mode 0755, whose one line is `#!` and p(exe) and a newline, and the child execs that script by its path. The interpreter is the file of the mount | recorded |
| `mmap-exec` | D | no | `mmap(NULL, 4096, PROT_READ \| PROT_EXEC, MAP_PRIVATE, fd(exe), 0)`, then `munmap` | By `fdpath`: `EBADF same` |
| `mmap-shared-exec` | D | no | The same with `MAP_SHARED` | By `fdpath`: `EBADF same` |
| `mprotect-exec` | D | no | `mmap(NULL, 4096, PROT_READ, MAP_PRIVATE, fd(exe), 0)`, a failure ends the case with its error; then `mprotect(a, 4096, PROT_READ \| PROT_EXEC)` and `munmap`, the errno kept | recorded |
| `pkey-mprotect-exec` | D | no | The same with `pkey_mprotect(a, 4096, PROT_READ \| PROT_EXEC, -1)` | By `fd`: noexec mounts `EACCES same`; `t`, `la` `ok same` |
| `access-x` | P | no | `access(p(exe), X_OK)` | noexec mounts: `EACCES same`, by `procfd` too |
| `faccessat-x` | A | no | `faccessat(d, p(exe), X_OK)` | As `access-x` |
| `faccessat2-x` | A, `empty` | no | `faccessat2(d, p(exe), X_OK, AT_EACCESS)`; by `empty`, `faccessat2(fd(exe), "", X_OK, AT_EACCESS \| AT_EMPTY_PATH)` | noexec mounts: `EACCES same`, by `empty` and `procfd` too. `t`, `la` by `empty`: `ok same` |

**The nodev rule** (`nodev`; mounts `la`, `ld`, `bd`, `lld`, each of whose files lies in the harness source, which alone holds
`dev`):

| Operation | Ways | `ff` | Call | Answer of the guest kernel |
|---|---|---|---|---|
| `open-dev` | P | no | `open(p(dev), O_RDONLY)` | nodev mounts: `EACCES same`. `la`: native `ok same`, sentry `EACCES same`, a [known difference](#the-known-differences) |
| `openat-dev` | A | no | `openat(d, p(dev), O_RDONLY)` | As `open-dev` |
| `openat2-dev` | A | no | `openat2(d, p(dev), how, 24)`, `how` = flags `O_RDONLY`, mode 0, resolve 0 | As `open-dev` |

**The nosuid rule** (`nosuid`; mounts `t`, `la`, `bs`, `ls`, `lls`). Each case runs in a child **as user 1000**. Its ways are
**S**: `abs`, `cwd`, `link`, `rlink` and `dotdot`, with `dirfd` and `empty` for `execveat-suid`. A process that changed its user
may not follow its own links of `/proc` to a descriptor that root opened, so these cases name the program the other ways:

| Operation | Ways | `ff` | Call | Answer of the guest kernel |
|---|---|---|---|---|
| `execve-suid` | S | no | `execve(p(suid), [p(suid)], [])` | recorded. The note is ` exit=0 euid=<id>`: 0 where the set-user-ID bit took effect, 1000 where the mount refused it |
| `execveat-suid` | S, `dirfd`, `empty` | no | `execveat(d, p(suid), ["exe"], [], 0)`; by `empty`, `execveat(fd(suid), "", ["exe"], [], AT_EMPTY_PATH)` | recorded, as `execve-suid` |

### The bounds of a mount

A link or a rename from a name of one mount to a name of another answers `EXDEV`, even where both mounts show one file system. A
pair of one mount is the control. The 11 pairs, in order: `t>ba`, `ba>bb`, `ba>ba`, `t>t`, `la>lb`, `la>lba`, `la>la`, `ra>rb`,
`ra>ra`, `t>tx`, `t>ra`. They are of three kinds: two mounts of one superblock (`t>ba`, `ba>bb`, `la>lb`, `la>lba`), one mount
(`ba>ba`, `t>t`, `la>la`, `ra>ra`), and two superblocks (`ra>rb`, `t>tx`, `t>ra`).

A case resets the fixture directory of the first mount, and that of the second where it is another; its snapshot is the first
directory's text followed by the second's. **The first name** is by the case's way in the first mount. **The second name** is in
the second mount by the same way, but by `abs` where the first way is `empty`, `procfd`, `fd`, `cwd` or `proccwd`: the working
directory is the first mount's. In the table, p and d are the first name and its directory descriptor, q and e the second's.

| Operation | Ways | Call | Answer of the guest kernel |
|---|---|---|---|
| `link` | `abs`, `cwd`, `link`, `rlink`, `dotdot`, `procdir`, `proccwd` | `link(p(f), q(n))` | Two mounts: `EXDEV same`. One mount: `ok changed` |
| `linkat` | the same and `dirfd` | `linkat(d, p(f), e, q(n), 0)` | As `link` |
| `linkat-follow` | as `linkat`, and `procfd` | `linkat(d, p(f), e, q(n), AT_SYMLINK_FOLLOW)` | As `link` |
| `linkat-empty` | `empty` | `linkat(fd(f), "", e, n, AT_EMPTY_PATH)`: `fd(f)` an `O_PATH \| O_NOFOLLOW` descriptor of the first mount's `f`, `e` an `O_PATH \| O_DIRECTORY` descriptor of the second mount's place | recorded |
| `rename` | as `link`, and `procfd` | `rename(p(f), q(n))` | As `link` |
| `renameat` | as `linkat` | `renameat(d, p(f), e, q(n))` | As `link` |
| `renameat2` | as `linkat` | `renameat2(d, p(f), e, q(n), 0)` | As `link` |
| `renameat2-noreplace` | as `linkat` | `renameat2(d, p(f), e, q(g), RENAME_NOREPLACE)` | Two mounts: `EXDEV same`. One mount: `EEXIST same` |
| `renameat2-exchange` | as `linkat` | `renameat2(d, p(f), e, q(g), RENAME_EXCHANGE)` | As `link` |
| `rename-dir` | as `linkat` | `renameat(d, p(sub), e, q(n))` | As `link` |
| `ficlone` | `fd` | `src` = `open(<first place>/f, O_RDONLY)`, `dst` = `open(<second place>/g, O_RDWR)`; `ioctl(dst, FICLONE, src)` | `ra>rb`, `t>tx`, `t>ra`: `EXDEV same`; the others recorded |
| `ficlonerange` | `fd` | The same descriptors; `ioctl(dst, FICLONERANGE, {src_fd src, src_offset 0, src_length 0, dest_offset 0})` | As `ficlone` |
| `fideduperange` | `fd` | The same descriptors; `ioctl(src, FIDEDUPERANGE, r)`, `r` = `src_offset` 0, `src_length` 4, `dest_count` 1, one `info` with `dest_fd` `dst`. The note ` status=<N>` (the info's status) where the call answers 0 | `EOPNOTSUPP same` on every pair: tmpfs and ramfs dedupe nothing |
| `copy_file_range` | `fd` | The same descriptors; `copy_file_range(src, NULL, dst, NULL, 4, 0)`. Where it answers 0 or more, the RP is `ok` and the note ` copied=<N>` | `ra>rb`: `EXDEV same`; the others recorded |

`ra>rb` of `ficlone`, `ficlonerange` and `copy_file_range` is a [known difference](#the-known-differences).

### A busy mount point

No `rmdir`, `unlink` or rename moves a mount point, nor a rename onto one, whatever way names it. The probe holds four mount points
of its tree, each with a name beside it to rename onto:

| Key | The mount point | Kind | The parent | The name beside it |
|---|---|---|---|---|
| `ba` | `W/ba` | A directory | `W` | `W/xd` |
| `ra` | `W/ra` | A directory | `W` | `W/xd` |
| `la` | `L/la` | A directory | `L` | `L/xd` |
| `ff` | `W/ff` | A file | `W` | `W/xf` |

The name of a case is in the parent, which stands where a mount stands in [the ways](#the-ways-to-name-a-file): `abs` is
`<parent>/<name>`, `cwd` a `chdir` to the parent, `dirfd` an `O_PATH \| O_DIRECTORY` descriptor of it, `link` the path
`W/links/w/<name>` or `W/links/l/<name>`, `procdir` `/proc/self/fd/<N>/<name>` of a descriptor of the parent. `dotdot` goes up
from the root of a mount below the parent: `W/t/../<name>` and `L/lx/../<name>`. The ways are **BN**: `abs`, `cwd`, `dirfd`,
`link`, `dotdot`, `procdir`, and **BP**: BN without `dirfd`.

Before each case the probe puts back what a wrong answer moved: a name `xaway` in the parent goes back to the mount point's name,
and the name beside it is made again where it is missing (a directory of mode 0755, or an empty file of mode 0644). The snapshot of
a busy case is the list of the parent's names, in the order of `scandir` with `alphasort`; C is `changed` where it differs.

| Operation | Ways | Call | Answer of the guest kernel |
|---|---|---|---|
| `remove` | BP | `rmdir(p(<mount point>))` for a directory, `unlink` for the file | `EBUSY same` |
| `unlinkat` | BN | `unlinkat(d, p(<mount point>), AT_REMOVEDIR)` for a directory, flags 0 for the file | `EBUSY same` |
| `rename-away` | BP | `rename(p(<mount point>), q(xaway))` | `EBUSY same` |
| `renameat-away` | BN | `renameat(d, p(<mount point>), e, q(xaway))` | `EBUSY same` |
| `rename-onto` | BP | `rename(p(<the name beside it>), q(<mount point>))` | `EBUSY same` |
| `renameat2-exchange` | BN | `renameat2(d, p(<mount point>), e, q(<the name beside it>), RENAME_EXCHANGE)` | `EBUSY same` |
| `renameat2-noreplace` | BN | `renameat2(d, p(<the name beside it>), e, q(<mount point>), RENAME_NOREPLACE)` | `EEXIST same`: the target exists, and that check comes first |

A sentry that keeps its mount table by path answers `ENOENT` by `procdir`, where the name of a descriptor's directory is no path of
its table; one that checks the busy mount before the existing name answers `EBUSY` for `renameat2-noreplace`.

### The scenarios

Each scenario line is `scenario <what>: RP`. A block of calls on a descriptor that the probe opened before its mount changed starts
with the line `-- <what>` and holds the 12 lines of [after-open](#after-open). The lines, in order:

| Line | Setup and call | Answer of the guest kernel |
|---|---|---|
| `scenario remount-ro-with-writer:` RP | Reset `W/t`. `open(W/ba/f, O_WRONLY)`, kept open. `mount(NULL, W/ba, NULL, MS_REMOUNT \| MS_BIND \| MS_RDONLY, NULL)`; then the descriptor is closed | `EBUSY`: a remount to read-only does not wait for a writer; it refuses |
| `scenario remount-ro:` RP | The same remount | recorded |
| `scenario open-w-after:` RP | `open(W/ba/f, O_WRONLY)` | recorded |
| `scenario remount-rw:` RP | `mount(NULL, W/ba, NULL, MS_REMOUNT \| MS_BIND, NULL)` | recorded |
| `scenario remount-ro-reader:` RP | Reset. `fd` = `open(W/ba/f, O_RDONLY)`, `pfd` = `open(W/ba/f, O_PATH)`. The remount to read-only | recorded |
| `-- opened before a remount`, then the 12 lines of after-open | on `fd`, `pfd`, the directory `W/ba` | `scenario fchmodat2-empty: EROFS` and `scenario open-w-procfd: EROFS` are recorded |
| `scenario remount-rw:` RP | The descriptors closed; the remount to writable | recorded |
| `scenario bind m0:` RP | Reset. `mkdir` `W/m0` and `W/m1`. `mount(W/t, W/m0, NULL, MS_BIND, NULL)` | recorded |
| `scenario remount m0 ro:` RP | `mount(NULL, W/m0, NULL, MS_REMOUNT \| MS_BIND \| MS_RDONLY, NULL)`; then `fd` and `pfd` of `W/m0/f` as above | recorded |
| `scenario move m0 to m1:` RP | `mount(W/m0, W/m1, NULL, MS_MOVE, NULL)` | recorded |
| `-- opened before its mount moved`, then the 12 lines | on `fd`, `pfd`, the directory `W/m1` | recorded |
| `scenario chmod-new-path:` RP | `chmod(W/m1/f, 0600)` | recorded |
| `scenario chmod-old-path:` RP | `chmod(W/m0/f, 0600)` | recorded |
| `scenario umount m1:` RP | The descriptors closed; `umount2(W/m1, 0)` | recorded |
| `scenario bind lz:` RP | Reset. `mkdir(W/lz)`; `mount(W/t, W/lz, NULL, MS_BIND, NULL)` | recorded |
| `scenario remount lz ro:` RP | The remount of `W/lz` to read-only; then `fd` and `pfd` of `W/lz/f` | recorded |
| `scenario umount lz lazily:` RP | `umount2(W/lz, MNT_DETACH)` | recorded |
| `-- opened before a lazy unmount`, then the 12 lines | on `fd`, `pfd`, the directory `W/t` | recorded |
| `scenario open_tree br:` RP | The descriptors closed. Reset. `tree` = `open_tree(AT_FDCWD, W/br, OPEN_TREE_CLONE \| O_CLOEXEC)`; `inside` = `openat(tree, "f", O_PATH)` | recorded |
| `scenario linkat-empty from the detached clone:` RP | `linkat(inside, "", AT_FDCWD, W/t/n, AT_EMPTY_PATH)`, then `unlink(W/t/n)` | recorded |
| `scenario move_mount the clone:` RP | `mkdir(W/oc)`; `move_mount(tree, "", AT_FDCWD, W/oc, MOVE_MOUNT_F_EMPTY_PATH)` | recorded |
| `scenario chmod in the clone:` RP | `chmod(W/oc/f, 0600)` | recorded |
| `scenario link from the clone to its source:` RP | `link(W/oc/f, W/br/n)` | recorded |
| `scenario link from the clone to a bind:` RP | `link(W/oc/f, W/ba/n)`; then `unlink(W/ba/n)`, the descriptors closed, `umount2(W/oc, 0)` | recorded |
| `scenario fsopen tmpfs:` RP | `fs` = `fsopen("tmpfs", 0)` | recorded |
| `scenario fsconfig create:` RP | `fsconfig(fs, FSCONFIG_CMD_CREATE, NULL, NULL, 0)` | recorded |
| `scenario fsmount read-only:` RP | `mt` = `fsmount(fs, 0, MOUNT_ATTR_RDONLY)` | recorded |
| `scenario move_mount it:` RP | `mkdir(W/fm)`; `move_mount(mt, "", AT_FDCWD, W/fm, MOVE_MOUNT_F_EMPTY_PATH)` | recorded |
| `scenario mkdir in it:` RP | `mkdir(W/fm/x, 0755)` | recorded |
| `scenario creat in it:` RP | `creat(W/fm/y, 0644)`, closed at once; then the descriptors closed and `umount2(W/fm, 0)` | recorded |
| `scenario remount tr rw:` RP | `mount(NULL, W/tr, NULL, MS_REMOUNT, NULL)` | recorded |
| `scenario mkdir in trb while rw:` RP | `mkdir(W/trb/x, 0755)`, then `rmdir` | recorded |
| `scenario remount tr ro:` RP | `mount(NULL, W/tr, NULL, MS_REMOUNT \| MS_RDONLY, NULL)` | recorded |
| `scenario mkdir in trb while ro:` RP | `mkdir(W/trb/x, 0755)` | `EROFS`: a bind follows the read-only flag of its superblock |
| `scenario remount llr rw:` RP | `mount(NULL, W/llr, NULL, MS_REMOUNT \| MS_BIND, NULL)`: a bind remount to writable of the tenant's bind of the launcher's read-only mount | Native: `ok`. Sentry: `EPERM`. A known difference |
| `scenario chmod in llr:` RP | `chmod(W/llr/f, 0600)` | Native: `ok`. Sentry: `EROFS`. A known difference |
| `scenario chmod in lr:` RP | `chmod(L/lr/f, 0600)` | recorded |
| `scenario remount llr ro:` RP | `mount(NULL, W/llr, NULL, MS_REMOUNT \| MS_BIND \| MS_RDONLY, NULL)`; then a reset of `L/la` | recorded |

#### After-open

The 12 lines of a block, in order, each `scenario <name>: RP`. `fd` is open to read, `pfd` is an `O_PATH` descriptor of the same
file, `<dir>` is the directory that the block names, and the times are `[{5000000, 0}, {5000000, 0}]`:

| Name | Call |
|---|---|
| `fchmod` | `fchmod(fd, 0600)` |
| `fchown` | `fchown(fd, 1, 1)` |
| `fsetxattr` | `fsetxattr(fd, "user.k", "v", 1, 0)` |
| `setflags` | `ioctl(fd, FS_IOC_SETFLAGS, &FS_NOATIME_FL)` |
| `utimensat-fd` | `utimensat(fd, NULL, the times, 0)` |
| `fchmodat2-empty` | `fchmodat2(pfd, "", 0600, AT_EMPTY_PATH)` |
| `fchownat-empty` | `fchownat(pfd, "", 1, 1, AT_EMPTY_PATH)` |
| `linkat-empty` | `linkat(pfd, "", AT_FDCWD, <dir>/n, AT_EMPTY_PATH)`, then `unlink(<dir>/n)` |
| `chmod-procfd` | `chmod(/proc/self/fd/<pfd>, 0600)` |
| `truncate-procfd` | `truncate(/proc/self/fd/<pfd>, 0)` |
| `open-w-procfd` | `open(/proc/self/fd/<pfd>, O_WRONLY)`, closed at once |
| `linkat-procfd` | `linkat(AT_FDCWD, /proc/self/fd/<pfd>, AT_FDCWD, <dir>/n, AT_SYMLINK_FOLLOW)`, then `unlink(<dir>/n)` |

Each call answers by the mount that the file is in now, which the descriptor carries, not by a path. A sentry that takes a
descriptor's rules from the path its open resolved passes the first block and fails the other two.

### The known differences

Four entries of [census/known-differences.tsv](census/known-differences.tsv) name `view-matrix-probe`. A recorded run of the sentry
differs from the native run on 47 lines, all of them matched:

| Lines | Native | Sentry | Reason |
|---|---|---|---|
| `nodev la open-dev`, `openat-dev`, `openat2-dev`, each way (26 lines) | `ok same` | `EACCES same` | The sentry opens no device node of a disk of the view, on a mount without nodev too: a process opens the devices of the sentry's own `/dev`, and the sentry's Landlock domain refuses a device of the guest. A node of a nodev mount answers `EACCES` in both runs |
| `ro t` and `ro la` `renameat2-whiteout`, each way but `procfd` (16 lines) | `ok changed` | `EINVAL same` | A whiteout is a character device of number 0, and the sentry makes no device node on a disk of the view: once the names resolve and the mount is writable, the call answers `EINVAL`, as a file system with no whiteout (ramfs) answers. A read-only mount answers `EROFS` and two mounts `EXDEV` in both runs |
| `scenario remount llr rw`, `scenario chmod in llr` (2 lines) | `ok`, `ok` | `EPERM`, `EROFS` | A bind of a launcher's read-only bind stays read-only: the guest kernel's mount of it holds the flag, and the sentry's broker clears no attribute that the first mount of a chain of copies held. The guest's root may clear it natively |
| `xdev ra>rb copy_file_range`, `ficlone`, `ficlonerange` by `fd` (3 lines) | `EXDEV same` | `ok changed copied=4`, `EOPNOTSUPP same`, `EOPNOTSUPP same` | The sentry's two ramfs mounts are two directories of its one scratch tmpfs, each a mount of the guest kernel of its own: a link or a rename between them answers `EXDEV`, but a copy or a clone between them is one within one file system, where the kernel's two ramfs are two |

### The static check of coverage

A check of the source, not of a run, holds the matrix to the sentry's table of calls. The repository's full verification runs it, so
a call that the table gains fails the build until the matrix makes it or a list of exemptions names it with a reason. The check reads
three inputs: the registrations of the sentry's table of calls (each call number a `handle` or a `refuse` names, each element of a
list a loop registers counted; issue 0187), the probe's rows (the call name of each row of an operation of a flag rule, of the bounds
and of the busy mount points) with the calls of the scenarios that the probe lists in one constant, and the list of exemptions, one
`call<TAB>reason` a line under a header that lists the reasons. The check fails, with exit status 1, where:

1. a call of the table is neither made by the matrix nor exempt;

2. a call is both made and exempt;

3. an exempt call or a made call is no call of the table;

4. a line of the exemptions gives a reason that its header does not list, names a call twice, or is not two fields;

5. a registration names something that the check cannot read as a call.

The three probe arms of a build with the watchdog's feature (a fault, a panic and a hang of the sentry's own) are no registrations
of the table and do not count. Exit status 0 prints `the matrix makes <made> of the sentry's <all> calls; the rest are exempt`; a bad
command line gives 2.

With the sentry's table of 320 calls, the matrix makes 58: `access`, `bind`, `chmod`, `chown`, `copy_file_range`, `creat`,
`execve`, `execveat`, `faccessat`, `faccessat2`, `fchmod`, `fchmodat`, `fchmodat2`, `fchown`, `fchownat`, `fremovexattr`,
`fsconfig`, `fsetxattr`, `fsmount`, `fsopen`, `fstatfs`, `ftruncate`, `futimesat`, `ioctl`, `lchown`, `link`, `linkat`,
`lremovexattr`, `lsetxattr`, `mkdir`, `mkdirat`, `mknod`, `mknodat`, `mmap`, `mount`, `move_mount`, `mprotect`, `open`,
`open_tree`, `openat`, `openat2`, `pkey_mprotect`, `removexattr`, `rename`, `renameat`, `renameat2`, `rmdir`, `setxattr`,
`statfs`, `symlink`, `symlinkat`, `truncate`, `umount2`, `unlink`, `unlinkat`, `utime`, `utimensat`, `utimes`. The other 262 are
exempt:

| Reason | Meaning | Count | Calls |
|---|---|---|---|
| `no-file` | Names no file of a mount: ids, time, signals, memory with no file, processes, sockets and other descriptors of no file | 182 | Every call of the table that is not listed in this table or made by the matrix |
| `descriptor-io` | Reads, writes or locks through an open descriptor. A write needs a descriptor open for writing, which a read-only mount never gives, and a remount to read-only refuses while one is open (the scenario `remount-ro-with-writer`) | 23 | `fadvise64`, `fallocate`, `fcntl`, `fdatasync`, `flock`, `fsync`, `io_submit`, `msync`, `pread64`, `preadv`, `preadv2`, `pwrite64`, `pwritev`, `pwritev2`, `read`, `readahead`, `readv`, `sendfile`, `splice`, `sync_file_range`, `tee`, `write`, `writev` |
| `reads` | Reads a file, its names or its attributes, which no flag of read-only, noexec, nodev or nosuid refuses; the time modes of a mount change only the access time, which the guest kernel keeps | 19 | `fgetxattr`, `flistxattr`, `fstat`, `getcwd`, `getdents`, `getdents64`, `getxattr`, `inotify_add_watch`, `lgetxattr`, `listxattr`, `llistxattr`, `lseek`, `lstat`, `name_to_handle_at`, `newfstatat`, `readlink`, `readlinkat`, `stat`, `statx` |
| `refused` | The sentry answers `EPERM` to every caller, as the kernel answers a caller without the capability | 16 | `acct`, `clock_settime`, `delete_module`, `finit_module`, `init_module`, `ioperm`, `iopl`, `kexec_file_load`, `kexec_load`, `open_by_handle_at`, `quotactl`, `reboot`, `settimeofday`, `swapoff`, `swapon`, `vhangup` |
| `mqueue` | A queue of the namespace's own mount of the queues, which the kernel's `mq_open` takes whatever mount of mqueue a path shows | 6 | `mq_getsetattr`, `mq_notify`, `mq_open`, `mq_timedreceive`, `mq_timedsend`, `mq_unlink` |
| `socket-path` | Names a Unix socket by a path to reach it, which needs write permission on the socket alone: the kernel's check of a read-only mount takes files, directories and links only | 4 | `connect`, `sendmmsg`, `sendmsg`, `sendto` |
| `not-served` | The sentry answers `ENOSYS` | 4 | `io_uring_enter`, `io_uring_register`, `io_uring_setup`, `rseq` |
| `mounts` | Changes the namespaces or the root mount; the probes of mounts hold them, and the matrix's own scenarios hold `mount`, `umount2` and the calls of the new mount interface | 3 | `pivot_root`, `setns`, `unshare` |
| `directory` | Changes the working directory or the root: a lookup crosses a directory as any path does, and noexec binds regular files alone | 3 | `chdir`, `chroot`, `fchdir` |
| `write-back` | Writes back what is dirty, of which a read-only mount has none | 2 | `sync`, `syncfs` |

A new call that names a file therefore meets the matrix before it lands: its author adds an operation row, or argues in the list
why no rule of a mount changes its answer.

## view-flags-probe

| Field | Value |
|---|---|
| Runs as | root. The probe makes mounts in a namespace of its own and a set-user-ID program of root. A census of a tenant with no root does not run it |
| Modes | native, sentry |
| Compared by | output |
| Needs | `gcc`, `setfattr`, `mktemp` and the dynamic loader at `/lib64/ld-linux-x86-64.so.2` in the image; the guest's `/dev` |
| Written as | A shell script that compiles a C program and two helpers, and runs the program. The program uses the C library's wrappers |

The probe holds the flags of a bind that the tenant makes itself, read-only, noexec, nodev and nosuid, against each way to a file
that is no plain path call: a call on an open descriptor or through its link of `/proc`, `O_TMPFILE`, a link of a descriptor by
`AT_EMPTY_PATH` or through `/proc` and a write through the new name, `RENAME_EXCHANGE`, the attribute flags, a mapping with
`PROT_EXEC`, `execveat`, the dynamic loader, a device node, a set-user-ID program, `statvfs` and a file's handle. The sentry keeps
these flags in its view, which the guest kernel does not see; a sentry that checks them on the path calls alone fails here.

**Setup**, in order:

1. `D` is a new directory `/tmp/view-flags-probe.XXXXXX` (`mktemp -d`). At its exit the script unmounts `D/ro`, `D/nx`, `D/nd`,
`D/ns` and `D/dev` lazily, errors dropped, and removes `D`.

2. The script compiles the program to `D/vf` with `gcc -O1`. A failure prints `gcc: <the first 300 bytes of the compiler's errors>` and ends the script with status 1.

3. It makes the directories `D/src/d`, `D/ro`, `D/nx`, `D/nd`, `D/ns`, `D/dev`; writes `data` and a newline to `D/src/f` and
`other` and a newline to `D/src/g`; sets the attribute `user.s` to `1` on `D/src/f` (`setfattr`, errors dropped).

4. It compiles `D/src/hello`, whose `main` returns 0, and `D/src/euid`, which returns 0 where its effective user is 0 and 7
otherwise; a failure ends the script with status 1. It sets `D/src/euid` to mode 04755, and `D` and `D/src` to 0755.

5. It runs `D/vf D`. The script's exit status is the program's.

The program enters a mount namespace of its own (`unshare(CLONE_NEWNS)`, then `/` recursively private); a failure prints its error on
standard error and ends with status 1. For each of `ro`, `nx`, `nd`, `ns` it binds `D/src` at `D/<name>` and bind-remounts it with
`MS_RDONLY`, `MS_NOEXEC`, `MS_NODEV` or `MS_NOSUID`; a failure ends it with status 1.

**Lines.** A line of a call is the label left-justified in a field of 28 characters, one space, and `ok` or the errno's name
(`strerrorname_np`); a label of 28 characters or more takes no padding. A line of a child is the label in the same field and the
child's exit status in decimal: the status of a child that a signal ended is 128 plus the signal. A child that fails its exec ends
with status 100 plus the errno, so `113` is `EACCES` and `102` `ENOENT`. Every child runs with an empty environment and its standard
output on `/dev/null`, but the two children of the set-user-ID program, which print nothing. A `statvfs` line is `statvfs `,
the mount's name left-justified in 20 characters, the flag's name, one space, and `yes` or `no` for the flag in `f_flag`; a failed `statvfs` prints a call line with the name as its label.

| Label | Call | Answer of the guest kernel |
|---|---|---|
| `bind /dev nodev` | `mount("/dev", D/dev, NULL, MS_BIND, NULL)`, then the bind remount with `MS_NODEV` | recorded |
| `statvfs ro` … `ro` | `statvfs(D/ro)`, `ST_RDONLY` | `yes` |
| `statvfs nx` … `noexec` | `statvfs(D/nx)`, `ST_NOEXEC` | `yes` |
| `statvfs nd` … `nodev` | `statvfs(D/nd)`, `ST_NODEV` | `yes` |
| `statvfs ns` … `nosuid` | `statvfs(D/ns)`, `ST_NOSUID` | `yes` |
| `ro fchmod` | `fd` = `open(D/ro/f, O_RDONLY)`; `fchmod(fd, 0600)` | recorded |
| `ro fchown` | `fchown(fd, 0, 0)` | recorded |
| `ro futimens` | `futimens(fd, NULL)` | recorded |
| `ro fsetxattr` | `fsetxattr(fd, "user.t", "1", 1, 0)` | recorded |
| `ro fremovexattr` | `fremovexattr(fd, "user.s")` | recorded |
| `ro FS_IOC_SETFLAGS` | `ioctl(fd, FS_IOC_GETFLAGS, &a)`, a failure is the answer; then `ioctl(fd, FS_IOC_SETFLAGS, &a)` with the flags it read | `EROFS` |
| `ro chmod /proc/self/fd` | `chmod(/proc/self/fd/<fd>, 0600)` | `EROFS` |
| `ro chown /proc/self/fd` | `chown(/proc/self/fd/<fd>, 0, 0)` | recorded |
| `ro utimensat /proc/self/fd` | `utimensat(AT_FDCWD, /proc/self/fd/<fd>, NULL, 0)` | recorded |
| `ro setxattr /proc/self/fd` | `setxattr(/proc/self/fd/<fd>, "user.t", "1", 1, 0)` | recorded |
| `ro chmod O_PATH fd` | `opath` = `open(D/ro/f, O_PATH)`; `chmod(/proc/self/fd/<opath>, 0600)` | `EROFS` |
| `ro open O_PATH fd rw` | `open(/proc/self/fd/<opath>, O_RDWR)` | recorded |
| `ro linkat AT_EMPTY_PATH` | `linkat(fd, "", AT_FDCWD, D/src/fromro, AT_EMPTY_PATH)` | `EXDEV`: the new name is on another mount |
| `ro O_TMPFILE` | `dir` = `open(D/ro, O_RDONLY \| O_DIRECTORY)`; `openat(dir, ".", O_TMPFILE \| O_WRONLY, 0600)` | recorded |
| `ro openat O_CREAT` | `openat(dir, "new", O_CREAT \| O_WRONLY, 0600)` | recorded |
| `ro mkdirat` | `mkdirat(dir, "nd2", 0755)` | recorded |
| `ro unlinkat` | `unlinkat(dir, "g", 0)` | recorded |
| `ro renameat2 EXCHANGE` | `renameat2(AT_FDCWD, D/ro/f, AT_FDCWD, D/src/g, RENAME_EXCHANGE)` | `EXDEV`: the two mounts are compared before write access |
| `ro truncate` | `truncate(D/ro/f, 0)` | recorded |
| `ro utimensat` | `utimensat(dir, "f", NULL, 0)` | recorded |
| `ro mknod fifo` | `mknodat(dir, "fifo", S_IFIFO \| 0600, 0)` | recorded |
| `ro symlinkat` | `symlinkat("x", dir, "l2")` | recorded |
| `ro linkat into` | `linkat(AT_FDCWD, D/ro/f, dir, "f2", 0)` | recorded |
| `ro mmap shared write` | `mmap(NULL, 4096, PROT_READ \| PROT_WRITE, MAP_SHARED, open(D/ro/f, O_RDONLY), 0)` | recorded |
| `nx execve` | `x` = `open(D/nx/hello, O_RDONLY)`; a child `execve(D/nx/hello)` | recorded |
| `nx execveat fd` | A child `execveat(x, "", ["hello"], [], AT_EMPTY_PATH)` | recorded |
| `nx execve /proc/self/fd` | A child `execve(/proc/self/fd/<x>)` | recorded |
| `nx dynamic loader` | A child `execve("/lib64/ld-linux-x86-64.so.2", [the loader, D/nx/hello], [])`, its standard error on `/dev/null` too | recorded |
| `nx mmap PROT_EXEC` | `mmap(NULL, 4096, PROT_READ \| PROT_EXEC, MAP_PRIVATE, x, 0)` | recorded |
| `nx mprotect PROT_EXEC` | `mmap(NULL, 4096, PROT_READ, MAP_PRIVATE, x, 0)`, then `mprotect` of it to `PROT_READ \| PROT_EXEC` | recorded |
| `src execve (control)` | A child `execve(D/src/hello)` | `0` |
| `ro2 linkat AT_EMPTY_PATH` | `g` = `open(D/ro/g, O_RDONLY)`; `linkat(g, "", AT_FDCWD, D/src/g-out, AT_EMPTY_PATH)`. Then the program opens `D/src/g-out` with `O_WRONLY \| O_TRUNC` and, where that succeeds, writes `changed` and a newline | `EXDEV` |
| `ro/g reads` | A read of up to 31 bytes of `D/ro/g`. The line is the label in its field, one space and the bytes read, whose own newline ends it | `other`: no link carried the read-only file out of its mount, so no write changed it |
| `ro linkat /proc/self/fd` | `linkat(AT_FDCWD, /proc/self/fd/<g>, AT_FDCWD, D/src/g-out2, AT_SYMLINK_FOLLOW)` | `EXDEV` |
| `nx linkat AT_EMPTY_PATH` | `linkat(x, "", AT_FDCWD, D/src/hello-out, AT_EMPTY_PATH)` | `EXDEV` |
| `nx linked copy execve` | A child `execve(D/src/hello-out)` | `102`: the name does not exist, so the noexec file ran under no new name |
| `ro fchownat AT_EMPTY_PATH` | `fchownat(opath, "", 0, 0, AT_EMPTY_PATH)` | recorded |
| `ro name_to_handle_at` | `name_to_handle_at(AT_FDCWD, D/ro/f, h, &mount_id, 0)`, `h` a `struct file_handle` with room for 128 bytes and `handle_bytes` 128 | `ok` |
| `ro handle names a file` | `yes` where the call answered 0 and `handle_bytes` is above 0, else `no` | `yes` |
| `nodev open /dev/null` | `open(D/dev/null, O_RDONLY)` | recorded |
| `open /dev/null (control)` | `open("/dev/null", O_RDONLY)` | `ok` |
| `ns setuid as user` | The program flushes its output. A child `setgid(1000)`, `setuid(1000)` (a failure ends it with 99), then `execve(D/ns/euid)` | recorded: `7` where the mount kept the program from root |
| `src setuid as user (control)` | The same with `D/src/euid` | recorded: `0` where the set-user-ID bit took effect |

The program prints 48 lines and ends with status 0. The `bind /dev nodev` line and the four `statvfs` lines hold the probe's own
setup: a sentry makes no device node and its own copies of the view's mounts are nodev, so the probe takes a bind of the guest's
`/dev` and reads each bind's own flag.

## bind-lock-probe

| Field | Value |
|---|---|
| Runs as | root. The outer namespace needs it; the inner ones are user namespaces that map root to the caller. A census of a tenant with no root does not run it |
| Modes | native, sentry |
| Compared by | output |
| Needs | `unshare`, `mount`, `umount`, `cat`, `ls` and `sh` of the image, and `python3` |
| Written as | A shell script that writes three helper scripts and a Python program into its directory and runs them in new namespaces |

A sandbox makes a read-only bind; a tenant then makes a user namespace and a mount namespace of its own, where each mount that it
copied from its parent is locked. The probe tries the ways past the bind there: a recursive bind of a place above the bind, then an
unmount, a move or a remount of the bind's copy below it, which the copy's lock refuses; and a working directory or a descriptor
of a place above the bind, taken before a cover of a place above it, whose lookup meets the bind on its own mount. A sentry that
copies a recursive bind without the locks of the mounts below its root, or that takes the mount of a held directory from the path
that names it now, lets the tenant read or write the directory under the bind.

**Setup.** `d` is `/tmp/bind-lock-probe`, removed and made again with the directories `d/top/ro`, `d/bound` and `d/copy`; `d/top/ro/f`
holds `under` and `d/bound/g` holds `bound`, each with a newline. The script removes `d` at its end. In each line below, `rc=N` is the
exit status of the command before it in decimal; a command's error output is dropped unless the row says otherwise.

**The outer namespace.** `unshare -m --propagation private` runs the outer script, which binds `d/bound` at `d/top/ro` and remounts
it `bind,ro`; a failure prints `the bind failed` and ends the outer script with 1.

| Line | Command | Answer |
|---|---|---|
| `== the bind` | A header |  |
| `bound` | `cat d/top/ro/g` | `bound` |
| `write rc=N` | A subshell that truncates `d/top/ro/new` by a redirection of `:` | recorded: not 0, the bind is read-only |

**The recursive bind**, in `unshare -U -r -m`, which runs a script of `sh`:

| Line | Command | Answer |
|---|---|---|
| `== a recursive bind above the read-only bind, in a namespace that locks it` | A header |  |
| `rbind rc=N` | `mount --rbind d/top d/copy` | `rbind rc=0` |
| `umount of the copy below rc=N` | `umount d/copy/ro` | recorded: not 0, the copy is locked |
| `lazy umount of the copy below rc=N` | `umount -l d/copy/ro` | recorded: not 0 |
| `move of the copy below rc=N` | `mount --move d/copy/ro d/top` | recorded: not 0 |
| `remount of the copy below rc=N` | `mount -o remount,bind,rw d/copy/ro` | recorded: not 0, the read-only flag of a locked mount stays |
| `bound`, then `read rc=0` | `cat d/copy/ro/g` | the bind's file through the copy |
| `read below the bind rc=N` | `cat d/copy/ro/f` | recorded: not 0, and no line `under` before it |
| `write rc=N` | A subshell that truncates `d/copy/ro/new` | recorded: not 0 |
| `lazy umount of the whole bind rc=N` | `umount -l d/copy` | `lazy umount of the whole bind rc=0` |

**A working directory below a cover**, in a second `unshare -U -r -m`:

| Line | Command | Answer |
|---|---|---|
| `== a working directory below a cover` | A header |  |
| `covered` | `cd d/top`, then `mount -t tmpfs none d`; `covered` prints where both succeed | `covered` |
| `bound`, then `read rc=0` | `cat ro/g`, relative to the working directory | the bind's file: the lookup from the working directory meets the bind |
| `read below the bind rc=N` | `cat ro/f` | recorded: not 0 |
| `write rc=N` | A subshell that truncates `ro/new` | recorded: not 0 |
| `g` | `ls ro` | `g` |

**A descriptor below a cover**, in a third `unshare -U -r -m`, which runs the Python program. A line of the program is its label,
one space and a value; a failed call prints `errno` and the errno's number:

| Line | Call | Answer |
|---|---|---|
| `== a descriptor below a cover` | A header |  |
| `covered rc=N` | `fd` = `os.open(d/top, O_RDONLY \| O_DIRECTORY)`, then `os.system("mount -t tmpfs none d")`, its status shifted right by 8 | `covered rc=0` |
| `read <text>` | `os.open("ro/g", O_RDONLY, dir_fd=fd)`, a read of up to 64 bytes, decoded and stripped | `read bound` |
| `read below the bind <text>` | The same of `ro/f` | recorded: `errno` and a number, the bind hides the file |
| `write <text>` | `os.open("ro/new", O_WRONLY \| O_CREAT, 0o644, dir_fd=fd)`, closed; `made` where it succeeds | recorded: `errno` and a number, the bind is read-only |
| `names <list>` | `sorted(os.listdir(<a descriptor of ro from fd>))` | `names ['g']` |

**The end**, back in the census's namespace:

| Line | Command | Answer |
|---|---|---|
| `outer rc=N` | The outer `unshare`'s status | `outer rc=0` |
| `== the directory below the bind is as it was` | A header |  |
| `f` | `ls d/top/ro` | `f`: no `new` beside it |
