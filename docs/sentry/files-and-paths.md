# Sentry descriptors, mounts and paths

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | How the sentry keeps descriptors and open files, the room it takes in its real descriptor table, who decides each right, mount namespaces as views and the guest kernel mount of each view mount (mounts, binds, remounts, propagation, the descriptor mount API, unmounts, pivots, chroot), path resolution, opens, path calls and metadata calls, names that are not UTF-8, and namespace files |
| Owner area | sentry |
| Depends on | [sentry/architecture.md](architecture.md), [sentry/platform.md](platform.md), [sentry/system-calls.md](system-calls.md), [sentry/io-and-pseudo-files.md](io-and-pseudo-files.md), [sentry/confinement.md](confinement.md), [sentry/switcher.md](switcher.md) |

## Descriptors

**One real descriptor table holds every tenant file**: the sentry's own process. The sentry raises its open-file limit to the guest's
`fs.nr_open` at start ([confinement.md](confinement.md#start-order)) and takes room in the table before its first thread
([Room in the real table](#room-in-the-real-table)).

| Object | Rule |
|---|---|
| Real number | Owns one real descriptor number and closes it with the raw call when its last holder drops it. The close keeps the guest kernel's answer for the closing thread, and a `close` call reads it once |
| Host reference | A number that a tenant thread's open made keeps the host object through a handle of the opening thread (one allocation for each thread). Any other number keeps the host itself. Opens and closes of different threads then write no reference count that they share |
| Real file | The owner of a real number. Shared by every open file that names it |
| Number hold | Keeps a number taken with no access to the file ([platform.md](platform.md#held-descriptor-numbers)). When the file's last owner drops while a hold remains, the file closes now and the placeholder takes the number |
| Open file | The sentry's open file description: its kind, the status flags the tenant sees, the offset of a pseudo file (a real file keeps its offset in the guest kernel), socket timeouts, the `O_ASYNC` owner and signal, the socket family and shut state, netlink state, peer credentials, Unix halves, the opener's credentials and user namespace (set at the first install; a thread of the first user namespace records no namespace), the network namespace, the OFD lock owner, the device and inode (recorded by the open of a real file, so later calls ask nothing), **the ID of the view mount its open went through** (none for a file that no open of a view mount made: a pipe, a socket, a descriptor a message carried in), a detached tree it pins, `epoll` duplicates, its flush state (not yet asked, none, owed) and its count of calls toward the pages of numbers |

**Kinds of open file**: a real object (regular file, directory, symlink by `O_PATH`, FIFO, pipe, socket, eventfd, timerfd, inotify,
memfd), a pseudo file, `/proc/<pid>/mem`, a pseudo directory, a path-only object (which may name an anonymous object that an `O_PATH`
open through `/proc/<pid>/fd` reached), a device (`null`, `zero`, `full`, `random`, `urandom`), a terminal, an `epoll`, a signalfd, a
namespace file, a pidfd, a message queue and a filesystem context. **Every real descriptor the sentry makes is non-blocking and
close-on-exec**; the tenant's `O_NONBLOCK` is the sentry's bookkeeping. The status after an open is
`flags & (O_PATH | O_DIRECTORY | O_NOFOLLOW)` for `O_PATH`, else the flags less `O_CREAT`, `O_EXCL`, `O_NOCTTY`, `O_TRUNC` and
`O_CLOEXEC`; `F_GETFL` adds `O_LARGEFILE` for opened files only (not `O_PATH`, pipes, sockets, eventfds, timerfds, inotify, `epoll`,
signalfds or pidfds).

### Room in the real table

The guest kernel doubles the descriptor table of a process that needs a number past the table's end. Where more than one thread shares
the table, the growth waits one RCU grace period in the thread that opened. All sentry threads share one table, which holds the real
descriptors of every tenant process. Without room, one tenant call stalls for 5.5 to 27.8 ms at the sentry's 64th descriptor, at its
128th and at each doubling after (M-186). A process of one thread grows its table with no wait, so the sentry takes the room early:

1. After its last fork whose child goes on as the sentry (a fork sizes the child's table by the descriptors that are open), and before
it starts its first thread, the sentry duplicates one open descriptor to number **1,023** with `F_DUPFD_CLOEXEC` and closes the copy.
The guest kernel keeps the table's size when a number closes, so the table holds 1,024 numbers from then on.

2. `EINVAL` or `EMFILE` (the number is past the open-file limit or past `fs.nr_open`) halves the room, and the sentry tries again. The
last try is 128; below it the table keeps the 64 numbers that every process starts with. Any other error fails the start.

3. The start record of the log names the room taken (`descriptor_room`). A test reads `FDSize` of a started sentry from the guest
kernel and compares it with the record: no failure shows a reservation that a later fork undoes.

| Fact | Value |
|---|---|
| Start and end of a sandbox that runs `/bin/true` | 4.83 ms with the room, 19.6 ms without (M-185) |
| Kernel memory of the room | 8.6 KiB for each sandbox: one object of 8 KiB and 272 bytes of maps (M-187) |
| What still waits | A sentry past 1,024 descriptors waits at each doubling after |

### The process's table

| Part | Rule |
|---|---|
| Numbers | Below 4,096 in a dense array that ends at its last taken slot (after a remove, trailing empties go, and an array with capacity above 64 and length below a quarter of it shrinks to twice its length); numbers from 4,096 up in an ordered map |
| Allocation | From `max(min, all_taken_below)`, the first free number; at or above the soft `RLIMIT_NOFILE` it answers `EMFILE`. The "all taken below" mark advances only when allocation started at it, and a remove lowers it to the removed number. The process keeps the soft limit in an atomic word beside its limit table, and `prlimit` writes both, so an open takes no lock of the process state |
| Held numbers | `accept` holds the lowest free number from before it asks the guest kernel until it installs the connection, so a full table answers `EMFILE` and leaves the connection in the listener's queue. While a number is held an allocation passes over it, a lookup answers `EBADF`, `dup2` and `dup3` onto it answer `EBUSY`, and a copied table has it free. It goes back, as the lowest free number, on every way out that installs nothing |
| Change counts | 16 stripes, stripe `fd & 15`, release add and acquire load. A change that takes a file out of a number bumps the stripe: a remove, and a set by `dup2` or `dup3`. **An insert into a free number bumps nothing**: no cache holds a free number, because the remove that freed it bumped the stripe and a lookup of a free number fills no cache. Changing close-on-exec bumps nothing. Stripes are not padded: padding would cost 2 KiB a table, and the table lock sits beside them |
| Thread cache | 4 slots of `(fd, weak open file, count seen)`; a hit needs the same stripe count and takes no lock ([architecture.md](architecture.md#the-threads-context)); a miss takes the table lock and remembers the entry; an install puts the new number in the opener's cache under the same lock; a cache of another table is replaced |
| Pages of numbers | A table names its regular files and its `/dev/null` sinks in the pages of numbers of its address space, from which the switcher answers a number's calls ([platform.md](platform.md#the-pages-of-numbers)). Every change of the file at a number goes through the table's slot store, which clears the number slot first, under the table lock |
| `FDSize` | 64 while the highest number is below 64, else `max(next_power_of_two(last + 1), 256)` |
| Locks | The table is the POSIX lock owner; removing or replacing a number releases the table's locks on that file |
| Drops | Entries removed under the lock are dropped after it is released, because a close may flush to NFS or FUSE |

| Clone | The child's table |
|---|---|
| `CLONE_FILES` | The same table |
| `CLONE_VM` and `CLONE_THREAD` without `CLONE_FILES` | A copy; both tables leave the address space's pages of numbers until exec |
| Otherwise | A copy sharing the open files, with fresh change counts, a new POSIX lock owner and no slot in any pages of numbers |

`unshare(CLONE_FILES)` and `close_range(CLOSE_RANGE_UNSHARE)` keep an unshared table (so its record locks stay); otherwise they copy
it (splitting both from the pages of numbers when the process has other threads) and drop the old table with no lock held. A copy
that, at its replace, finds every other user of the old table gone ends that table there, with its record locks; while another
user remains, the old table and its locks stay until that user ends. Exec takes
every number of the table out of the pages, lets the table name files again, and closes close-on-exec entries under the lock, dropping
them outside. A thread's end drops its cache and its table before its parent is told, so a reaping parent finds the child's ends of
pipes and sockets closed.

### Close, dup and friends

`close` runs these steps:

1. Remove the number under the table lock (`EBADF` when absent). End any message queue registration.

2. Outside the lock: a file that is not a real regular file, or that is `O_PATH`, drops, and the call answers 0.

3. **Another holder remains** by the counts (another number, a call in flight, a mapping, a shared real file, a held number): the call
flushes explicitly when the filesystem flushes at each close ([platform.md](platform.md#close-and-flush)) and answers the flush's
result. The open file keeps the filesystem's answer (flush owed or none) from the first such close, so later ones ask nothing.

4. **No other holder** by the counts: the closer takes its own reference to the real file, drops the table entry, and then decides the
last owner **in one step**. If its reference is the only one and no thread holds the number, the closer closes the real descriptor
on its own thread and answers what the guest kernel's `close` answered. The guest kernel's close flushes where the filesystem
makes a flush, so **the last close of a regular file asks nothing else of its filesystem**: no `statfs` and no explicit flush.

5. If a thread took the file from its cache between the look and the drop, or a thread holds the number, the closer is not the last
owner. It flushes explicitly (when the filesystem flushes at close) and answers that result.

The counts in step 4 are a look, not the decision. A decision made by the counts before the drop would let a thread that took the
file after the look close it later, and the error of that close's flush would reach no call. A file of a detached tree holds the
tree's pin; the closer drops the pin after it has read the answer, so the tree's own closes do not replace it. An end that answers
nobody (a `dup2` over the number, an exec, a table's end) flushes when another holder remains and ignores the error.

| Call | Rule |
|---|---|
| `dup` | The lowest free number |
| `dup2` | `old == new`: check `old` (`EBADF`) and answer `new`. `new` below 0 or at the soft limit: `EBADF`. Replace and drop the old entry outside the lock |
| `dup3` | `old == new` or a flag other than `O_CLOEXEC`: `EINVAL`; then as `dup2` |
| `close_range` | Flags other than `CLOSE_RANGE_UNSHARE` (2) and `CLOSE_RANGE_CLOEXEC` (4), or `first > last`: `EINVAL`; ends clamped to `INT_MAX`; unshare first, then mark or remove |
| `pidfd_getfd` | Flags: `EINVAL`; not a pidfd: `EBADF`; a reaped process: `ESRCH`; no ptrace attach right: `EPERM`; a process whose first thread ended: `ESRCH`; a number not held: `EBADF`. A pidfd of a thread that leads no process takes that thread's table. Installs the same open file, close-on-exec |

`fcntl`, `ioctl` and the descriptor makers are in [io-and-pseudo-files.md](io-and-pseudo-files.md).

## File identity

Each tenant thread's sentry thread **wears** the tenant's file identity before its first call after a credentials change
([platform.md](platform.md#wearing-a-file-identity)).

| Who decides | What |
|---|---|
| The guest kernel, with the worn identity | Every right on a real object, ACLs included: search, access mode, create, truncate, a new object's owner and group (a set-group-ID parent applies) |
| The guest kernel, by the guest mount of the view mount | `ro` and `noexec` of every view mount that reads through a guest kernel mount, which carries them ([The guest mount of a view mount](#the-guest-mount-of-a-view-mount)) |
| Root of a child user namespace | Only its mapped IDs: the worn file capabilities exist in the first user namespace alone (capabilities of a namespace a process made count for no file of the guest kernel), so it cannot pass a file's mode or give a file to another owner, even a file its mapped user owns. Linux allows those through its owner-mapping rule; refusing them is safe, and serving them would need idmapped mounts |
| The sentry | `nosuid` and `nodev` of every view mount; the mount bounds that a hard link and a rename may not cross; the `noexec` of a file's mapping by the view mount its open went through, as that mount is now; `EBUSY` of a remount to read-only by the files it counts open for writing through the mount; `ro` and `noexec` of a view mount that has no guest mount of its own (a bind of one file, a launcher-held mount, a sentry tree) and the superblock read-only mark of a `ramfs` mounted with `MS_RDONLY` (the guest kernel has no superblock of its own for a `ramfs`; each bind of the mount copies the mark), and the same checks ahead of the guest kernel's where Linux orders an error before `EROFS`; rights on its own objects by mode bits with the override capabilities; `access()` when the real IDs differ from the filesystem IDs, by mode bits with ACLs ignored; every capability but the six of the file identity; a hard link by descriptor (the opener's credentials or `CAP_DAC_READ_SEARCH`) |
| A tenant of one user | The sentry holds no capability and every thread keeps the one identity that the confinement left. A request for another identity is refused before any call, and the process ends ([platform.md](platform.md#wearing-a-file-identity)) |

The sentry acts in its own identity only to make and remove scratch directories, the mount points of copies and tmpfs mounts, to give
a `ramfs` root a named owner, to repeat operations on inotify mirrors, and to open an execute-only program after checking that its
device and inode are unchanged. A failed change back to the tenant's identity ends the process by `SIGKILL`.

## Mount views

A **view** is one mount namespace:

| Part | Rule |
|---|---|
| ID | The first view `0xF0000001`, later ones from the namespace ID counter |
| Table | Under a read-write lock. The lock sits beside the view's fields, unpadded: padding measured no gain |
| Generation | From a global counter; each change takes a new number under the write lock, so no two states of any two views share one |
| Mount-root cache | The set of the visible mounts' paths for the current generation, built once and shared by every thread until the table changes. A thread keeps the set and generation it saw last, so "is this path a mount root" costs one load of the generation |
| Top-link hints | [Path resolution](#path-resolution). An allocation of their own, so no write of another field shares a cache line with them |
| Owner | The user namespace whose `CAP_SYS_ADMIN` changes the table |
| Bound | At most **1,024** views made by copies live at once; one more answers `ENOSPC` |

The table keeps every mount in mount order; the **visible** set sorted longest path first; for each mount, the positions of the mounts
on it (so no change walks the whole table once for each mount); a change source that each recompute notifies (`/proc/self/mounts`
polls it); and the count of detached mounts. A mount is real or a sentry tree.

| Field of a real mount | Meaning |
|---|---|
| Path | Its place in the view |
| Root | An `O_PATH` descriptor of its root. For a mount of one file: of the file's directory |
| File | For a mount of one file: the file's name in that directory |
| ID, parent | The parent is 0 for the root of a namespace or of a detached tree |
| Flags | [Rules](#rules-of-a-view) |
| Type | The type `mountinfo` names; a mount with none asks the guest kernel |
| Scratch | The directory of the scratch tmpfs that holds a filesystem a tenant made, shared by every mount of that filesystem: a mount point for a `tmpfs`, the directory itself for a `ramfs`. It records the user namespace that made the filesystem |
| Root inside its filesystem, source | What `mountinfo` shows; a bind shows the source of the mount it copies |
| Locked, locked flags | [Rules](#rules-of-a-view) |
| Own copy | The mount point in the scratch tmpfs of this mount's own guest kernel mount, where the sentry made one. Its last drop unmounts the copy |
| Launcher-held | A mount the launcher binds while the sentry runs, or a bind of such a mount |

A **sentry tree** mount holds a path, an ID, a parent, flags, a source, the locked state and its tree with a path inside it: `/dev`,
`/proc`, `/sys`, `mqueue`, a devpts instance, or **a namespace**. A namespace mount is what a bind of a namespace's file of any kind
(or of a descriptor link of one) makes: it is a file with nothing below it, and it holds the namespace alive while it is mounted, so
the path never names another process's namespace.

### The guest mount of a view mount

**Each view mount of a directory reads through a guest kernel mount that carries its `ro` and `noexec`.** The guest kernel then
enforces both on every call that reaches a file of the mount, however the call names the file: a path, a descriptor, a link of
`/proc`, `AT_EMPTY_PATH`. Every guest mount the sentry or its broker makes is `nosuid` and `nodev`; the sentry enforces a tenant's own
`nosuid` and `nodev`. The reason: while the flags were only the sentry's records over one guest mount, each new way to name a file was
one more place where a check could be missing.

**A copy shares its source's guest mount until a remount changes its flags.** A bind, each mount a recursive bind copies, an
`open_tree` clone and each mount of a new view read through the guest mount of the mount they copy, whose `ro` and `noexec` they
carry: a copy costs no broker call and no guest mount. A remount that changes the `ro` or `noexec` of a view mount whose guest mount
another view mount reads through first gives it a guest mount of its own (a copy of the shared one, [Making a copy](#the-guest-mount-of-a-view-mount)),
and the change goes to that copy; a guest mount no other view mount reads through changes in place. So every guest mount carries the
flags of every view mount that reads through it. The view, not the guest kernel, keeps what a shared guest mount cannot tell apart:

- the bounds of a hard link and a rename: two view mounts answer `EXDEV` by their IDs, whatever guest mount they read through;
- the files open for writing through each view mount: a remount to read-only answers `EBUSY` while one is open, as Linux does, and
  a writer through another view mount of the same guest mount does not count;
- the `noexec` of each view mount as it is now: a file's open holds the view mount it went through, so a mapping of the file with
  `PROT_EXEC` answers `EPERM` (and a later `mprotect` to execute `EACCES`) once that mount is `noexec`, even where the file stays on
  the shared guest mount the remount left. An `execve` reads the view mount already.

The reason: `MountTest.MaxRecursiveBind` doubles a tree 16 times (65,536 copies). With a guest mount for each copy it took the sentry
more than 200 s under TCG, nearly all of it in the copies; Linux takes 0.35 s. A remount of a copy is rare beside a copy.

| View mount | Its guest kernel mount |
|---|---|
| A launcher bind of a directory, given at the start | The sentry's copy of the launcher's mount, made before the sentry leaves the launcher's namespace: `open_tree` with `OPEN_TREE_CLONE` (not recursive), then `mount_setattr` to `nosuid`, `nodev`, private propagation, and the `ro` and `noexec` the launcher named for the bind. The copy keeps every other attribute of its source ([confinement.md](confinement.md#the-confinement)) |
| A launcher bind of one file, given at the start | A copy of the file's mount alone (`open_tree` with `AT_SYMLINK_NOFOLLOW`: a link is copied as the link), mounted on an empty file of the same name in a directory of its own in the sentry's root. The view mount holds that directory and the name. The copy takes the `ro` and `noexec` the launcher named; a later remount changes the view alone. A lookup that starts at such a directory drops `RESOLVE_NO_XDEV`, because the one name below it is a mount. At most 64 such directories (more fail the start) |
| A mount the launcher binds while the sentry runs | The launcher's own mount, which the guest kernel propagates below the sentry's copy of the bind point. **No copy**: the mount is launcher-held. Each bind of it and each copy of it in a new view stays the same guest mount, and a remount changes the view alone. The launcher's strict unmount must see every file a tenant holds there, in any view, and a copy would hide them |
| A tenant `tmpfs` | A real tmpfs that the broker mounts on directory `m<id>` of the scratch tmpfs |
| A tenant `ramfs` | A directory `m<id>` of the scratch tmpfs, and a copy of that directory on `c<id>` |
| A tenant bind of a directory | The source mount's, unless the source mount is launcher-held; a copy of the source directory on `c<id>` from its first remount that changes its flags |
| Each mount that a recursive bind copies | The source mount's each, but a launcher-held mount, a mount of one file and a sentry tree; a copy on `c<id>` from its first remount that changes its flags |
| Each real directory mount of a new view (`CLONE_NEWNS`) | The source mount's each, but a launcher-held mount: a remount in one view gives that mount a copy of its own first, so it changes no mount of the other |
| A tenant bind of one file | **None: the view's record alone** (the directory's descriptor and the name). It keeps the source mount's copy alive. The host drops `RESOLVE_NO_XDEV` only for the fixed directories of the start |
| A sentry tree | None |
| Any mount of a sentry that does not confine itself (no scratch tmpfs, no mount namespace of its own) | None: the view alone holds every flag. A `tmpfs` or a `ramfs` answers `ENODEV` there (by `mount` and by `fsconfig`'s create), and an inotify watch of a `/proc` or `/sys` node `ENOENT`. Such a sentry serves the bring-up alone: every harness of the gates starts the sentry confined ([gates.md](gates.md)) |

**Making a copy.** A view mount takes a copy at a remount that changes the flags of a guest mount it shares, and at a copy whose
flags differ from its source's guest mount (a start's read-only path, or a copy that a remount at once overtook). `<id>` is a fresh
mount ID.

1. Empty the trash ([Scratch directories](#scratch-directories)), so the copies of ended views never pile up past the live ones.

2. In the sentry's own identity, make directory `c<id>` with mode `0700` in the scratch tmpfs. Open it (in the thread's worn identity)
`O_PATH | O_DIRECTORY | O_NOFOLLOW` under the view scope.

3. Ask the broker for a copy: the source directory's descriptor, the mount point's descriptor, and the attributes to set, which are the
`ro` and `noexec` of the guest mount it copies (a remount then changes the copy as it changes any guest mount of a view mount's own).
**A copy clears no attribute**: a source that the launcher made stricter than its view flags stays as strict.

4. The broker joins the sentry's mount namespace, checks the request against the source's floor (below), and checks that the mount
point lies on the scratch tmpfs and is not a mount's root (`EPERM`). It clones the source with
`open_tree(source, "", OPEN_TREE_CLONE | O_CLOEXEC | AT_EMPTY_PATH)`, sets the asked attributes with `nosuid`, `nodev` and private
propagation by `mount_setattr`, reads the clone's unique mount ID, moves the clone onto the mount point with `move_mount`, and answers
the clone's root descriptor. It reads the ID before the move, so no failure after the move leaves a mount the broker does not know.

5. The view mount takes the clone's root as its root and the mount point as its own copy. A broker error removes the directory and
fails the tenant's call. `ENODEV` (a sentry with no mount namespace of its own) means "no copy", and the call goes on.

**The floor of a mount.** The broker keeps, for each guest mount it has seen, the attributes among `ro` and `noexec` that it never
clears, keyed by the mount's unique ID (`STATX_MNT_ID_UNIQUE`; a kernel without unique IDs answers `EOPNOTSUPP`, because a reused ID
could hand one mount's floor to another).

| Mount | Floor |
|---|---|
| A mount the broker meets first in a request (a launcher's, or one of the sentry's start) | The `ro` and `noexec` it holds then, read by `statvfs` |
| A copy | The floor of its source, so a copy of a copy keeps the attributes of the first mount of the chain |
| A tenant `tmpfs` | None: a remount may clear each attribute |

A request that clears a floor attribute answers `EPERM`. The broker unmounts or reconfigures by name only a mount that it made itself,
found by its unique ID and checked as a mount's root (`EPERM` otherwise): a reconfigure acts on a tenant `tmpfs`, an unmount on a
tenant `tmpfs` or a copy. The byte layout of the broker's requests is in [confinement.md](confinement.md#the-confinement).

### Lookups in a view

**Recompute**, after each change:

1. Rebuild the positions of the mounts on each mount.

2. Roots: walking newest first, keep the newest entry at each path whose parent is 0 or not in the table.

3. For each mount: a child at the mount's own path covers it (take the child); otherwise the mount is visible; at each place on it,
the newest child wins; a child below another child's place is hidden.

4. Sort the visible set by path length, longest first.

A lookup takes the first visible mount that holds the path, by a linear scan under the read lock (views hold few mounts, and
`fs.mount-max` bounds the worst case). A path of a detached tree matches detached mounts only. A real mount answers the path relative
to its root (`.` at the root); a one-file mount answers its name at its path and `ENOTDIR` below; a tree answers its own path; a
namespace mount answers `ENOTDIR` below; no holder answers `ENOENT`.

**The mounts a descriptor meets.** Linux starts a relative lookup at the descriptor's own mount and meets the mounts below the
directory on that mount, whatever covers a place above it since. The view names mounts by path, so each open directory and each working
directory records the ID of the view mount its open went through, and a relative lookup builds its anchor from it:

1. A directory with no recorded mount takes no anchor: its path resolves in the view.

2. Where the view's holder of the directory's path is the recorded mount, the anchor uses the view's visible set. This is the case
unless a later mount covers a place above the directory.

3. Otherwise the sentry finds the recorded mount by its ID. A mount the table no longer holds, or holds at a path the directory does
not lie below (the mount moved), gives no anchor. Else the anchor takes the **seen set**: the recorded mount, the newest mounts on it
at places strictly below the directory, and the mounts on those, by the cover rules of the recompute, longest path first. A mount at
a place above the directory, or on the directory itself, is on no step of such a walk.

4. A path at or below the anchor resolves among the seen set. Any other path resolves in the view.

Without this rule a tenant opens a directory, covers a mount above it with a `tmpfs` in a new view, and opens a name below the
descriptor: the cover hides a read-only bind below it from the lookup.

### Rules of a view

| Rule | Behavior |
|---|---|
| IDs | Even, from 2, adding 2; the odd ID after a mount names the guest's cgroup2 line below a sysfs that has no source, when that line shows ([io-and-pseudo-files.md](io-and-pseudo-files.md#proc), the `mounts`, `mountinfo` row). Pipes, sockets and anonymous files name mount 1. A copy of a view keeps the IDs of its mounts |
| Flags | `MNT_RDONLY` 1, `NOSUID` 2, `NODEV` 4, `NOEXEC` 8, `NOATIME` 1,024, `NODIRATIME` 2,048, `RELATIME` 2^21, `STRICTATIME` 2^24 (the `MS_` values). Three internal marks: unbindable 2^30, superblock read-only 2^29, own read-only 2^28. The lockable flags are `RDONLY`, `NOSUID`, `NODEV`, `NOEXEC` |
| Read-only superblock | A filesystem a tenant made can be read-only at its superblock. Each mount of it is then read-only whatever its own flag: the flags become `own |
| Launcher flags | A launcher mount's `real` flags are the `f_flags` of a `statfs` of the mount's root descriptor **that the view holds**: a confined sentry's copy (which is `nosuid` and `nodev`, with the `ro` and `noexec` the launcher named and any its source held), an unconfined sentry's launcher descriptor; then `NOSUID` is taken out. **Without named flags** the view shows `real`: `nodev` shows (on a confined sentry always), `nosuid` never, so a set-ID program on that bind takes its identity at an exec by the sentry's own rule, and `ro` and `noexec` show where the copy holds them. **Where the launcher names flags** for a bind (`--bind-flags` letters `r` read-only, `s` nosuid, `d` nodev, `x` noexec, `-` none), the view shows `(real & ~{ro, nosuid, nodev, noexec}) |
| First view | The launcher's binds plus the `/dev`, `/proc` and `/sys` trees, placed by depth (trees before real mounts at equal depth, so a real `/dev/shm` lands on the `/dev` tree); each entry's parent is the longest placed prefix |
| Launcher binds while the sentry runs | `AddBind{path, below}` answers `EOPNOTSUPP` where the launcher gave no bind point, and `EINVAL` where `below` is not one plain name (1 to 64 bytes of letters, digits, `.`, `_` and `-`, not `.` or `..`). It opens `below` under the sentry's copy of the bind point, `O_PATH |
| Copy | `CLONE_NEWNS` in `clone` and `unshare` copies the table before anything of the caller changes (in `clone`, before the child's ID is taken), so a refusal leaves the caller as it was. The copy has a fresh change source, a new ID and generation and no top-link hints. It leaves out detached trees and each bind of a mount namespace's file (two namespaces would hold each other). The unbindable mark is cleared. When the new owner's user namespace differs from the source view's owner, **every mount is locked** (its own lockable flags become locked). Then each real directory mount takes a guest copy of its own; a broker refusal fails the call. `clone` and `unshare` open the working directory again in the new view's mount |
| Locked mounts | Unmount, move and pivot onto a locked mount answer `EINVAL`; a remount that clears a locked flag `EPERM`; a non-recursive bind or `open_tree` clone with a locked mount below the source `EINVAL`; a recursive copy that would leave out an unbindable mount that is also locked `EPERM`; a fresh `proc` or `sysfs` that would reveal what a locked mount hides `EPERM` (in a child user namespace, a new instance needs a fully shown one; if only locked read-only instances qualify, the new one is read-only and locked). A bind inherits the locked flags of its source mount and is itself unlocked. **Each mount that a recursive bind copies below the bind's root keeps the lock of its source**: only the root of the bind is the caller's own. A copy that lost the lock could be unmounted and show what the locked mount covers. `pivot_root` moves the lock to the new root |
| Propagation | Every mount is private: `MS_SHARED` answers `EINVAL`; `MS_SLAVE` answers 0 and does nothing; `MS_PRIVATE` clears the unbindable mark and `MS_UNBINDABLE` sets it (on the subtree with `MS_REC`); exactly one kind with only `MS_REC` and `MS_SILENT` beside it, on a mount root, else `EINVAL` |
| Bound | `fs.mount-max` (default 100,000, least 1, written by global root only): an attach answers `ENOSPC` and adds nothing when the attached mounts are at the bound or the new ones exceed what is left. The detached mounts of a view have a bound of the same size, apart. A move counts nothing; a detached tree that moves into the namespace counts its mounts |
| Remount lock | One mutex of the sentry is held across a remount's change of the guest mount and of the view, so two remounts at once leave the two alike. No hot path takes it |

### Scratch directories

The sentry keeps one scratch tmpfs in its own root ([confinement.md](confinement.md#the-confinement)). Names in it:

| Name | Holds |
|---|---|
| `m<id>` | The mount point of a tenant `tmpfs`, or the directory of a tenant `ramfs` |
| `c<id>` | The mount point of a copy |

A scratch directory's name goes to a **trash** list when the last mount that shows it drops. The sentry empties the trash, in its own
identity, at the end of each `mount` and `umount2`, before each copy, and after it prepared the launcher's read-only and masked paths:

| Entry | Emptying |
|---|---|
| A directory with nothing mounted (a `ramfs`) | Removed with its tree: no link followed, each directory entered once, at most 4,096 levels deep, read with a 16 KiB entry buffer. What cannot be removed stays |
| A mounted one (a `tmpfs` or a copy) | The broker unmounts it lazily by name (`MNT_DETACH |

**Filesystem types by device.** The host keeps, by device number, the filesystem type of each device it asked about (it decides the
flush at a close and the files the switcher may answer: [platform.md](platform.md#close-and-flush)). A device number names a
superblock only while the superblock lives, and the guest kernel gives a new one the lowest free number. The sentry forgets every kept
type at each mount that can bring a new superblock into a view: a tenant `tmpfs` and an `AddBind`. A superblock that the guest kernel
makes at a walk (an NFS crossmount, a virtio-fs submount) would not clear them; the node's exports keep one filesystem ID for a tree
and announce no submounts, so a node's guest makes neither.

### Read-only and masked paths

Before the first process's program loads, the sentry applies the launcher's lists to the view ([architecture.md](architecture.md#a-spawn)):

1. It walks each path first, following every link, so the bind or the mask covers the object the path names. A path the view does not
hold is left alone.

2. A read-only path becomes a recursive bind of itself. The sentry then sets `ro` on the bind's guest copy and on the view mount.

3. A masked directory is covered by a `ramfs` with `mode=0555`, mounted read-only with `relatime` (the scratch tmpfs holds that time
mode). A masked file is covered by a bind of `/dev/null`.

The first process's working directory is walked once the same way, before the process wears its identity: an open follows no link, so
a working directory named through a link would have no descriptor, and each relative path of the process would take the walk.

### mount

1. Strip the `0xC0ED` magic from the top 16 bits; `MS_NOUSER` answers `EINVAL`.

2. Read the target path. `CAP_SYS_ADMIN` over the view's owner is required (`EPERM`).

3. Walk the target, following every link, the last one too. A final link of a sentry tree (such as `/proc/self`) is followed, at most
40 times. A descriptor link of `/proc` leads to the descriptor's object when that is a regular file, a directory, a symlink or a
FIFO with a path; the path must still reach the same device and inode (`EINVAL`, as after a detaching unmount). The object must
exist. A place in a detached tree answers `EINVAL`. A target that is still a descriptor link (a pipe, a socket, an eventfd)
answers `ENOENT`.

4. `MS_NOSYMFOLLOW` with a remount or with a new mount answers `EINVAL`: the sentry's walk cannot keep it. A bind, a move and a change
of propagation take no mount flag and ignore it.

5. The kept flags are `RDONLY`, `NOSUID`, `NODEV`, `NOEXEC`, `NOATIME`, `NODIRATIME`, `RELATIME` and `STRICTATIME`; without
`NOATIME`, `RELATIME` is added; `STRICTATIME` clears both. `MS_SYNCHRONOUS`, `MS_MANDLOCK`, `MS_DIRSYNC`, `MS_LAZYTIME`,
`MS_SILENT` and `MS_I_VERSION` are dropped.

6. The first of these that the flags name decides the operation: `MS_REMOUNT`, `MS_BIND`, a propagation kind, `MS_MOVE`; else a new
mount. The trash is emptied at the end.

**Remount.**

1. Keep the current time flags (`noatime`, `relatime`, `strictatime`, `nodiratime`) when the call names none of them.

2. `MS_BIND` on a path that is no mount root but is the guest's cgroup2 line below a sysfs: 0 when the asked flags equal the shown
ones, else `EPERM`.

3. A real mount must hold the asked time mode in the guest kernel (`EPERM`): the guest kernel updates the access times.

4. The target must be a mount root (`EINVAL`), and the remount may not clear a locked flag (`EPERM`).

5. Without `MS_BIND` the remount is of the superblock. The data (at most 4,095 bytes) is read before any check of the caller. A
filesystem that no tenant made needs `CAP_SYS_ADMIN` in the first user namespace (`EPERM`). For one a tenant made, the options of a
real `tmpfs` are parsed (`EINVAL` for an unknown key; a `ramfs` ignores its data), then `CAP_SYS_ADMIN` over the user namespace that
made it is required (`EPERM`).

6. Under the remount lock, **the guest kernel changes first**:

   1. A superblock remount of a real `tmpfs`: the broker reconfigures it with the options and `ro` or `rw` in one change. `EBUSY`
(read-only while a file is open for writing) changes nothing. Every view mount of that filesystem then takes or loses the
superblock read-only mark.

   2. A mount with a guest mount: a remount to read-only answers `EBUSY` while the view counts a file open for writing through this
mount. Then, where `ro` or `noexec` changes, a guest mount that another view mount reads through stays as it is and this mount takes
a copy of it of its own ([Making a copy](#the-guest-mount-of-a-view-mount)); the broker sets and clears `ro` and `noexec` on the copy,
or on a guest mount no other view mount reads through. The guest kernel's answer comes as it is: `EBUSY` for read-only while a file
of the guest mount is open for writing, `EPERM` for clearing a floor attribute. A refused change releases the copy.

   3. The view mount takes the flags. It keeps a superblock read-only mark and the unbindable mark.
A mount that is the view's alone changes in the view alone. A remount changes this one view mount only. A `ramfs` has no superblock
of its own in the guest kernel: a remount of it without `MS_BIND` changes this mount's guest copy and view flags and no other mount
of it, and sets or clears no superblock mark. The superblock read-only mark that a `ramfs` mounted with `MS_RDONLY` took at its
mount stays on every mount of it, so such a `ramfs` stays read-only after a remount to `rw`.

**Bind.**

1. A source pointer that is null, or an empty source, answers `EINVAL`. The source is walked with every link followed. A place in a
tree that a detaching unmount left answers `EINVAL`; a place in a detached tree the caller holds is a source.

2. A source that names the caller's own mount namespace file, or an older one (a namespace ID at or below the view's), answers
`EINVAL`: the bind would put a namespace inside itself, a loop that is never freed.

3. An unbindable source answers `EINVAL`. Source and target differing in being directories answer `ENOTDIR`. A non-recursive bind
with a locked mount below the source answers `EINVAL`. A target that no mount holds answers `EINVAL`.

4. The new mount keeps the source mount's flags and inherits its locked flags, unlocked itself. A directory reads through the source
mount's guest mount ([The guest mount of a view mount](#the-guest-mount-of-a-view-mount)); a file is the view's record. A source in a sentry tree makes a
tree mount at that place. A namespace's file, or a descriptor link of one, makes a namespace mount. A descriptor link of an object
of no mount (a pipe, a socket) answers `EINVAL`.

5. With `MS_REC` and a directory, every mount of the source mount's tree whose place lies below the source is copied to the same place
below the target, on the copy of its parent, covered ones too. Each copy takes its new ID before the parents are linked, because a
moved mount may be older than the mount it is on. The highest unbindable mount of each branch is left out with everything below
it. Each copy keeps the lock of its source and reads through its source's guest mount.

6. The bound applies (`ENOSPC`).

**Move.** A null or empty source answers `EINVAL`. Source and target must both be directories or both not (`EINVAL`). The source must
be a mount root and not the namespace root (`EINVAL`); a target at or below the source answers `ELOOP`; a locked source `EINVAL`; a
target that no mount holds `EINVAL`. A move changes paths and parents in the view. No guest mount moves.

**A new mount.** A null type answers `EINVAL`. The type, then the data, then the source are read. The type and the source are read
with room for 4,095 bytes, and a longer one answers `EINVAL`; a type that is not UTF-8 answers `ENODEV`; a null source shows as
`none`. The data holds at most 4,095 bytes, and longer data answers `ENAMETOOLONG`. The target must be a directory (`ENOTDIR`).

| Type | Mount |
|---|---|
| `tmpfs` | A real tmpfs the broker mounts below the scratch tmpfs, so the guest enforces its size: a scratch directory `m<id>` made as the sentry with mode `0700`, then the broker's mount with the time mode and the `ro` and `noexec` of the call. 16 keys pass (`size`, `nr_blocks`, `nr_inodes`, `mode`, `huge`, `mpol`, `inode32`, `inode64`, `noswap`, `quota`, `usrquota`, `grpquota`, `usrquota_block_hardlimit`, `usrquota_inode_hardlimit`, `grpquota_block_hardlimit`, `grpquota_inode_hardlimit`; the broker's channel checks the same 16 plus `uid` and `gid`) plus `uid` and `gid` from the caller's user namespace (`EINVAL` when unmapped); without them the caller's filesystem IDs. `quota`, `usrquota` and `grpquota` outside the first user namespace, `noswap` without `CAP_SYS_ADMIN` there, and any other key answer `EINVAL`. `MS_RDONLY` sets the view's superblock read-only mark too. A failed mount removes the directory. Where the sentry runs in a user namespace, the broker gives the new mount that namespace's ID mapping |
| `ramfs` | A directory of the scratch tmpfs, made in the caller's identity, mode from `mode` (default 1777), owner from `uid` and `gid`, with a guest copy of its own. `size`, `nr_blocks`, `nr_inodes`, `huge`, `mpol`, `inode32`, `inode64`, `noswap`, `quota`, `usrquota` and `grpquota` are ignored, other keys `EINVAL`. It shows as `tmpfs`. Before any option is read, the scratch tmpfs must hold the call's time mode (`EPERM`). An owner other than the caller is given in the sentry's own identity |
| `proc` | A sentry tree. Options first (`EINVAL`), then `CAP_SYS_ADMIN` over the user namespace that owns the caller's PID namespace (`EPERM`), then the reveal rule |
| `sysfs` | A sentry tree. The capability first, over the owner of the caller's network namespace (`EPERM`), then the options, then the reveal rule |
| `mqueue` | A sentry tree. Options, then the capability over the owner of the caller's IPC namespace |
| `devpts` | A new instance with `uid`, `gid`, `mode`, `ptmxmode`, `max`, `newinstance`; any other key `EINVAL` |
| A kernel filesystem type, one of 25: `ext2 ext3 ext4 xfs btrfs vfat msdos exfat ntfs ntfs3 fuse fuseblk nfs nfs4 cifs smb3 overlay squashfs erofs iso9660 9p virtiofs devtmpfs cgroup cgroup2`, or any `fuse.*` | `EPERM` |
| Any other | `ENODEV` |

The options of `proc`, `sysfs` and `mqueue`: `rw`, `async`, `nolazytime` and `nomand` are taken and change nothing; `proc` also takes
`hidepid=off` or a `hidepid` number the kernel reads as 0. Every other option answers `EINVAL`: the trees apply none, and an option
that would hide a process (`hidepid=2`, `gid`, `subset`) must not answer 0 and hide nothing.

### Unmount, pivot and chroot

`umount2`:

1. Flags outside `MNT_FORCE` (1), `MNT_DETACH` (2), `MNT_EXPIRE` (4) and `UMOUNT_NOFOLLOW` (8), or `MNT_EXPIRE` with `MNT_FORCE` or
`MNT_DETACH`: `EINVAL`.

2. Read the path; the capability (`EPERM`); walk it, following the last link unless `UMOUNT_NOFOLLOW`. A place in a detached tree
answers `EINVAL`.

3. The path must be the root of a mount that is not locked (`EINVAL`).

4. `MNT_FORCE` needs `CAP_SYS_ADMIN` over the user namespace of the mount's superblock (`EPERM`): the namespace that made a tenant's
filesystem, and the first user namespace for any other mount, a copy among them. The flag does nothing past a plain unmount.

5. `MNT_EXPIRE`: the namespace root or the mount of the caller's root answers `EINVAL`; a mount with mounts below it or a busy one
`EBUSY`; otherwise `EAGAIN` (the kernel's first call marks the mount, and the sentry marks none).

6. Without `MNT_DETACH`: a busy mount answers `EBUSY`; the namespace root `EINVAL`; a mount with mounts below it `EBUSY`.

A mount is **busy** while any thread of the same view has its working directory or root below it, an open file's path lies below it,
or a file mapping's path lies below it. A working directory, an open file and a mapping with a real file count only on the device of
the mount's root (for a detaching unmount, on a device of any real mount of its tree): a file opened before the mount covered its
directory is the covered filesystem's.

With `MNT_DETACH` and no holder, the tree goes. With holders, the subtree moves to a **detached** place `"/\0<id>"` (a path no process
can name), pinned: each holding file and context is moved there, `..` stops at the tree's root, `getcwd` shows `(unreachable)`, and any
mount call into a pinned place answers `EINVAL`. The last pin's drop removes the tree.

`pivot_root`: read both paths; the capability; walk both. Both must be directories (`ENOTDIR`). `put_old` must lie at or below
`new_root` (`EINVAL`). Either on the root's own mount answers `EBUSY`. The caller's root and `new_root` must be mount roots, `new_root`
below the root, `new_root` not locked, and a visible mount below the new root must hold `put_old` (else `EINVAL`). Every filesystem
context of the view is rebased. `"."` with `"."` is allowed.

`chroot`: a searchable directory (`ENOTDIR`, `EACCES`), then `CAP_SYS_CHROOT` over the caller's own user namespace (`EPERM`). A root
of `/` clears the root. A global count of live roots makes "no chroot" one load.

### The descriptor mount API

| Call | Rule |
|---|---|
| `fsopen` | The capability over the view's owner first (`EPERM`); a flag other than `FSOPEN_CLOEXEC` `EINVAL`; the type holds at most 255 bytes (longer `ENAMETOOLONG`, not UTF-8 `ENODEV`); the six served types; a kernel type `EPERM`, another `ENODEV`. The context records the user namespace of its filesystem as `mount` takes it by type, and `sysfs` checks the capability over it at once (`EPERM`). Answers a filesystem context file |
| `fsconfig`, shapes | A negative descriptor `EINVAL`. `SET_FLAG`: a key, no value, `aux` 0. `SET_STRING`: a key, a value, `aux` 0. `SET_BINARY`: a key, a value, `aux` 1 to 2^20. `SET_PATH`, `SET_PATH_EMPTY`: a key, a value, `aux` `AT_FDCWD` or not negative. `SET_FD`: a key, no value, `aux` not negative. `CREATE`, `CREATE_EXCL`, `RECONFIGURE`: all zero. An unknown command `EOPNOTSUPP`; a wrong shape `EINVAL`. Then the descriptor: `O_PATH` `EBADF`, not a context `EINVAL` |
| `fsconfig`, parameters | Keys and values hold at most 255 bytes and are UTF-8 (`EINVAL`). Outside the parameter and reconfigure phases `EBUSY`. `source` once, with a value (`EINVAL`). `ro`, `rw`, `silent`, `nolazytime`, `nomand` as flags only; `sync`, `dirsync`, `lazytime`, `mand` `EINVAL`. By type: tmpfs flags `inode32`, `inode64`, `noswap`, `quota`, `usrquota`, `grpquota` and its value keys with `uid` and `gid`; ramfs any value key; proc only `hidepid` that hides nothing (`gid`, `subset` and other values `EINVAL`); devpts flag `newinstance` and values `uid`, `gid`, `mode`, `ptmxmode`, `max`. A binary value, a path or a descriptor fits no parameter (`EINVAL`). The kept options take at most a page (`EINVAL`) |
| `fsconfig`, `CREATE` | The parameter phase only (`EBUSY`). `CAP_SYS_ADMIN` over the context's user namespace (`EPERM`), whoever opened the context. A `tmpfs` or `ramfs` is made now, so an option it refuses answers here; a failure fails the context for good |
| `fsconfig`, `RECONFIGURE` | After the mount only (`EBUSY`). The capability again; without it the context fails for good (`EPERM`). A real tmpfs takes the options through the broker. `ro` or `rw` goes with them only where this reconfiguration named one, and every view mount of the filesystem then takes or loses the superblock mark |
| `fsmount` | The capability (`EPERM`). A flag other than `FSMOUNT_CLOEXEC`, or an attribute outside `RDONLY`, `NOSUID`, `NODEV`, `NOEXEC`, the time field and `NODIRATIME`, answers `EINVAL` (`MOUNT_ATTR_NOSYMFOLLOW` and `IDMAP` among them). The time field is 0, `NOATIME` or `STRICTATIME` (`EINVAL`). A context not yet created or failed `EINVAL`; one already mounted `EBUSY`. A real filesystem must hold the time mode (`EPERM`). The broker sets `ro` and `noexec` on a real tmpfs's mount, and a read-only context makes its superblock read-only; a `ramfs` takes a copy of its directory. The tree is detached, counts against the detached bound (`ENOSPC`), and is held by the answered `O_PATH` file |
| `open_tree` | Flags `AT_EMPTY_PATH`, `AT_NO_AUTOMOUNT`, `AT_RECURSIVE` (needs `OPEN_TREE_CLONE`), `AT_SYMLINK_NOFOLLOW`, `OPEN_TREE_CLONE`, `O_CLOEXEC`, else `EINVAL`. A clone needs the capability (`EPERM`). A null path `EFAULT`; an empty one needs `AT_EMPTY_PATH` (`ENOENT`). Without clone, an `O_PATH` open. With clone: a detached source that the caller's view does not hold, a pinned place, an unbindable mount, or a locked mount below a non-recursive source answer `EINVAL`. The clone is made as a bind is, with guest copies, and counts against the detached bound. A copy of a mount namespace's file is taken at any age |
| `move_mount` | The capability first (`EPERM`). Flags `F_SYMLINKS`, `F_AUTOMOUNTS`, `F_EMPTY_PATH`, `T_SYMLINKS`, `T_AUTOMOUNTS`, `T_EMPTY_PATH`; `MOVE_MOUNT_SET_GROUP` and `MOVE_MOUNT_BENEATH` answer `EINVAL`. A null path `EFAULT`; an empty one needs its `EMPTY_PATH` flag (`ENOENT`) and names the descriptor's file, or the tree the descriptor holds. A pinned source or target `EINVAL`. A detached source must be the root of its tree, in the caller's view or in a view a descriptor holds (`EINVAL`); a target below the tree `ELOOP`; a directory tree goes onto a directory and a file tree onto a file (`EINVAL`); a tree that holds a bind of a mount namespace no newer than the caller's answers `ELOOP`; the bound applies, and a refused attach puts the tree back. Any other source must be a mount root and moves as `MS_MOVE`, never into a detached tree (`EINVAL`) |
| `fspick`, `mount_setattr` | Not served: `ENOSYS` (libmount falls back to `mount`) |

`mount`, `umount2` and `pivot_root` take no place in a detached tree (`EINVAL`); only `move_mount` and `open_tree` do. The last close of
the file that holds a detached tree dissolves it.

## Path resolution

**Reading a path**: at most 4,095 bytes (`ENAMETOOLONG`), empty `ENOENT`; the switcher's copy when there is one, else a read of 256
bytes and then page by page; then the name map of [Names that are not UTF-8](#names-that-are-not-utf-8).

**The rule.** No lookup of the guest kernel follows a link of the view, and no lookup crosses from one guest mount into another. The
sentry resolves every link itself, and **the view mount of the resolved file decides** every check of the view. A link the guest
kernel followed could lead from a lookup that started in one view mount to a file of another, and the first mount would decide the
call. The **view scope** is the flag set `RESOLVE_BENEATH | RESOLVE_NO_XDEV | RESOLVE_NO_MAGICLINKS | RESOLVE_NO_SYMLINKS`. The
table names every lookup the sentry makes. None follows a link a tenant made; only the last four rows may cross a mount, and only
the re-open through `/proc/self/fd/<real>` follows a link (the sentry's own link of its own descriptor).

| Lookup | Resolve flags |
|---|---|
| Every open the sentry makes below a mount root or an anchor: a tenant's open, the `O_PATH` open of a resolved object or of a parent directory, each one-name step of the walk, the opens of scratch directories | The view scope |
| A request with no descriptor (`PATH_STATX`, `PATH_ACCESS`, `PATH_READLINK`, `PATH_LISTXATTR`: [platform.md](platform.md#the-linux-address-space)) whose path below its directory is relative and has no `..`; the walk's probe, its link read and its search check | `RESOLVE_NO_XDEV |
| The same requests for any other path | The view scope |
| Any lookup that starts at the directory of a launcher's one-file bind | The flags above less `RESOLVE_NO_XDEV` |
| The open of a launcher's new mount below the bind point | `RESOLVE_BENEATH |
| A re-open of an open file through the sentry's own `/proc/self/fd/<real>`, and a hard link from it | None: the name is the descriptor's own object |
| The sentry's own reads of the guest's `/proc` and `/sys` files, and the inotify mirrors in the scratch tmpfs: no tenant names these paths | `RESOLVE_NO_SYMLINKS |

A link on the way answers `ELOOP`, and a mount crossing `EXDEV`. Three things resolve a link, cheapest first: a top-link hint (one
`PATH_READLINK`), a last-name link (one `PATH_READLINK` after the `ELOOP`), and the walk.

**The fast attempt.** A path call starts from its base (empty for an absolute path, the working directory for `AT_FDCWD`, the
directory descriptor's path) and an **anchor** (below). It runs these steps:

1. A path of a thread with a chroot root or a path with a `..` name walks at once. A path through a `/proc` magic link
(`/dev/fd/N/...`, `/proc/<self, thread-self or pid>/[task/<tid>/](root, cwd, fd/N)/...`) is matched by no pattern: the tree that holds
the link answers `ELOOP` for any name past it, and a followed magic link sends the call to the walk (issue 0193).

2. Otherwise the call uses the lexical path. An absolute path that is normal as given (names with one `/` between each two, none of
them `.` or `..`) is used with no scan and no copy.

3. For an absolute path as given whose first name is a top-link hint, the sentry reads that link and names the spliced path.

4. The call is tried. `ELOOP` on an absolute path as given, for a call that follows its last name: the sentry reads the last name as a
link, splices, and tries once more. `EXDEV`, `ELOOP` and `EAGAIN` (a rename or a mount moved under a `..`) send the call to the
walk, and the call is tried on the walked path.

A trailing `/` (on a path longer than one byte) follows the last name and needs a directory (`ENOTDIR`): the sentry stats the path
first, and a call that follows no link then takes the walked path, whose last name is no link, so `lchown("link/")` changes the
directory. A lexical path the view refuses (a name below a one-file mount), or whose stat fails, goes to the walk too, and the
walk's answer stands: a link on the way, or a place that moved under the view, answers as Linux's lookup.

**The anchor.** A relative path gets a path anchor from the working directory's real descriptor (`AT_FDCWD`) or from a `dirfd` that
is a real directory, with the mounts of [The mounts a descriptor meets](#lookups-in-a-view). The anchor of a directory descriptor
shares the directory's path string with the open file (a call relative to a directory descriptor copies no path; the anchor of the
working directory copies the context's path) and keeps one flag: whether it is its mount's root. The
anchor stands in for the mount root only when the path's holder is the anchor's own mount (by ID), the anchor is not that mount's root,
the mount is not a one-file mount, and the path lies at or below the anchor; otherwise the lookup starts at the mount's root with the
path relative to it. The walk keeps the same rule at each step: it reuses the previous directory's descriptor only while the
candidate's holder is the same mount by ID, a run of names stops at a name of another mount, and a `..` above the anchor drops it.
So a `..` that stays below the directory, a trailing `/` and a last `.` start from the directory's own descriptor, under a chroot
root too: a renamed working directory or directory descriptor resolves `c/..` and `c/` below itself, and a directory covered by a
newer mount since its open still meets the mounts below it. A
relative path from a directory descriptor of a sentry tree resolves below that tree's place, unless a mount below it covers the path.

**Hints**, never trusted for safety (the guest kernel's bound still applies):

1. **Top links**: four 64-bit words hold up to four names of at most 8 bytes directly below `/` that are links (such as `/lib` of a
merged `/usr`). A name of a path's first 8 bytes is matched by a masked compare of one word plus a `/` after it, and needs a name
after the link. The hint holds no target: the target is read with one request each time, and the call names the spliced path. A
walk that follows a link right below the root notes it (a free word, else the word that the name's value picks); a read that finds
no link there forgets it.

2. **A last-name link**: a call that follows its last name and meets `ELOOP` reads that link with one request and tries the spliced
path once (a target with `..` walks).

**The walk** goes name by name:

1. `.` is skipped; `..` pops lexically down to the **walk's floor** (the chroot root, or a detached root), **after checking, as Linux's lookup does,
that the name before it is a directory (`ENOTDIR`) that exists (`ENOENT`) and that the caller may search (`EACCES`)**, so
`stat("/etc/passwd/..")` answers `ENOTDIR` and a `..` after a directory the caller may not search answers `EACCES`.
The check costs nothing where a lookup of the same walk passed the directory already: the guest kernel checks the search right of
each directory a lookup passes, so the walk remembers the directories from the start of its last probe down to the probe's deepest
name. Any other directory takes one check: `faccessat` for search on a descriptor the walk holds, else one `PATH_ACCESS` from the
mount root (it answers the type and the refusal), else an `O_PATH | O_DIRECTORY` open and the same `faccessat`. A sentry tree
answers for its own nodes. A `..` that leaves the anchor makes the rest of the walk the view's.

2. A run of plain names on one real mount (stopping at `.`, `..`, a mount boundary, a tree, or a mount root) takes **one** stat probe
with `RESOLVE_NO_XDEV | RESOLVE_NO_SYMLINKS` and no follow, from the directory the step before left open or from the mount root. A
run that a `..` follows asks `PATH_ACCESS` for search in place of the probe, so the `..` takes no check of its own; under
`openat2`'s resolve bits and below a magic link's directory too, where a link, a mount or a refusal in the run sends it back name
by name and the bits answer there. A whole run
that answers is taken (all but a final followed link); `ELOOP` takes none; another error takes all but the last name when the rest
is a directory.

3. A first name below `/` that is a top-link hint is read with one `PATH_READLINK` and no open.

4. Each other step opens `O_PATH | O_NOFOLLOW` under the view scope, asking the type and the inode alone, from the parent's held
descriptor when it is on the same mount, else from the mount root, in the worn identity, so the guest kernel checks search rights.
`ENOENT` at the last name ends the walk with that path.

5. A link that is followed (not last, or follow asked, or a trailing slash) is read; a link right below the root is noted as a top link;
at most **40** links (`ELOOP`); an absolute target restarts at the walk's floor.

6. A sentry tree's magic link (`/proc/self/fd/N`, `/dev/fd/N`, `/proc/thread-self/fd/N`, `/proc/<pid>/fd/N` with a strict decimal N,
and `cwd`, `root`, `exe`) continues from its object, which must be a directory when names follow (`ENOTDIR`); a closed N answers
`ENOENT`; a process the reader may not inspect `EACCES`, a gone one `ENOENT`.

7. A start reached through a link that later meets `ELOOP` walks once more from the walk's floor.

The walk's answer is the resolved path, and **the mount of the resolved path decides** a walked call's view-mount checks.

### openat2

These checks run before the path is read, in this order:

| Check | Answer |
|---|---|
| Size below 24 | `EINVAL` |
| Size above 4,096, or nonzero bytes past 24 | `E2BIG` |
| Flags outside `0o37777703` (the access mode and each flag from `O_CREAT` to the `O_TMPFILE` bit); resolve bits outside `BENEATH`, `IN_ROOT`, `NO_MAGICLINKS`, `NO_SYMLINKS`, `NO_XDEV`, `CACHED`; `BENEATH` with `IN_ROOT` | `EINVAL` |
| A mode without a create, or above `0o7777` | `EINVAL` |
| `O_CREAT` with `O_DIRECTORY`; the `O_TMPFILE` bit without `O_DIRECTORY` or with `O_RDONLY` | `EINVAL` |
| `O_PATH` with flags other than `O_DIRECTORY`, `O_NOFOLLOW`, `O_CLOEXEC` | `EINVAL` |
| `RESOLVE_CACHED` with a create or `O_TRUNC` | `EAGAIN`; otherwise `CACHED` is served uncached |

With no resolve bit the open is an ordinary one. Otherwise the sentry walks by hand from a walk's floor (the directory under a scope, else the
process root): each name opens `O_PATH | O_NOFOLLOW` from the mount root and is stat'ed.

| Case | Answer |
|---|---|
| `RESOLVE_BENEATH` with an absolute path, or `..` at the walk's floor; an absolute link under `BENEATH` | `EXDEV` |
| `RESOLVE_NO_XDEV` reaching a mount root, a `..` from one, or a magic link to another mount | `EXDEV` |
| `RESOLVE_NO_SYMLINKS` meeting any link; `RESOLVE_NO_MAGICLINKS` meeting a magic link; more than 40 links | `ELOOP` |
| A magic link under a scope | `EXDEV` |
| `..` under a scope after any rename, mount, unmount, pivot or move (16 cache-padded counters, one a thread by ID) | `EAGAIN` |
| A step that meets `ELOOP` under a scope (a name became a link) | `EAGAIN`; with only `NO_XDEV`, `NO_SYMLINKS` or `NO_MAGICLINKS`, `ELOOP` |
| A non-directory before the last name | `ENOTDIR` |

The final open takes the view scope; `ELOOP` there answers `EAGAIN`, but a last-name link under `O_NOFOLLOW` answers `ELOOP`. A
trailing `/` with `O_CREAT` answers `EISDIR`; a trailing `/` on a device of a sentry tree, or on a non-directory without
`O_DIRECTORY`, answers `ENOTDIR` before anything opens. Only successful renames, mounts, unmounts, pivots and moves raise the counters.

## Opens

1. `open` and `openat` drop every flag bit outside `0o37777703`, and with `O_PATH` every flag but `O_DIRECTORY`, `O_NOFOLLOW`,
`O_PATH` and `O_CLOEXEC`. `openat2` refuses them ([openat2](#openat2)).

2. Before the path is read: `O_CREAT | O_DIRECTORY` answers `EINVAL`; the `O_TMPFILE` bit without `O_DIRECTORY`, or with `O_RDONLY`,
answers `EINVAL`.

3. The path is read. `open` and `openat` keep a mode (`& 0o7777`) only for a create (`O_CREAT` or the full `O_TMPFILE`).

4. A trailing `/` with `O_CREAT` answers `EISDIR`.

5. A trailing `/` follows a link at the last name whatever `O_NOFOLLOW` says. The guest kernel gets the name with no slash. Without
`O_DIRECTORY`, or with `O_NOFOLLOW`, the sentry looks at the name first with a request that makes no descriptor: a directory opens,
a link answers `ELOOP` (so the walk follows it), anything else answers `ENOTDIR`. An open with `O_DIRECTORY` alone needs no look.
A device of a sentry tree answers `ENOTDIR` before it opens, so no terminal is made or taken.

6. Resolve as above; open the resolved name under the view scope from the mount root or an anchor, with
`flags & !(O_NOCTTY | O_ASYNC) | O_NONBLOCK | O_CLOEXEC`. An `O_PATH` open passes only `O_PATH | O_DIRECTORY | O_NOFOLLOW`.

7. The mode goes less the tenant's umask (the sentry's own umask is 0). **An open that makes no file has mode 0 and reads no umask**:
the umask lives in the filesystem context that the threads of a process share.

8. One `OPEN_STATX` request opens the file and asks **its type and inode alone** (mask `STATX_TYPE | STATX_INO`). A full attribute
mask makes a network filesystem revalidate the attributes at each open (M-190). A thread that has no page of the switcher opens
with `openat2` and stats the new descriptor. An exec's open asks every attribute, for the set-ID bits and the owner.

9. **The type check** after the open: regular, directory, symlink, FIFO and socket stay; **anything else closes and answers `EACCES`**,
also under `O_PATH`. No device node is ever opened; the sentry's devices are its own.

10. The open file records the kind, the path, the device and inode, and the ID of the view mount the lookup found.

11. A trailing slash on a non-directory, or `O_DIRECTORY` on one (not `O_TMPFILE`), answers `ENOTDIR`.

12. The install takes the lowest free number and puts it in the opener's cache ([The process's table](#the-processs-table)).

**On a read-only view mount** the sentry answers in the kernel's order before the guest kernel's own refusal. It applies when the open
writes (a write access mode, `O_TRUNC` or `O_TMPFILE`) or creates:

1. The lookup first. An open that writes, or has `O_EXCL`, looks with `O_PATH` (`O_NOFOLLOW` with `O_EXCL` or when asked,
`O_DIRECTORY` when asked). A create that only reads opens the name without `O_CREAT | O_EXCL`, and that open is the answer when the
name exists.

2. `ENOENT` for a create: a missing parent directory answers its own error, else `EROFS`.

3. A name that exists: `O_CREAT | O_EXCL` answers `EEXIST`; `O_TMPFILE` `EROFS`; a link `ELOOP`; a directory `EISDIR`; a FIFO, a
socket or a device opens for writing all the same (the kernel takes write access to the mount only for a file of data); any other
`EROFS`.

| Case | Rule |
|---|---|
| A FIFO | The sentry counts ends by device and inode, as the kernel counts readers and writers. A blocking read-open waits for a sentry writer's open, or for input or a hang-up on the descriptor (a writer outside the sentry), with no timeout. A blocking write-open whose real open answers `ENXIO` waits for a reader's open, or retries every 20 ms for a reader outside. A signal answers `ERESTARTSYS` |
| `/dev/tty` with no controlling terminal | `ENXIO` |
| A terminal slave without `O_NOCTTY` | Becomes the controlling terminal of a session leader that has none, on a terminal that has no session, when the open's access mode reads |
| A `/dev` name on a `nodev` view mount | `EACCES`, but `pts`, `shm` and `fd`; a device of a devpts instance on a `nodev` mount `EACCES` |
| `/dev/stdin`, `stdout`, `stderr` | The files of descriptors 0, 1, 2 |
| `/proc/<pid>/fd/N`, `O_PATH \| O_NOFOLLOW` |  |
| `/proc/<pid>/fd/N` of an anonymous object (epoll, signalfd, pidfd, namespace file, eventfd, timerfd, inotify), a message queue or a filesystem context, `O_PATH` | A path-only object that names it for a stat alone; every read, write and seek answers `EBADF`; `O_DIRECTORY` answers `ENOTDIR`; it is no directory for the `*at` calls (`ENOTDIR`) |
| `/proc/<pid>/fd/N` of a real file, `O_PATH` | A new real `O_PATH` descriptor through `/proc/self/fd/<real>`. **It keeps the linked file's view mount**, so a later open, write or exec through it takes that mount's `ro`, `noexec` and `nosuid` |
| `/proc/<pid>/fd/N` of a socket, not `O_PATH` | `ENXIO` |
| `/proc/<pid>/fd/N` of a regular file or memfd | A new real open through `/proc/self/fd/<real>`, with its own offset, mode and status. A write or truncate answers `EROFS` when the view mount of the file's open is read-only now: a re-open never widens past it. It keeps that mount |
| `/proc/<pid>/fd/N` of another real kind, with a narrower access than an `O_RDWR` open file | A new open file sharing the real file, so the same offset |
| `/proc/<pid>/fd/N`, otherwise | The same open file |
| `O_TMPFILE` through a `/proc` link to a directory | The unnamed file is made in the linked directory, whose own mount decides; with `O_NOFOLLOW`, `ENOTDIR` |
| A sentry tree | Read-only trees answer `EROFS` to a create (in `/proc`, the lookup's error, or `EEXIST` with `O_EXCL`); a directory opened for writing, or with `O_TRUNC` or `O_CREAT`, answers `EISDIR`; a namespace file opened for writing `EACCES`; a `/proc` link opens its target (at most 40 links) |

`truncate(path)`: a negative length answers `EINVAL` before the path is read. The path opens `O_PATH` by the open rules, so nothing
is opened for writing and no terminal is made. A directory answers `EISDIR`, any other non-regular file `EINVAL`. A read-only view
mount of the file's open answers `EROFS`. A regular file of a sentry tree then takes the right to write by mode bits (`EACCES`) and
changes nothing. A real file with a length past `RLIMIT_FSIZE` checks the right to write first (`EACCES`), then the limit; the guest
truncates by the descriptor's own `/proc/self/fd/<real>` path.

## Path calls

Every call below resolves by the fast attempt and the walk above, and the view mount of the resolved file decides each `EROFS`,
`EXDEV`, `noexec` and busy answer. A call that reaches a file through a descriptor (an empty path with `AT_EMPTY_PATH`, a followed
descriptor link of `/proc`, an `f*` call) reads the flags of **the view mount the file's open went through**, as that mount is now and
wherever a move took it. A file with no recorded mount takes the mount its path names; a memfd is of no view mount.

| Rule of a mount | Held by the guest kernel | Held by the sentry |
|---|---|---|
| Read-only | Every call that reaches a file of a view mount with a guest mount of its own | The same refusal ahead of the guest call, where Linux orders it; alone for a one-file bind, a launcher-held mount, a sentry tree and the superblock read-only mark of a `ramfs` mounted with `MS_RDONLY` |
| `noexec` | An exec and an executable mapping of a file of such a mount | The `access(X_OK)` answer; exec and `mmap` read the file's own mount |
| `nosuid`, `nodev` | No tenant flag (every guest mount is `nosuid` and `nodev`) | Always |
| The bound of a mount for a link or a rename | `EXDEV` between two guest mounts | The view mount IDs are compared first |
| A busy mount point | Not known to it | Always (`EBUSY`) |

Two orders hold for every row of the tables below. A flag check, a name check and a size check that the kernel makes before it reads
the path come before the path here, and the sentry opens nothing to refuse. The lookup comes before the view's checks, so a lookup
error answers before `EROFS`.

### Metadata calls

`chmod`, `chown`, `utimensat` and their forms change the inode of the resolved file through an `O_PATH` descriptor of it
(`fchmodat(fd, "", mode, AT_EMPTY_PATH)` and the like); `stat`, `access`, `statfs`, `readlink` and `listxattr` read it. A call that
changes a name (`mkdir`, `mknod`, `symlink`, `unlink`, `rmdir`, `rename`, `link`) opens the resolved parent directory `O_PATH | O_DIRECTORY` and checks the parent's view mount. **Every one of these lookups refuses links as an open does** ([The
rule](#path-resolution)): a link on the way answers `ELOOP`, the walk resolves it, and the view mount of the resolved file or parent
decides. So a relative link inside a writable view mount that leads into a read-only bind of the same filesystem, or into a directory a
mask covers, changes nothing under the bind and shows nothing under the mask.

| Call | Checks in order | Request or guest call |
|---|---|---|
| `stat`, `lstat`, `newfstatat` | Flags outside `AT_SYMLINK_NOFOLLOW`, `AT_EMPTY_PATH`, `AT_NO_AUTOMOUNT` and the `statx` sync bits (`0x6000`): `EINVAL`. A null path with `AT_EMPTY_PATH` is the empty one. An empty path without `AT_EMPTY_PATH`: `ENOENT`. A trailing `/` follows and needs a directory (`ENOTDIR`) | An empty path is an `fstat`, carried to the enter for a real descriptor that is not `O_PATH`, outside a child user namespace. A path: one `PATH_STATX` from the mount root or the anchor; the mount root itself answers by `fstat` of its descriptor, which asks no right of the root. IDs are mapped to the caller's user namespace (overflow ID when unmapped) |
| `statx` | Flags as above; both sync bits, or mask bit 31: `EINVAL`. A null path is empty only with `AT_EMPTY_PATH`, else its read faults. Empty without the flag: `ENOENT` | As `stat`. The answer's mask is always `0x7ff`; the birth time is not reported (its slot holds ctime, its bit unset); `STATX_MNT_ID` or `STATX_MNT_ID_UNIQUE` writes the view mount ID and sets `STATX_MNT_ID` only; `STATX_ATTR_MOUNT_ROOT` is always in the attribute mask and set at a visible mount root; `DIOALIGN`, subvolume and atomic-write fields are 0 |
| `access`, `faccessat`, `faccessat2` | `mode & ~7`, or flags other than `AT_EACCESS`, `AT_SYMLINK_NOFOLLOW`, `AT_EMPTY_PATH`: `EINVAL` (`access` and `faccessat` pass no flag). An empty path without `AT_EMPTY_PATH`: `ENOENT`; with it, the descriptor's own file, an `O_PATH` one too. Then: execute of a regular file on a `noexec` mount `EACCES`; the right; write on a regular file, directory or link of a read-only mount `EROFS` | The guest kernel decides with `AT_EACCESS`, or when the filesystem IDs equal the real IDs (and the file capabilities equal the ones the real IDs would have, or in a child user namespace): one `PATH_ACCESS` answers the type and the refusal, or `faccessat2(fd, "", mode, AT_EACCESS |
| `chmod`, `fchmodat`, `fchmodat2` | Flags other than `AT_SYMLINK_NOFOLLOW` and `AT_EMPTY_PATH`: `EINVAL` (only `fchmodat2` passes flags). An empty path without `AT_EMPTY_PATH`: `ENOENT`; with it, the descriptor's file or the working directory. The lookup; a read-only mount `EROFS`; no-follow on a link `EOPNOTSUPP`. A tree: no-follow on a link of it `EOPNOTSUPP` too, as the kernel answers for a link of `/proc`; a followed descriptor link changes that file; a pty node by its owner or `CAP_FOWNER` (set-group-ID dropped without the group or `CAP_FSETID`); another node `EPERM` | `O_PATH` open with a stat, then `fchmodat(fd, "", mode & 0o7777, AT_EMPTY_PATH)` |
| `fchmod` | An `O_PATH` descriptor `EBADF`; a pty slave by the pty rule; the file's mount read-only `EROFS`; a non-real file `EPERM` | `fchmod` |
| `chown`, `lchown`, `fchownat` | Flags other than `AT_SYMLINK_NOFOLLOW`, `AT_EMPTY_PATH`: `EINVAL`. IDs from the caller's user namespace (`EINVAL` when unmapped; -1 stays). An empty path without the flag `ENOENT`; with it, the descriptor's file. The lookup; a read-only mount `EROFS`. A tree: a followed descriptor link changes that file; a link of `/proc` itself with no-follow answers 0 with `CAP_CHOWN` and changes nothing (the sentry's `/proc` keeps no owner of a link), else `EPERM`; a pty node by the chown rule; another node `EPERM` | `O_PATH` open, then `fchownat(fd, "", uid, gid, AT_EMPTY_PATH)` |
| `fchown` | An `O_PATH` descriptor `EBADF`; the IDs; a pty slave; the file's mount read-only `EROFS`; a non-real file `EPERM` | `fchown` |
| `utimensat`, `utime`, `utimes`, `futimesat` | Both times `UTIME_OMIT`: 0 with no lookup. A nanosecond value outside 0 to 999,999,999 that is not `UTIME_NOW` or `UTIME_OMIT`: `EINVAL` (`utimes` microseconds outside 0 to 999,999 `EINVAL`). A null path with `AT_FDCWD` `EFAULT`, with flags `EINVAL`. Flags other than `AT_SYMLINK_NOFOLLOW`, `AT_EMPTY_PATH`: `EINVAL`. A null path changes the descriptor's file (`O_PATH` `EBADF`; `EROFS`; non-real `EPERM`). An empty path with `AT_EMPTY_PATH` changes the descriptor's file, an `O_PATH` one too, or the working directory. The lookup; a read-only mount `EROFS`; a tree path `EPERM` but a followed descriptor link | `futimens`; or `O_PATH` open, then `utimensat(fd, "", times, AT_EMPTY_PATH)` |

### Name changes

**The parent of a name.** A call that makes, removes or moves a name splits its path into the parent and the last name (trailing
slashes trimmed) and opens the parent:

1. A name that is empty, `.` or `..`: the parent is looked up first (its own error, or `ENOTDIR`). Then a create answers `EEXIST`, an
`unlink` `EISDIR`, an `rmdir` `EINVAL` for `.` and `ENOTEMPTY` for `..`, a rename `EBUSY`.

2. The parent resolves with every link followed and opens `O_PATH | O_DIRECTORY` under the view scope. A parent that is its mount's
root uses the mount's own descriptor, so a name right below a mount root takes no descriptor. A parent named through a descriptor
link of `/proc` is the descriptor's own directory in the mount of its open; another `/proc` link (`cwd`) leads to its path.

3. A tree parent: `/proc` answers `ENOENT`, `EEXIST`, `EPERM` or `EACCES` by its lookup; other trees `EROFS`.

**A new name** (`mkdir`, `mknod`, `symlink`, the new name of `link`) then takes the kernel's create order:

1. Where the path has a trailing `/` and the call makes no directory, or the parent's mount is read-only, the sentry looks the name up
(`fstatat` with no follow): a name that exists answers `EEXIST`; a trailing `/` on a missing name `ENOENT`.

2. A read-only mount answers `EROFS`.

3. The guest create runs. On a writable mount with no trailing slash it answers `EEXIST` itself, so the sentry adds no lookup.

**A removed or moved name** takes: the parent's mount writable (`EROFS`), then no view mount at the name (`EBUSY`). A name that moves
is busy too when a mount lies below it: the view names mounts by path, so the mounts would stay behind.

| Call | Checks in order | Guest call |
|---|---|---|
| `mkdir`, `mkdirat` | The new-name order | `mkdirat(parent, name, mode & ~umask)` |
| `mknod`, `mknodat` | The type before the path: regular (or 0), character, block, FIFO and socket pass, a directory answers `EPERM`, any other type `EINVAL`. The new-name order. A device: a name that exists `EEXIST`; a removed parent `ENOENT`; the right to write and search the parent (its error); then `EPERM`, with `CAP_MKNOD` too | `mknodat(parent, name, type |
| `symlink`, `symlinkat` | The target first: raw bytes, at most 4,095, empty `ENOENT`. The new-name order (a trailing `/` makes nothing) | `symlinkat(target, parent, name)` |
| `unlink`, `rmdir`, `unlinkat` | A flag other than `AT_REMOVEDIR` `EINVAL`. An `unlink` of a name with a trailing `/`: `EISDIR` for a directory, else `ENOTDIR`. A name in a message queue mount unlinks the queue. The parent; `EROFS`; a mount point `EBUSY`. An `rmdir` of a tree node that is no directory `ENOTDIR` | `unlinkat(parent, name, flags)`; a removed directory raises the removed-directories count |
| `rename`, `renameat`, `renameat2` | Flags outside `RENAME_NOREPLACE`, `RENAME_EXCHANGE`, `RENAME_WHITEOUT`, or `RENAME_EXCHANGE` with either other: `EINVAL`. An old name ending in `.` or `..`, once its path resolves, `EBUSY`; a new one `EEXIST` with no-replace else `EBUSY`. A trailing `/` on either name needs the old name to be a directory (`ENOTDIR`, the old name not followed); for an exchange, each name with a trailing `/` must be a directory instead. Both parents, the old one first. One parent open when both names have the same directory text and the same base; otherwise **the two parents must be on the same view mount, else `EXDEV`**, as for `link`, so no rename between two view mounts of one real filesystem carries a file out of a `noexec`, `nosuid` or `nodev` mount, and that answer comes before any flag of either mount. Then `EROFS`; then busy: the old name when a mount is at or below it; the new name when a mount is at it, when one is at or below it for an exchange, and never with no-replace (the guest answers `EEXIST` first). `RENAME_WHITEOUT` then answers `EINVAL` | `renameat2(old parent, old, new parent, new, flags)`; success raises the move counters, and without an exchange the removed-directories count |
| `rename` with a sentry tree | Both parents resolve to two mounts, one a tree: `EXDEV`. A read-only tree parent `EROFS`. One tree node renamed to itself: 0 (`EEXIST` with no-replace). A new name of a tree that does not exist `ENOENT`, one that exists `EEXIST` with no-replace | None |
| `link`, `linkat` | Flags other than `AT_SYMLINK_FOLLOW` and `AT_EMPTY_PATH`: `EINVAL`. `AT_EMPTY_PATH` with an empty old path links the descriptor's file: it needs the opener's credentials (the caller's credential ID equal to the one the open file recorded at its first install, [memory-and-processes.md](memory-and-processes.md#processes-and-threads)) or `CAP_DAC_READ_SEARCH` in the opener's user namespace (`ENOENT`), and a real file (`ENOENT`). The new-name order. The old name's lookup. **Any** two different view mounts, the source by path or by descriptor (`AT_EMPTY_PATH`, a followed `/proc/<pid>/fd/N`; a descriptor's view mount is the one its open went through, as for its read-only check), answer `EEXIST` when the new name exists, else `EXDEV`; a tree source `EXDEV`. Where the new name fails before the old one is reached, the old name is looked up and its error answers first | By path: `O_PATH` open of the old name, then `linkat(fd, "", parent, name, AT_EMPTY_PATH)`. By descriptor: `linkat(AT_FDCWD, "/proc/self/fd/<real>", parent, name, AT_SYMLINK_FOLLOW)` |

### Other path calls

| Call | Checks in order | Request or guest call |
|---|---|---|
| `readlink`, `readlinkat` | The size is a 32-bit `int`: 0 or less `EINVAL`. An empty path reads the link of an `O_PATH \| O_NOFOLLOW`descriptor; any other descriptor and`AT_FDCWD`answer`ENOENT`. A trailing `/`follows and needs a directory, then answers`EINVAL`. **A mount's root, and the directory a call names by its descriptor, answer `EINVAL`with no guest call**: a mount root is a directory. Not a link`EINVAL`. A `/proc` link is shown from the reader's root |  |
| `statfs` | The lookup with follow. A followed descriptor link of `/proc` answers its file's filesystem; another `/proc` link to a path that path (at most 40 links, `ELOOP`) | `O_PATH` open, then `fstatfs`. The view mount's flags replace the guest's (the filesystem's own read-only bit kept; `ST_NOSYMFOLLOW` cleared). Trees answer their magic, block size 4,096, name length 255, counts 0 |
| `fstatfs` | — | `fstatfs` of the real descriptor, with the flags of the view mount of the file's open |
| `getxattr`, `lgetxattr`, `fgetxattr` | The name first: empty or longer than 255 bytes `ERANGE`. Names allowed: `user.*`, `system.posix_acl_access`, `system.posix_acl_default`, `system.sockprotoname`. A hidden name of a known prefix on a real path: the lookup (its error first), then `ENODATA` for `security.*` and `trusted.*`, else `EOPNOTSUPP` (file capabilities are invisible); on a descriptor of a socket, a pipe, an eventfd, a timerfd or an inotify, `security.*` and `trusted.*` (the latter with `CAP_SYS_ADMIN`) answer `EOPNOTSUPP` too. A name of an unknown prefix asks the object's read right first. An `f*` call on an `O_PATH` descriptor `EBADF` | Hidden name: one `PATH_STATX`. Allowed name: `O_PATH` open, then `getxattr` through the descriptor; a value above 65,536 bytes is cut to that room. ACL IDs are mapped to the caller's user namespace (-1 when unmapped) |
| `setxattr`, `lsetxattr`, `fsetxattr` | Before the path: flags outside `XATTR_CREATE`, `XATTR_REPLACE` `EINVAL`; the name (`ERANGE`); a value above 65,536 bytes `E2BIG`. The lookup; a read-only mount `EROFS`. `security.*` and `trusted.*` `EPERM` (so `setcap` fails); another `system.*` name `EOPNOTSUPP`; an unknown prefix asks the write right, then `EOPNOTSUPP`. ACL IDs from the caller's user namespace (`EINVAL` when unmapped) | `O_PATH` open, then `setxattr` through the descriptor |
| `listxattr`, `llistxattr`, `flistxattr` | The lookup. Hidden names leave the list; a size of 0 answers the filtered length; `ERANGE` against the filtered size. A sentry object answers an empty list | A real path with no trailing `/` that is not a mount's root: one `PATH_LISTXATTR` into 256 bytes of the stack, and on `ERANGE` once more with 65,536. Else an `O_PATH` open and `listxattr` through the descriptor, with the same two buffers. The list the caller sees never needs more room than the filtered names |
| `removexattr`, `lremovexattr`, `fremovexattr` | The name (`ERANGE`); the lookup; a read-only mount `EROFS`; hidden names as `setxattr` | `O_PATH` open, then `removexattr` through the descriptor |
| xattr of a sentry object | A get: `user.*` on a node that is no regular file or directory, and `trusted.*` without `CAP_SYS_ADMIN`, `ENODATA`; then `ENODATA` where the tree's filesystem keeps names of that kind (`/dev`: `security`, `trusted`, `user` and ACLs; `/sys` and cgroup2: all but ACLs), else `EOPNOTSUPP`. A change: `user.*` on such a node `EPERM`, else `EOPNOTSUPP` | None |
| xattr through a descriptor's link | A followed `/proc/<pid>/fd/N` acts on the open file itself, for a get, a change, a removal and a list alike, as the descriptor's `f` form does, whatever the file's name is now: the mount of the file's open decides `EROFS`, not `/proc`'s, and a sentry file answers as the descriptor's own call (an empty list). The `l` forms act on the link: no value (`ENODATA`), no change of a user name (`EPERM`), no names | The call through the real descriptor's path |
| `chdir` | Always walks, so the stored path holds no link. The target a directory (`ENOTDIR`) the worn identity may search (`EACCES`) | `O_PATH` open with a stat, then `faccessat` for search on it. The context keeps the path, the descriptor and the view mount ID |
| `fchdir` | A descriptor without a path, or not a directory: `ENOTDIR`; search right `EACCES` | `faccessat` for search on the real descriptor. The context keeps the file's path, descriptor and view mount |
| `getcwd` | After any `rmdir` or rename, a working directory with no links answers `ENOENT`; detached or outside the root `(unreachable)` plus the path; a path past 4,095 bytes `ENAMETOOLONG`; too small `ERANGE` | `fstat` of the working directory only after the removed-directories count moved |
| `umask` | `& 0o777`; the sentry applies it to every create, also below a default ACL (Linux skips it there) | None |
| `name_to_handle_at` | Flags outside `AT_SYMLINK_FOLLOW`, `AT_EMPTY_PATH`, `AT_HANDLE_FID`, `AT_HANDLE_MNT_ID_UNIQUE`: `EINVAL`. An empty path without `AT_EMPTY_PATH` `ENOENT`. The lookup. A sentry object `EOPNOTSUPP`. A handle room above 128 bytes `EINVAL` | `O_PATH` open, then the guest's `name_to_handle_at(fd, "", AT_EMPTY_PATH)`. The answered mount ID is the view mount's (64 bits with the unique flag), written with the handle and also with `EOVERFLOW` and the needed size |
| `open_by_handle_at` | A descriptor that names no file, an `O_PATH` one too: `EBADF`. Then `EPERM` for every caller: a handle reaches any object of a filesystem, past the view | None |

## Names that are not UTF-8

The view is UTF-8. A path is decoded at each entry and encoded at each guest call, at `getcwd`, `/proc` link text and `mountinfo`:

1. A valid UTF-8 path with no `0xF4` byte is unchanged (one byte scan).

2. Otherwise each **invalid** byte maps to `U+10FF00 + byte` (always `U+10FF80` to `U+10FFFF`), and a valid character already in
`U+10FF80..U+10FFFF` is escaped byte by byte the same way, so the map stays one to one; other characters stay.

3. Encoding maps each character of that range back to its byte. No escape makes `/` or NUL.

Length checks count encoded bytes (the Unix socket path bound of 108). Symlink targets pass raw.

## Namespace files

A namespace file stats with inode the namespace ID, mode `S_IFREG | 0444`, device 4, and link text `<kind>:[<id>]`. Fixed IDs: IPC
`0xEFFFFFFF`, UTS `0xEFFFFFFE`, user `0xEFFFFFFD`, PID `0xEFFFFFFC`, cgroup `0xEFFFFFFB`, network `0xF0000000`, mount `0xF0000001`. A
later namespace of any kind takes the smallest free ID from `0xF0000002`, when it is first asked for, and gives it back at its end, so no
two that live show one ID. `ioctl` on one serves `NS_GET_NSTYPE`, `NS_GET_USERNS`, `NS_GET_PARENT` and
`NS_GET_OWNER_UID`.

A bind of a namespace file mounts the namespace itself ([Mount views](#mount-views)). `setns` takes a namespace file or a pidfd:
an `O_PATH` descriptor answers `EBADF`, any other file `EINVAL`, and an `nstype` that is neither 0 nor the file's kind `EINVAL`. `setns` to a mount namespace needs
`CAP_SYS_ADMIN` over the view's owner and in the caller's own user namespace, with `CAP_SYS_CHROOT` (`EPERM`), then a filesystem context
that no other thread shares (`EINVAL`). The thread takes a context of its own in that view, with root and working directory `/`.

## Known differences

| Difference | Reason |
|---|---|
| A relative path below a working directory or a directory descriptor meets the mounts of the directory's own mount, as in Linux; a `..` that leaves the directory resolves by path in the view, where Linux goes to the directory's own parent. A directory with no recorded mount, or one whose mount moved, resolves by path | The view names mounts and working directories by path |
| A rename keeps the working directory's stored path: after a rename of an ancestor, `getcwd` answers the old path and `..` resolves from it (relative paths without `..` still work through the real descriptor); `ENOENT` only when the directory has no links | The view keys working directories by path; a rebuild that tracks renames needs a walk of every filesystem context at each rename |
| A rename of a directory that has a view mount below it (not at it) answers `EBUSY`, where Linux moves the directory and its mounts with it | The view names its mounts by path, so a moved directory would leave its mounts at the old paths; renaming the mounts with it is not built. A rename of the mount point itself answers `EBUSY` in both |
| A copy of a mount namespace keeps the IDs of its mounts, where Linux gives new ones: `mountinfo` of two namespaces shows the same IDs | An open file reads the flags of the mount of that ID in the caller's view; the guest mount of the file's open still holds its `ro` and `noexec` |
| A bind of a launcher's read-only (or `noexec`) bind stays read-only in every copy, where the guest's root may clear the flag natively (`EPERM`) | The floor of a mount: a tenant clears only what a tenant set |
| Two `ramfs` mounts are two mounts of one tmpfs: a copy or a clone between them is one within one filesystem | Both are directories of the scratch tmpfs |
| A remount without `MS_BIND` of a tenant `ramfs` changes that one mount, and a `ramfs` mounted with `MS_RDONLY` stays read-only on every mount of it after a remount to `rw`; Linux changes the superblock, which every mount of it reads | A `ramfs` is a directory of the scratch tmpfs with no superblock of its own; only its mount sets the sentry's superblock mark |
| A remount to read-only of a mount with a guest mount answers `EBUSY` while a file opened through it is open for writing, as Linux does; one of a mount that is the view's alone (a bind of one file, a launcher-held mount) succeeds then. | The view counts the writers of each mount with a guest mount, which may share it; it counts none for a mount that is the view's alone |
| A hard link by descriptor between two mounts of one ID in two views (a file passed from the other view) succeeds where they read through one guest mount; Linux answers `EXDEV` | The view checks the bounds by mount ID, which a copy of a view keeps, and two copies share a guest mount until a remount |
| The data of `mount` holds at most 4,095 bytes, and longer data answers `ENAMETOOLONG`, where Linux takes one page of it | The data is read as a string of the call |
| The umask applies under a default ACL | The sentry passes every mode as final (its own umask is 0) |
| `RENAME_WHITEOUT` answers `EINVAL` once the names resolve and the mount is writable, as a filesystem with no whiteout answers | A whiteout is a device node, which the sentry makes on no disk of the view. The kernel asks no capability for one, so every caller meets the same answer |
| `mknod` of a device answers `EPERM`, with `CAP_MKNOD` too; a device node of a disk of the view opens nowhere (`EACCES`), on a mount without `nodev` too | A device node is the classic way out of a sandbox, and a process outside the sentry (the agent's file operations) could open it |
| On a `nodev` view mount, a `/dev` name outside `pts`, `shm` and `fd` that does not exist, or that is a link opened with `O_NOFOLLOW` (`stdin`), answers `EACCES`, and so does a missing name of a devpts instance, where Linux answers `ENOENT` or `ELOOP`; an `O_PATH` open is not refused, as in Linux | The check goes by the name in the sentry's tree, before the tree's lookup answers, as the rule of [Opens](#opens) states it (issue 0187) |
| `MS_NOSYMFOLLOW` and `MOUNT_ATTR_NOSYMFOLLOW` answer `EINVAL`; `hidepid`, `gid` and `subset` of `proc` answer `EINVAL` | The sentry's walk and its `/proc` keep neither, and a call must not answer 0 for a change it did not make |
| `mount` of a type the guest serves but the sentry does not (the 25 names) answers `EPERM`; an unknown type `ENODEV` | See [mount](#mount) |
| Every mount is private; `pivot_root` succeeds where Linux refuses a shared new root or parent | No peer groups |
| Root of a child user namespace cannot pass a file's mode | [File identity](#file-identity) |
| `openat2` with `RESOLVE_NO_MAGICLINKS` (or `RESOLVE_NO_SYMLINKS`) and `RESOLVE_BENEATH` or `RESOLVE_IN_ROOT` meeting a magic link answers `EXDEV`, where Linux answers `ELOOP` | Kept as the source has it: a scope refuses every magic link first |

## Constants

| Constant | Value |
|---|---|
| Path bound; links followed | 4,096 bytes; 40 |
| Room in the real descriptor table; a process's first table | 1,024 numbers; 64 |
| Dense descriptor numbers; change stripes; cache slots | Below 4,096; 16; 4 |
| `fs.nr_open` | 2^20 default; writes 64 to 2,147,483,584 by global root |
| `fs.mount-max`; live views made by copies | 100,000; 1,024 |
| Move counters | 16, cache-padded |
| Top links | 4 names of at most 8 bytes |
| Directories of one-file launcher binds | 64 |
| `readlink` buffers | 256 bytes of the stack, then 4,096 |
| Extended attributes | Name 255 bytes; value 65,536 bytes; list buffer 256 bytes of the stack, then 65,536 |
| File handle room | 128 bytes |
| `fsconfig` | Key and value 255 bytes; kept options one page |
| Trash removal | 4,096 levels; 16 KiB entry buffer |
| FIFO writer retry | 20 ms |
| Detached place; scratch names | `"/\0<id>"`; `m<id>` and `c<id>` |
| `statfs` magics | proc `0x9fa0`, sysfs `0x62656572`, cgroup2 `0x63677270`, tmpfs (and `/dev`) `0x01021994`, devpts `0x1cd1`, mqueue `0x19800202`, nsfs `0x6e736673`, anonymous `0x09041934`, pidfs `0x50494446` |
| Device numbers | null (1, 3), zero (1, 5), full (1, 7), random (1, 8), urandom (1, 9), tty (5, 0), ptmx (5, 2), a pty slave (136 + index / 256, index % 256) |

Evidence (sandbox-lab): historical measurement. Removing the lines that every thread shares from the open and close path (no change
count for an insert, no umask read, the soft limit with no lock, the last close with no question, the per-thread host handle) took 2.7
and 2.4 % off `rg -j4` and 0.6 and 0.3 % off `rg -j1` (M-188). The anchor that shares its directory's path took 6.7 % of the user
instructions off `find` with `stat` and 7.1 % off `du` (M-192). The `readlink` buffer on the stack took 108 of 2,753 user instructions off a call (M-189),
and the `EINVAL` of a mount root with no guest call ended one NFS request for each file that `rg` matched (M-191). A `..` after a run of
names costs 2 requests for a compiler's library path where a check for each `..` cost 5 (M-193).

## Tests

| Test | Checks |
|---|---|
| Room | The table grows to the room; the number that made the room names no file; a low limit halves the room; a room of 64 or less asks the guest kernel nothing, and an error other than `EINVAL` and `EMFILE` fails; `FDSize` of a started sentry equals the start record |
| Table | 6,000 random steps keep the lowest free number; `EMFILE` at the limit; 8,000 steps around 4,096 with `FDSize` and the shrink; the cache follows each change; a lookup answers the current file; a slot of the pages of numbers is cleared at each change of its number |
| Close | The last owner answers what its close answers; a closer that is not the last owner makes its own flush; the last owner of a held number makes its own flush; a close answers a flush of its own thread whenever a thread takes the file during it |
| Views | Longest prefix wins; trees with real mounts below; a mount covering its own path; a later cover hides a deeper place; pivot as bubblewrap uses it with the lock transfer; a copy into a child user namespace locks; unbindable marks; a recursive bind keeps the lock of each mount below its root; the reveal rules; one-file mounts; the `ENOSPC` bound with whole trees; 12 self-binds against the bound; copies and detached trees answer `ENOSPC` past their bounds |
| Descriptor mounts | A descriptor below a cover meets the mounts of its own mount; a mount on the descriptor's own place is on no step of its walk; the anchor of a directory is at its path before and after a detach |
| Walks | `openat2` checks; a scoped open answers `EAGAIN` after a move; a path past a `/proc` link; `..` after a link; another user's link answers `EACCES`; top-link note, forget and overwrite; the word compare equals a scan for 1 to 8 bytes; a `..` after a run of names takes no request of its own; a `..` from a directory no lookup passed is checked; a `..` after a file or a refused directory answers its error |
| Opens | An open takes no link; a last-name link read once; a link below the root read once; a re-open may not widen to write; `O_TMPFILE`; the type check; `O_PATH` of a device; a FIFO of a read-only mount opens for writing; an open on a read-only mount answers its lookup first; a trailing slash opens nothing of a file; an `O_PATH` open through a link keeps the linked file's mount |
| Resolved mount | An open, a metadata call or a name change through a link in a writable mount into a read-only bind of the same filesystem answers `EROFS`, and into a masked directory `ENOENT`; a relative link across a view mount point reaches the mounted file; a change through a descriptor link of `/proc` meets the file's view mount |
| Name changes | A hard link and a rename across two view mounts `EXDEV`, before `EROFS`; a link of a descriptor into another view mount `EXDEV`; a busy mount point; a rename within one directory opens it once; a name below a mount's root takes no descriptor of the root; dots refused; a create on a read-only mount answers the name first; `mknod` makes no device and checks in the kernel's order; a whiteout; `getcwd` of a removed directory |
| Reads | A stat of a mount's root asks its descriptor and no right of the root; a `readlink` of a mount's root asks the guest kernel nothing; a `readlink` of no link takes no descriptor; link targets of 1 to 4,095 bytes on two filesystems equal Linux's answers |
| Mounts | The capability; binds and remounts; a bind of a namespace file holds the namespace; propagation; mount-max; unmount flags; an expiry; a forced unmount by the owner of the superblock; busy against detach; a detach moves holders; no mount call in a detached place; the last holder dissolves a tree; time modes; tmpfs; pseudo filesystem options; the descriptor mount API; chroot and pivot under chroot |
| Broker | A copy on the scratch tmpfs only and never on a mount root; private copies; the floor through a chain of copies; unmount and reconfigure only of mounts the broker made |
| The matrix of mount rules | A probe runs natively and in the sentry and the outputs must match: each rule of a mount (read-only, `noexec`, `nodev`, `nosuid`, the bounds for a link, a rename and a clone, a busy mount point) against each way to name a file (a path, a directory's descriptor, the working directory, an absolute and a relative link, `..`, a link of `/proc` to the directory, to the working directory and to the file, `AT_EMPTY_PATH`, a descriptor) on each kind of mount (the launcher's binds with each flag, tenant binds and binds of them, tmpfs, ramfs, a bind of one file, a read-only superblock). Each line is `<rule> <mount> <operation> <naming>: <answer> <same |
| The matrix check | A build gate reads the sentry's dispatch table and fails when a call is neither made by a row of the matrix nor listed as exempt with one of ten reasons (`no-file`, `reads`, `descriptor-io`, `write-back`, `socket-path`, `mqueue`, `directory`, `mounts`, `not-served`, `refused`), when a call is both, or when the matrix or the list names a call the table lacks. A new call that names a file then meets the matrix before it lands |
| Names | Invalid bytes round-trip; `U+10FFFF` and its escapes stay distinct |
