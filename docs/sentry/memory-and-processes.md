# Sentry memory and processes

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | How the sentry serves memory, exec, processes and threads, exit and wait, credentials, namespaces, scheduling, NUMA, keys, resource limits and tenant seccomp filters: the record of each mapping and its placement, the memory calls in order, the memory watch that ends a tenant process before the guest kernel's OOM killer, fork, the ELF loader and the order of an exec, clone flags, PID and user namespaces, `prctl` and the capability rules |
| Owner area | sentry |
| Depends on | [sentry/architecture.md](architecture.md), [sentry/platform.md](platform.md), [sentry/switcher.md](switcher.md), [sentry/signals-and-time.md](signals-and-time.md), [sentry/confinement.md](confinement.md), [sentry/integration.md](integration.md) |

## The mapping record

**The guest kernel owns every page.** The sentry keeps a record of each address space's mappings so it can place new ones, answer
`/proc/<pid>/maps`, keep `brk` and `mremap`, and bound `RLIMIT_AS` and `RLIMIT_DATA`. Every change is made in the switcher's address
space first (map, unmap, protect, remap); the record changes only after that succeeds. Where a call changes a part and then fails,
the record follows the part the guest kernel changed: an `mprotect` up to a hole, a move of several mappings up to the one that
failed, a fixed `mremap` that the guest kernel refused after it unmapped the place.

| Record | Holds |
|---|---|
| A mapping | Start, end, protection, shared or private, backing, NUMA policy, anonymous name, locked mark, may-write, may-execute, don't-fork, don't-dump |
| Backing | Anonymous; shared anonymous (an object ID from a global counter from 1 and an offset, kept across fork, used as a futex key; `/dev/zero` maps this way); named (`[heap]`, `[stack]`, `[vdso]`, `[vvar]`, `[vvar_vclock]`); a file (its real descriptor, path, offset, device and inode, and its System V segment when it is one) |
| An address map (one per address space) | Its address space; the mappings by start; reserved ranges (the sentry's executable ranges and the vDSO with 64 pages on each side); `brk` start and end; mapped and peak bytes; peak resident; the argument, environment and stack ranges and the raw auxiliary vector; the per-image places (mmap top, PIE base, stack ceiling, brk gap); `MCL_FUTURE`; `membarrier` registrations; the data length of the program (the file bytes of its highest segment, which `brk` counts against `RLIMIT_DATA`); code and data ranges; AIO contexts by page (an AIO call finds a context only while a mapping that may be read holds its page, else `EINVAL`, so an `mprotect` of the page to `PROT_NONE` makes each call on it `EINVAL`) |
| A process's sharing slot | The address map, shared by `vfork` and `CLONE_VM`, swapped by an exec |
| A process | A copy of its soft `RLIMIT_DATA` in one atomic word, so a process with no limit pays one load at a map or a protection change |

**Invariants**:

1. **A change joins no records.** A split stays split, with one exception: a `brk` growth extends the `[heap]` record that ends where
the growth starts, when the two agree in everything but their place. The guest kernel joins adjacent mappings that agree again,
so three places join records on demand, and no change of a mapping pays for it:

   - the count of mappings, only where the plain count would refuse a call, joins the records themselves, over the whole address
space, and the joined records stay ([the count of mappings](#the-count-of-mappings));

   - an `mremap` with no fixed place takes the records of its range as one mapping for that call; its move or growth then leaves one
record;

   - the renderers of `maps` and `smaps` join for the reader alone and change no record.

2. **Two adjacent records agree** when they have the same protection, sharing, NUMA policy, anonymous name, locked mark, may-write,
may-execute, don't-fork and don't-dump, and their backing continues: both anonymous; the same shared object at the offset that
follows; or the same open file (the same real descriptor object) at the offset that follows, with no System V segment. A named
record never joins. The page of an AIO context never joins.

3. A new map records `[vvar]` (4 pages) and `[vvar_vclock]` (2 pages) right below the vDSO's 2 recorded text pages, and reserves 64 pages
on each side of the vDSO. `[vvar]` and `[vvar_vclock]` are read-only, may never write or execute, and carry the don't-dump mark;
`[vdso]` is read and execute. These 8 pages count in the mapped bytes, as the kernel counts its special mappings, so an unmap of
them takes away exactly what they added.

4. Every reserved range also guards the page below it.

5. The mapped bytes change only by the new length less the bytes a change cut.

**A cut** of `[start, end)` takes the highest mapping below `end` that ends after `start`, removes it, reinserts its parts outside the
range (a file or shared offset moves with its part), and repeats until nothing overlaps; it answers the bytes removed.

| Constant | Value |
|---|---|
| Top of user space | `0x7fff_ffff_f000` |
| Mmap top before an exec | Top of user space less 128 MiB |
| PIE base before randomization | `0x5555_5555_4000` |
| Stack top before randomization | `0x7fff_fff0_0000` |
| Lowest placed mapping | `0x1_0000` |
| `MAP_32BIT` range | `0x4000_0000` to `0x8000_0000`, placed bottom-up |
| Stack size at an exec | At least 128 KiB, at most 128 MiB |
| `vm.max_map_count` | 65,530 at the sentry's start; a sysctl of the sentry ([io-and-pseudo-files.md](io-and-pseudo-files.md#proc)) |
| One populate request | 16 MiB ([populating a range](#populating-a-range)) |
| `/proc/<pid>/maps` name | After the head padded to 72 characters and one space: the 74th character ([io-and-pseudo-files.md](io-and-pseudo-files.md#exact-renderings)) |

**What `maps` and `smaps` show**: one line for each run of adjacent records that agree (invariant 2), from the first record's start to
the run's end, with the first record's fields. No record changes. So a mapping that a protection change split and made whole again
shows one line, as the kernel holds one mapping. `smaps_rollup` sums every record.

## Placement

- **Randomization at each exec**: one 32-byte `getrandom`; bytes 0 to 15 are `AT_RANDOM`; of the rest, word `a` and word `b` (little
endian) give the PIE base `PIE_BASE + (a & (2^28 - 1)) * 4096`, the mmap top (below) with `(a >> 28) & (2^28 - 1)` random pages, the
stack ceiling `STACK_TOP - (b & (2^22 - 1)) * 4096`, and the `brk` gap `((b >> 22) & 8191) * 4096`. `ADDR_NO_RANDOMIZE` turns it off,
never for a file with a set-ID bit (applied or not).

- **The kernel's `mmap_base` rule**: gap = stack rlimit plus a pad (the stack's random range of `2^22 - 1` pages when randomized, plus a
256-page guard), the limit alone if the sum overflows, clamped to at least 128 MiB and at most five sixths of user space; mmap top =
top of user space less the gap less the random pages, rounded up to a page. **Sanitizers depend on it**: ThreadSanitizer finds its
shadow above `0x7e80_0000_0000` only when mappings start where the kernel would put them.

- **Free-range search**: top-down from a top: take `end - len`, find the lowest blocker (a mapping, or a reserved range extended one page
down) that overlaps, move `end` to its start, repeat; below the lowest placed address answers `ENOMEM`.

- **A hint** without `MAP_FIXED` is rounded down to a page and taken when it is at least `0x1_0000`, ends within user space, and
overlaps no mapping, reserved range or guard page. Otherwise the free-range search places the mapping: with huge-page alignment for
a file mapping that qualifies (below), and never for an anonymous mapping that named a hint.

- **Huge-page alignment**: a file mapping (not System V) whose range covers a whole 2 MiB block of its file, and an anonymous or
shared anonymous mapping of a whole count of 2 MiB with no hint, are placed so the address equals the file offset modulo 2 MiB, as
the kernel's `thp_get_unmapped_area` does. The search asks for 2 MiB more and finds its lowest address `low`; the mapping starts at
`low + ((offset - low) mod 2 MiB)`, or at `low + 2 MiB` when that remainder is 0. With no room for the larger range, it is placed
normally. An `mremap` move uses the same rule with the offset of the moved range. Without it a first write to a 64 MiB shared file
mapping cost 11.5 times native; with it, 1.03 times (M-36).

- **`MAP_FIXED`**: an unaligned address answers `EINVAL`; past user space `ENOMEM`; `MAP_FIXED_NOREPLACE` over a mapping `EEXIST`; a
reserved range `ENOMEM`; over the sentry's own memory the switcher answers `EPERM`. `MAP_FIXED_NOREPLACE` implies fixed.

- **`RLIMIT_AS`**: refused (`ENOMEM`) when mapped bytes less the replaced range plus the new length pass the limit, so a replaced range
counts once. An `mremap` growth is held the same way: mapped bytes less what a fixed place replaces plus the growth.

- **The stack**: its size is `RLIMIT_STACK` clamped to 128 KiB and 128 MiB and rounded down to a page, then at most what `RLIMIT_AS`
leaves (the limit less the mapped bytes), and never below 128 KiB. It takes the highest free room below the stack ceiling, mapped
whole and fixed with no-reserve, `[stack]`, read-write (and executable when the program asks); no grows-down and no guard gap below
it. The sentry grows no stack at a fault, so an infinite limit maps the most.

## Memory calls

Every limit kept under the process state lock (`RLIMIT_AS`, `RLIMIT_DATA`, `RLIMIT_MEMLOCK`) is read **before** the map lock is taken:
no thread holds both. Checks run in the order given, which is the order of the Linux call except where
[known differences](#known-differences) names another. The flags of `mmap`, `mremap`, `msync`,
`mlock2`, `mlockall` and `membarrier` and the key of `pkey_mprotect` are read as 32 bits, as the kernel takes an `int`.

**Locked pages, the right to lock and the room.** The **locked pages** of an address map are the pages of its mapping records that
carry the lock mark (the kernel's `locked_vm`): one count for each address map, so the threads and the `CLONE_VM` processes that share
the map share it, and a fork's child starts at 0. The **right to lock** is a soft `RLIMIT_MEMLOCK` above 0, or `CAP_IPC_LOCK` (the
effective bit in the first user namespace). The **room** (the locked room) is the caller's soft `RLIMIT_MEMLOCK` in bytes divided by
4,096, in pages; a caller with `CAP_IPC_LOCK` has no room bound. A check compares the locked pages plus the pages the call adds with
the room. `SHM_LOCK` sets a segment's mark and charges nothing ([network-and-ipc.md](network-and-ipc.md#shared-memory)).

| Call | Order and answers |
|---|---|
| `mmap` | (1) an unaligned offset or a protection bit outside read, write, execute `EINVAL`; (2) the type is the low 4 bits of the flags: shared (1), private (2) or shared-validate (3), any other value `EINVAL`; (3) `MAP_HUGETLB`: a bad descriptor of a file mapping `EBADF`, then `ENOMEM` for an anonymous mapping of nonzero length with size bits 0, 21 (2 MiB) or 30 (1 GiB), else `EINVAL`; counted as a refusal; (4) not anonymous: the descriptor (`EBADF`); `/dev/zero` maps as anonymous memory but takes the file checks of step 6 first (flags, access, `noexec`); (5) anonymous with shared-validate `EINVAL`; `MAP_GROWSDOWN` on a shared mapping or on `/dev/zero` `EINVAL`; (6) a file: an `O_PATH` descriptor `EBADF`; offset plus length past `i64` `EOVERFLOW`; shared-validate with a flag outside `0x7c07f9f3` `EOPNOTSUPP`; a shared writable mapping of a descriptor not open for writing, or any mapping of a write-only one, `EACCES`; not a regular file or memfd `ENODEV`; executable on a `noexec` mount `EPERM`; `MAP_GROWSDOWN` `EINVAL`; (7) `MAP_LOCKED` without the right to lock (a soft `RLIMIT_MEMLOCK` of 0 and no `CAP_IPC_LOCK`) `EPERM`; (8) the count of mappings above `vm.max_map_count` after a join `ENOMEM`; (9) locked pages past the room `EAGAIN` (also for any mapping after `MCL_FUTURE`); (10) `MAP_32BIT` without fixed places bottom-up in its window, no room `ENOMEM`; (11) the placement step: a length of 0 `EINVAL`, a length that overflows when rounded to pages or exceeds the top of user space `ENOMEM`, a fixed unaligned address `EINVAL`, a fixed end past the top `ENOMEM`, `MAP_FIXED_NOREPLACE` over a mapping `EEXIST`, a reserved range `ENOMEM`; (12) `RLIMIT_AS` `ENOMEM`; (13) a private writable mapping past [the limit of data](#the-limit-of-data) `ENOMEM` (not asked for `MAP_GROWSDOWN`); (14) the switcher maps, then the record: the cut of the range and the new mapping, locked when `MCL_FUTURE` is set; (15) `MAP_LOCKED` marks it locked; (16) `MAP_POPULATE` without `MAP_NONBLOCK` [populates](#populating-a-range) the mapping, and the call answers the address whatever the populate answered. Other flags of a private or shared mapping are ignored. A mapping is may-write unless it is a shared mapping of a file or of `/dev/zero` whose descriptor is not open read-write; may-execute unless its mount is `noexec`. The sentry asks the guest kernel for no seal of a memfd: the guest kernel's own map refuses a sealed writable shared mapping. So a bad descriptor answers `EBADF` before any length check |
| `munmap` | An unaligned address or a length of 0 `EINVAL`; a length whose rounding or whose end overflows, or an end past user space, `EINVAL`; the switcher unmaps; then the cut. An unmap of the vDSO's pages subtracts their bytes |
| `mprotect`, `pkey_mprotect` | The protection is 64 bits. (1) `PROT_GROWSDOWN` with `PROT_GROWSUP`, or an unaligned address, `EINVAL`; (2) a length of 0 answers 0; (3) a length whose rounding or whose end overflows `ENOMEM`; (4) a protection bit outside read, write, execute and `PROT_SEM` (which means nothing on x86_64), or a key other than 0 or -1, `EINVAL`; (5) with `PROT_GROWSDOWN` or `PROT_GROWSUP`: no mapping in the range `ENOMEM`; `PROT_GROWSUP` answers `ENOMEM` when the first mapping starts above the address, else `EINVAL` (no mapping grows up); `PROT_GROWSDOWN` needs the first mapping to be `[stack]` (`EINVAL`) and takes the change down to that mapping's start; (6) the splits past the count of mappings `ENOMEM`; (7) the walk in address order: a hole ends it with `ENOMEM`; a shared mapping that may not write asked to write, or a mapping that may not execute asked to execute, ends it with `EACCES`; a private mapping that is not `[stack]` and becomes writable past the limit of data ends it with `ENOMEM`; (8) the switcher protects the part before the end of the walk and the record follows that part, then the walk's error is the answer. One whole mapping changes in place (JITs and garbage collectors do this constantly), else the middle parts are sliced |
| `brk` | Answers the old end for every refusal: below the start; the heap plus the program's data length past the soft `RLIMIT_DATA`; an end whose rounding overflows; a growth with the count of mappings above the limit, with the pages of data past `RLIMIT_DATA`, or, after `MCL_FUTURE`, with locked pages past the room; a growth that the map refuses (a neighbour, `RLIMIT_AS`, a reserved range). Growth maps a fixed no-replace `[heap]` (read-write, may execute) and joins it to the heap record before it; shrinking unmaps; the end keeps the exact value asked. It starts at the highest end of any loaded segment, rounded up to a page, plus the random gap |
| `mremap` | (1) `MREMAP_DONTUNMAP` `EINVAL`; (2) a growth of a mapping locked at the old address past the locked room `EAGAIN`; (3) an AIO ring page that grows `EFAULT`; (4) with `MREMAP_FIXED`, a count of mappings plus 5 above `vm.max_map_count - 1` after a join `ENOMEM`; (5) an unaligned old address or a new length of 0 `EINVAL`; flags other than `MREMAP_MAYMOVE` and `MREMAP_FIXED` `EINVAL`; fixed without may-move `EINVAL`; a length whose rounding overflows `EINVAL`; an old end that overflows, or no mapping at the old address, `EFAULT`; (6) fixed: an unaligned place, a new length or an end past user space, an overlap with the old range, or a reserved range `EINVAL`; (7) a new end that overflows `ENOMEM`; (8) not fixed and no longer than before: the tail is unmapped, across several mappings too, and the old address is the answer; (9) the range must be one mapping. Where it spans several records: not fixed, the records are taken as one when each follows the one before it and agrees with it, else `EFAULT`; fixed with the same length, **each mapping of the range moves in turn** by the same distance, in address order, a gap staying a gap, and a failure ends the call with the mappings before it moved; fixed with a new length `EFAULT`; (10) an old length of 0 on a private mapping `EINVAL`; a growth of `[vdso]`, `[vvar]` or `[vvar_vclock]` `EFAULT`; (11) `RLIMIT_AS` `ENOMEM`; a growth of a data mapping past the limit of data `ENOMEM`; (12) not fixed, the new end within user space, the room after the old end free (no mapping, reserved range or guard page) and no record starting there: grow in place; (13) else without may-move `ENOMEM`; (14) move to the fixed place or to a placed one. A guest refusal of the move with `EFAULT`, `EINVAL` or `ENOMEM` is taken as one that came after the guest kernel unmapped the place: the record drops the place, and the old tail when the call shrinks. `EAGAIN` and the switcher's `EPERM` come before the unmap and keep the record. An AIO context follows its page, also in a move of several mappings |
| `madvise` | (1) an advice the kernel does not know, or an unaligned address, `EINVAL`: known are 0 to 4, 8 to 25, 102 and 103, so the two advices that poison a page answer `EINVAL` for a length of 0 too, as a kernel built without memory failure; (2) a length of 0 answers 0; (3) a length whose rounding or whose end overflows `EINVAL`; (4) `MADV_DONTNEED`, `MADV_FREE`, `MADV_COLD` or `MADV_PAGEOUT` over a locked page `EINVAL`; (5) `MADV_DONTFORK`, `MADV_DOFORK`, `MADV_DONTDUMP`, `MADV_DODUMP`: under one hold of the map lock, the splits past the count of mappings `ENOMEM`, then the switcher's call, then, when it answered 0 or `ENOMEM` (a hole), the record's mark over the mapped parts; any other refusal leaves the record; (6) `MADV_POPULATE_READ` and `MADV_POPULATE_WRITE` [populate the range](#populating-a-range), `EINTR` at a fatal signal; (7) every other advice goes to the switcher, which serves its own list ([switcher.md](switcher.md#errors-of-each-request)) and answers `EINVAL` for the rest. `MADV_WIPEONFORK` and `MADV_KEEPONFORK` reach the guest kernel; the record does not track them |
| `mlock`, `mlock2` | (1) `mlock2` flags beyond `MLOCK_ONFAULT` `EINVAL`; (2) no right to lock `EPERM`; (3) the range rounded out to pages with the kernel's wrapping arithmetic; (4) the pages of the range plus the locked pages past the room, after subtracting what the range holds locked already, `ENOMEM`; (5) an end that overflows `EINVAL`; (6) a length of 0 answers 0; (7) the splits past the count of mappings `ENOMEM`; (8) a hole `ENOMEM`; (9) the marks are set; then a mapping of the range with no read protection answers `ENOMEM` unless `MLOCK_ONFAULT`, as the kernel's populate of it fails. Locks are **marks**: the guest has no swap |
| `munlock`, `munlockall` | `munlock`: the same rounding; an end that overflows `EINVAL`; a length of 0 answers 0; the splits past the count `ENOMEM`; a hole `ENOMEM`. `munlockall` clears every mark and `MCL_FUTURE` |
| `mlockall` | Flags 0, unknown, or `MCL_ONFAULT` alone `EINVAL`; no right `EPERM`; `MCL_CURRENT` with the mapped pages past the room `ENOMEM`; then `MCL_FUTURE` is set or cleared as the flags say, and `MCL_CURRENT` marks every mapping |
| `mincore` | Unaligned `EINVAL`; a range that overflows or passes user space `ENOMEM`; a vector past user space `EFAULT`; no page answers 0; a hole `ENOMEM`; the guest kernel fills the vector when the thread's enter carries the call ([platform.md](platform.md#carried-calls)), its `EFAULT` for a vector the application may not write being the call's own, and any other error of the guest kernel bringing the call back to the answer below; a thread whose enter may carry no call answers every page resident, written 4,096 pages at a time. That is a traced thread, and every thread while an armed `O_ASYNC` file of every kind exists anywhere in the sentry: an inotify instance, or a socket outside `AF_UNIX`, `AF_INET` and `AF_INET6` ([io-and-pseudo-files.md](io-and-pseudo-files.md#the-events-of-a-call)); a terminal is never armed |
| `msync` | (1) unaligned, an unknown flag, or `MS_ASYNC` with `MS_SYNC` `EINVAL`; (2) the length rounds up with the kernel's wrapping arithmetic; an end that overflows `ENOMEM`; a length of 0 answers 0; (3) `MS_INVALIDATE` over a locked page `EBUSY`; (4) a hole without `MS_SYNC` `ENOMEM`; (5) **only `MS_SYNC` writes**: one data sync (`fdatasync`) of each file that a shared may-write mapping of the range maps, the pieces of one mapping counting once, each file held so that an unmap by another thread cannot close it first; (6) a hole then answers `ENOMEM`, after the rest of the range was written. `MS_ASYNC` and `MS_INVALIDATE` alone write nothing |
| `membarrier` | Flags other than 0 `EINVAL`; `QUERY` answers 0 on purpose; `REGISTER_GLOBAL_EXPEDITED` (4) and `REGISTER_PRIVATE_EXPEDITED` (16) answer 0 and are recorded; `GET_REGISTRATIONS` (512) answers the record; `GLOBAL`, `GLOBAL_EXPEDITED` and a registered `PRIVATE_EXPEDITED` run the guest's global barrier (about 9 ms on 4 vCPUs, M-176); an unregistered `PRIVATE_EXPEDITED` `EPERM`; `SYNC_CORE`, `RSEQ` and the rest `EINVAL`. The command is read as 32 bits |
| `memfd_create` | [io-and-pseudo-files.md](io-and-pseudo-files.md#descriptor-makers) |
| `shmat`, `shmdt` | [network-and-ipc.md](network-and-ipc.md); a segment maps as a shared file mapping named `/SYSV<key> (deleted)`; `RLIMIT_AS` applies |
| Refused | `pkey_alloc` (`ENOSPC`); `pkey_free` (`EINVAL`); `rseq` (`ENOSYS`); `userfaultfd`, `modify_ldt`, `migrate_pages`, `move_pages`, `remap_file_pages` have no handler (`ENOSYS`, counted). `userfaultfd` stays refused by design: an argument copy at an exit must never wait for a fault a tenant serves |

### The count of mappings

`vm.max_map_count` bounds the mappings of one address space, as the kernel counts them. The record holds more records than the kernel
holds mappings, because a change joins none (invariant 1). So a check first compares the plain count of records; only when that would
refuse, it joins every record with the one before it where the two agree (invariant 2), over the whole address space, and compares
again. No change of a mapping pays for the join.

| Call | Refused (`ENOMEM`) when, after the join |
|---|---|
| `mmap`, a `brk` growth | The count is above the limit |
| `mprotect`, `mlock`, `munlock`, the four marking advices of `madvise`, `mbind`, `PR_SET_VMA` | The count plus the splits of the range is above the limit; a split is an end of the range that falls inside a mapping (0, 1 or 2) |
| `mremap` with `MREMAP_FIXED` | The count plus 5 is above the limit less 1, checked before the guest kernel's move so that a guest `ENOMEM` means "after its unmap" |
| `munmap` | Never checked |

Evidence (sandbox-lab): historical measurement. A guard page set and cleared at 40,000 places of one mapping left three records for
the kernel's one mapping each time; without the join, 7,246 of its calls failed, the first with `ENOMEM`, and the next `mmap`
answered `ENOMEM`, where none fails natively (M-174). The fix costs no hot path: the user instructions of three file workloads stayed
within 0.2 % (M-177).

### The limit of data

A process with a finite soft `RLIMIT_DATA` sums its data mappings where a call would make more; a process with none pays one atomic
load, which showed in none of three file workloads (M-178). **Data** is a private mapping with write protection that is not `[stack]`. The rule is the kernel's `may_expand_vm`: the pages
of data plus the new pages must be within the soft limit; where the soft limit is 0, within the hard limit.

| Where | New pages counted |
|---|---|
| `mmap` of a private writable mapping | The length less the bytes of every mapping a fixed place replaces (never below 0). A `MAP_GROWSDOWN` mapping is not asked: the kernel takes it as a stack |
| `mprotect` that adds write | Each private mapping that is not data yet and not `[stack]`, in address order, the parts before it added. The check is skipped where the mapped bytes plus the part already pass `RLIMIT_AS`, as the kernel compares the old and the new flags |
| `mremap` growth of a data mapping | The growth |
| `brk` growth | The growth, against the soft limit only; and the heap's length plus the program's data length must be within the soft limit |

No count is kept at a change of the record: the sum walks the records, only for a process with a limit. The record keeps no
grows-down mark, so a `MAP_GROWSDOWN` mapping counts as data after its map (a known difference).

### Populating a range

To populate a range is to fault it in: `MAP_POPULATE` without `MAP_NONBLOCK`, `MADV_POPULATE_READ` (22) and `MADV_POPULATE_WRITE`
(23). After an `mmap` the populate runs with the map lock released, with `MADV_POPULATE_WRITE` for a private writable mapping,
`MADV_POPULATE_READ` for any other mapping with a protection, and nothing for a mapping with none.

1. The sentry asks the switcher for at most 16 MiB at a time.

2. Before each request it checks whether the thread is interrupted and its process is ending or has `SIGKILL` pending. If so it stops:
`madvise` answers `EINTR`, and `mmap` answers its address.

**Why pieces**: the guest kernel stops a populate only at a fatal signal of the sentry thread itself, and the sentry's kill is no such
signal. One request for the whole range would run to its end whatever the kill, so the [memory watch](#the-memory-watch) could not
end a process that fills its cgroup before the guest kernel's OOM killer ends the sentry. The piece size is a design goal, not
measured: faulting 16 MiB takes about a millisecond, a request a few microseconds.

**Fork of the record**: the child's record copies the parent's less the don't-fork mappings (their bytes leave the mapped count); locks
and `MCL_FUTURE` are cleared; AIO contexts are emptied; `membarrier` registrations and don't-dump marks stay; the peaks reset. The
switcher makes a copy-on-write clone after the sentry flushes the writes it deferred to the next enter, with the parent's map lock held
across the clone.

**NUMA**: one node, node 0. Modes 0 to 6 with `MPOL_F_STATIC_NODES` or `MPOL_F_RELATIVE_NODES` (not both) and
`MPOL_F_NUMA_BALANCING` (only with bind or preferred-many); node masks of at most 32,768 bits with no node but 0 (`EINVAL`); a preferred
policy with no node is local; an empty mask for bind, interleave or preferred-many `EINVAL`. `set_mempolicy` is per thread and inherited;
`mbind` records per mapping (the splits past the count of mappings `ENOMEM`, a hole `EFAULT`) and moves nothing; `MPOL_MF_MOVE_ALL` needs
`CAP_SYS_NICE`, which no tenant holds (`EPERM`). `get_mempolicy` writes `maxnode - 1` bits rounded up to 64 with wrapping arithmetic,
so a `maxnode` within a word of the top writes no byte and answers 0, as Linux does.

## The memory watch

The guest kernel's OOM killer scores the sentry by the sentry's own pages. The tenants' pages lie in application address spaces, which
are no task's memory. At the cgroup's limit the guest kernel therefore ends the sentry, and every tenant process with it. **The sentry
ends one tenant process itself first**: while memory that reclaim cannot drop is at the cgroup's soft limit (`memory.high`), or while
file pages churn there.

The rules below (the reading, the judge, the choice, the soft limit) make no call and allocate nothing. They live in one library
that the sentry, the guest agent's guard and the launchers share, so all decide alike. The same library holds the launcher's
read-ahead ([what a launcher owes the watch](#what-a-launcher-owes-the-watch)), which opens, reads and advises a file.

### What it holds

| Item | Value |
|---|---|
| The cgroup | The sentry's own: the line `0::<path>` of `/proc/self/cgroup` under `/sys/fs/cgroup`, taken only when its file system is cgroup2 (magic `0x63677270`): the guest kernel keeps the line after an unmount of the hierarchy. The sentry opens the directory before its confinement; a confined sentry keeps a copy of that mount in its own root in place of the first descriptor, and its Landlock rules give it read access only |
| The files | `memory.events`, `memory.stat`, `memory.high`, `memory.max`, opened once from that directory with `openat2` (`O_RDONLY`, `O_CLOEXEC`, `RESOLVE_NO_SYMLINKS`, `RESOLVE_NO_MAGICLINKS`) and kept for the sentry's life. The watch writes nothing there |
| No watch | No cgroup2: no watch and no record. A file of the four that does not open: the sentry closes those it opened, records `memory watch off` with the file's name and the error number, at level info for `ENOENT` (no memory controller) and at level warn for any other error, and starts with no watch. The guest kernel alone acts then |
| The thread | One thread with a 128 KiB stack, blocked in `ppoll`. An idle sentry pays the stack and no CPU (design goal, not measured) |
| The buffers | One 8 KiB text buffer (a `memory.stat` of a 6.x kernel holds about 1.5 KiB), written whole when it is made, a list made with room for 256 processes, and the wait's descriptor set, all before the first wait: a wait allocates nothing. A look charges no new page to a cgroup at its limit; an end allocates the frame of its event, and grows the list where more processes live |
| The first look | Made at the start, before the thread starts, where `memory.high` holds a number and the reading succeeds: it sets where counting starts, so the look at the first change can act |
| The switch | One shared flag, "early kills off", stored with release order and loaded with acquire order. The control request `MemoryGuard {early_kill}` stores the opposite of `early_kill` in it ([confinement.md](confinement.md#control-channel)), so a later request turns ends on again; a sentry that got no request ends processes |

### One look

A **reading** is taken with `pread` at offset 0, `memory.events` first and then `memory.stat`. Lines are `key value`; a value is decimal
digits only; unknown keys are ignored.

| Field | Source |
|---|---|
| `anon`, `file`, `shmem`, `kernel`, `slab_reclaimable` | The keys of the same names in `memory.stat`, in bytes |
| `kernel_parts` | The sum of `slab_unreclaimable`, `kernel_stack`, `pagetables` and `percpu`, for a kernel that names no total |
| `file_refaults` | `workingset_refault_file` |
| `major_faults` | `pgmajfault`; recorded only. A major fault counts every first read of an uncached page, so it says nothing of a churn |
| `high_events`, `max_events`, `oom_events`, `oom_kills` | `high`, `max`, `oom`, `oom_kill` of `memory.events` |

- **Held** memory, which the kernel cannot reclaim without ending a process (a guest has no swap):
`anon + shmem + max(kernel - slab_reclaimable, kernel_parts)`.

- **The margin** of a limit: `min(limit / 64, 16 MiB)`.

- **The limit** of the judge is `memory.high`. A `memory.high` of `max` means no soft limit: nothing holds an allocator back while
the sentry acts, so the watch does nothing.

### The loop

1. Wait in `ppoll` for `POLLPRI` on `memory.events`, which the kernel sets when a charge passes a limit and keeps set until the file is
read. With no churn count in progress the wait has no timeout; with one, it ends after 1 s.

2. Take a reading. **The read of `memory.events` always comes first**, whatever the look finds: it clears `POLLPRI`, or the wait would
wake at once for ever.

3. Read `memory.high`. With no soft limit, a failed read, or a failed reading of step 2, go to step 9.

4. Ask the judge (below). Unless it answers "end a process" with a cause, go to step 9.

5. If early kills are off, go to step 9.

6. If the process that the watch ended last, less than 10 s ago, still holds its address space, wait as step 8 does and go to step 9:
its memory is on its way back, and a second end frees nothing sooner. **Unless others still charge past it**: held memory grew by
more than the margin since that end, or `max_events` rose past its value there. Several allocators at the wall then go on while the
first exits, the hard limit comes, and the guest kernel's OOM killer would end the sentry; go on to step 7.

7. Read `memory.max`; the choice weighs against its pages, or against `memory.high` where the hard limit is `max` or its read fails.
End the chosen process (below). If no process is worth ending, go to step 9.

The judge's answer of step 4 already counts as an end: where step 5, 6 or 7 ends nothing, the gap of 2 s still starts.

8. Wait for the memory to come back, at most 2 s, reading every 20 ms. When held memory plus the margin is below `memory.high`, or
others still charge past the last end as step 6 says (held memory more than the margin above its value at that end, or `max_events`
past it), **lift the gap**: the next look may end another process at once. Go to step 1 with no pause.

9. Pause 50 ms, then go to step 1. Past the soft limit the events change at each charge, and the guest kernel's OOM killer acts
within a second of the hard limit.

### The judge

State: the last reading and its time; the refaults and the time a churn rate counts from; a count of churn looks; the time of the last
end. Each look, in order:

1. The first look stores the reading, sets the churn base, and waits.

2. `oom_kills` rose: the guest kernel ended a process. Set the time of the last end to now, clear the churn count, reset the churn base,
and wait: the kernel's kill gets the same gap as the watch's own.

3. **At the limit** means `high_events`, `max_events` or `oom_events` rose since the last reading. Not at the limit: clear the churn
count, reset the churn base, and wait.

4. Let `elapsed` be the time since the churn base (both times are the looks' own clock reads). If `elapsed` is at least 1 s: the
rate is the refaults since the base times 1,000 divided by `elapsed` in milliseconds. The look **churns** when `elapsed` is at most
3 s and the rate is at least `max(1,024, file / 4,096 / 4)` pages a second (the larger of 1,024 pages and a quarter of the cgroup's
file pages). A churning look adds 1 to the count; any other look of this step clears it. Then reset the churn base to this look.
A look with `elapsed` below 1 s changes neither the count nor the base. A watcher that looks more often than once a second still
needs three seconds of churn.

5. If the last end is less than 2 s ago (and the gap is not lifted), wait.

6. The cause: **wall** when held memory plus the margin reaches the limit, or `max_events` rose (a charge reached the hard limit all the
same: the hold did not hold, and the kernel's OOM killer is next, whatever file pages the cgroup still has); else **churn** when
the count reached 3; else wait.

7. Set the time of the last end to now, clear the churn count, and answer the cause.

A rise of `high_events` counts as "at the limit" only for a judge of the soft limit, which the sentry's is: the kernel holds an allocator
back and reclaims at `memory.high`, so file pages can churn there with no charge ever reaching the hard limit. The guest agent's guard
judges the hard limit and counts `max` and `oom` only.

### The choice and the end

1. Copy the process table: read its count under the table lock, grow the list off the lock (room for the count plus 64), then copy
under the lock. A new page of the list can wait at the soft limit, and every fork and exit takes that lock.

2. Weigh each process. Pass over: a process that is exiting or a zombie; one with `SIGKILL` pending; one with no thread; a `vfork`
child whose parent still waits (its memory is its parent's). The pages are the resident pages of its address space, as the switcher
reports them through the first thread's own handle (a failed read counts 0 pages). They are **not** read under the process's map
lock, which a call holds while the kernel populates a mapping: the end must not wait for the call that fills the cgroup.

3. Pass over a process with no resident page or with an `oom_score_adj` of -1,000. The score is
`pages + oom_score_adj * (limit_pages / 1000)`, as the kernel's `oom_badness`. The highest score is the victim; equal scores have no
defined order.

4. Log `memory end` at level warn with the PID, the `comm`, the resident pages and the cause (`wall` or `churn`).

5. Send the event `EndedForMemory {pid, cause, comm, rss_pages}` to every launcher connection, **before** the signal, so the process's
exit event cannot overtake it. The cause is one byte: 0 wall, 1 churn.

6. Send `SIGKILL` to the victim as a kill from user 0 and PID 0, and end in their place its threads in a killable sleep
([platform.md](platform.md#the-end-in-a-threads-place)).

7. Do the same to every other process that shares the victim's address map, as the kernel's OOM killer does: ending one of them frees
nothing.

### Settings

| Setting | Value | Chosen by |
|---|---|---|
| Soft limit a launcher writes | `limit - limit / 16` ([integration.md](integration.md#the-memory-soft-limit); the guest agent writes it beside the workload's `memory.max` where the sentry runs; the OCI runtime writes it where a container's spec sets a positive memory limit and names no `memory.high`, and writes `max` for a limit of -1) | Design goal, not measured |
| Pause after a look that ended nothing | 50 ms | Design goal, not measured |
| Churn count period | 1 s | Design goal, not measured |
| Churn looks before an end | 3 | Design goal, not measured: a burst passes within fewer |
| Churn floor | 1,024 pages a second, and a quarter of the cgroup's file pages | Design goal, not measured: a one-pass read of new files counts nothing |
| A look says nothing of a rate after | 3 s | Design goal, not measured |
| Least time between two ends (the gap) | 2 s, lifted as step 8 of the loop says | The drill below: without the lift, four allocators outran the watch |
| Read period while an end frees its memory | 20 ms | Design goal, not measured |
| Longest wait for an ended process that still holds its memory | 10 s | Design goal, not measured; the guest agent's guard waits as long |
| Margin | A sixty-fourth of the limit, at most 16 MiB | Design goal, not measured |
| Thread stack, text buffer, list room | 128 KiB, 8 KiB, 256 (plus 64 at the copy) | Design |
| Early kills | On, until a `MemoryGuard` request turns them off | The node's create option that turns early kills off |

### What a launcher owes the watch

1. It writes the soft limit. With no `memory.high` the watch is idle.

2. Before the sentry's cgroup holds the sentry, it brings the sentry binary's loaded segments into the page cache with
`posix_fadvise(POSIX_FADV_WILLNEED)`, so the pages are charged to the launcher's cgroup. It reads the first 4,096 bytes of the
file; for a little-endian ELF64 file it advises the file range (offset, file size) of each `PT_LOAD` header; for any other file, or
headers past those bytes, the whole file (a header size below 40 counts as no ELF64 file). Nothing is copied into the launcher,
and a cached page keeps its charge. The guest agent logs a failure of the read-ahead and goes on; the OCI runtime fails the create.

3. The guest agent sends `MemoryGuard` to the running sentry when the node sets the option, and to each sentry it launches later
right after the hello, before any process starts.

4. On `EndedForMemory` the guest agent marks the process's end as an OOM kill, and records the PID, the `comm` (at most 64
characters, printed escaped) and the resident bytes.

Items 3 and 4 are the guest agent's alone. The OCI runtime writes the soft limit and makes the read-ahead (items 1 and 2), sends no
`MemoryGuard` (its sentry keeps early kills on, the default) and keeps no connection that would hear `EndedForMemory`: a container's
process that the watch ends exits killed by `SIGKILL`, as its waiter sees it, and the sentry's log holds the `memory end` record with
its PID, `comm`, pages and cause ([oci.md](oci.md)).

**Why the read-ahead**: the sentry's code is page cache, and the kernel charges a page to the cgroup that first reads it. After a drop
of caches that was the workload's cgroup; its reclaim took the code at the limit, the watch's thread faulted it back while the kernel
held it back at `memory.high`, and the kernel's killer ended the sentry first.

Evidence (sandbox-lab): historical measurement, the OCI drill of four containers, three runs. One allocator at a 128 MiB limit: one
process ended at the wall. Four allocators of 256 MiB at 128 MiB: four ended at the wall within 300 ms. A holder of 100 MiB with reads
of a 96 MiB file at 160 MiB: the holder ended for a churn. `tail /dev/zero` at 128 MiB: ended. Each container ran on, with no kernel
OOM kill, and `max` events stayed 0 in the first two. Before the read-ahead and the lifted gap the four-allocator case lost the sentry
to the kernel in each run, and the one-allocator case after a drop of caches (M-170).

**Known limits**: the victim is the process that holds the memory, not always the one that reads the files; the kernel counts refaults
for the whole cgroup. The sentry sets no OOM score of its own (it keeps the one its launcher gave it; the OCI runtime gives it the
container's `oom_score_adj`), so the guest kernel still ends the whole sentry when the watch falls behind.

## The ELF loader

**Parse** (bad means `ENOEXEC` for a program, `ELIBBAD` for an interpreter):

1. Read 64 bytes. An interpreter shorter than 64 bytes that starts with the ELF magic answers `EIO`.

2. Fewer than 64 bytes, no magic, not 64-bit, not little-endian, or not x86_64: bad.

3. A program's type other than `ET_EXEC` or `ET_DYN`: `ENOEXEC` (an interpreter's type is checked at load).

4. Program header size other than 56, no headers, or more than 4,096 bytes of them: bad; a short read of them: bad.

5. A program's first `PT_INTERP`: size below 2 or above 4,096 `ENOEXEC`; a short read `EIO`; not NUL-terminated `ENOEXEC`; cut at the
first NUL. An interpreter's own `PT_INTERP` is ignored.

**Load segments**:

1. A type other than `ET_EXEC` or `ET_DYN` `ELIBBAD`; no `PT_LOAD` `ENOEXEC`.

2. For `ET_DYN`: the span is the lowest page to the highest end, over the segments in any order; an end that overflows `EINVAL`. The
interpreter goes top-down from the mmap top. A program aligns to the largest `p_align` that is a power of two (at least a page; any
other value counts for nothing): the PIE base lowered to that alignment when the span fits there, else a top-down search of
`span + alignment - 4096` rounded up to the alignment.

3. For each `PT_LOAD` in header order: `filesz > memsz`, or a file part whose address differs from its offset modulo the page,
`EINVAL`; a `memsz` above the top of user space, or a segment that ends past it, `EINVAL`, an empty segment too. The file part is a
private fixed mapping of the file; when `memsz > filesz`, the segment is writable and its file part ends inside a page, the rest of
that page is zeroed; the rest of `memsz` is anonymous, read-write plus execute when the segment is executable. A segment with no
file bytes is anonymous from the start of its page.

4. `AT_PHDR` is the address of the program headers inside the first `PT_LOAD` that holds them, else 0 (not taken from `PT_PHDR`).

5. The loader also answers: where `brk` starts (the highest end of `memsz`); the data length (the highest end of file bytes less the
highest segment start); and the code and data ranges that `/proc/<pid>/stat` shows.

**Executable stack**: the program's **last** `PT_GNU_STACK` decides, by `PF_X`. A program with no `PT_GNU_STACK` gets a stack that does
not execute, as x86_64 gives since Linux 5.8.

**The stack image**: from the top down: the executable's name, `"x86_64"`, the environment and argument strings (last first), 16-byte
alignment, the 16 random bytes, then `argc`, `argv`, `envp` and the auxiliary vector at a 16-aligned stack pointer. Running out of room
is an `E2BIG` of the build, which comes past the point of no return and so ends the process by `SIGSEGV` ([exec](#exec), step 4); the
argument budget, checked before, keeps the strings within a quarter of the stack where the stack limit is 512 KiB or more; a smaller
limit, or an `RLIMIT_AS` that shrinks the stack, can leave less room than the budget. The image is written in 1 MiB requests. The vector is kept, to its null entry, for `/proc/<pid>/auxv`.

| Order | Entry | Number | Value |
|---|---|---|---|
| 1 | `AT_PHDR` | 3 | The address of the program headers, or 0 |
| 2 | `AT_PHENT` | 4 | 56 |
| 3 | `AT_PHNUM` | 5 | The count of program headers |
| 4 | `AT_PAGESZ` | 6 | 4,096 |
| 5 | `AT_BASE` | 7 | The interpreter's base, or 0 |
| 6 | `AT_FLAGS` | 8 | 0 |
| 7 | `AT_ENTRY` | 9 | The program's entry |
| 8 to 11 | `AT_UID`, `AT_EUID`, `AT_GID`, `AT_EGID` | 11, 12, 13, 14 | The new credentials' IDs, not translated |
| 12 | `AT_SECURE` | 23 | 1 for a secure exec ([exec](#exec), step 8), else 0 |
| 13 | `AT_CLKTCK` | 17 | 100 |
| 14 | `AT_RANDOM` | 25 | The address of the 16 random bytes |
| 15 | `AT_PLATFORM` | 15 | The address of `"x86_64"` |
| 16 | `AT_HWCAP` | 16 | `0x178bfbff` |
| 17 | `AT_HWCAP2` | 26 | 2 |
| 18 | `AT_EXECFN` | 31 | The address of the executable's name |
| 19 | `AT_SYSINFO_EHDR` | 33 | The vDSO's address; only when the address space has a vDSO |
| 20 | `AT_MINSIGSTKSZ` | 51 | The value the guest kernel gave the sentry in its own auxiliary vector; left out when that is 0 |
| Last | `AT_NULL` | 0 | 0 |

`AT_MINSIGSTKSZ` is the guest kernel's to name: a signal frame holds the FPU state the guest kernel saves, and a C library sizes an
alternate stack from it (`sysconf(_SC_SIGSTKSZ)`). There is no `AT_RSEQ_*`.

## Exec

**Arguments** are read a page at a time (16 pages cached; the strings of an everyday exec lie on 2 to 4 pages). The budget is
`RLIMIT_STACK / 4` clamped to 128 KiB and **2 MiB**; each string costs its length plus 9 bytes and holds at most 131,072 bytes with its
NUL (`E2BIG`); a fault `EFAULT`. An empty `argv` gets one empty string (9 bytes of the budget). The path holds at most 4,095 bytes;
empty `ENOENT`. The strings of an exec in flight live in the sentry's heap, each in an allocation of its own, so short strings take
several times their bytes there; this is why the bound is 2 MiB, as the reference user-space kernel's, and not the kernel's 6 MiB. The
default stack limit of 8 MiB gives 2 MiB either way.

**The deferred `RLIMIT_NPROC`**: a `setuid`, `setreuid` or `setresuid` that changed the real user to one that is not root and holds
more tasks than its limit (the caller left out) fails no such call and marks the thread. The thread's next exec, after it read the path
and before the flags of `execveat`, answers `EAGAIN` while that user still holds more tasks than the limit (the caller included); an
exec under the limit clears the mark. A clone that passes the limit clears the caller's mark and gives it to the child.

**`execveat`**: an empty path needs `AT_EMPTY_PATH` (`ENOENT`); then the deferred `RLIMIT_NPROC`; flags other than `AT_EMPTY_PATH` and
`AT_SYMLINK_NOFOLLOW` `EINVAL`; a final link with no-follow `ELOOP`; an empty path runs the descriptor's object (a regular file or
memfd, else `EACCES`; on a `noexec` mount `EACCES`), named `/dev/fd/N`; an `O_PATH` or write-only descriptor is reopened through
`/proc/self/fd/N` as the sentry. A relative path from a directory descriptor is one lookup from that directory and is named
`/dev/fd/N/path`. A program found through a descriptor with no record of its mount gets no set-ID identity.

**Opening** the program, in order: the lookup opens it read-only and non-blocking (a FIFO answers at once), or, where that open answers
`EACCES`, resolves it without a right to read; a `noexec` mount `EACCES`, decided by the mount of the program the lookup resolved, not
the mount the path names; a trailing `/` on a non-directory `ENOTDIR`; a regular file (`EACCES`) the caller may execute (the guest
checks with the worn identity, its error). A link of the sentry's `/proc`, such as `/proc/self/exe`, is followed,
at most 40 times. An execute-only file is opened again in the sentry's own identity through the link of the descriptor that was
checked, and its device and inode must match the object checked (`EACCES`); such an image makes the process undumpable, and its user
namespace for `/proc` reads is the nearest one that maps both the file's owner and group.

**Scripts**: the first 256 bytes; the line ends at the first newline, and with none it runs only when the interpreter's name ends inside
the bytes; a carriage return is part of the name; trailing spaces and tabs are trimmed; the argument is the rest of the line. A bad line
`ENOEXEC`; more than 5 levels `ELOOP`; a script found through a close-on-exec descriptor `ENOENT`. The new `argv` is the interpreter, its
argument, the script's name as given, and the old `argv` past its first entry.

**Order of an exec**:

1. Resolve scripts, parse the ELF, open and parse the interpreter. Errors here reach the caller.

2. Create the new address space and make the program its executable: a program open for writing answers `ETXTBSY` before the point of
no return (only the program, not the interpreter or a script).

3. Make the new map, read 32 random bytes and randomize.

4. Load the program's segments, then the interpreter's, then set the start of `brk`. **A failure here ends the process by `SIGSEGV`**,
because the kernel maps after its point of no return too. The same holds for the stack's build (step 8) and for an error of step 5
other than `ERESTARTNOINTR`.

5. **End the other threads.** The first exec wins; a second answers `ERESTARTNOINTR`. The caller interrupts the others, ends in their
place those in a killable sleep ([platform.md](platform.md#the-end-in-a-threads-place)), and waits until it
is the only thread and, when it is not the leader, until the leader left the table. It looks for sleeping threads again after 10 ms,
then after twice as long each time, at most 1 s. A fatal signal or the process's end stops the wait with `ERESTARTNOINTR`, before
any thread ended. A caller that is not the leader takes the leader's PID, leaves its old ID in its PID namespaces, hangs up the
pidfds of `PIDFD_THREAD` that named its old ID, and takes the leader's place in its children's creator records.

6. **The point of no return.** Take the process's credential guard, a lock that an attach of a tracer and a read or write of the
process's memory by another process also take. It is held from the credential decision to the swap of the address map, so no such
check sees the old image with the new credentials, or the reverse. No holder waits for anything while it holds it.

7. Compute the credentials. A set-ID bit is honored unless the mount is `nosuid` or `no_new_privs` is set; the caller's user namespace
must map both the file's owner and its group; set-group-ID needs `S_IXGRP`. Then the kernel's capability rules for exec:
keep-caps cleared; a changed effective ID clears the ambient set; uid 0 (or effective uid 0) of the namespace, unless
`SECBIT_NOROOT`, gets `inheritable | bounding` within the honored set (the sixteen of a root tenant in the first namespace, all in a
namespace a process made); permitted is that set plus the ambient set; effective is permitted for effective uid 0, else the ambient
set. No file capabilities are read. **An unsafe exec** (`no_new_privs`, a filesystem context another thread shares, or a tracer
that does not hold `CAP_SYS_PTRACE` over the caller's namespace) that changed an ID or gained a capability keeps the permitted set
within the old one, and puts the effective IDs back to the real ones when the caller lacks `CAP_SETUID` or has `no_new_privs`. The
saved and filesystem IDs become the effective ones.

8. Build the stack. The exec is **secure** (`AT_SECURE`) when an effective ID changed, the new effective user or group differs from
the old real one, or, for a real user that is not root, the effective user is root or the permitted set holds a capability the
ambient set lacks.

9. Set dumpability from the caller's old IDs: dumpable when the program is readable and the old effective IDs were the old real ones. A
secure exec clears the parent-death signal. Then commit the credentials, which clears both flags when an effective or filesystem ID
changes or a capability is gained ([credentials](#credentials)), and always gives a new credential ID. Then `comm` (the base name of
the path the caller gave, a script's own name and not its interpreter's, or the image's own file name for a descriptor alone; less
` (deleted)`; its first 15 bytes, kept as bytes whatever their encoding), the memory's user namespace and the executable path. A set-ID file clears the personality bits
`READ_IMPLIES_EXEC`, `ADDR_NO_RANDOMIZE`, `ADDR_COMPAT_LAYOUT` and `MMAP_PAGE_ZERO`.

10. Swap the address map and release the credential guard. The old map is dropped with no lock held. Drop the argument copies and
withdraw the published answers.

11. **Keep the thread's old address space, off the exec's path**, so the guest kernel's teardown of a fork's copy does not run inside
the exec. The space is not kept when another process still uses it (a `vfork` child's old address space is its parent's), which is dropped
at once; when it is the empty space of a process's first image; or when the thread still keeps the space of an earlier exec
(the newer one is then dropped on the exec's path). [The old address space](#the-old-address-space-of-an-exec) says when it goes.

12. Give a new copy of the signal-action table: handled signals become default, ignored ones stay ignored. Unshare a descriptor table
that another thread holds; disarm the alternate stack; clear the child-TID address and the robust list; clear the number slots of
the descriptor table and name anew in the new address space ([platform.md](platform.md#when-slots-leave)); close the close-on-exec descriptors;
reset the FPU; set `rip` to the entry, `rsp` to the stack, `rflags` to `0x202`.

13. Count the exec, clear POSIX timers (`ITIMER_REAL` stays), release a `vfork` parent, and last report the ptrace exec event with the
thread's ID before the exec. A `setpgid` of the process from its parent answers `EACCES` from here on.

### The old address space of an exec

The address space that step 11 keeps goes at the first of three events: the thread's first sleep in a wait of its new program, its
end, or a sweep 10 ms after the exec. The sweep runs on the end-wait thread, which serves no request. While the old address space
of a fork's child lives, each page the parent writes is copied and both copies stay, and a record lock or `flock` of a file that
the old image mapped stays held. The old-space slot, the sweep, its timer and the measurement that chose 10 ms are in
[platform.md](platform.md#an-execs-old-address-space).

## Processes and threads

`fork` is `clone(SIGCHLD)`; `vfork` is `clone(CLONE_VM | CLONE_VFORK | SIGCHLD)`. `clone` takes the low 32 bits of its flags, and writes
a pidfd's number at the parent-TID address (`CLONE_PIDFD` with `CLONE_PARENT_SETTID` `EINVAL`).

**`clone3`**, in order: a size above 4,096 `E2BIG`; below 64 `EINVAL`; a nonzero byte past the 88 bytes the sentry knows `E2BIG` (a
fault of that read `EFAULT`); at most 88 bytes are read. The words are, from 0: flags, pidfd, child TID, parent TID, exit signal,
stack, stack size, TLS, `set_tid`, `set_tid_size` (the last two only for a size of 80 or more). Then `EINVAL` for: `set_tid_size`
above 32; `set_tid` and its size not both zero or both set; an exit signal outside `CSIGNAL` or above 64. Then the IDs of `set_tid`
are read (`EFAULT`). Then `EINVAL` for: `CLONE_DETACHED` or any bit of the low byte in the flags; `CLONE_NEWTIME`; an exit signal with
`CLONE_THREAD` or `CLONE_PARENT`; a stack of 0 with a size, a stack with a size of 0, a stack at or past the top of user space, or a
size past the room above it. The child's stack pointer is the stack plus its size. `CLONE_INTO_CGROUP` is an unknown flag.

**Flags**: served are `CSIGNAL`, `VM`, `FS`, `FILES`, `SIGHAND`, `THREAD`, `VFORK`, `PARENT`, `SETTLS`, `PARENT_SETTID`, `CHILD_SETTID`,
`CHILD_CLEARTID`, `PIDFD`, `PTRACE`, `CLEAR_SIGHAND`, and `NEWNS`, `NEWUTS`, `NEWIPC`, `NEWPID`, `NEWUSER`, `NEWCGROUP`, `NEWNET`.
`DETACHED` and `IO` have no effect; `UNTRACED` stops a tracer from attaching the child; `SYSVSEM` shares the undo record; `PTRACE`
attaches the child to the caller's tracer as the tracer's option would. Anything else answers `EINVAL`.

**The checks of a clone**, in the kernel's order:

| Step | Check | Answer |
|---|---|---|
| 1 | `PIDFD` and `PARENT_SETTID` name one word (always so for the legacy call) | `EINVAL` |
| 2 | An unknown flag | `EINVAL` |
| 3 | An exit signal above 64 | `EINVAL` |
| 4 | `CLEAR_SIGHAND` with `SIGHAND`; `PIDFD` with `THREAD` or `DETACHED`; `PARENT` from a namespace init; `THREAD` without `SIGHAND`; `SIGHAND` without `VM` | `EINVAL` |
| 5 | `NEWUSER` or `NEWNS` with `FS`; `NEWUSER` with `THREAD` | `EINVAL` |
| 6 | `THREAD` with `NEWPID` or `NEWUSER`, or `THREAD` from a caller whose PID namespace for children differs from its own | `EINVAL` |
| 7 | `NEWUSER` from a caller inside a `chroot` | `EPERM` |
| 8 | `NEWUSER`: the new user namespace ([namespaces](#namespaces)) | `ENOSPC`, `EPERM` |
| 9 | `RLIMIT_NPROC`: a finite soft limit, a caller whose real user is not root and that has neither `CAP_SYS_RESOURCE` nor `CAP_SYS_ADMIN` in the first namespace, counting every thread of the same real uid. The caller's own credentials decide, not those of the namespace the clone makes | `EAGAIN` |
| 10 | A namespace flag without `NEWUSER` and without the caller's own `CAP_SYS_ADMIN` | `EPERM` |
| 11 | `NEWIPC` with `SYSVSEM` | `EINVAL` |
| 12 | `NEWPID` from a caller that already set a PID namespace for its children | `EINVAL` |
| 13 | A TLS at or past the top of user space | `EPERM` |
| 14 | Any `set_tid`: the sentry chooses every ID, and refuses before it makes a namespace | `EPERM` |
| 15 | The new PID, network and mount namespaces, each of which can refuse | Their errors |
| 16 | A new ID: the table at its bound of tasks, or no free ID ([IDs](#exit-and-wait)) | `EAGAIN` |
| 17 | The ID in each PID namespace: a namespace, or one above it, whose init ended. The same is checked again under the table lock when the process joins the table, so no process joins after the init's end killed the members | `ENOMEM` |
| 18 | After the task is in the table: the calling thread has `SIGKILL` pending or its process is ending. The clone is taken back | `EINTR` |
| 19 | The pidfd cannot be installed or its number written; the sentry thread cannot start. The clone is taken back | The error |

A clone that fails before its task is in the table gives its PID namespace IDs back. If the failed task was the first of a new PID
namespace, the namespace is marked dead and takes no process after.

| New task | Address space | Descriptor table |
|---|---|---|
| A thread | The same map; a new handle of the address space for the thread (out of descriptors: `EAGAIN`) | Shared with `CLONE_FILES`. Without it, both tables clear their number slots and name none until an exec ([platform.md](platform.md#when-slots-leave)) |
| `vfork`, or `CLONE_VM` without a thread | The same map and address space | Without `CLONE_FILES`, a copy; every number slot is cleared, and no table of the map names one while the child holds the map |
| `fork` | A copy-on-write clone | A copy |

A new task gets: the parent's FPU state; its registers with `rax` 0 (the stack and TLS when given); its blocked mask, `comm`, seccomp
mode and filters, NUMA policy, timer slack (as both slack and default) and session keyring; scheduling with reset-on-fork applied
(real-time and deadline become normal, a negative nice 0); the alternate stack unless the flags are `CLONE_VM` without `CLONE_VFORK`. In
this section **the caller** is the thread that calls `clone`. **The credential ID** is a 64-bit number that names a thread's
credentials as the kernel's `struct cred` pointer does: a new thread of the same process (`CLONE_THREAD`) shares the caller's; any
other new task takes a new one; a change of credentials that changes anything takes a new one, and every exec takes a new one,
equal credentials or not. An open file records its opener's credential ID at its first install, and `linkat` with `AT_EMPTY_PATH`
compares the two ([files-and-paths.md](files-and-paths.md#name-changes)). A new thread of the same process copies the caller's filter
and `no_new_privs` a second time under the process state lock, as it joins the thread set: a filter sync holds that lock, so the sync
reaches every thread. A new process
inherits the process group, session, rlimits, terminal, executable, personality, `coredump_filter`, `oom_score_adj` and its floor, the
mm's user namespace and `comm`, and the System V undo record only with `SYSVSEM`; it is dumpable, and has no subreaper mark and no
parent-death signal. Its exit signal is the flags' low byte; its parent is the caller's process. With `CLONE_PARENT` it is the
caller's sibling: its parent, its creator thread, its exit signal and its parent's exec count are the caller's own. A finite `RLIMIT_CPU` arms the
CPU watch for it. A new thread joins a group stop in progress. `CLONE_CHILD_SETTID` writes the child's namespace ID through the child's
address space; faults on either TID write are ignored. A tracer with the matching option, or `CLONE_PTRACE`, attaches before the child
runs. A failed start removes the task that never ran. A `vfork` parent waits until the child execs or ends; only `SIGKILL`, the
process's end or another thread's exec ends that wait.

## Exit and wait

`exit` ends the thread. **When every thread calls `exit`, the process's status is the code of the last thread to begin its exit**, as
Linux decides it under its signal lock: one hold of the process state lock marks the thread's begun exit and looks at the others, and
the thread that finds every other one begun sets the status, so two threads that end at once never leave status 0. `exit_group` and fatal signals set the process's status (the first wins), mark it exiting and interrupt every thread. A
thread's end, in order:

1. Flush its counts. If another thread already made this thread's end in its place
([platform.md](platform.md#the-end-in-a-threads-place)), let go of the descriptor cache and stop.

2. Release a `vfork` parent; release its tracees and report to its tracer.

3. Walk its robust list ([signals-and-time.md](signals-and-time.md#futexes)), then write 0 at its child-TID address and wake one waiter
there.

4. **Drop its descriptor table before the parent can hear of the end** (the kernel's `exit_files` before `exit_notify`): a parent that
reaps a child finds the child's pipe and socket ends closed and its record locks released. The last holder's close also ends the
process's message-queue registrations. Deliver queued hang-ups.

5. Under the process state lock: add its CPU time, switches and I/O; leave the thread set; a leader that ends before the others is
marked, and reads as a zombie until the process ends; complete a group stop (telling the parent).

6. Hand the children this thread made to the first remaining thread, sending each one's parent-death signal.

7. Leave the table. A thread that is not the leader leaves its PID namespaces and makes its `PIDFD_THREAD` pidfds readable; the leader
keeps its ID while the process is a zombie. Wake an exec waiter.

8. If it was the last thread: record the peak resident size, **drop the memory first** (the address space becomes one that answers
`ESRCH`: a zombie holds no memory), then finish the process.

9. After the parent heard: let go of the address space an exec left, if the thread still keeps one.

A thread in a killable sleep (a read of NFS whose server does not answer) sleeps on after the kick of its process's end. When a
process ends, has `SIGKILL` pending, or one of its threads execs, another sentry thread makes that thread's end in its place: steps
2 to 8 above, on a sentry thread of its own that wears the ended thread's file identity
([platform.md](platform.md#the-end-in-a-threads-place)).

**Finishing a process**: drop its timers; apply the System V semaphore undo record; mark it a zombie and signal its pidfd; re-parent its
children: a namespace init that ends marks the namespace dead (a later entry answers `ENOMEM`), kills every member, and hands its
children to the sentry's process 1; any other process hands them to the nearest living subreaper in the same PID namespace, else the
namespace's init, else the sentry's process 1 (heir state locked before each child's). An adopted child's exit signal becomes `SIGCHLD`
and its creator a live thread of the new parent; one that is already a zombie tells its new parent now. **Orphaned process groups**:
where the end leaves a process group with no member whose parent is in another group of the same session, and a member of it is
stopped, every member gets `SIGHUP` then `SIGCONT`. The groups looked at are those of the children it leaves and its own; a sentry in
which no process ever stopped at a stop signal skips the look. A session leader with a terminal sends `SIGHUP` to its foreground group
and clears the terminal's session. Then the `Exited` event, and, unless held for a tracer, the exit signal to the parent with
`CLD_EXITED` or `CLD_KILLED`; a parent that ran an exec since it made the child hears by `SIGCHLD` whatever the child's exit signal; a
parent that ignores `SIGCHLD` or set `SA_NOCLDWAIT` reaps the child at once. The sentry's process 1 reaps its children itself.

| Call | Rule |
|---|---|
| `wait4` | Options `WNOHANG`, `WUNTRACED`, `WCONTINUED`, `__WNOTHREAD`, `__WALL`, `__WCLONE`, else `EINVAL`. A PID of `INT_MIN` `ESRCH`. PID -1 any child, 0 the caller's group, a positive PID, a negative group; an ID outside the caller's PID namespace names no child. Status: exited `(code & 0xff) << 8`; killed the signal (the core bit never set); stopped `0x7f |
| `waitid` | Options `WNOHANG`, `WNOWAIT`, `WEXITED`, `WSTOPPED`, `WCONTINUED` and the three `__W` ones, with at least one state, else `EINVAL`; types `P_ALL`, `P_PID` (an ID of 0 or less `EINVAL`), `P_PGID` (negative `EINVAL`; 0 the caller's group), `P_PIDFD` (negative `EINVAL`; not a pidfd `EBADF`; a gone process, or a `PIDFD_THREAD` pidfd of a thread that leads no process, `ECHILD`); others `EINVAL`. A pidfd with `O_NONBLOCK` waits as `WNOHANG` and answers `EAGAIN` where no child changed. Nothing with `WNOHANG` writes 128 zero bytes at the info address (when not null), writes no usage, and answers 0. A child found: the 128-byte siginfo at the info address when not null (`SIGCHLD`, the code `CLD_EXITED`, `CLD_KILLED`, `CLD_STOPPED`, `CLD_TRAPPED` or `CLD_CONTINUED`, the PID and the real uid in the caller's namespaces, the status: the exit code or the signal), **then the 144-byte usage at the fifth argument when not null**, the same usage as `wait4` writes (the child's plus its waited children's; a tracee's is 0), for a stop and a continue too. A zombie that the wait took is reaped even where either write faults, and the call then answers `EFAULT` |
| Selection | A clone child (exit signal other than `SIGCHLD`) needs `__WCLONE`, unless `__WALL`; `__WNOTHREAD` takes only the caller's own children. A zombie (not held for a tracer) is taken under its own state lock by one waiter only: a zombie another wait took counts as no child. Then an unreported stop with `WUNTRACED`; then an unreported continue with `WCONTINUED`; `WNOWAIT` keeps each. Tracees are scanned after children, whatever their parent. None at all `ECHILD`. An interrupted wait answers `ERESTARTSYS`. The ID is translated before the reap removes it. A wait that took a zombie reaps it even when its writes fault, then answers the fault |
| `pidfd_open` | Flags other than `PIDFD_NONBLOCK` and `PIDFD_THREAD`, or a PID of 0 or less, `EINVAL`. A process ID answers a pidfd of the process; with `PIDFD_THREAD` it names the leader thread. The ID of a thread that leads no process answers a pidfd of that thread with `PIDFD_THREAD`, and `ENOENT` without. No such ID `ESRCH`. Close-on-exec, open read-write. A process's pidfd is readable (`POLLIN`) from the process's end and hangs up (`POLLHUP` beside it) at its reap. A thread's pidfd is readable once the thread ended and hangs up when its ID goes: at the thread's drop, or at an exec that gives the thread its process's ID. Both poll a guest pipe ([io-and-pseudo-files.md](io-and-pseudo-files.md#kinds-of-open-file)) |

**IDs**: one table from 2, wrapping at 4,000,000 (below the `pid_max` of 4,194,304 that `/proc/sys/kernel` reports; a known difference of the source kept) ([architecture.md](architecture.md#state-objects)). A new ID skips each ID a live process or thread holds and, once the IDs wrapped, each ID a live process group or session uses. **The table holds at most 65,536 tasks**: the threads, the IDs a process holds with no thread (a zombie, or a process whose leader ended first), and the ended threads a trace keeps for its tracer's wait. A clone past the bound answers `EAGAIN`, so a process that forks and never waits, or a tracer that never waits, fills no more of the sentry's memory than that. The sentry's own process 1 (root
credentials, its own empty space, `comm` `init`) reads as PID 0 to tenants, and no call can name it; `getppid` of a top-level tenant
reads 0.

## Process groups and sessions

Each process holds, under its state lock, two sentry IDs, its **process group ID** and its **session ID**, and its controlling
terminal. Neither a group nor a session is an object: a group is the set of processes in the table (zombies among them, until their
reap) whose group ID equals it, and a session likewise. A clone's child takes both IDs and the terminal from its parent. A group's
or a session's ID stays taken while any task uses it ([IDs](#exit-and-wait), [PID namespaces](#namespaces)). Every ID a call
answers is translated into the caller's PID namespace, 0 where that namespace does not show it.

| Call | Checks in order, and the answer |
|---|---|
| `getpgrp` | The caller's group ID |
| `getpgid(pid)` | `pid` 0: the caller's group ID. Else the process of that ID in the caller's PID namespace, where a thread's ID names its process; none `ESRCH`. Its group ID |
| `getsid(pid)` | As `getpgid`, with the session ID |
| `setsid` | A process in the table whose group ID equals the caller's process ID, the caller itself among them when it leads its group, `EPERM`. Else the session ID and the group ID become the caller's process ID, and the process drops its controlling terminal (the terminal keeps its record of the session). Answers the new session's ID |
| `setpgid(pid, pgid)` | `pgid` negative `EINVAL`. The target: the caller for `pid` 0, else the process of that ID in the caller's namespace; the ID of a thread that leads no process `EINVAL`; none `ESRCH`. A target that is neither the caller's process nor its child `ESRCH`. Then, under the target's state lock: another session than the caller's `EPERM`; a child that ran an exec `EACCES`; a target that leads its session `EPERM`. The new group is the target's own ID for `pgid` 0, else `pgid` in the caller's namespace (an ID the namespace does not hold `EPERM`); a group other than the target's own ID needs a member in the caller's session (`EPERM`), looked at with each member's lock taken alone. Last, under one hold of the target's state lock, the session checks again (`EPERM`) and the group is set, so a `setsid` of the target comes wholly before or after |

The end of a process looks at the groups it may orphan ([Exit and wait](#exit-and-wait)); a terminal's foreground group and the
background check are in [io-and-pseudo-files.md](io-and-pseudo-files.md#terminals).

## Credentials

A thread's credentials: real, effective, saved and filesystem user and group IDs (the sentry's IDs, translated at the call boundary), the
groups, the five capability sets, `no_new_privs`, keep-caps, the securebits, and the user namespace. Each thread holds its own; the
process's copy mirrors the leader's. A new tenant's root holds the sixteen root capabilities ([architecture.md](architecture.md#constants))
in effective and permitted; every bounding set is that set; inheritable and ambient are empty. `CAP_SYS_NICE` is not among them.

### Whose IDs the sentry holds

| The sentry runs | A credential's IDs are | Who maps them |
|---|---|---|
| In the guest's first user namespace (the default) | The guest's IDs | Nobody |
| Joined to a user namespace its launcher made ([confinement.md](confinement.md)) | The tenant's own numbers, 0 to 65,535, which are that namespace's | **The guest kernel**, onto the tenant's range of 65,536 guest IDs. No code of the sentry translates: `setfsuid`, `setgroups` and `statx` take and answer the namespace's numbers. An ID above 65,535 is not mapped: a `chown` to it fails, and a file it owns reads as 65,534 |
| As the one user of a tenant with no root (below) | That user's IDs | Nobody, or the guest kernel when the namespace option is also on |

**What the sentry translates** is only a user namespace **a tenant process makes** ([namespaces](#namespaces)), which exists in the
sentry alone. A call translates an ID the process names into a sentry ID at its start (`EINVAL` for an unmapped ID) and a sentry ID it
answers into the caller's namespace at its end (65,534 for an unmapped one). The checks between work on sentry IDs. A thread in the
first namespace skips the translation after one load. The capabilities of a made namespace count for no file of the guest kernel: the
file identity such a thread wears carries no capability.

**A tenant with no root.** A launcher may start the sentry as one user ([confinement.md](confinement.md)). The sentry then holds no
capability at all, so no thread can wear another file identity.

| Part | Rule |
|---|---|
| A spawn | The user, the group and the sorted set of groups must be that user's, else `EPERM` |
| Its credentials | No capability in effective, permitted, inheritable or ambient; an **empty bounding set**; `no_new_privs` set. So no set-ID exec, no call and no later exec gives an ID or a capability of the first user namespace |
| A wear of another identity | Refused before any call of the guest kernel (`EPERM`), and the process ends: only a fault of the sentry could ask for it |
| A user namespace it makes | Still gives every capability inside it, which counts only there; its owner maps only its own ID |
| A program it may execute and not read | `EACCES` (a known difference): the sentry reads the file as that user |

| Call | Rule |
|---|---|
| `setuid`, `setreuid`, `setresuid` and the group forms | An unmapped ID `EINVAL`; -1 unchanged (`setuid(-1)` `EINVAL`). With `CAP_SETUID` (own): any; else the kernel's sets of allowed values (`EPERM`). `setreuid` sets the saved ID to the effective one when the real one is given, or when the effective one is given and differs from the old real one. `setresuid` with no change keeps the filesystem ID. The filesystem ID follows the effective one. A change of the real user sets or clears the deferred `RLIMIT_NPROC` mark ([exec](#exec)) |
| The fix-ups | Unless `SECBIT_NO_SETUID_FIXUP`: leaving uid 0 in all three IDs clears permitted and effective (unless keep-caps) and always the ambient set; leaving it in the effective ID clears effective; returning to it there sets effective to permitted. **uid 0 is the user namespace's root whatever `SECBIT_NOROOT` says**, as the kernel does |
| `setfsuid`, `setfsgid` | Answer the old ID; change only to a mapped ID allowed by privilege or one of the four IDs; leaving root as filesystem user clears the filesystem capabilities from effective, returning adds them back from permitted (unless no-fix-up) |
| `getgroups` | A negative count `EINVAL`; 0 answers the count; a count below the number of groups `EINVAL` |
| `setgroups` | First the right (`EPERM`): `CAP_SETGID`, `setgroups` not denied, and the first namespace or a mapped effective group. Then 0 to 65,536 entries (`EINVAL`); each group mapped (`EINVAL`). The groups are kept sorted, and `getgroups` answers them so |
| `capget` | Versions `0x19980330` (one word), `0x20071026` and `0x20080522` (two words); an unknown version writes the newest and answers `EINVAL` (0 with no data), before the PID is read. No data answers 0. A negative PID `EINVAL`; 0 or the caller's own thread ID the caller; any other the thread of that ID in the caller's PID namespace (`ESRCH`) |
| `capset` | An unknown version writes the newest and answers `EINVAL`. A PID other than 0 or the caller's own thread ID `EPERM`. Bits past the last capability (40) are dropped, not refused. `EPERM`: a new permitted outside the old, effective outside permitted, inheritable outside old inheritable and permitted without `CAP_SETPCAP`, or outside inheritable and bounding; ambient is masked to permitted and inheritable |
| A change | Raises the credential generation (every call), and gives a new credential ID when anything changed. **When the effective or filesystem IDs change, or the new permitted set is not within the old** (within one namespace: a subset; across namespaces: the old namespace is the parent of one in the new one's line that the old effective user owns), the process becomes **not dumpable** and its parent-death signal clears. The two flags change **before** the new credentials are visible: the old credentials are put back, the flags change under the process state lock, then the new ones are stored. A check that reads the credentials and then the flag never finds the new ones with the old flag. The thread wears its new file identity before its next call ([platform.md](platform.md#wearing-a-file-identity)) |

**Capability checks**: "has" means the effective bit in the first user namespace; "capable over a namespace" walks from the target up:
the caller's own namespace takes its effective bit; an ancestor level fails; a child namespace whose owner is the caller's effective uid
passes.

## Namespaces

**PID namespaces**: each keeps local-to-global and global-to-local maps. Local IDs go up from 1; past 3,999,999 they start again at
300, and each ID in use is skipped. An entry registers the ID in the namespace and every ancestor below the first, and the thread that
gets local ID 1 is the namespace's init. At most 32 levels (`ENOSPC`). The owner of a new one must be the parent namespace's owner or a
user namespace below it (`EINVAL`). A namespace whose init ended, or with such a namespace above it, is dead (`ENOMEM`).
`unshare(CLONE_NEWPID)` sets the namespace for children; a second answers `EINVAL`; `setns` to the caller's own PID namespace clears it.
The namespace for children is the thread's own. **A local ID stays taken while any task of the namespace uses it as its process
group's or session's ID**, as the first namespace's table keeps it: after the leader's reap `getpgid` and `getsid` still answer it
inside the namespace, and no new process takes it after the local wrap.

**User namespaces**: a child of the caller's namespace, owned by its effective uid and gid: a parent at level 32 makes none (`ENOSPC`;
Linux allows one level more), an unmapped owner (`EPERM`), 1,024 alive and per-user charges up the chain (`ENOSPC`), a caller inside a
`chroot` (`EPERM`). Entering one gives every capability set all capabilities (inheritable and ambient empty) and clears keep-caps and
securebits. An unmapped ID reads as 65,534.

**Bounds.** Each namespace a process makes holds state of the sentry, and a descriptor or a bind keeps one past its processes. So each
kind has a bound, and a namespace past it answers `ENOSPC`, as the kernel's `user.max_*_namespaces` do:

| Kind | At most alive at once |
|---|---|
| User | 1,024, and each user's count against `max_user_namespaces` of every ancestor |
| PID, IPC, UTS, cgroup | 1,024 each. A namespace gives its place back when its last holder drops it; the copies of a UTS namespace's names that readers take share one place |
| Mount | 1,024 copies ([files-and-paths.md](files-and-paths.md)) |

| Write | Rule |
|---|---|
| `uid_map`, `gid_map` | Not in the first namespace, by a writer in the namespace or its parent, with `CAP_SYS_ADMIN` over it, once (`EPERM`). The text ends at its first NUL. Lines `first lower count` of decimal digits only (a sign is refused), with a count above 0, each range ending below 2^32, no overlap, at most 340 lines (`EINVAL`); each line inside one extent of the parent's map (`EPERM`). One line of one ID mapping the owner's own effective uid (or gid after `setgroups` is denied) by the owner passes; else `CAP_SETUID` or `CAP_SETGID` over the parent, held by **both the file's opener and the caller of the write** (`EPERM`). The namespace is the one of the opened process at the write, not at the open |
| `setgroups` | Not in the first namespace; `CAP_SYS_ADMIN` over it; `allow` or `deny` (under 8 bytes); `deny` after `gid_map`, or `allow` after `deny`, `EPERM`. A child inherits `deny` |

**`unshare`**: `CLONE_NEWNS`, `NEWUTS`, `NEWIPC`, `NEWPID`, `NEWUSER`, `NEWCGROUP`, `NEWNET`, `CLONE_FS`, `CLONE_FILES`,
`CLONE_SYSVSEM`; any other flag `EINVAL`. `CLONE_THREAD`, `CLONE_SIGHAND` and `CLONE_VM` are a no-op for a task that shares none of
them, as in Linux, and `EINVAL` otherwise: a process with more than one thread; for `SIGHAND` or `VM`, another process that shares the
signal-action table; for `VM`, another live process that shares the address map. The namespace permission of clone applies; a second
`NEWPID` `EINVAL`; `NEWUSER` with other threads `EINVAL`, inside a `chroot` `EPERM`. **Every new namespace is made before any change**,
owned by the user namespace the caller will have, so a refusal leaves the caller as it was. Then, in order: the credentials, PID for
children, network (the thread's own), the undo record left (for `NEWIPC` or `SYSVSEM`), IPC, cgroup, UTS (the thread's), the descriptor
table (copied only when another thread holds it), and the filesystem context (`NEWNS` copies the view and moves the working directory
into it).

**`setns`**: an `O_PATH` descriptor `EBADF`; a descriptor that is neither a namespace file nor a pidfd `EINVAL`. A namespace file with a
type other than 0 or its kind `EINVAL`. A pidfd with a mask of 0 or outside the seven kinds (no time namespace) `EINVAL`: a zombie
`ESRCH`, no read right with real IDs against the first thread's credentials ([signals-and-time.md](signals-and-time.md#ptrace)) `EPERM`, the caller's own user namespace `EINVAL`, then join user, mount, UTS, IPC, PID, cgroup, network in that
order after every check, each check after the user namespace seeing the credentials that joining it gives. Network, IPC, cgroup and UTS
need `CAP_SYS_ADMIN` over the owner and the caller's own (`EPERM`); PID also needs the caller's own or a descendant namespace
(`EINVAL`); mount needs admin and `CAP_SYS_CHROOT` (`EPERM`) and then an unshared filesystem context (`EINVAL`), and resets the working
directory and root; user refuses the same namespace, other threads or a shared context (`EINVAL`) and needs `CAP_SYS_ADMIN` over the
target (`EPERM`). A join of an IPC namespace leaves the undo record.

**UTS names**: a host or domain name is the caller's bytes, any byte and a NUL too, with no encoding. `sethostname` and `setdomainname`
check `CAP_SYS_ADMIN` over the UTS owner first (`EPERM`), then the length, read as 32 bits: negative or above 64 `EINVAL`. `uname` copies
at most 64 bytes of each. The files of `/proc/sys/kernel` read a name up to its first NUL.

## prctl and arch_prctl

| Option | Rule |
|---|---|
| `PR_SET_NAME`, `PR_GET_NAME` | 15 bytes, a longer name cut; per thread |
| `PR_SET_DUMPABLE`, `PR_GET_DUMPABLE` | 0 or 1, else `EINVAL` |
| `PR_SET_NO_NEW_PRIVS`, `PR_GET_NO_NEW_PRIVS` | Set: 1 only, and arguments 3 to 5 zero; get: arguments 2 to 5 zero; else `EINVAL` |
| `PR_SET_PDEATHSIG`, `PR_GET_PDEATHSIG` | 0 to 64; kept per process (a known difference) |
| `PR_SET_KEEPCAPS`, `PR_GET_KEEPCAPS` | 0 or 1; the lock bit `EPERM` |
| `PR_SET_SECUREBITS`, `PR_GET_SECUREBITS` | The bits are `0x555` and their locks `0xaaa` (the four of capabilities and the two that tell an interpreter, as Linux 6.18). A change of a locked bit, an unlock, an unknown bit, then no `CAP_SETPCAP`: `EPERM` |
| `PR_SET_TIMERSLACK`, `PR_GET_TIMERSLACK` | 0 restores the default; reaches the sentry thread at a timed wait |
| `PR_SET_VMA` | `PR_SET_VMA_ANON_NAME` only; at most 79 printable characters, no `\ ` $ [ ]` (`EINVAL`); an unaligned address or a range that overflows `EINVAL`; the splits past the count of mappings `ENOMEM`; a file mapping `EBADF`; a hole `ENOMEM` |
| `PR_SET_CHILD_SUBREAPER`, `PR_GET_CHILD_SUBREAPER` | Served |
| `PR_GET_SECCOMP`, `PR_SET_SECCOMP` | Modes 1 and 2 |
| `PR_CAPBSET_READ`, `PR_CAPBSET_DROP` | A capability above 40 `EINVAL`; a drop needs `CAP_SETPCAP` first |
| `PR_CAP_AMBIENT` | Is-set, raise (in permitted and inheritable, not under `NO_CAP_AMBIENT_RAISE`), lower, clear-all; unused arguments 0 |
| `PR_SET_MM` | A nonzero fifth argument, or a nonzero fourth for an option that takes none, `EINVAL`. `PR_SET_MM_MAP_SIZE` writes 104. `PR_SET_MM_MAP` checks its size is 104 (`EINVAL`) and reads the record (`EFAULT`) before any capability. Then `EPERM` without `CAP_SYS_RESOURCE`, else `EINVAL`: the sentry keeps the layout record itself |
| Everything else | `EINVAL`: `PR_SET_THP_DISABLE`, `PR_GET_THP_DISABLE`, `PR_SET_PTRACER`, `PR_GET_TID_ADDRESS`, `PR_SET_SPECULATION_CTRL`, `PR_SET_TAGGED_ADDR_CTRL`, `PR_SET_IO_FLUSHER`, `PR_SET_SYSCALL_USER_DISPATCH`, `PR_SCHED_CORE`, `PR_SET_MDWE`, `PR_GET_AUXV` and others |

`arch_prctl`: `ARCH_SET_FS` and `ARCH_SET_GS` (an address at or past the top of user space `EPERM`), `ARCH_GET_FS` and `ARCH_GET_GS`;
everything else `EINVAL`. `PTRACE_ARCH_PRCTL` takes the same four. `personality` refuses `MMAP_PAGE_ZERO`, `ADDR_COMPAT_LAYOUT`,
`READ_IMPLIES_EXEC`, `ADDR_LIMIT_32BIT` and `ADDR_LIMIT_3GB` (`EINVAL`), and keeps every other bit, also one it does not act on, as
Linux does; `ADDR_NO_RANDOMIZE` turns exec randomization off; `PER_LINUX32` and `UNAME26` change `uname` (`i686`; release
`2.6.78-sentry`); `STICKY_TIMEOUTS` applies to `select`. `uname` answers release `6.18.0-sentry` and the UTS namespace's names.
`syslog` answers 0 bytes for a read of the whole log (a null buffer or a negative length `EINVAL`) and 131,072 for the buffer size;
every other known action `EPERM`; an unknown action `EINVAL` for a caller with `CAP_SYS_ADMIN`, else `EPERM`.

**`sysinfo`** asks the guest kernel's `sysinfo` for its 112-byte record (the uptime, the loads, the memory and swap counts and the
unit, which change as the guest resizes), replaces the 16-bit `procs` field at offset 80 with the count of processes in the sentry's
table (every PID namespace, zombies until their reap, not the guest's tasks), and writes the record at once (`EFAULT`).

**`getrandom(buf, count, flags)`**, in order: a flag outside `GRND_NONBLOCK` (1), `GRND_RANDOM` (2) and `GRND_INSECURE` (4), or both
`GRND_RANDOM` and `GRND_INSECURE`, `EINVAL`; the count is cut to 1 MiB, so a call answers at most 1 MiB, as a call that a signal cuts
short answers less. A count of 0 answers 0. A count above 0 is carried: the guest kernel fills the application's own buffer at the thread's enter, and
every error of that call (`EFAULT`, `EAGAIN` of `GRND_NONBLOCK`, `EINTR`) is the call's own answer
([platform.md](platform.md#carried-calls)). Where the enter may carry nothing (a traced thread, an armed `O_ASYNC` file of every
kind), the sentry calls the guest's `getrandom` with the same flags into a buffer of its own (256 bytes of the stack, else an
allocation of the count) and writes the bytes as a result that lands at the thread's return, or at once when they pass its room
([system-calls.md](system-calls.md#answers-written-at-the-threads-return)). The bound keeps a carried call short: it runs before the
thread can be brought out of its application for a signal.

## Scheduling

A thread's scheduling word holds its policy, priority, nice, reset-on-fork and I/O priority; **its sentry thread's guest nice is
`max(nice, 0)`**, never below 0, and real-time and deadline policies answer `EPERM` after validation: a tenant thread is a thread of the
sentry and must not run ahead of the guest's own processes.

| Call | Rule |
|---|---|
| `sched_setscheduler`, `sched_setparam`, `sched_setattr` | Policies 0, 1, 2, 3, 5, 6 (else `EINVAL`); flags within `0x7f` and priority at most 99; a bad deadline triple `EINVAL`; real-time and nonzero priority must agree; real-time or deadline `EPERM`. Unprivileged: lowering nice past `RLIMIT_NICE`, leaving idle without room, another owner, or clearing reset-on-fork `EPERM`. `sched_setattr` size 0 means 48; outside 48 to 4,096 or a nonzero tail past 56 writes 56 and answers `E2BIG`; `KEEP_POLICY` and `KEEP_PARAMS` honored; reclaim, overrun and utilization clamps have no effect |
| `sched_getattr` | The size is read as 32 bits; a null address, a negative PID, a size outside 48 to 4,096 or a flag `EINVAL`. The sentry writes its structure and zeroes the caller's bytes past it, up to the caller's size |
| `setpriority`, `getpriority` | Process, group, user; nice clamped to -20..19; another owner `EPERM`; lower than `RLIMIT_NICE` allows `EACCES`; `getpriority` answers `20 - nice` |
| `sched_get_priority_max`, `min` | 99 and 1 for real-time, 0 for the others and for `SCHED_EXT` (7), which the kernel knows here whether or not it can run it |
| `sched_setaffinity`, `getaffinity` | The target's sentry thread in the guest; the size is read as 32 bits; a mask of at most 1,024 bytes; `sched_getaffinity` with a size of 0 or not a multiple of 8 `EINVAL`, before the thread is looked up; setting needs the same owner or `CAP_SYS_NICE` over the namespace |
| `ioprio_set`, `ioprio_get` | Stored only; the real-time class needs `CAP_SYS_NICE` or `CAP_SYS_ADMIN` |
| `sched_rr_get_interval` | The caller's sentry thread's interval; the target is only checked (`ESRCH`) |
| `getcpu` | Always CPU 0, node 0 |

## Resource limits

| Limit | Enforced at |
|---|---|
| `RLIMIT_AS` | `mmap`, `brk`, `mremap` growth, `shmat`, exec (the stack takes what it leaves) |
| `RLIMIT_DATA` | `brk`, and every private writable mapping: `mmap`, `mprotect`, `mremap` growth ([the limit of data](#the-limit-of-data)) |
| `RLIMIT_STACK` | The exec argument budget, the stack size, the mmap base |
| `RLIMIT_MEMLOCK` | The `mlock` family, `MAP_LOCKED`, `mremap` of locked memory, a `brk` growth after `MCL_FUTURE` |
| `RLIMIT_NOFILE` | Install, `dup`, `F_DUPFD`, `poll`; read from an atomic copy with no lock |
| `RLIMIT_FSIZE` | Writes ([io-and-pseudo-files.md](io-and-pseudo-files.md#reads-and-writes)) |
| `RLIMIT_NPROC` | `clone`, and deferred to the next exec after a change of the real user |
| `RLIMIT_NICE` | Scheduling calls |
| `RLIMIT_SIGPENDING` | Real-time signal queues, and the POSIX timers of each user, counted for a user in every namespace ([signals-and-time.md](signals-and-time.md#posix-timers)) |
| `RLIMIT_MSGQUEUE` | `mq_open`, charged to the real user |
| `RLIMIT_CPU` | The CPU watch |
| `RLIMIT_CORE`, `RSS`, `LOCKS`, `RTPRIO`, `RTTIME` | Stored only |

Raising a hard limit needs `CAP_SYS_RESOURCE`; `RLIMIT_NOFILE` above `fs.nr_open` `EPERM`; soft above hard `EINVAL`; a resource from 16
up `EINVAL`. `prlimit64` reads the new limit first (`EFAULT`), then finds the process, by a process ID or a thread ID of the caller's
namespace (`ESRCH`); another process needs `CAP_SYS_RESOURCE` or all six IDs equal (`EPERM`); it writes the old limit last, only after
a set that succeeded, and keeps a new limit whose old one it could not write. The first limits are the launcher's, less `RLIMIT_NICE`
and `RLIMIT_RTPRIO` ([architecture.md](architecture.md#constants)).

## Keys

`keyctl` serves `KEYCTL_GET_KEYRING_ID`, `KEYCTL_JOIN_SESSION_KEYRING`, `KEYCTL_SETPERM` and `KEYCTL_DESCRIBE`; every other command
answers `ENOSYS`. A keyring holds no key: `add_key` and `request_key` answer `ENOSYS`. The keys are the sentry's alone.

| Part | Rule |
|---|---|
| A keyring | A random ID (31 bits, at least 3, unused); a description; an owner and a group, as IDs of the first user namespace (the real IDs of the thread that made it); a permission word; the user namespace that made it. The table holds each keyring weakly: one that no thread holds ends |
| A thread's session keyring | Each thread holds its own; a clone copies it, an exec and an unshare keep it |
| Special IDs | `-3` (session) is served, and makes an unnamed keyring `_ses` at first use. `-6` (group) and any ID below 1 that is not special `EINVAL`. The other special IDs, `-8` to `-1`, `ENOSYS`. A positive unknown ID `ENOKEY` |
| Possession | The special ID is possessed whatever the rights. The session keyring named by its own ID is possessed where the caller may search it as its possessor. Any other keyring is not possessed |
| Rights | The owner's class for the keyring's owner (by filesystem uid); the group's class for a member of its group where that class holds any right; the others' class else; and the possessor's class beside for a possessed keyring |
| Permissions at a join | Unnamed: everything for the possessor, view and read for the owner (`0x3f030000`). Named: the same plus link for the owner (`0x3f130000`) |
| `KEYCTL_GET_KEYRING_ID` | The key must be searchable (`EACCES`). The second argument, nonzero, lets a first session keyring be made past the quota |
| `KEYCTL_JOIN_SESSION_KEYRING` | A null name makes a new unnamed keyring (a thread's first may pass the quota). Then, in order: a name above 4,095 bytes `EINVAL`; a leading `.` `EPERM`; an empty name `EINVAL`; a name that is not UTF-8 `EINVAL`. An existing keyring of that name, made in the caller's user namespace and searchable without possession, is joined and its ID answered, or 0 when the thread already holds it. Else a new named keyring |
| `KEYCTL_SETPERM` | A bit outside the four classes' six rights `EINVAL` (the low 32 bits count). Needs the set-attribute right, and the caller's filesystem uid as owner unless it has `CAP_SYS_ADMIN` (`EACCES`) |
| `KEYCTL_DESCRIBE` | Needs view (`EACCES`). The text is `keyring;uid;gid;perm;desc` with a NUL, the IDs in the caller's namespace and the permission as 8 hexadecimal digits; it is copied only into a buffer that holds it all, and the answer is its length with the NUL |
| The quota | A user's keyrings are held to `maxkeys` (200) and their descriptions, each with its NUL, to `maxbytes` (20,000); root's to `root_maxkeys` (1,000,000) and `root_maxbytes` (25,000,000), the `kernel/keys` sysctls. Past either `EDQUOT`. A keyring that may pass the quota still counts |

## Tenant seccomp filters

**Install** (`seccomp` and `prctl(PR_SET_SECCOMP)`):

1. The operation is the low 32 bits of its register, as Linux takes it. Operations: strict mode (flags and arguments 0; `EINVAL` for a
thread already in filter mode), filter mode, `SECCOMP_GET_ACTION_AVAIL` (flags 0; the 8 standard actions answer 0, others
`EOPNOTSUPP`), `SECCOMP_GET_NOTIF_SIZES` (flags 0; 80, 24, 64); others `EINVAL`.

2. Flags: `TSYNC`, `LOG` (stored, never read), `SPEC_ALLOW` (no effect), `TSYNC_ESRCH`; unknown flags `EINVAL`; `TSYNC` with a
listener and no `TSYNC_ESRCH` `EINVAL`; `WAIT_KILLABLE_RECV` without `NEW_LISTENER` `EINVAL`; then `NEW_LISTENER` `EINVAL`: the
sentry has no process that answers for a filter. A thread in strict mode `EINVAL`.

3. Read the 16-bit length of the 16-byte `sock_fprog` (4 bytes at its address, `EFAULT`); a program of 0 or more than 4,096
instructions `EINVAL`; neither `no_new_privs` nor the caller's `CAP_SYS_ADMIN` `EACCES`; read the program's address (8 bytes at
offset 8, `EFAULT`); a null program address `EINVAL`; read the `8 * length` bytes of the instructions (`EFAULT`); a bad program
`EINVAL`; a new program whose instructions, plus those of the filters already installed with 4 more for each of them, pass 32,768
`ENOMEM`.

4. `TSYNC`, under the process state lock: every other thread that has not begun its end must have no filter or one the new chain
descends from, and not be in strict mode; else answer that thread's ID in the caller's PID namespace, or `ESRCH` with `TSYNC_ESRCH`
or when the namespace has no ID for it. Then each thread takes the filter, and `no_new_privs` is copied. After the lock is
released, each thread is kicked out of its address space, so the filter sees its next call.

**The checker** allows `LD|W|ABS` at word offsets below 64 that are multiples of 4; `LD` and `LDX` of the length (as the constant 64);
`RET` of a constant or `A`; `ADD`, `SUB`, `MUL`, `DIV` (a constant 0 `EINVAL`), `AND`, `OR`, `XOR`, `LSH`, `RSH` with a constant or `X`
(a shift by a constant of 32 or more `EINVAL`), and `NEG`; `LD` and `LDX` immediates; `TAX`, `TXA`; `LD` and `LDX` of scratch memory and
`ST`, `STX` (index below 16); `JA` within the program; `JEQ`, `JGT`, `JGE`, `JSET` with a constant or `X`, targets within the program.
Anything else, `MOD` included, `EINVAL`; the last instruction must be a return; a scratch word may be loaded only after every path
stored it.

**The interpreter** keeps `A`, `X` and 16 scratch words; the data words are the call number at 0, the architecture `0xc000003e` at 4,
the instruction pointer at 8 and 12, and argument i at `16 + 8i` (low) and `20 + 8i` (high). A division by an `X` of 0 answers 0; shifts
use 5 bits; running off the end answers 0.

**The always-allow cache**: at install, each filter is run abstractly for each call number below 512, knowing only the number and the
architecture; a filter that reads anything else, uses `X`, scratch memory or stores is unknown for that number. A number every filter of the
chain allows whatever its arguments runs no filter (a 512-bit mask, 64 bytes a filter). Otherwise every filter runs, newest first, and the
most severe action wins (signed compare of the action bits; the first of equals). The switcher's answers and file answers stay on only
when the chain always allows their calls, and its answer of a `write` to a sink only when the chain always allows `write`
([platform.md](platform.md#published-answers)). The actions are in
[architecture.md](architecture.md#the-tenants-seccomp-actions). Evidence (sandbox-lab): with a Docker-like profile, the cache cut a null
call from 1,308 to 652 ns and a `stat` from 3,208 to 1,867 ns; an always-allow filter keeps `getpid` at 75 ns
([provenance.md](../provenance.md#measurements), M-110).

## Known differences

| Difference | Reason |
|---|---|
| `max_user_namespaces` reads 1,024 in the first namespace and `i32::MAX` in a namespace a process made; at most 1,024 namespaces live in all (`ENOSPC`), and each ancestor's count is charged | The sentry's own table bounds what the guest never sees |
| User namespaces nest 32 levels below the first; Linux allows 33 | The depth of the reference user-space kernel, with Linux's `ENOSPC` |
| A map of `uid_map` or `gid_map` that names root needs no `CAP_SETFCAP` | The sentry writes no file capability for any process, so the rule would guard nothing and refuse every map of root |
| An exit signal of `clone` above 64 answers `EINVAL`; Linux keeps it | No end could send it |
| `ioprio_set` on another user's process answers `EPERM` even with `CAP_SYS_NICE` | The value is stored only; no guest I/O priority changes |
| `membarrier` `QUERY` answers 0 (no command) | A forced barrier takes milliseconds (about 9 ms on 4 vCPUs, M-176): programs take their fallback; a forced command still runs the global barrier |
| `mmap` of a file makes the file's checks (`EOVERFLOW`, `EOPNOTSUPP`, `EACCES`, `ENODEV`, `EPERM`) before the length's, so a length of 0 on a file that fails one answers that error where Linux answers `EINVAL`; an offset plus length past the largest file answers `EOVERFLOW` where Linux places first (`ENOMEM`) | The checks run in the order of [mmap](#memory-calls) |
| `mremap` to a fixed place with a new length, over records the guest kernel holds as one mapping, answers `EFAULT` | A refusal of the guest kernel there cannot be told from one that came after its unmap of the place; the switcher has no request that answers what an address space maps |
| A fixed `mremap` makes the sentry's own refusals before the guest kernel unmaps the place; Linux unmaps first for some of them | The record could not follow an unmap it did not see |
| A fixed `mremap` the guest kernel refuses with `EFAULT`, `EINVAL` or `ENOMEM` leaves the place unmapped in the record, also when the guest kernel refused before its unmap | The sentry made the earlier checks itself, so such an error is taken as one of the later steps |
| A move of several mappings moves a file mapping whose driver places its own mappings; Linux refuses such a range | The record cannot tell such a file |
| `munmap` checks no count of mappings; a `MAP_GROWSDOWN` mapping keeps no grows-down mark and counts as data | The record is kept simple; no workload needs more |
| `mprotect` with `PROT_GROWSDOWN` on a `MAP_GROWSDOWN` mapping answers `EINVAL` (Linux takes it on any mapping that grows down); only `[stack]` takes the flag | The record keeps no grows-down mark, and no such mapping grows |
| `mremap` with `MREMAP_DONTUNMAP` answers `EINVAL` | The switcher's remap request has no such flag: it moves to a fixed place or remaps in place, and always unmaps the old range |
| `madvise` of `MADV_REMOVE` (9), `MADV_MERGEABLE` (12), `MADV_UNMERGEABLE` (13), `MADV_DONTNEED_LOCKED` (24), `MADV_COLLAPSE` (25), `MADV_GUARD_INSTALL` (102) and `MADV_GUARD_REMOVE` (103) answers `EINVAL`, for a length other than 0 | The switcher serves a list of 18 advices ([switcher.md](switcher.md#errors-of-each-request)) and answers `EINVAL` for the rest: each of these reaches code of the guest kernel (hole punching, KSM, collapse, guard markers) that the tenant does not need |
| The stack is mapped whole at the exec, at most 128 MiB, with no guard gap; a limit above that maps 128 MiB | The sentry grows no stack at a fault |
| The exec argument budget stops at 2 MiB; Linux allows 6 MiB with a large stack limit | The strings live in the sentry's heap |
| `ETXTBSY` covers the program only, not its interpreter or script | Only the program is the address space's executable |
| `AT_UID`, `AT_EUID`, `AT_GID`, `AT_EGID` are the sentry's IDs, not a made namespace's | A made namespace's view is translated at the call boundary only; no file capabilities exist |
| A set-user-ID program whose owner the sentry's joined user namespace does not map runs as user 65,534 with no capability; Linux ignores the bit | The guest kernel answers the overflow ID as the owner, and the first namespace of the sentry maps every ID |
| A clone that fails before its task is in the table gives back each PID namespace ID that was the last one given, so the next process takes it again; Linux moves a namespace's cursor back only when the first PID of a new namespace fails | The rule of a failed clone ([Processes and threads](#processes-and-threads)), kept; a process's or a thread's end gives no ID back, as in Linux (issue 0199) |
| A fork makes the child dumpable | No core file is ever written |
| `SA_NOCLDWAIT` with a handler sends no `SIGCHLD` | The child is reaped at once |
| `PR_SET_PDEATHSIG` is per process | Not served per thread |
| `PR_SET_MM` changes nothing | The sentry keeps the layout record itself |
| Exec clears the child-TID address and the robust list with no write, wake or walk | The old address space is gone |
| The old address space of an exec, with its pages and the locks of the files it mapped, lives up to 10 ms after the exec (1 ms more where another sweep came within that time); Linux ends it at the exec | The teardown stays off the exec's path ([the old address space](#the-old-address-space-of-an-exec)) |
| `smaps`, `smaps_rollup` and `VmFlags` count every mapped page resident and private | The sentry cannot read an application address space's page tables |
| A tenant with no root cannot run a program it may execute and not read (`EACCES`) | The sentry reads the program as that user and holds no capability |
| A thread in a sleep that no signal ends keeps its process after `SIGKILL` | As natively; only a sleep that a fatal signal ends is ended in the thread's place |
| The memory watch's victim is the process with the most resident pages, also for a churn another process causes | The kernel counts refaults for the whole cgroup |

## Tests

| Test | Checks |
|---|---|
| Record | Placement never covers the vDSO or its margin, and goes top-down, skipping reserved ranges and their guard page; a fixed mapping replaces and splits; no-replace `EEXIST`; a file offset follows a split; `RLIMIT_AS` counts a replacement once; a map the guest refuses records nothing; `mprotect` splits the middle and changes a whole mapping in place; an `mprotect` across a hole, or up to a mapping that may not write, changes the record up to there; `brk` grows, shrinks, refuses below its start, stops at a neighbour, extends one record, and keeps to the count and lock limits; `mremap` shrinks across two mappings, grows in place, moves only with may-move, grows within `RLIMIT_AS`, takes adjacent records that agree as one, moves each mapping of a fixed move of the same length, refuses an overlap and a place past the top, refuses first what the kernel refuses after its unmap, and drops the place when the guest refuses after its unmap; the count of mappings joins the records before it refuses; the limit of data holds each private writable mapping; an unmap of the vDSO takes away what its pages add; `maps` format and names, one line for the parts the kernel joins, the rollup header's column; `smaps` shows the don't-dump and don't-fork marks; fork leaves out don't-fork mappings |
| Placement | Randomization extremes with all-0 and all-1 seeds; the mmap base for 8 MiB, 1 TiB and infinite stack limits; huge alignment of a file at offsets 0 and 5 pages, of 8 MiB anonymous, not of a hint, and the fallback with no room |
| Memory watch (the shared rules) | A look reads the kernel's keys and ignores the rest; a kernel with no total sums the parts; reclaimable slab is not held memory; a number is digits only; `max` is no limit; the margin and its cap; the soft limit is the hard one less a sixteenth; the first look only sets the base; held memory at the limit ends a process; page cache at the limit is left to reclaim; nothing new at the limit needs nothing; three churning looks end a process; a churn at the soft limit counts only for a judge of the soft limit; a look without churn starts the count again; a look after a long quiet says nothing of a rate; a kernel's kill is not followed by the watch's; the choice is the kernel's; a lifted gap lets the next end go at once; a charge at the hard limit is the wall only for a judge of the soft limit; looks more often than a second still need three seconds; only the loadable segments of a program are read ahead, another file whole |
| Loader | Another machine `ENOEXEC`; truncated headers `ENOEXEC` and `ELIBBAD`; `ET_EXEC` and `ET_DYN` placement; bss with no zeroing at a page end; the stack layout and `AT_RANDOM`; 4 x 128 KiB arguments `E2BIG`; interpreter checks; the PIE base lowered to `p_align`; the last `PT_GNU_STACK` decides and none gives no executable stack; the stack takes at most 128 MiB and what `RLIMIT_AS` leaves; an empty segment past the top of user space is refused; the vector names no signal frame size the guest kernel did not name |
| Exec | Shebang parsing; a line past 256 bytes; `comm`; argument strings across pages; the budget is a quarter of the stack and at most 2 MiB; threads ended at the point of no return; `execveat` of a memfd; exec capabilities; root gets no capability that `no_new_privs` holds back; the rules of an unsafe set-ID exec; an exec with an effective ID of its own is secure; the image is dumpable by the caller's old IDs; a set-ID bit needs the file's user and group mapped |
| Clone | A parent-TID fault ignored; a failed start leaves nothing; pidfd placement; an exit signal above 64 `EINVAL`; `clone3` refusals, a nonzero tail `E2BIG`; `vfork` waits; a clone into a namespace whose init ended `ENOMEM` |
| Credentials | Thread-only credentials; worn once and again after a change; root's file capabilities only; `setfsuid` capability fix-ups; a no-op `setresuid`; `SECBIT_NOROOT` with `setuid` away from 0 clears the capabilities; capset, ambient, securebits and keep-caps; a change of IDs clears the dump flag before the new credentials are seen; a spawn of another user in a sentry of one user `EPERM` |
| Namespaces | Numbering and visibility; a dead namespace `ENOMEM`; depth; a namespace keeps the last ID it gave; IDs start again past the top and skip each one in use; a group's and a session's local ID outlives its leader's reap; a PID namespace is owned at or below its parent's owner; the bubblewrap self-map; map rules; a map takes no sign before a number; a map needs the opener's right and the writer's; nesting stops at the deepest level with `ENOSPC`; `setgroups`; `setns`; the bound of each kind; a host name keeps the bytes its caller gave |
| Exit | When every thread calls `exit`, wait reports the code of the last thread to begin its exit (the leader first, then the other: the other's), also with two threads exiting at once |
| Keys | A session keyring named by its ID is possessed where its caller may search it; the quota |
| Seccomp | Architecture and number denials; data words; invalid programs; a shift by a constant of 32 or more; the most severe action wins; 32,768 instructions; division by zero; strace's program; the cache equals the uncached result over 520 numbers and three argument sets |
| Limits | The `mlock` limit is read first; `MAP_32BIT`; `brk` against `RLIMIT_DATA`; `prlimit64` on another user; `vm.max_map_count` |
| Census probes | A memory probe (an `mremap` that grows two mappings side by side, and one that grows a mapping a protection change split and made whole); a split-count probe (a guard page set and cleared at 40,000 places of one mapping, then an `mmap` and a split); a limits probe (under a data limit of 64 MiB: an `mmap` of 128 MiB to write, an `mprotect` that makes 128 MiB writable, an `mremap` of 16 MiB to 128 MiB and a `malloc` of 128 MiB each answer `ENOMEM`). Each prints under the sentry what it prints natively ([census-probes.md](census-probes.md)) |
