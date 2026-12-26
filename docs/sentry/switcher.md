# The address space switcher

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | The interface of the guest kernel patch the sentry stands on: requirements, the device and its handshake, every request with its number, structure and errors, exit reasons, the register file, the shared pages, the enter through the page, carried calls and the placeholder, argument and result copies, answered calls, the waiter table, the pages of numbers, the answer counts, the thread-state request, requests through the page, memory and FPU rules, the known differences from Linux, and the revision rule |
| Owner area | sentry |
| Depends on | [sentry/README.md](README.md), [sentry/switcher-kernel.md](switcher-kernel.md), [guest/boot-contract.md](../guest/boot-contract.md#kernel), [sentry/gates.md](gates.md) |

This page is the contract between the switcher (a guest kernel patch) and the sentry. Both sides are AgentRun code, and both
must match it byte for byte. [switcher-kernel.md](switcher-kernel.md) says how the kernel side is built. [platform.md](platform.md)
says how the sentry uses it. The reasons and the history are in [decisions/sentry.md](../decisions/sentry.md).

## Requirements

| Requirement | Value |
|---|---|
| Kernel | The pinned guest kernel (Amazon Linux `kernel6.18-6.18.48-109.150.amzn2023`), x86_64 only |
| Option | `CONFIG_ASPACE_SWITCHER` (bool, default n), depending on `X86_64` and `SECCOMP_FILTER`; on in every 6.18 x86_64 recipe but Android. The kernel must select `MMU_GATHER_RCU_TABLE_FREE` (x86 does); without it the patch does not build |
| Boot parameter | `aspace=on` (any true value of the kernel's boolean parser). Without it the device does not register (`open` answers `ENOENT`), and every hook is a read-only static branch that does nothing |
| Boot parameter | `ia32_emulation=off`. A 32-bit entry is not hooked, so `CREATE` refuses while the kernel offers 32-bit entries |
| CPU | `FSGSBASE`. Without it the kernel logs one warning and the device stays off |
| Interface revision | **30**. The sentry refuses any other at start ([Revisions](#revisions)) |

## The device and the handshake

`/dev/aspace` is a misc device with a dynamic minor and mode 0600. Only root opens it; the agent opens it and hands the
descriptor to the sentry ([confinement.md](confinement.md#start-order)).

| Step | Request | Rule |
|---|---|---|
| 1 | `REVISION` on the device | Answers the revision as the result. A kernel with no such request answers `ENOTTY`; the sentry then refuses to start, as for any other number |
| 2 | `CREATE` on the device | Answers a new close-on-exec descriptor of an empty address space, the **space descriptor**. The sentry's first one is its spare space |
| 3 | `PLACEHOLDER` on the device | Answers a new close-on-exec descriptor of a placeholder file ([The placeholder](#the-placeholder)) |
| 4 | `ATTACH`, `BIND`, `mmap` on a space descriptor | Make, map and bind the thread's two shared pages ([The shared pages](#the-shared-pages)) |

The kernel checks no order among steps 1 to 3. The sentry makes them in the order of the table: the revision and the spare space after
its confinement's fork, which makes the mm that owns every space, and the placeholder after its confinement ends
([confinement.md](confinement.md#start-order), steps 11 and 14). Step 4's `ATTACH` and mapping come at each
thread's first enter, and its `BIND` at each enter of a space other than the one the thread bound last.

The device serves four requests: `CREATE`, `REVISION`, `PLACEHOLDER` and `TASK_STATE`. It answers any other request with `ENOTTY`, and it
checks no owner: whoever holds the device descriptor may make them. Every request on a space descriptor, and every `mmap` of one, requires
that the calling process's mm is the space's **owner**, the mm of the sentry that made it (`EPERM`). A fork child of the sentry is not the
owner. The five path requests use no space: any space descriptor of the caller serves them.

## Requests

The ioctl base is `0xAE`. Direction W is user to kernel, R kernel to user. "Page" marks a request that the page request call also
serves ([Requests through the page](#requests-through-the-page)).

| Nr | Request | Dir | Argument (bytes) | Value | On |
|---|---|---|---|---|---|
| `0x01` | `CREATE` | WR | `create` (16) | `0xC010AE01` | Device |
| `0x02` | `MMAP` | WR | `map` (40) | `0xC028AE02` | Space, page |
| `0x03` | `MPROTECT` | W | `prot` (24) | `0x4018AE03` | Space, page |
| `0x04` | `MUNMAP` | W | `unmap` (16) | `0x4010AE04` | Space, page |
| `0x05` | `READ` | W | `rw` (24) | `0x4018AE05` | Space, page |
| `0x06` | `WRITE` | W | `rw` (24) | `0x4018AE06` | Space, page |
| `0x08` | `CLONE` | none | 0; answers a descriptor | `0xAE08` | Space |
| `0x09` | `STAT` | R | `stat` (48) | `0x8030AE09` | Space |
| `0x0a` | `KICK` | W | `kick` (8) | `0x4008AE0A` | Space |
| `0x0b` | `MADVISE` | W | `madvise` (24) | `0x4018AE0B` | Space, page |
| `0x0c` | `MREMAP` | W | `mremap` (40) | `0x4028AE0C` | Space, page |
| `0x0d` | `FPU_GET` | WR | `fpu` (16) | `0xC010AE0D` | Space |
| `0x0e` | `FPU_SET` | W | `fpu` (16) | `0x4010AE0E` | Space |
| `0x0f` | `IO` | WR | `io` (64) | `0xC040AE0F` | Space, page |
| `0x10` | `ATOMIC` | WR | `atomic` (24) | `0xC018AE10` | Space, page |
| `0x11` | `SET_EXE` | W | `exe` (8) | `0x4008AE11` | Space |
| `0x12` | `HANDLE` | none | 0; answers a descriptor | `0xAE12` | Space |
| `0x13` | `PATH_STATX` | W | `path_statx` (40) | `0x4028AE13` | Space, page |
| `0x14` | `ATTACH` | W | `attach` (24) | `0x4018AE14` | Space |
| `0x15` | `BIND` | none | 0 | `0xAE15` | Space |
| `0x16` | `FUTEX_TABLE` | none | 0 | `0xAE16` | Space |
| `0x17` | `REVISION` | none | Ignored; answers 30 | `0xAE17` | Device |
| `0x18` | `OPEN_STATX` | W | `open_statx` (48) | `0x4030AE18` | Space, page |
| `0x19` | `PATH_ACCESS` | WR | `path_access` (40) | `0xC028AE19` | Space, page |
| `0x1a` | `PATH_READLINK` | W | `path_readlink` (32) | `0x4020AE1A` | Space, page |
| `0x1b` | `PATH_LISTXATTR` | W | `path_listxattr` (40) | `0x4028AE1B` | Space, page |
| `0x1e` | `PLACEHOLDER` | none | Ignored; answers a descriptor | `0xAE1E` | Device |
| `0x20` | `TASK_STATE` | WR | `task_state` (8) | `0xC008AE20` | Device |

**Removed request numbers.** `0x07` made an enter by ioctl, and `0x1c`, `0x1d` and `0x1f` filled and cleared two tables of files and of sinks
that each space once held. The switcher has none of them: each number answers `ENOTTY` on a space descriptor and through the page. No
request ever takes `0x07` again, and this design keeps the other three unused as well, so an old sentry never meets a new meaning. The
sentry's own filter refuses all four. The reasons are in [decisions/sentry.md](../decisions/sentry.md#switcher-revisions).

A request marked W still writes its outputs through the user pointers its structure holds (`READ` into its local buffer,
`PATH_STATX` into its `statx` buffer).

### Structures

All fields are little-endian. `u64` unless marked. Offsets are in bytes.

| Structure | Size | Fields (offset: name) |
|---|---|---|
| `regs` | 160 | 20 `u64` in this order: `r15 r14 r13 r12 rbp rbx r11 r10 r9 r8 rax rcx rdx rsi rdi rip rflags rsp fsbase gsbase` (0 to 152) |
| `create` | 16 | 0: flags (bit 0 = map a vDSO); 8: `vdso_addr` (in: the first vDSO page; out: the vDSO text, or 0) |
| `map` | 40 | 0: addr (in and out); 8: length; 16: offset; 24: prot `u32` (read 1, write 2, exec 4); 28: flags `u32` (anonymous 1, fixed 2, shared 4, no-reserve 8, populate 16); 32: fd `s32`; 36: pad `u32` |
| `prot` | 24 | 0: addr; 8: length; 16: prot `u32`; 20: pad |
| `unmap` | 16 | 0: addr; 8: length |
| `rw` | 24 | 0: address in the space; 8: address in the sentry; 16: length |
| `stat` | 48 | 0: resident pages (the sum of the three kinds); 8: swapped pages; 16: resident anonymous pages; 24: resident file pages; 32: resident shared-memory pages; 40: bytes of page tables |
| `kick` | 8 | 0: thread ID `s32`; 4: flags `u32`, must be 0 |
| `madvise` | 24 | 0: addr; 8: length; 16: advice `s32`; 20: pad |
| `mremap` | 40 | 0: old addr; 8: old length; 16: new addr; 24: new length; 32: flags `u32` (may-move 1); 36: pad |
| `fpu` | 16 | 0: buffer address; 8: size `u32`; 12: pad |
| `iovec` | 16 | 0: address; 8: length |
| `io` | 64 | 0: op `u32` (read 1, write 2, pread 3, pwrite 4, recvmsg 5, sendmsg 6); 4: fd `s32`; 8: iovec array; 16: count `u32`; 20: flags `u32`; 24: offset `s64`; 32: name; 40: control; 48: name length `u32` (in: the room at name; out of a receive: the address's size); 52: control length `u32` (in: the room at control; out of a receive: the bytes of control messages written); 56: message flags `u32` (out of a receive only; no op reads it); 60: pad |
| `atomic` | 24 | 0: addr; 8: op `u32` (compare-exchange 0, set 1, add 2, or 3, and-not 4, xor 5); 12: argument `u32`; 16: expected `u32`; 20: old `u32` (out) |
| `exe` | 8 | 0: fd `s32`; 4: flags `u32`, must be 0 |
| `path_statx` | 40 | 0: dirfd `s32`; 4: flags `u32`; 8: path; 16: resolve; 24: mask `u32`; 28: pad; 32: `statx` buffer |
| `path_access` | 40 | 0: dirfd `s32`; 4: flags `u32`; 8: path; 16: resolve; 24: mode `u32`; 28: kind `u32` (out: the inode's whole mode, type and permission bits); 32: denied `u32` (out: a positive errno, or 0); 36: pad |
| `path_readlink` | 32 | 0: dirfd `s32`; 4: size `u32` (1 to `INT_MAX`); 8: path; 16: resolve; 24: buffer |
| `path_listxattr` | 40 | 0: dirfd `s32`; 4: flags `u32`; 8: path; 16: resolve; 24: buffer; 32: size `u32`; 36: pad |
| `open_statx` | 48 | 0: dirfd `s32`; 4: mask `u32`; 8: path; 16: open flags; 24: mode; 32: resolve; 40: `statx` buffer |
| `task_state` | 8 | 0: thread ID `s32`; 4: state `u32` (in: 0; out: a value of [Thread states](#thread-states)) |
| `attach` | 24 | 0: text start; 8: text end; 16: flags, must be 0 |
| `copy` | 16 | 0: address; 8: length `u32`; 12: offset in the data page `u32` |

Bounds: `IO` moves at most 1 MiB through at most 64 ranges; more than 64 ranges answer `EINVAL`. The switcher computes two sums:

| Sum | Rule |
|---|---|
| Wanted | The sum over the ranges of each range's length clamped to 1 MiB on its own |
| Pinned | The pages pinned from the first range on, each range clamped to what is left of 1 MiB, up to the first page the application may not use |

A wanted sum above 0 with nothing pinned answers `EFAULT`. On a file the request moves the pinned bytes: a request above 1 MiB answers a
short count, never `EINVAL`. On a socket a pinned sum below the wanted sum answers `EFAULT`, because a socket copies a chunk whole or fails.
So one socket range above 1 MiB moves 1 MiB and answers that count, and two or more socket ranges whose clamped lengths add up to more than
1 MiB always answer `EFAULT`. The sentry cuts every transfer into requests of at most 64 ranges and 1 MiB in all, so it never meets the
second case. The `statx` buffer is the kernel's 256-byte `struct statx`.

**`io` flags**: a file operation (read, write, pread, pwrite) needs flags, name, name length, control and control length all 0, and an
offset only when positioned. A message operation refuses `MSG_ZEROCOPY` and `MSG_CMSG_COMPAT` (`EINVAL`) and passes every other bit to the
socket (a send drops the kernel's internal send flags; a descriptor opened non-blocking adds `MSG_DONTWAIT`). A send reads the name,
the name length, the control and the control length, and never reads the message flags field. A receive starts the message's own flags
from the request's `MSG_CMSG_CLOEXEC` bit, as `recvmsg` does, and writes back: the name bytes (the smaller of the received and the given length) when a
name buffer is given, the name length as received (which may exceed the given one), the control length as the bytes of control messages
written (the given room less the room left, as `recvmsg` answers it; the control bytes go to the caller's buffer directly), and the
message flags; the whole structure is copied back.

| Request | Success answer |
|---|---|
| `READ`, `WRITE` | 0, only for the whole range (a prefix may have been copied before a failure); a length of 0 answers 0 with no check |
| `STAT`, `PATH_STATX`, `ATOMIC`, `MMAP`, `MUNMAP`, `MPROTECT`, `MADVISE`, `MREMAP`, `TASK_STATE` | 0 (`MMAP` writes the address back; `ATOMIC` the old value; `TASK_STATE` the state) |
| `PATH_ACCESS` | 0, writing only the kind and the denial (8 bytes); the denial is a positive errno or 0 |
| `PATH_READLINK` | The byte count of the target, with no terminating NUL |
| `PATH_LISTXATTR` | The byte count of the list, each name with its NUL; a size of 0 answers the count alone and writes nothing |
| `IO` | The bytes moved |
| `CREATE`, `CLONE`, `HANDLE`, `OPEN_STATX`, `PLACEHOLDER` | A new descriptor |
| `REVISION` | 30 |

**`STAT`** answers the counts as the kernel counts them for `/proc/<pid>/status`: the resident anonymous, file and shared-memory pages
(`MM_ANONPAGES`, `MM_FILEPAGES`, `MM_SHMEMPAGES`, each the exact sum), their total, the swap entries, and the bytes of the page tables. The
sentry shows `RssAnon`, `RssFile`, `RssShmem` and `VmPTE` from them.

### Errors of each request

Every request also answers `EFAULT` when its structure cannot be copied. A request on a space descriptor first answers `EPERM` from an
mm that is not the owner. The checks run in the order each row lists them.

| Request | Errors |
|---|---|
| `CREATE` | `EOPNOTSUPP` while the kernel offers 32-bit entries (checked first, before the argument is read); `EINVAL` for unknown flags, or a vDSO address without the flag; `ENOMEM`; with the flag: `EINVAL` for an address of 0 or not page-aligned, the kernel's vDSO mapping errors, `EOPNOTSUPP` when the kernel has no vDSO, `EINVAL` for more than 8 vDSO mappings or a lowest mapping not at the named page, `EPERM` when the vDSO or the page after it touches an executable mapping of the owner; `EMFILE`; `EFAULT` when the answer cannot be written (no descriptor is left) |
| `MMAP` | `EINVAL` for pad, flags or prot bits outside the sets above; `EOPNOTSUPP` without fixed placement; `EPERM` by the overlap rule below; `EBADF` for a file mapping whose fd is not open; the kernel's `mmap` errors |
| `MPROTECT` | `EINVAL` for pad or prot bits; the kernel's errors. No overlap rule: a protect changes only mappings the space already has, and none of them lies on the owner's code |
| `MUNMAP` | The kernel's errors |
| `READ`, `WRITE` | `EFAULT` for a range of either address at or past the top of user space, or a partial copy (success means the whole copy); `EINTR` for a fatal signal between pages; `ENOMEM` |
| `CLONE`, `HANDLE` | `EINVAL` for a nonzero argument; `ENOMEM`; `EMFILE` |
| `STAT` | None of its own |
| `KICK` | `EINVAL` for a thread ID of 0 or less or nonzero flags; `ESRCH` for a thread that is gone (the ID is read in the caller's PID namespace); `EPERM` for a thread of another process; `EAGAIN` when the thread is not entering or running **this** space |
| `MADVISE` | `EINVAL` for pad or an advice outside: normal 0, random 1, sequential 2, will-need 3, don't-need 4, free 8, don't-fork 10, do-fork 11, huge page 14, no huge page 15, don't-dump 16, do-dump 17, wipe-on-fork 18, keep-on-fork 19, cold 20, page-out 21, populate-read 22, populate-write 23 |
| `MREMAP` | `EINVAL` for pad or flags; `EPERM` by the overlap rule (the destination with the new length under may-move, else the old address with the new length); the kernel's errors. Success answers 0, never an address |
| `FPU_GET`, `FPU_SET` | `ENOMEM`; `EINVAL` for pad, a get buffer smaller than the state (the needed size is written back into `size`), a set size other than the state's, or a bad header; `EFAULT` for a buffer that cannot be copied. A set of address 0 and size 0 resets the state. Both act on the **calling thread's** application FPU state and its application PKRU, which the thread holds across all spaces; the named space only passes the owner check. The state's size is that buffer's user size: the kernel's default user size (`fpu_user_cfg.default_size`) from its allocation, larger only after a dynamic feature such as AMX reallocated it during a run |
| `IO` | `EINVAL` for pad or more than 64 ranges, an op outside 1 to 6, flags, a name, a name length, control or a control length on a file op, or an offset on an op that is not positioned; `EFAULT` for a range array that cannot be copied or a range past user space; `ENOMEM`; `EFAULT` for a buffer with no page that can be pinned. Then a file op: `EBADF` for a descriptor that is not open; for a positioned op `EINVAL` for a negative offset and `ESPIPE` without positioned reads or writes; `EBADF` for a file not open for the direction; `EINVAL` for a file that cannot read or write that way; `EFAULT` for a partial buffer on a socket; the file's own errors. A message op: `EBADF`; `ENOTSOCK`; `EINVAL` for `MSG_ZEROCOPY` or `MSG_CMSG_COMPAT`; `EFAULT` for a partial buffer; for a send the address copy's errors, `EINVAL` for a name length with no name, `ENOBUFS` for a control length above `INT_MAX` or no room for it, `EFAULT` for control bytes that cannot be copied; the socket's own errors |
| `ATOMIC` | `EINVAL` for an op above 5 or an address not 4-aligned; `EFAULT` for an address past user space or a page that cannot be pinned for writing |
| `SET_EXE` | `EINVAL` for flags; `EBADF`; `EACCES` for a file that is not regular; `ETXTBSY` while the file is open for writing; `EBUSY` for a second executable |
| `PATH_STATX` | `EINVAL` for pad, then **the resolve rules**: flags other than `AT_SYMLINK_NOFOLLOW`, unknown resolve bits, `RESOLVE_CACHED`, or `RESOLVE_BENEATH` with `RESOLVE_IN_ROOT`; `EINVAL` for reserved `statx` mask bits; the path copy's errors (`ENOENT` for an empty path); the lookup's errors (`ENOENT`, `ENOTDIR`, `ELOOP`, `EXDEV`, `EACCES`); the `statx`'s errors |
| `PATH_ACCESS` | `EINVAL` for pad, then for an access mode above 7; the resolve rules; the path copy's and the lookup's errors; a security module's refusal of the file's attributes. A refused access is no error: it is the answer in `denied` |
| `PATH_READLINK` | `EINVAL` for a size above `INT_MAX`, then for a size of 0; the resolve rules (the last name is never followed); the path copy's and the lookup's errors; `EINVAL` for a file that is no link; a security module's refusal; the read's errors |
| `PATH_LISTXATTR` | `EINVAL` for pad; the resolve rules; the path copy's errors; `ENOMEM` for the kernel's buffer (at most 65,536 bytes); the lookup's errors; `ERANGE` for a list that does not fit, or `E2BIG` when the buffer had the kernel's 65,536 bytes |
| `OPEN_STATX` | `EINVAL` for reserved `statx` mask bits; `openat2`'s own checks of flags, mode and resolve bits (these accept `RESOLVE_CACHED` as `openat2` does); the path copy's errors; `EMFILE`; the open's errors; the `statx`'s errors; `EFAULT` when the answer cannot be written. Every failure leaves no descriptor |
| `ATTACH` | `EINVAL` for flags, a start not below the end, or an end past user space; `ENOMEM`; `EBUSY` when the thread already has its pages (a second `ATTACH`) |
| `BIND` | `EINVAL` for a nonzero argument; `ENOMEM`; `EBUSY` from a thread that is running an application |
| `FUTEX_TABLE` | `EINVAL` for a nonzero argument; `ENXIO` before the waiter page is mapped |
| `TASK_STATE` | `EINVAL` for a thread ID of 0 or less or a nonzero state on input; `ESRCH` for a thread that is gone (the ID is read in the caller's PID namespace); `EPERM` for a thread of another process |
| `mmap` of a space descriptor | `EPERM` from a non-owner. The thread's pages (offset 0): `ENXIO` with no pages; `EINVAL` for another size, a private mapping or an executable one. The waiter page and a page of numbers: `EINVAL` for a size other than 4,096, a private mapping or an executable one; `ENOMEM`. Any other offset is judged as the thread's pages: `ENXIO` with no pages, else `EINVAL` |

**The overlap rule.** The sentry's own filter and the switcher's text check accept a call only from the sentry's text. So no executable
mapping of the owner may ever hold application bytes, and none may sit directly above them. A map, a remap destination and a vDSO place
answer `EPERM` when `[start, page_align(start + length) + 4096)` touches a mapping of the owner's mm that is executable. The same answer
covers a range the rule cannot check: a length of 0, a start above the top of user space less one page, or a length that reaches within one
page of the top.

## Exits

An enter runs the application until one of these, and the exit fields name it:

| Reason | Value | Code | Address and error |
|---|---|---|---|
| System call | 1 | The call number as a `u32`, the x32 bit kept | None |
| Fault | 2 | `(signo & 0xff) \| ((trap & 0xff) << 8) \| ((si_code & 0xffff) << 16)` | The fault address; the CPU's error code |
| Signal | 4 | 0 | None |
| Kick | 5 | 0 | None |

Value 3 is unused. A fault on a mapped page resolves in the application's mm and makes no exit. A fault exit carries only
`SIGSEGV`, `SIGBUS`, `SIGILL`, `SIGFPE` or `SIGTRAP`; a forced signal with no trap of its own carries the thread's last trap number
and error code. A jump to the vsyscall page (`0xffffffffff600400`) is a fault exit with `SIGSEGV` and trap 14, and an `int $0x80` is a
fault with `SIGSEGV` and trap 13 (no 32-bit entry exists). A `sysenter` in 64-bit mode is a fault with `SIGSEGV` and trap 13 on an Intel
CPU, where the kernel leaves the entry's segment invalid; an AMD CPU has no such instruction in 64-bit mode and raises an invalid opcode,
`SIGILL` with trap 6. An x32 call exits as a system call and is never answered,
copied or carried. When several causes are pending, the order is: fault, kick, signal.

The `rax` field of a system call exit holds the value of the kernel's entry frame, not the call number; the sentry reads the number
from the exit code only.

**A kick arms no later enter, with one stated exception.** A kick that succeeds sets a request and a signal notice on the target thread.
The exit clears the request. Where the thread left its application for another reason before the notice reached it, the notice can still
be pending at the thread's next enter: that run then ends at once with reason 4 (signal), and no signal comes. This is the safe side: an
exit with nothing to do costs one round trip, and no kick is lost.

### The register file

`regs` holds the application's general registers, `rip`, `rflags`, `rsp` and the two segment bases. At an enter the switcher
checks that `rip`, `rsp` and the FS base are below the top of user space (`EINVAL`). It never reads or writes the GS base field
([Memory, FPU and isolation](#memory-fpu-and-isolation)). It loads
`rflags` as `(rflags & 0x250dd5) | 0x2 | IF`: carry, parity, adjust, zero, sign, trap, direction, overflow, resume, alignment check
and ID pass; IOPL and the other privileged bits never do. `rcx` and `r11` load as given. The return is a fast `SYSRET` only when
`rcx` equals `rip`, `r11` equals the flags, the segments are the user ones, `rip` is canonical, and neither `RF` nor `TF` is set;
otherwise it is `IRET`. Segment selectors are not part of the file.

## The shared pages

Each sentry thread has two pages (8,192 bytes): page 0 holds the control fields, page 1 is data. `ATTACH` makes them and records
the sentry's text range; `mmap` of the space descriptor at offset 0 with size 8,192, shared and not executable, maps them; `BIND`
names the space the thread's enters use. The mapping is not copied by fork, not dumped, cannot grow and cannot become executable later.
The pages belong to the thread: they are freed at its exit, and a user mapping keeps its own references.

**A mapping holds the space it was made through.** Any space descriptor of the caller maps the thread's pages, and the mapping keeps that
descriptor's file, and so its space, alive until the mapping ends. The sentry therefore maps every thread's pages through a spare space
that holds nothing ([platform.md](platform.md)): a mapping made through a process's own space would keep that space, with every page of it,
for the thread's life.

Page 0 (the structure is 2,048 bytes; the rest is zero):

| Offset | Size | Field | Direction |
|---|---|---|---|
| 0 | 160 | `regs` | In at an enter (the GS base ignored); out at an exit (the GS base untouched) |
| 160 | 4 | Exit reason | Out |
| 164 | 4 | Exit code | Out |
| 168 | 8 | Exit address | Out |
| 176 | 8 | Exit error code | Out |
| 184 | 4 | Result copy count | In; 0 after the copies succeed |
| 188 | 4 | Argument copy count | Out; 0 at every exit that is not a system call |
| 192 | 64 | 4 result copy slots (`copy`) | In |
| 256 | 32 | 2 argument copy slots (`copy`) | Out; length `0xFFFFFFFF` means not copied |
| 288 | 4 | Call state | In: armed 1; any other value arms nothing. Out: done 2, failed 3, not run 4; an enter with no armed call leaves the field as it was |
| 292 | 4 | Call number | In |
| 296 | 48 | Six call arguments | In |
| 344 | 8 | Call result (`s64`) | Out |
| 352 | 4 | Answers enabled | In: any value but 0 enables |
| 356 | 4 | Call pass | In: an errno, or `0xFFFFFFFF` for every error |
| 360 | 8 | Answered count | Out: calls answered with no exit |
| 368 | 64 | 8 answer slots (`s64`) | In |
| 432 | 4 | FPU operation | In: 0 none; save 1, restore 2, init 3 (any other nonzero value fails the enter); 0 after success |
| 436 | 4 | FPU size | In: the bytes of room at the FPU address; a save needs at least the state's user size plus 4 ([The FPU frame operation](#the-fpu-frame-operation)) |
| 440 | 8 | FPU address | In: the frame's FPU area in the application; 64-aligned for a save |
| 448 | 8 | Answered reads | Out: answered calls of the read family |
| 456 | 8 | Answered read bytes | Out |
| 464 | 8 | Answered writes | Out: answered calls of the write family |
| 472 | 8 | Answered write bytes | Out |
| 480 | 8 | Least count (`call_least`) | In: the least count of the armed call that the application takes; 0 takes every count |
| 488 | 536 | Reserved |  |
| 1024 | 1024 | 512 argument-copy descriptors, one `u16` for each call number | In |

Page 1: the switcher writes argument copies in its first 2,048 bytes; result copies may come from anywhere in the page (the sentry
uses 2,048 and up). The waiter table and the pages of numbers are separate pages of a space, not of a thread
([Answered calls](#answered-calls)).

The switcher reads every "In" field once for each use, because other sentry threads can write the page. During an enter only the switcher
writes the "Out" fields, in the thread's own context. Between enters the thread's own sentry code may clear Out fields, and only these:

| Field | The sentry writes | When |
|---|---|---|
| Argument copy count | 0 | When the application's memory may no longer hold the copies, and at a thread's reuse |
| Call state | 0 | After it read the state of an enter that answered `ENTER_CALL`, after it took the answer of a done call, when it takes back an armed call, and at reuse |
| Answered count, the four answered I/O counts | 0 | At reuse, before the next application thread runs |

Other sentry threads only read the answered I/O counts, as plain 64-bit reads. No field holds a value the kernel follows without a check, so
a stale or torn value can make the sentry wrong about its own thread, never the kernel unsafe.

## The enter through the page

The system call `0x21535001`, with no argument, enters. It is the **only** way into an application. A thread with no pages gets `ENOSYS`.
In order:

1. The caller's return address must lie inside the attached text range (`EPERM`). Only the sentry's own code may enter.

2. The thread must be bound to a space whose owner is the current mm (`EBADF`).

3. The thread must run a seccomp filter (`EPERM`), and must have no live supervisor FPU state: a CET user shadow stack or an
`ENQCMD` PASID (`EPERM`).

4. The switcher reads each register of page 0 once (other sentry threads may write the page) and validates them (`EINVAL`).

5. It clears any earlier exit and kick request. An FPU operation together with an armed call answers `EINVAL`.

6. It switches to the application's mm and PKRU. **From here a kick lands.**

7. It copies the result slots into the application. A failure answers `EINVAL` or `EFAULT` with the slots already copied left in
place.

8. It runs either the FPU frame operation or the armed call, if one is set. The frame operation runs **with the application's FPU state
already loaded** (the enter's FPU swap made early), so save, restore and init act on the application's live state. Any failure of it
(an area not 64-aligned, too little room, a fault, a frame that holds no valid state, an operation number above 3) swaps the sentry's
state back, leaves the application's mm and answers 2 (`ENTER_FPU`), with the operation left in the page; after a failed restore the
application holds the initial state. An armed call that fails, moves less than the least count, or does not run, answers 1
(`ENTER_CALL`), with the call state and result in the page. Neither starts the application.

9. It loads the application's registers, FS base and FPU, suspends the sentry's rseq, and returns to user mode. A pending fault,
kick or signal exits before the application's first instruction.

10. At the exit the sentry's call returns 0, with the exit fields filled and the application's registers in page 0. The sentry keeps
every general register but `rax`, `rcx` and `r11`.

A negative answer is an errno. The exit writes the page through the kernel's own mapping of it: no copy to user memory can fail, so an
exit always completes.

**No system call work surrounds an enter, a page request or an application's call.** The hook takes each of them before the kernel's
entry work and returns as an interrupt returns. No seccomp filter, audit rule, trace event or ptrace stop sees one, at the entry or at the
return. A tracer of a sentry thread sees only that thread's ordinary system calls, each with its entry and its return.

### The call slot

The sentry may arm one call in page 0 before an enter. The switcher runs it **in the application's mm, with the sentry's
credentials and descriptor table**, and the application's buffer as the buffer. A result the rules below accept becomes the
application's `rax`, and the application runs on with no exit.

| Calls the slot carries | Condition |
|---|---|
| `read`, `write`, `pread64`, `pwrite64`, `readv`, `writev`, `lseek`, `getrandom`, `mincore`, `getdents64` | None |
| `fstat` | An `O_PATH` descriptor answers `EBADF` |
| `recvfrom`, `sendto` | No address argument and no `MSG_ZEROCOPY`; otherwise not run |

Any other number is not run. The switcher pins no page and bounds no size for a carried call (the sentry bounds `getrandom` to
1 MiB). The switcher reads the number, the six arguments, the pass and the least once each.

| State after the enter | Meaning |
|---|---|
| Done (2) | The call ran and its result passed: the application ran |
| Failed (3) | The call ran and its result did not pass: the result is in the page; the application did not run |
| Not run (4) | The switcher did not run the call, or the call met the placeholder; the result is `-ENOSYS`. The sentry serves the call itself |

**The call pass field** holds a positive errno (`11` lets `-EAGAIN` pass), `0xFFFFFFFF` for every error, or 0 for none.
**The least-count field** holds the least count the application takes, or 0. **The pass rule**:

| Result of the call | Passes when |
|---|---|
| An error (below 0) | It is above `-512` and its negation equals the call pass field, or the field is `0xFFFFFFFF` |
| A count (0 or more) | It is at least the least count |

Every kernel restart code is `-512` or below, so a restart always ends the enter and the sentry decides. A count below the least ends the
enter as failed **with the count in the result**: the call did move those bytes, and the sentry goes on from them. The least exists for
one case. A blocking write of one range to a socket (any socket but a Unix socket that is no byte stream, whose write marks a record
end that a send does not) runs at the enter as a `sendto` with `MSG_DONTWAIT | MSG_NOSIGNAL`, with the whole length as the least: the
application sees the write only whole, as a blocking write answers. A part, or `EAGAIN`, comes back to the sentry's write loop, which
sends the rest only to the open file the enter wrote to ([io-and-pseudo-files.md](io-and-pseudo-files.md)). Without the least, the
sentry could not carry such a write at all. Evidence (sandbox-lab): historical measurement of a lab build that lacked only the least,
the carried send took 16.0 % off the time of a threaded messaging workload and 9.5 % off a process one (M-124). The field is a count
compared once: it is never an index or a length.

### The placeholder

The sentry names a descriptor number in an armed call, and another sentry thread may close or replace that number before the
switcher runs the call. The placeholder keeps the number taken without an open file behind it:

1. At start the sentry asks the device for one placeholder descriptor. It is an anonymous file on the kernel's **shared** anonymous
inode (the switcher makes no inode of its own), opened read-write with positioned read and write allowed, whose read, write, seek and
directory read do nothing and answer `EBADF`. That inode is private (`S_PRIVATE`), so no LSM labels or checks the file.

2. While a thread's enter may still name number N, the sentry holds N. If N's file closes meanwhile, the sentry puts the placeholder
on N with `dup3(placeholder, N, O_CLOEXEC)`. A failed `dup3` stops the sentry.

3. A carried call that reaches the placeholder (a read, write, seek, directory read, or `fstat`), or a `recvfrom` or `sendto` that
finds no socket (`ENOTSOCK`), is **not run**: state 4, result `-ENOSYS`, and the application has not run. The call pass field does
not change this.

4. The sentry makes the call again on the file its own table names now. A call that races a `dup2` answers from the old file or the
new one, never `EBADF`.

A file's own errors stay the call's: a write to a read-only file is failed (or done with that pass), never not run. Outside an
enter, a plain `fstat` of the placeholder succeeds. The switcher's test of a regular file is `S_ISREG` of the inode's mode, in the slot
lookup and in `SET_EXE`. The placeholder's inode must fail it: the pinned kernel makes its shared anonymous inode with the mode
`S_IRUSR | S_IWUSR` and no file type bits, so a number slot that names a placeholder's descriptor answers nothing and `SET_EXE` refuses it
with `EACCES`. The same holds for every other file on that inode (an eventfd, an epoll, a space descriptor). A kernel tag that gives the
inode a file type breaks this test, so a tag move reads that mode ([switcher-kernel.md](switcher-kernel.md#a-move-of-the-kernel-tag)).

### Argument and result copies

At a system call exit the switcher copies up to two arguments into page 1, still in the application's mm and protection keys, so
the sentry needs no `READ` for them. Each call number's `u16` descriptor holds one byte for each argument, low byte first:

| Bits | Meaning |
|---|---|
| 0 to 2 | The argument index plus one; 0 ends the list; 7 (index 6) means the bytes at the stack pointer |
| 3 and 4 | Kind: 0 a NUL-terminated string; 1 a fixed size of `8 << class` bytes; 2 as many bytes as the next argument's value, at most 256 |
| 5 to 7 | The size class of kind 1 |

A high byte whose low three bits are 7 is not an argument: it marks an answer kind ([Answered calls](#answered-calls)). Argument
registers are `rdi rsi rdx r10 r8 r9`. The exact rules:

| Rule | Value |
|---|---|
| The argument copy count | The descriptor bytes processed, copied or not: the low byte, then the high byte, stopping at a byte whose bits 0 to 2 are 0 or at a high byte whose bits 0 to 2 are 7. It is 0, 1 or 2. A call number of 512 or more processes none |
| Index 7 (the bytes at the stack pointer) | Valid in the low byte only |
| An address below 4,096 | Not copied |
| A string | Copied with its NUL while the string and its NUL fit the room left; the recorded length excludes the NUL. A string that does not fit, and a fault, are not copied |
| A fixed size (`8 << class`) | Copied only when it fits the room left whole |
| A sized copy | Its length is the next argument's value; a length of 0 or above 256 is not copied, nor is the sixth argument or the stack bytes (no next argument). It must fit the room left whole |
| Kind 3 | Not copied |
| A fault during a fixed or sized copy | Not copied; bytes of it may stay in the page, and the room does not advance |
| Each processed slot | Records the argument's address and the offset where the copy starts (for a slot not copied, the offset the next copy would take) |
| The room | 2,048 bytes of page 1 from offset 0; each copy advances it by the length plus one, rounded up to 8 |
| A slot not copied | Length `0xFFFFFFFF`; the sentry reads the argument with `READ` |

The `page` self-test's copies group pins each kind and each case not copied ([switcher-kernel.md](switcher-kernel.md#tests)).
**An argument copy can block on a fault in the application's memory**, so the sentry offers no
`userfaultfd` and no device mapping to tenants. The descriptor table is the sentry's own choice: which calls read which arguments from
the copy is a sentry rule ([system-calls.md](system-calls.md)), and a change of it changes nothing here.

At the next enter the switcher copies the result slots out: more than 4 answers `EINVAL`; each slot is read once and must lie within
page 1 (an offset above 4,096, or a length above 4,096 less the offset, answers `EINVAL`); a slot of length 0 is valid and copies nothing;
a copy that faults answers `EFAULT`, with the earlier slots already copied. The count becomes 0 only after every slot copied; after a
failure it stays, and the sentry clears it.

### The FPU frame operation

A save writes the application's FPU state as a signal frame at the FPU address (which must be 64-aligned) after it checks the room
against the size, then resets the state. The room needed is the kernel's frame size: the state's user size, plus the 4-byte trailing
magic where the CPU has XSAVE. The switcher writes the whole FPU area itself: the XSAVE image, the software bytes at offset 464 of it
(the first magic, the sizes and the features), the application's PKRU in the image, and the trailing magic at the user size. The sentry
gives only the address and the room. Every failure of a frame operation (misaligned, too little room, a fault, an invalid frame) makes the
page enter answer 2 (`ENTER_FPU`) and leaves the operation in the page; the internal error is not reported. Every protection key is open
during a save, for the frame and for the result copies of that enter. A restore loads the state from a frame (`EFAULT`). Init resets the
state. The sentry uses these to build and return from the signal frames it delivers ([signals-and-time.md](signals-and-time.md)).

**The application's PKRU** after a frame operation:

| Outcome | The PKRU the application keeps | The PKRU the sentry gets back |
|---|---|---|
| A save or an init that succeeds | The kernel's initial value, which the reset writes into the register; the exit reads the register back | Its own, as at every exit |
| A restore that succeeds | The frame's value, which the restore loads into the register; the exit reads it back | Its own |
| Any operation that fails | The value of the last exit, unchanged, even after a failed restore left the initial FPU state | Its own, the value it had at the enter |
| A failed result copy before the operation | The value of the last exit | Its own |

## Answered calls

While page 0's answers-enabled field is set, a call whose descriptor's high byte marks an answer kind is answered with no exit:

| Kind | Calls | Answer |
|---|---|---|
| 0 to 7 | Any | The value in that answer slot (`getpid`, `gettid`) |
| 8 | `sched_yield` only | The kernel's `sched_yield` |
| 9 | `futex` only | 0, for `FUTEX_WAKE` or `FUTEX_WAKE_BITSET` with `FUTEX_PRIVATE_FLAG` (129 or 138; a bitset mask of 0 is not answered), a 4-aligned address in user space, a declared waiter table, and a waiter count of 0 |
| 10 | `read`, `pread64`, `lseek`, `fstat` | The call itself, on the regular file that the space's pages of numbers name at the descriptor number ([The pages of numbers](#the-pages-of-numbers)) |
| 10 | `write` | The count, for a descriptor number that the pages of numbers name as a sink |
| 11 to 31 | None | Exit |

The mark of kind `k` is the high byte `7 | (k << 3)`: `0x5700` marks kind 10, `0x4f00` kind 9. A check that fails makes an ordinary exit.
The kernel answers only a call number below 512. Each answered call adds one to the answered count.
**Withdrawing answers is the sentry's duty**: the kernel has no exec hook and no tracer check for them, so the sentry clears the
enabled field while a thread has a tracer, or a filter that does not always allow the answered calls, and rebuilds the slots at
every exec.

**The waiter table** is one page of 1,024 `u32` counts, mapped from offset `0x10000` of a space descriptor (exactly 4,096 bytes,
shared, not executable). `FUTEX_TABLE` declares it after the first mapping. The slot of an address is
`((addr >> 2) * 0x9e3779b97f4a7c15) >> 54`. The switcher reads the count after a full barrier; the sentry adds to the count with a
locked instruction before it compares the futex word. So the switcher reads no application memory and runs no futex code. A `CLONE` starts
with no waiter table.

### The pages of numbers

A space's **pages of numbers** hold one 64-bit **number slot** for each descriptor number of the application, which the sentry
writes directly and the switcher reads. No request fills or clears them, and the space holds no file reference for a slot.

| Property | Value |
|---|---|
| Number slots | 512 in a page; at most 512 pages; numbers 0 to 262,143. Number `n` has slot `n % 512` of page `n / 512` |
| Making a page | `mmap` of exactly 4,096 bytes, shared and not executable, at offset `0x20000 + k * 4096` of a space descriptor makes page `k` (zeroed, charged to the memory cgroup) and maps it. A later mapping of the same offset maps the same page. The mapping is not copied by fork, not dumped and cannot grow |
| Cost | The first page costs a space one kernel page. The first later page adds one page of pointers. A space whose numbers stay below 512 costs one page; the end of a space frees at most 513 |
| A slot of 0 | Names nothing |
| Bits 0 to 19 | A descriptor of the sentry plus one, or `0xFFFFF` for a **sink**. The sentry names a descriptor only when its number plus one is below `0xFFFFF` |
| Bits 20 to 63 | A **serial number** that the sentry gives no other slot, of any page, for its whole life |
| A `CLONE` | Starts with no page. The end of the space frees its pages; a mapping keeps its own reference to a page |
| A number of 262,144 or more | Has no slot: its calls exit to the sentry |

**How the switcher reads a slot for a file**, for a marked `read`, `pread64`, `lseek` or `fstat` whose first argument is at most
`INT_MAX`:

1. Find the slot. A number with no page exits.

2. Read the slot once. A value of 0, or a sink, exits.

3. Take the file of the named descriptor from the calling thread's descriptor table, with a reference, as a system call does. A
descriptor that is not open, or one opened with `O_PATH`, exits.

4. Read the slot again, after the reference count's increment. A changed value, or a file that is not regular, puts the reference and
exits.

5. Run the call on the file, put the reference, and answer.

**What the sentry must keep**, so that step 4 proves the file:

| Duty | Reason |
|---|---|
| It writes a slot only while the application's number holds the open file of that real descriptor, under the lock of its descriptor table | The slot never names a file the number does not hold |
| It clears a slot, with a store that is a full barrier, **before** the number names another file or none, and so before the real descriptor can close | From a slot's store to its clearing the real descriptor names one file |
| It never uses a serial number twice | Two equal reads of a slot lie between one store and its clearing, so the file taken between them is that file |
| It names a file only while every thread of the space uses one descriptor table | A second table would give the number another meaning |

A call that races a change of its number is answered from the file before the change or exits, as Linux answers from the old file or the
new one. The kernel's memory safety rests on none of these duties: the file always comes through the caller's descriptor table with a
reference, and the page is the kernel's own. A sentry that skipped a clearing could make the switcher answer from whatever regular file
takes that real descriptor number next, a file of the same sandbox; it reaches no other sandbox and no host. The sentry decides which
files and sinks get a slot, and when ([platform.md](platform.md#the-pages-of-numbers)).

**Why slots and not a table of references.** An earlier form kept a file reference for each entry and needed two requests for each file,
so a file entered it only at its eighth call. A reference also kept a file open past its descriptor's close. With slots a regular file is
answered from its open, and nothing outlives the descriptor. Evidence (sandbox-lab): historical measurement. With the two requests, an
entry and its clearing cost 0.88 µs a file, and an entry at every open made a sixteen-thread search 11 % slower under the lock of the
descriptor table (M-125). With slots, a one-thread search fell from 2.445 to 2.027 times native and an archive creation from 1.841 to
1.589, while an open with its close rose about 3 % (M-122).

### File answers

| Call | Rule |
|---|---|
| `read` | A stream (`FMODE_STREAM`) gets no position, as the system call passes none, takes no position lock, and its file position stays. Any other file reads at its position, under the file position lock where the file has an atomic position, and the position moves only on a result of 0 or more. The kernel's read counts the call and its bytes for the task, once |
| `pread64` | `EINVAL` for a negative position; `ESPIPE` without positioned reads; the file position stays |
| `lseek` | `EINVAL` for a `whence` above `SEEK_MAX`; takes the position lock as `read` does |
| `fstat` | Fills a `struct stat` from the file's attributes |
| `write` to a sink | Answers `min(count, MAX_RW_COUNT)` (`0x7ffff000`) and reads no byte, as the kernel's `/dev/null` takes a write. A buffer the kernel's range check refuses exits, and the sentry answers `EFAULT`. No second read of the slot is needed: nothing is taken |

A regular file of any file system qualifies: a local one, an overlay's, an NFS or a FUSE file. The switcher reads no file system type.

**When the switcher gives a marked call back to the sentry** (an ordinary system call exit, with nothing done):

| Case | Applies to |
|---|---|
| Answers are not enabled, or the call number is 512 or more | Every kind |
| Kind 8 on a call other than `sched_yield`, kind 9 on a call other than `futex`, kind 10 on a call other than the five, or a kind of 11 or more | The mark |
| A futex call other than the answered wake, or a wake whose table counts a waiter | Kind 9 |
| A sink write whose buffer and count the kernel's range check refuses | Sink writes |
| The first argument is above `INT_MAX` | File calls and sink writes |
| The slot is missing, 0, names the other kind (a sink for a read, a file for a write), names a closed or `O_PATH` descriptor, changed between the two reads, or names a file that is not regular | File calls and sink writes |
| The result is a restart code (`-512`, `-513`, `-514` or `-516`) | File calls |
| The result is `-EINTR` | File calls |

Every other result, errors included (`EBADF` for a file not open for reading, `EINVAL`, `ESPIPE`, `EFAULT`, an I/O error), is the
application's answer. **`-EINTR` is never the application's.** The kernel holds no signal of the application, so `-EINTR` there can only
come from a wait that a kick of the sentry ended: a FUSE request that its daemon gave up at the interrupt. Linux interrupts no such wait
with no signal, so the sentry makes the call itself.

**A kick does not end every answered read.** The file position lock is a mutex that the switcher takes with `mutex_lock`, as the
read system call takes it: its wait is uninterruptible. Two kinds of thread sleep on through a kick:

| Thread | `TASK_STATE` | What the sentry does after the kicks of a `SIGKILL`, an `exit_group` or an exec |
|---|---|---|
| A read that sleeps in a wait that only a fatal signal ends (an NFS server that does not answer) | 2 | Ends it in its place ([Thread states](#thread-states)) |
| A read that waits for the position lock that such a read holds | 3 | Does not end it, and looks at it again later ([architecture.md](architecture.md)): Linux's own `SIGKILL` ends no such wait either. The thread moves only when the holder's read ends |

Evidence (sandbox-lab): historical measurement, a one-byte write to the sentry's `/dev/null` took 0.0887 µs answered as a sink, against
0.0974 µs natively and 0.600 µs as a round trip (M-123).

### Answer counts

The four counts of page 0 let the sentry show `/proc/<pid>/io` for calls it never saw.

| Event | Counted |
|---|---|
| An answered `read` or `pread64` whose result is not `-EBADF` and not `-EINVAL` | Answered reads plus one; answered read bytes plus the result when it is above 0 |
| An answered sink `write` | Answered writes plus one; answered write bytes plus the count |
| An answered `lseek` or `fstat`, a slot value, a yield, a futex wake | The answered count only |
| A call that exits to the sentry | Nothing: the sentry counts what it serves |

The rule is the sentry's own rule for a call it serves: a call that its descriptor or its arguments refused counts nothing, and a call
that failed later (an `EFAULT`) counts as a call. The counts are plain 64-bit fields that only the switcher writes, in the thread's own
context; other sentry threads read them, and the sentry clears them when it reuses a thread. The guest kernel's own task counters of the
sentry thread also move, once for each answered read (the kernel's read path counts it); the sink write moves none.

## Thread states

`TASK_STATE` on the device answers how a thread of the caller's process sleeps, as `/proc` reads a task's state. It is a read of one
word, which may change at once.

| Value | State | Decided, in this order |
|---|---|---|
| 0 | Running, or ready to run | The task state is 0 |
| 1 | A sleep that a signal ends | The interruptible bit is set |
| 2 | A sleep that only a fatal signal ends | The wake-kill and uninterruptible bits are both set (`TASK_KILLABLE`) |
| 3 | A sleep that no signal ends | The uninterruptible bit is set |
| 4 | Other: stopped, traced or ending | Anything else |

A kick sets a signal notice and no fatal signal, so it ends a sleep of kind 1 and none of kind 2. A native `SIGKILL` ends kind 2. The
sentry reaches a tenant thread only by a kick, so after the kicks of a `SIGKILL`, of an `exit_group` or of an exec it asks the state of
each thread that stays inside its application, and ends a thread of kind 2 on a sentry thread of its own
([architecture.md](architecture.md)). The request reads; it changes nothing.

## Requests through the page

The system call `0x21535002` (`rdi` the request's full ioctl value, such as `0xC028AE02`, compared as 32 bits; `rsi` its argument) serves `READ`, `WRITE`, `IO`, `ATOMIC`, `MMAP`, `MUNMAP`,
`MPROTECT`, `MADVISE`, `MREMAP`, `PATH_STATX`, `OPEN_STATX`, `PATH_ACCESS`, `PATH_READLINK` and `PATH_LISTXATTR` on the bound
space, with the text, owner and filter checks of the enter (`EPERM`, `EBADF`, `EPERM`, in that order; no FPU check); any other request answers
`ENOTTY`, and a thread with no pages `ENOSYS`. Each request runs the same handler as its `ioctl`, which serves all 14 on any space
descriptor of the owner; the call adds only the dispatch and the checks. It runs before the kernel's entry work, so neither the sentry's own filter nor an LSM sees it: **the text check stands
alone**. An application that makes either call number itself while it runs exits as an ordinary call. A request that a restart code ends
is restarted by the kernel's own signal path under the same call number, as a system call is: the frame still holds the number.

| Request | Rule |
|---|---|
| `READ`, `WRITE` | Copy page by page; a write keeps the application's protection; no `FOLL_FORCE` |
| `IO` | Read, write, positioned read and write, `recvmsg` and `sendmsg` on a sentry descriptor, with application pages as the buffer, pinned with the application's protection; the buffer ends at the first page that cannot be pinned. Addresses and control messages stay in the sentry's memory; `O_NONBLOCK` becomes `MSG_DONTWAIT`. A transfer of no bytes still reaches the descriptor; only bytes that move make a file event |
| `ATOMIC` | On an aligned `u32` in a writable page; compare-exchange stores nothing when the word differs; `old` answers the value before |
| `MMAP` | Fixed placement only; anonymous, or a file through `fd`; shared, no-reserve and populate allowed |
| `MREMAP` | With may-move, forced fixed at the named destination; without it, a resize in place (flags 0) |
| Path requests | Resolve under `openat2`'s rules with the thread's credentials, with no automount, and repeat the lookup once on `ESTALE`. `PATH_ACCESS` asks the security modules for the file's attributes first, as a stat does, and writes the inode's mode to `kind`. Its denial is then, in order: `EACCES` for execution of a regular file on a `noexec` mount, the kernel's permission check of the mode as `faccessat2` with `AT_EACCESS` makes it, and `EROFS` for a write to a read-only mount of a file that is not a device, a FIFO or a socket. `OPEN_STATX` adds `O_LARGEFILE` unless `O_PATH`, is close-on-exec only with `O_CLOEXEC`, and installs its descriptor only after the `statx` and its copy succeed |

## Memory, FPU and isolation

| Rule | Mechanism |
|---|---|
| `READ`, `WRITE`, `IO` and `ATOMIC` take no `mmap_lock` on the fast path | A gup-fast walk of the foreign mm with interrupts off; the lock only for a page the walk cannot take |
| A map request takes no lock of the sentry's mm on the fast path | The overlap rule walks the owner's mappings under RCU between two reads of the mm's writer count, and takes the lock only when a writer came between. Evidence (sandbox-lab): historical measurement, a map and unmap from eight spaces at once took 10 % less time, and one alone the same (M-121) |
| A round trip writes no cache line the space's threads share | A thread keeps a reference to the space of its last enter, and takes no mm reference for each run; `HANDLE` gives each thread its own descriptor of the space, so threads share no file reference count |
| A space outlives the thread that made it | The space holds its creator task, so the memory cgroup owner stays valid |
| The sentry's rseq area | Suspended across a run and restored at the exit. An exit that follows a preemption or a migration of the run sets the kernel's resume notice, so the area names the new CPU before the sentry's first instruction |
| Speculation | Each switch applies the kernel's conditional IBPB, plus a return stack buffer fill; every index a tenant or the sentry chooses is clamped against speculation. A guest that boots with `mitigations=off` has neither barrier ([README.md](README.md#when-a-guest-runs-it)) |
| The application's FPU | Saved and restored in full (XSAVE) by the switcher. The sentry's enter is a C-ABI call, so only its MXCSR and x87 control word are kept; after an exit `VZEROUPPER` runs, and `FNINIT` only where x87 is in use |
| The GS base | An enter neither loads nor answers it. The thread holds the application's value on both sides of a run; the sentry, which keeps nothing behind GS, loads and reads it with `WRGSBASE` and `RDGSBASE` |
| Protection keys | The application's PKRU is its own, starting at the kernel's initial value; the exit reads the live register back as the application's and writes the sentry's. A request (map, protect, unmap, advise, remap, I/O, atomic, read, write) swaps no PKRU: it runs with the sentry's ([Known differences from Linux](#known-differences-from-linux)) |
| Accounting | All application memory counts to the sentry's memory cgroup; `/proc`, ptrace and the OOM killer see the sentry's process. `STAT` answers a space's pages by kind |
| Executable | `SET_EXE` makes a file the space's executable, so a write-open of it answers `ETXTBSY`; a `CLONE` keeps it; the last descriptor's close gives write access back |

## Known differences from Linux

None of these gives a tenant a right. Each follows from the register file, from the thread the application borrows, or from requests
that run on the sentry's thread.

| What | The switcher | Linux |
|---|---|---|
| Segment selectors (`ds`, `es`, `fs`, `gs`) | The register file holds the two bases and no selector. A selector an application loads stays with the sentry thread, into the sentry and into the next application thread it runs | Each thread keeps its own |
| A thread in a 32-bit code segment | The register file holds no `cs`: after an exit the thread runs on as 64-bit code. No 32-bit entry reaches the kernel with `ia32_emulation=off` | The thread keeps its mode |
| Execute-only memory on a CPU with protection keys | A map or protect request of `PROT_EXEC` alone takes the kernel's execute-only key of the space, and the kernel denies that key's access in the calling thread's live PKRU, which is the sentry's during a request. The application's PKRU never denies the key, so the application can read its execute-only pages. The sentry's PKRU gains the denial, which no sentry mapping uses | A read of an execute-only page faults |
| A stack pointer or an FS base outside the user half | The next enter answers `EINVAL`, and the sentry decides the signal | The thread runs on until it uses the value |
| The flags | An exit reports `NT` as it is, and the next enter drops it; an enter keeps `ID` | The thread keeps `NT` |
| A descriptor argument above `INT_MAX` in an answered file call | The call exits to the sentry | The call takes the low 32 bits |
| A fault exit | Carries the signal, its code and address, the trap number and the error code; no protection key and no bounds | The whole `siginfo` |
| Task state the application borrows | The application runs with what the sentry thread holds: the I/O bitmap, the time stamp counter's and `cpuid`'s faulting, the speculation controls, the debug registers. The sentry holds none of them, and the enter refuses a shadow stack and a PASID | Each process has its own |

## Revisions

The interface has one revision number. Every change of what a field of the pages or a request means raises it, and the sentry
refuses any revision but its own: the pages have no field an older switcher would refuse, so the pair must match exactly. A tools
release pairs each kernel with the drive's sentry by this number ([control-plane/templates.md](../control-plane/templates.md#tools-releases)).
The history of the revisions is in [decisions/sentry.md](../decisions/sentry.md#switcher-revisions). A switcher change lands only after
its regression passes ([gates.md](gates.md)), including a syzkaller run on its interface and its self-tests.

| Change | Raises the revision |
|---|---|
| A request's number, direction, structure size or field meaning; a new request; a removed request | Yes |
| A field of page 0, a constant of the pages, the meaning of a slot value or of an answer kind | Yes |
| The list of carried calls or of answered calls | Yes |
| A fix that makes the switcher follow this page more closely, with no field or request changed | No |
| Which calls the sentry marks, which files it names in a slot, which arguments it copies | No: these are the sentry's choices |

**What the sentry checks at start**, before any tenant code:

| Check | Refusal |
|---|---|
| `REVISION` answers exactly 30 | Any other number, or an error, stops the start with the two numbers in the message |
| `CREATE` makes a spare space | `EOPNOTSUPP` stops the start with the hint to boot with `ia32_emulation=off`; any other error stops it with the error |
| `PLACEHOLDER` answers a descriptor | An error stops the start |
| On a probe space (a second `CREATE`): `IO` (read, descriptor -1, no range), `SET_EXE` (descriptor -1), `ATOMIC` (set at address 0), `HANDLE`, `PATH_STATX` (descriptor -1) | An answer of `ENOTTY` to any of them stops the start; every other answer passes |

The probes exist for a kernel under construction that answers the right revision without every request. A shipped kernel carries every
request of its revision. The sentry has no other way in: a thread whose `ATTACH` fails does not enter.
