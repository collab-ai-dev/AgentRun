# Switcher kernel implementation

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | How the address space switcher is built inside the guest kernel: its files and hooks, the upstream functions it repeats, the per-task state and the address-space object with their lifetimes, the mm switch, the FPU, PKRU, rseq and segment bases, the enter and exit paths, the shared page's layout, argument and result copies, the I/O, atomic and page-walk paths, the pages of numbers, the lockless reads and their rules, locking, speculation hardening, the carry rules of the patch and a move of the kernel tag, and its tests |
| Owner area | sentry |
| Depends on | [sentry/switcher.md](switcher.md), [guest/boot-contract.md](../guest/boot-contract.md#kernel), [sentry/gates.md](gates.md) |

[switcher.md](switcher.md) is the interface the sentry sees. This page is what a kernel developer builds behind it, against the pinned
6.18 guest kernel. The reasons for the design and its history are in [decisions/sentry.md](../decisions/sentry.md).

## Carry rules

The switcher is **one patch** against one kernel tag, carried for as long as the switcher is used:

1. Its logic lives in new files. An upstream file gets one hook line a function, under `CONFIG_ASPACE_SWITCHER`, and no signature changes.

2. Where new code needs a static upstream helper, a new header is included at the end of that upstream file, so no upstream line moves.
The patch adds include lines to ten upstream files: `arch/x86/entry/syscall_64.c`, `arch/x86/kernel/process.c`, `arch/x86/kernel/traps.c`,
`arch/x86/mm/fault.c`, `kernel/entry/common.c`, `kernel/exit.c`, `kernel/signal.c` (each `<linux/aspace.h>`), and `fs/stat.c`,
`kernel/fork.c`, `mm/gup.c` (each its private header at the end). `include/linux/sched.h` gets three fields, `init/Kconfig` the option,
and three Makefiles one object line each: fifteen upstream files in all. `do_syscall_64` carries one hook, and the UMIP and vsyscall
hooks extend an existing condition.

3. No measurement code is carried.

4. A function of the patch that **repeats the steps** of an upstream function, and does not call it, names that function in a comment
line of the form `Repeats upstream: name, name` ([Repeated upstream functions](#repeated-upstream-functions)). A function that starts
to repeat upstream steps gets its line in the same change.

5. The tag moves only by the procedure of [A move of the kernel tag](#a-move-of-the-kernel-tag). **Only hook lines can conflict; the new
files' use of private internals, and the steps they repeat, can change meaning silently**, so the comparison of that procedure is
mandatory.

6. A change of what the switcher does is a revision of its own, with its own checks, and needs a gain that a measurement shows. A change
that only removes code needs no gain.

| New file | Holds |
|---|---|
| `kernel/aspace.c` | The device, the address-space objects, enter and exit, answers, the pages of numbers, the answer counts, the placeholder file, the thread-state request, and every request: map, protect, unmap, advise, remap, read, write, I/O, atomic, set-executable, handle, kick, statistics, clone, create, vDSO; the file operations (ioctl, mmap, release) and init |
| `arch/x86/kernel/fpu/aspace.c` | The application's `fpstate`: allocation, swap, get, set, reset, and the signal-frame FPU operation; the supervisor-state check |
| `arch/x86/kernel/aspace-barrier.S` | The return stack buffer fill (`FILL_RETURN_BUFFER`, gated on `X86_FEATURE_RSB_CTXSW`) |
| `mm/aspace-gup.h` | A gup-fast walk of a foreign mm, included at the end of `mm/gup.c` to reach its static helpers. It refuses to build without `CONFIG_MMU_GATHER_RCU_TABLE_FREE` |
| `fs/aspace-stat.h` | `fstat` of a descriptor or a file, `statx` by path, access, readlink, listxattr and open-with-statx, included at the end of `fs/stat.c` to reach its static `cp_statx`, `cp_new_stat` and `vfs_statx_path`. The access, readlink and listxattr requests **copy the steps** of `do_faccessat`, `do_readlinkat` and the `listxattr` wrapper into this header (no hunk in `fs/open.c` or `fs/xattr.c`): `PATH_STATX` is `filename_lookup` then `vfs_statx_path(path, AT_STATX_SYNC_AS_STAT, ...)`; `OPEN_STATX` is `build_open_flags`, `get_unused_fd_flags`, `do_filp_open`, `vfs_statx_path` before `fd_install`; `PATH_ACCESS` is `filename_lookup`, `security_inode_getattr` (its refusal is the request's error), `EACCES` for execute of a regular file on a `noexec` path, `inode_permission(idmap, inode, mode |
| `kernel/aspace-clone.h` | A wrapper of the static `dup_mm`, included at the end of `kernel/fork.c` |
| `include/linux/aspace.h`, `include/uapi/linux/aspace.h` | State bits, inline hooks and stubs; the user interface |
| `tools/testing/selftests/aspace/` | 13 self-test programs with their shared enter helper and text filter, the syzkaller description with its constants, the executor helper and the syzkaller integration patch |

`CONFIG_ASPACE_SWITCHER` depends on `X86_64` and `SECCOMP_FILTER`. The boot parameter `aspace=on` is parsed early; the device's init enables a
read-only-after-init static key only when the parameter is on, the CPU has `FSGSBASE` (else a warning and `ENODEV`), and the misc device
registers. Without the key every hook is a static branch that does nothing.

### Repeated upstream functions

A function that repeats upstream steps uses no symbol of the function it repeats. A check or a fix that upstream adds there reaches the
patch by no conflict and by no build error. Two defects of this kind were found by reading: the file answer had not followed the read
path's own task accounting, nor its rule that a stream gets no position. So each such function carries the comment line of carry rule 4,
and a tool lists the names.

| Switcher function | Upstream functions whose steps it repeats |
|---|---|
| The FPU swap | `fpu_swap_kvm_fpstate` |
| The allocation of the application's FPU buffer (sizes, features and `xfd` set by hand, then `fpstate_init_user`) | `__fpstate_reset`, `fpu_alloc_guest_fpstate` |
| The carried `fstat` | `vfs_fstat` |
| The lookup-flag translation of the path requests | `build_open_flags` |
| `PATH_STATX` | `vfs_statx` |
| `PATH_ACCESS` | `do_faccessat` |
| `PATH_READLINK` | `do_readlinkat` |
| `PATH_LISTXATTR` | `filename_listxattr`, `listxattr` |
| `OPEN_STATX` | `do_sys_openat2` |
| The fast-return test of the hook | `do_syscall_64` |
| The mm adoption and its return | `kthread_use_mm`, `kthread_unuse_mm` |
| The futex answer | `futex_wake`, `get_futex_key` |
| The sink answer | `write_null`, `vfs_write` |
| The file answer | `ksys_read`, `ksys_pread64`, `ksys_lseek`, `vfs_fstat` |
| The return to user mode of a hooked call | `syscall_exit_to_user_mode_work` |
| The overlap check | `find_active_uprobe_speculative` |
| The read or write of `IO` on a file | `vfs_read`, `vfs_write`, `new_sync_read`, `new_sync_write` |
| The file operations of `IO` by position | `ksys_read`, `ksys_write`, `ksys_pread64`, `ksys_pwrite64` |
| The message operations of `IO` | `____sys_sendmsg`, `____sys_recvmsg` |
| `SET_EXE` | `set_mm_exe_file` |
| `STAT` | `task_mem` |
| `TASK_STATE` | `task_state_index` |
| The foreign gup-fast walk | `gup_fast`, `gup_fast_fallback` |

That is 23 comment lines and 35 upstream names. The lockless walk also rests on two facts no symbol carries: x86 selects
`MMU_GATHER_RCU_TABLE_FREE` with no condition (asserted at build), and khugepaged calls `tlb_remove_table_sync_one()` after it collapses a
table, which interrupts every CPU. No assertion holds the second, so a tag move reads `mm/khugepaged.c` for it. The regular-file tests
of the slot lookup and of `SET_EXE` rest on a third such fact: `alloc_anon_inode` in `fs/libfs.c` makes the kernel's shared anonymous
inode with the mode `S_IRUSR | S_IWUSR` and no file type bits, so `S_ISREG` refuses the placeholder and every other file on that inode. A
tag move reads that line too; a tag that gives the inode a type needs the test `S_ISREG(mode) && !IS_ANON_FILE(inode)` in both places.

### A move of the kernel tag

A move can break the patch in three ways: a conflict at a hook line, a silent change of an internal the new files use, and an upstream
change to a repeated function that the patch does not get. The second and third cost the most to find late, so the procedure reads them
first. A build or a boot is setup, not a result.

**The listing tool.** The repository carries a tool that reads the patch and a git tree of the kernel and prints three tables: each
upstream function a hunk sits in (hooks); each function, macro and structure the new files use and the tree defines, with its kind and
file (interfaces); and each name of a `Repeats upstream:` line (repeats). Given a target commit, it compares each row's definition text
between the pinned commit and the target: same, changed (with the count of differing lines), moved, or gone. It exits 1 when any row is
not "same", or when the tree at the pinned commit defines no function of a repeated name.

1. Check that the kernel tree holds both commits.

2. Run the listing tool against the target. Read each row that is not "same" against the patch's use of it, and record a verdict:
harmless, or the change the patch needs. For a repeated function, read the upstream change itself: where it adds a check, a lock or a
fix to steps the patch repeats, the patch takes the same change in this move. The likeliest rows are the static functions of
`mm/gup.c`, `mm/mprotect.c`, `kernel/fork.c` and `fs/stat.c`; `struct fpstate`, `struct fpu` and the FPU functions (a new xstate
component, such as AMX or APX, changes what a swap must save); `exit_to_user_mode_loop`, `do_syscall_64` and the exception handlers; and `switch_mm_irqs_off`.
Read also the three facts no symbol carries ([Repeated upstream functions](#repeated-upstream-functions)): the table-free rule, the
khugepaged interrupt, and the mode of the shared anonymous inode.

3. Apply the patch to the target in a scratch tree. On a conflict, re-align the hook lines only. Regenerate the patch against the target
and end its message with the new tag and commit.

4. Pin the new tag and commit in the guest kernel recipes, and build the default recipe, the Cloud Hypervisor recipe, and a KASAN and
lockdep kernel of the default configuration.

5. Run the self-tests ([Tests](#tests)) on the KASAN kernel and on the default recipe. Any kernel warning fails the step.

6. Fuzz the switcher, seeded from the last accepted corpus.

7. Run the sentry's gate ([gates.md](gates.md)), with a new native baseline for the new kernel.

8. Compare the sentry's micro and concurrency cases on the old and the new recipe, the same sentry and image. A row slower beyond its
spread is a regression of the move: find its cause before the next step.

9. Publish the recipes' digests and run the node drills that the recipes feed.

10. Record the old and new tag, each reviewed row with its verdict, the re-aligned hooks, and each check with its result.

Never skip step 2 because step 3 applied cleanly. Keep the old recipe's kernels until the new ones passed step 9.

## Hooks

| Upstream function | Where | What it does | Gate |
|---|---|---|---|
| `do_syscall_64` | Second statement: after `add_random_kstack_offset()`, before `syscall_enter_from_user_mode()` | Intercepts an application's call, or the two switcher call numbers, and returns through the fast return when safe | Static key; the task is active, or the number is one of the two |
| `exit_to_user_mode_loop` | First statement of the work loop's body | Performs a requested exit and returns the new work flags | Static key; active |
| `force_sig_info_to_task` | Before the signal lock | A forced `SIGSEGV`, `SIGBUS`, `SIGILL`, `SIGFPE` or `SIGTRAP` on the current task while active becomes an exit request | Static key; active; the current task |
| `exc_general_protection` | The UMIP fix-up | No UMIP emulation for an application (a `sgdt` of the application exits instead of ending the sentry) | Static key |
| `do_user_addr_fault` | vsyscall emulation | No vsyscall emulation for an application: the fault exits | Static key |
| `arch_dup_task_struct` | After the copy | A child starts with no run, state 0 and no saved mm | None |
| `exit_thread` | First statement | Puts the held space and frees the FPU buffer, the pages and the run | None (returns when the task has no run) |
| `do_exit` | After `io_uring_files_cancel`, before `exit_signals` | Gives the sentry's mm, FPU, PKRU and rseq back before exit accounting and `exit_mm`, and puts the held space ([Exit paths](#exit-paths)) | None |
| `struct task_struct` | After `active_mm` | Three fields: the state bits, the run pointer, and the sentry mm saved while an application mm is adopted | Config |

**The hook runs below the kernel stack's random offset.** The intercept is the second statement of `do_syscall_64`, so a switcher path
takes the offset as every system call does, and a guest that turns `randomize_kstack_offset` on covers the enter, the page request and
each application call. The hook stays before the entry work: no seccomp filter, audit rule, trace event or ptrace stop runs for a hooked
call. Evidence (sandbox-lab): historical measurement, with the offset on a native null call costs 1.30 to 1.35 times and a null call of
the sentry, which enters the kernel twice, 1.07 to 1.11 times (M-126).

## Per-task state

| Bit | Meaning |
|---|---|
| `ACTIVE` (0x2) | The task runs in an application mm |
| `ENTERING` (0x4) | The mm is switched and the enter's call or copies run |

Bit 0x1 is unused (it marked an enter by ioctl, which the patch no longer has). Every transition of `ENTERING` and `ACTIVE`, and the kick
request, is written with `WRITE_ONCE`, because a kick reads them from another thread. The two plain stores are a fork child's 0 and the
dying path's last clear of an active task, which no kick can still find in the space's mm.

The task also holds **the saved sentry mm**: the adoption of an application mm stores the task's previous mm there under `task_lock`, and
the return clears it. A request keeps its own copy on the stack, but an oops rewinds the stack, so the dying path reads the task's field.

A **run** is allocated at the task's first FPU, bind or attach request and lives until `exit_thread`. It holds:

| Field | Use |
|---|---|
| The held space | The space of the last bind, with one reference |
| The saved mm of a run | The sentry mm across a run |
| The enter registers | The page's registers, read once at an enter |
| The sentry's frame | The sentry's full system call frame, copied field by field |
| The sentry's FS base and PKRU; the application's PKRU | Swapped by hand; the application's starts at the kernel's initial value |
| The application's `fpstate` (vmalloc'd) and the sentry's MXCSR and x87 control word | The FPU swap |
| The early-swap mark | Set while an enter that carries an FPU frame operation has swapped the FPU and has not yet become active |
| The two shared pages and the attached text range | Made by `ATTACH`; a thread that runs an application always has them |
| The sentry's saved rseq (pointer, length, signature) | Suspended across a run |
| The exit request, the kick request, the "call not run" mark, and the pending exit's reason, code, address and error | The exit loop and the placeholder |

A fork child starts with none. The shared pages are freed with the run; a user mapping keeps its own page references. The run holds no GS
base and no user pointer of a request: every enter comes through the page.

## The address-space object

A space holds its `mm` (from `mm_alloc` and `arch_pick_mmap_layout` with an 8 MiB stack limit), its owner (the creating sentry's mm, held by
`mmgrab`), its creator task (held, so the memory cgroup owner stays valid after the creating thread exits), a reference count, a handle count,
two pointers of the futex waiter page (the page a mapping made, and the same page once `FUTEX_TABLE` declared it; only the second is read
for an application), and two pointers of the pages of numbers (the first page, and a page of 512 pointers to the later ones).

| Event | Rule |
|---|---|
| Create | References and handles start at 1; the descriptor is installed **last** (`get_unused_fd`, `anon_inode_getfile`, copy the answer to the sentry, then `fd_install`), so a failed copy leaves no descriptor |
| Handle | One more reference and handle; a new close-on-exec descriptor |
| Bind | The run takes a reference only when it changes to another space, and puts the old one; refused `EBUSY` while active |
| Release of a descriptor | The last handle takes the executable file out under the mmap write lock and allows writes to it again; each release puts one reference |
| Last reference | `mmput`, `mmdrop` of the owner, put of the creator task, free of the waiter page, free of the pages of numbers (the first page, each later page, the page of pointers: at most 513), the object freed |
| Ownership check | Every ioctl and every `mmap` of the descriptor requires `current->mm` to be the owner (`EPERM`); a page enter and a page request too (`EBADF`) |
| Clone | `dup_mm` for a copy-on-write copy, a new space with no page of numbers and no waiters, and a new descriptor |

**The mm gets no reference per run**: the run's reference to its space keeps the mm's users alive, so a round trip writes no line the space's
threads share. Evidence (sandbox-lab): historical measurement, a call of eight threads took five times as long as a call of one while each
call wrote lines that every thread shared; the switcher's part of them was the reference counts of the space and of its mm, taken and put
at each enter and exit (M-132).

## The mm switch

Once per switch, modelled on `kthread_use_mm`:

1. Once per thread: release the task's mm CID (`sched_mm_cid_before_execve`), so later switches take no runqueue lock: a concurrency ID
belongs to one mm and taking or releasing one takes the runqueue lock, and the ID serves only rseq, which a run suspends. The task's
`mm_cid` is then set to 0 (the kernel warns on -1), so the sentry's rseq area reads CID 0.

2. `task_lock`, interrupts off.

3. Set `active_mm` and `mm` to the application's mm, and store the previous mm in the task's saved-mm field; `membarrier_update_current_mm`.

4. `switch_mm_irqs_off` (PCID or ASID, TLB, the kernel's conditional IBPB).

5. Interrupts on, unlock, then the return stack buffer fill.

The return mirrors it and clears the saved-mm field. With PCID a switch flushes no TLB. **`task_lock` stays**: a prototype without it
saved 36 ns a round trip (Evidence (sandbox-lab): historical measurement, M-130), but every writer of a task's mm holds it, and the readers
of that rule were not audited. A preemption while active is an ordinary context switch of a task whose mm is the
application's. The map, protect, unmap, advise, remap and vDSO requests adopt the application's mm around the kernel's own handler
(`vm_mmap`, `mprotect`, `vm_munmap`, `do_madvise`, `mremap`, `map_vdso_once`) and restore it after.

## Entry and exit glue

Every path below names the generic entry functions it calls; a rebuild must not substitute others, because the call-path costs and
the lockdep and RCU state at each step depend on them.

| Path | Sequence |
|---|---|
| The hook | `do_syscall_64` starts with `add_random_kstack_offset()`, then `if (aspace_syscall_intercept(regs, nr)) return aspace_sysret_ok(regs);`, then `syscall_enter_from_user_mode()`. The intercept (static key off: false) sends an active task to the application-call path. For an inactive task one unsigned comparison, `nr - 0x21535001 < 2`, serves both switcher numbers on the path of every system call: the first goes to the page enter, the second to the page request; anything else falls through. `aspace_sysret_ok` is the upstream tail's test (not Xen PV, `rcx == rip`, `r11 == flags`, user `CS` and `SS`, `rip` below the top of user space, no `RF` or `TF`): true returns by `SYSRET`, false by `IRET` |
| Page enter, page request | A thread with no run or no pages returns false and falls through to the ordinary path: its entry work (the thread's own seccomp filter sees the number), then the call table, which answers `ENOSYS`. Otherwise: `syscall_enter_from_user_mode_prepare(regs)` (context tracking and lockdep, then interrupts on; **no** seccomp, ptrace, audit or tracepoint entry work), `instrumentation_begin()`, the enter or the request (a nonzero answer of the enter, and every answer of the request, goes to `regs->ax`), `instrumentation_end()`, the hooked return, return true |
| An application's call (active task) | The same prepare; `instrumentation_begin()`; the answer, or else the argument copies and the exit to the sentry with reason `SYSCALL`; `instrumentation_end()`; the hooked return; return true |
| The hooked return | `instrumentation_begin()`, `local_irq_disable_exit_to_user()`, `instrumentation_end()`, `irqentry_exit_to_user_mode(regs)`: the work loop with interrupts off, then the last transition, as the end of an interrupt. **No** exit work of a system call runs: the hook ran no entry work, and a tracer would otherwise see an exit with no entry, and audit the exit of no call. The generic return chooses the next kernel stack offset, as for every return to user mode |
| Exit to the sentry | The first statement of the `exit_to_user_mode_loop` body, with interrupts off: an exit request (a recorded fault) first, then a kick request (`KICK`), then pending signal work (`TIF_SIGPENDING` or `TIF_NOTIFY_SIGNAL`: `SIGNAL`), else nothing. It enables interrupts, performs the exit, disables them, and returns the thread flags read again; the loop then delivers the sentry's own signal work on the sentry's frame |
| A fault | The diversion at the top of `force_sig_info_to_task` records the exit, sets notify-resume and queues no signal; the exception returns through `irqentry_exit_to_user_mode` into the loop above, and then `IRET` |

The three hook bodies are `noinstr` functions that open instrumentation themselves. The signal-restart code of the kernel runs on no frame
of an application: the exit-loop hook exits first where a signal waits, and after an exit the frame is the sentry's own with `rax` 0. A page
request that a restart code ends keeps its call number in the frame, so the kernel restarts it as it restarts a system call.

## FPU, PKRU, rseq and segment bases

**The swap**, under `fpregs_lock`: restore the user registers first if the task's FPU needs a load. Enter: keep the sentry's MXCSR and x87
control word; point the task's FPU at the application's `fpstate`; restore it. Exit: read the `fpstate` the task points at now, not the one the enter
stored (an AMX or XFD reallocation during the run can replace it); save the registers into it and keep it as the application's; point back
to the sentry's; `xfd_update_state`; `VZEROUPPER` with AVX; `FNINIT`
and the control word only where the saved header shows x87 in use (or without XSAVE), else the control word only if it differs from `0x037f`;
restore MXCSR. **The sentry's own vector and x87 registers are not saved**: its enter is a C-ABI call that clobbers every caller-saved register,
so only MXCSR and the control word matter. An enter refuses a thread with live supervisor FPU state (a CET user shadow stack, an `ENQCMD` PASID).
The swap leaves the record of the owner of the CPU's registers and the thread's flags as they are: the registers are the calling thread's
before and after it, and a kernel with `CONFIG_X86_DEBUG_FPU` checks that at each swap.

**The application's FPU buffer**: `vzalloc` of the kernel's default `fpstate` size (aligned header plus `fpu_kernel_cfg.default_size`),
marked as vmalloc'd, with the kernel's default size and features, the user default size and features (`fpu_user_cfg.default_size`; no
dynamic features such as AMX until a reallocation), the initial `xfd` (`init_fpstate.xfd`), then `fpstate_init_user`. These are the
steps of the static `__fpstate_reset`, repeated by hand, so the function carries a `Repeats upstream:` line. The buffer is the thread's:
`FPU_GET` and `FPU_SET` read and write it and the run's application PKRU whatever space descriptor they come through.

```
swap(app, ctl, enter):
  fpregs_lock(); if TIF_NEED_FPU_LOAD: fpregs_restore_userregs()
  enter: ctl.mxcsr = STMXCSR; ctl.fcw = FNSTCW
         fpu.__task_fpstate = fpu.fpstate; fpu.fpstate = app
         restore_fpregs_from_fpstate(fpu.fpstate, XFEATURE_MASK_FPSTATE)      # PKRU is not part of the swap
  exit:  saved = fpu.fpstate; save_fpregs_to_fpstate(fpu); app = saved          # a reallocation may have replaced it
         fpu.fpstate = fpu.__task_fpstate; fpu.__task_fpstate = NULL
         xfd_update_state(fpu.fpstate); if AVX: VZEROUPPER
         if no XSAVE or saved.header.xfeatures has FP: FNINIT; FLDCW ctl.fcw
         else if ctl.fcw != 0x037f: FLDCW ctl.fcw
         LDMXCSR ctl.mxcsr
  fpregs_assert_state_consistent(); fpregs_unlock()

frame(op, buf, size, pkru):            # runs after swap(enter): the live state is the application's
  SAVE:    buf not 64-aligned -> EINVAL (XSAVE would fault and the sigframe copy would retry forever)
           fpu__alloc_mathframe(buf + size, 0, ...) gives the size needed (the user size plus the 4-byte magic); size < needed -> EINVAL
           copy_fpstate_to_sigframe(buf, buf, size, pkru) fails -> EFAULT    # pkru: the application's, recorded in the frame
           then INIT
  INIT:    fpu__clear_user_states(fpu); 0                                     # the initial state and the default PKRU
  RESTORE: fpu__restore_sig(buf, 0) ? 0 : EFAULT                              # a failure leaves the initial state; buf 0 acts as INIT
  other:   EINVAL

```

**Live supervisor FPU state** means `shstk_is_enabled()` (a user shadow stack) or `current->pasid_activated` (an `ENQCMD` PASID). **PKRU**
is kept outside the swap: the run holds the sentry's and the application's values (the application's starts at `init_pkru_value`); the
enter writes the application's, the exit reads it back and writes the sentry's. For a `SAVE` the enter writes PKRU 0 (every key open)
before the result copies and the frame, and passes the application's value to the frame. The PKRU on each path:

| Path | PKRU |
|---|---|
| Enter, first step | `sentry = read_pkru(); write_pkru(application)` |
| `SAVE`, before the copies | `application = read_pkru()` is passed to the frame; `write_pkru(0)` |
| `SAVE` or `INIT` that succeeds | `fpu__clear_user_states` loads the initial state and writes the kernel's default PKRU into the register |
| `RESTORE` that succeeds | `fpu__restore_sig` loads the frame's state, its PKRU included, into the registers |
| Exit | `application = read_pkru(); write_pkru(sentry)`: the application keeps the live register, so after a frame operation it keeps what that operation left |
| A failed result copy, a failed frame operation | `write_pkru(sentry)` with the value of the enter's first step; the run's application value stays the last exit's, even where a failed `RESTORE` left the initial FPU state |
| The dying path of an entering task | `write_pkru(sentry)` |
| Map, protect, unmap, advise, remap, I/O, atomic, read and write requests | No swap: they run with the sentry's PKRU |

The last row has one effect a rebuild must know. A `MMAP` or `MPROTECT` of `PROT_EXEC` alone, on a CPU with protection keys, makes the
kernel's `execute_only_pkey()` pick the space's execute-only key and deny its access in the **live** PKRU, which is the sentry's. The
application's PKRU never denies that key, so the application reads its own execute-only pages
([switcher.md](switcher.md#known-differences-from-linux)). This design keeps the difference: it gives the tenant no right over memory
that is not its own, and a swap around each memory request would add two PKRU writes to every map. `FPU_GET` with a buffer smaller than the
user size answers `EINVAL` and the needed size; `FPU_SET` needs exactly the user size and updates the application's PKRU; `FPU_SET` of
address 0 and size 0 resets the state and PKRU. A first AMX use without permission faults `#NM` and becomes `SIGILL`, which exits.

| Piece | Rule |
|---|---|
| `FPU_GET`, `FPU_SET` | The UABI XSAVE format with PKRU; a set of no buffer resets |
| The page's frame operation | `SAVE` refuses an address not aligned to 64; it checks room with the kernel's frame allocator, copies the state to the frame and then resets; `RESTORE` runs the kernel's frame restore. Every PKRU key is opened for a save |
| PKRU | Swapped by hand at enter and exit; the application's starts at the kernel's initial value |
| rseq | The sentry's rseq registration is cleared across a run and restored at the exit: the kernel's notify-resume work would otherwise write the sentry's rseq area in the application's mm. While the area is gone, a preemption or a migration records its event and gives no notice. So the exit, after it puts the area back, sets `TIF_NOTIFY_RESUME` when the area exists and an event is recorded: the return to the sentry then writes the current CPU into the area and ends a sequence the event broke. A thread with no area pays one pointer test |
| FS base | Written at enter and at exit |
| GS base | Never read and never written by the switcher. The thread holds the application's value on both sides of a run, and the sentry loads and reads it with `WRGSBASE` and `RDGSBASE`. A read of the inactive GS base swaps GS twice with interrupts off, and each round trip made two |

## Enter paths

There is one enter: the call `0x21535001` of a thread with pages. A thread with no run or no pages falls through and gets `ENOSYS`.
Otherwise, with the entry prepared:

1. `rip` must be inside the attached text (`EPERM`; the test is one unsigned comparison, `rip - start < end - start`); the space must be
bound and owned by the current mm (`EBADF`); seccomp mode exactly `SECCOMP_MODE_FILTER`, per thread (`EPERM`: the launcher installs
the instruction-pointer policy before the first run, and that independent filter rejects a call the hook missed; strict mode is
refused); no supervisor FPU state (`EPERM`).

2. Snapshot the registers from the page, one `READ_ONCE` each (other sentry threads could write the page), and validate `rip`, `rsp` and
the FS base (`EINVAL`). The GS base field is not read.

3. Clear the exit and kick requests; read the FPU operation; an FPU operation with an armed call answers `EINVAL`.

4. Swap PKRU, adopt the mm, **set `ENTERING`: from here a kick lands**.

5. Copy the result slots into the application when the count is not 0 (with every protection key open when the operation is a save). A
failure clears `ENTERING`, restores the mm and the sentry's PKRU, and answers the error.

6. Either the FPU frame operation, made **after swapping the application's FPU state in** with the early-swap mark set (the step 7 swap
made early, so the frame helpers act on the application's live state; a failure clears the mark, swaps back, restores the mm and
returns `ENTER_FPU`; success writes 0 to the operation field); or the armed call. For the call the switcher reads the pass and the
least once, runs the call, and writes its result to the page. A call that was not run, an error the pass refuses, or a count below the
least writes state failed or not run, restores the mm and returns `ENTER_CALL`; otherwise it writes state done and puts the result in
the `rax` of the enter registers. The "not run" mark is cleared before the call and set by the placeholder's operations, see
[The placeholder](#the-placeholder).

7. Copy the sentry's frame field by field (the compiler's structure copy, a string instruction, cost about 240 ns of a call; Evidence
(sandbox-lab): historical measurement, M-131), load the application's registers and FS base, swap the FPU in
(unless step 6 already did), suspend rseq, set `ACTIVE` and clear `ENTERING` in one write, then clear the early-swap mark.

8. Return to user mode: a pending kick, signal or fault exits before the first application instruction. The fast `SYSRET` is taken only with no
Xen PV, `rcx` equal to `rip`, `r11` equal to the flags, user `CS` and `SS`, `rip` canonical and no `RF` or `TF`; otherwise `IRET`.

**Page request** (call `0x21535002`): the same text, ownership and filter checks (no FPU check), then one of 14 requests; any other answers
`ENOTTY`.

**Why there is no enter by ioctl.** An earlier form also entered through a request of the space: its handler marked the thread, and a
second hook after every system call's handler loaded the application. That form had a second hook line in `do_syscall_64`, a pending
state bit, a swap of the inactive GS base, and an exit that copied the answer to user memory and ran a system call's exit work on the
application's frame. Removing it left one way in to review, to fuzz and to carry over a tag move. Evidence (sandbox-lab): historical
measurement, a round trip then took 22 ns less (0.582 against 0.604 µs), because the exit no longer zeroed and guarded a 160-byte stack
frame for the request's answer (M-120).

## Exit paths

| Cause | Path |
|---|---|
| An application call | The intercept while active: try an answer ([switcher.md](switcher.md#answered-calls)); else copy the arguments and exit with reason 1 and the call number, the `int` the entry received, as a `u32` exit code (the x32 bit included). Seccomp, ptrace, audit and tracepoints never see an application call |
| A fault or exception | A mapped fault resolves in the application's mm as usual. An unresolved one reaches the forced-signal hook, which records the signal, trap number, `si_code`, address and error code, sets the exit request and the notify-resume work: reason 2 from the exit loop |
| A signal for the thread | The exit loop sees pending signal work: reason 4; the signal is then delivered on the restored sentry frame |
| A kick | Find the thread by ID (`ESRCH`), require the same thread group (`EPERM`); under `task_lock`, if its mm is the space's and it is active or entering, set the kick request, else `EAGAIN`; then `set_notify_signal`, which interrupts a running task and makes a waiting or looping carried call see a pending signal: reason 5 |
| An interrupt or a timer | No hook of its own. The exit-loop hook runs on a return with work and finds no request and no signal work: a return with only `NEED_RESCHED` schedules and leaves the task in the application's mm. The sentry preempts a tenant thread with a kick |
| Exit or kill while active, entering or inside a request | The `do_exit` hook, below |

**The exit**, in this order: write the application's registers into the page through the kernel's direct mapping of the page (no fault
possible; the GS base field stays as the sentry left it); read the application's PKRU and write the sentry's; restore the mm; swap the
FPU back; restore rseq and set the resume notice where an event is recorded; write the sentry's FS base; clear `ACTIVE`, then the exit
and kick requests, **after** the mm is back (so a kick never sticks to a later enter); copy the sentry's frame back with `rax` 0; fill
the exit fields; and write 0 to the argument copy count unless the reason is a system call. It runs with interrupts enabled, because it
may sleep. The run keeps its space for the next enter.

**The dying path** (the `do_exit` hook), for a task that ends while it holds an application mm:

1. If the task's saved-mm field is set and the task is not active, it died in the entering state of an enter or inside a request. Only
an oops reaches this. If it is entering: where the early-swap mark is set, clear it and swap the sentry's FPU state back, because
`exit_thread` frees the application's `fpstate` and the last context switch saves into the task's current one; then write the
sentry's PKRU. Restore the mm from the task's field and clear `ENTERING`.

2. With no run, return.

3. Not active: put the held space and return.

4. Active: write the sentry's PKRU, restore the mm, swap the FPU back, restore rseq, clear the state, put the held space.

The hook runs before `exit_signals` and so before exit accounting and `exit_mm`: `exit_mm` puts the mm the task holds a reference of,
and an adoption takes none.

## The shared page

Page 0 (offsets pinned by build-time assertions: the descriptors at 1,024, the call state at 288, the FPU operation at 432, the structure
within one page, and the two pages 8,192 bytes):

| Offset | Field |
|---|---|
| 0 | Registers: `r15 r14 r13 r12 rbp rbx r11 r10 r9 r8 rax rcx rdx rsi rdi rip rflags rsp fsbase gsbase`, 20 `u64` |
| 160 | Exit reason (u32), exit code (u32) |
| 168 | Exit address |
| 176 | Exit error code |
| 184 | Result copy count, argument copy count |
| 192 | 4 result copy slots `{u64 address; u32 length; u32 offset}` |
| 256 | 2 argument copy slots |
| 288 | Call state, call number |
| 296 | Six call arguments |
| 344 | Call result (s64) |
| 352 | Answers enabled, call pass |
| 360 | Answered count (u64) |
| 368 | 8 answer slots (s64) |
| 432 | FPU operation, FPU size |
| 440 | FPU address |
| 448 | Answered reads, answered read bytes, answered writes, answered write bytes (u64 each) |
| 480 | Call least (u64) |
| 488 | Reserved, 536 bytes |
| 1024 | Argument-copy descriptors: one `u16` for each of 512 call numbers |

Page 1 is data: the switcher writes argument copies in its first 2,048 bytes; result copies may lie anywhere in the page (the sentry uses 2,048
and up). The pages are zeroed, charged to the memory cgroup, and mapped from offset 0 of a space descriptor, shared, never executable,
not copied by fork, not expandable, not dumped. On load, flags are
masked to the user set (carry, parity, adjust, zero, sign, trap, direction, overflow, resume, alignment check, ID) with the interrupt flag set;
`rcx` and `r11` load as given.

**Argument-copy descriptor**: one byte an argument, low byte first. Bits 0 to 2 are the argument index plus one (0 ends the list; 7 is the bytes at
the stack pointer); bits 3 and 4 the kind (0 string, 1 fixed of `8 << size` bytes, 2 sized by the next argument, at most 256 bytes); bits 5 to 7 the
size class. A high byte with index 7 marks an answer of the kind in its upper bits. Copies run at the call's exit, in the application's mm with its
PKRU, for a call number below 512: an address below one page is not copied; a string is copied with `strncpy_from_user` into the room
left, and one with no NUL in the room is not copied; the others with `copy_from_user`. **An argument copy can block on a fault in the application's
memory**, which is why the sentry offers tenants no `userfaultfd` and no device mapping. Result copies run at the enter: more than 4 answers
`EINVAL`, each slot is read once and bounds-checked against the data page, then copied out (`EFAULT`).

## Data movement

**The foreign gup-fast walk** rejects a zero count, an overflow, an end past user space and a range the fast walk refuses; for a pin it marks the
mm as having pins and samples its write-protect sequence; it walks with interrupts off; a changed sequence unpins and reports nothing. It
checks page access against the **sentry's** PKRU, so a page under a key the sentry cannot use takes the locked path. It answers the pages
taken from the start, in order, up to the first it cannot take ([Lockless reads](#lockless-reads)).

| Request | How |
|---|---|
| `READ`, `WRITE` | Page by page: the fast walk (a reference for a read; a write pin, so a concurrent clone copies the page), a copy through a local kernel mapping; else `access_remote_vm` (never `FOLL_FORCE`) through a bounce page. A fatal signal between pages answers `EINTR`. Success means the whole copy |
| `IO` | At most 64 segments and 1 MiB (up to 384 pages); small requests keep their arrays on the stack. Pin by the fast walk, then `pin_user_pages_remote` under the mmap read lock from the first page that needs it; the buffer stops at the first page it cannot pin. Files: mode and capability checks, `rw_verify_area`, a synchronous kiocb, write start and end, `fsnotify` when bytes moved, I/O accounting; positioned calls need positioned modes (`ESPIPE`); a stream gets no position. Sockets: address and control messages stay in the sentry's memory; `O_NONBLOCK` becomes `MSG_DONTWAIT`. Unpin, dirtying the pages a read filled |
| `ATOMIC` | An operation up to xor on a 4-aligned address (`EINVAL`; past user space `EFAULT`); pinned for writing (breaking copy-on-write; a read-only page fails); a compare-exchange loop on the kernel mapping; unpinned dirty |
| `MMAP` | Only anonymous, fixed, shared, no-reserve and populate flags, or a file mapping through `fd` (`EBADF`); padding must be zero; not fixed answers `EOPNOTSUPP`; the overlap rule answers `EPERM` |
| `MREMAP` | The overlap rule on the result; forced fixed with may-move |
| `MADVISE` | 18 advices: normal, random, sequential, will-need, don't-need, free, cold, page-out, don't-fork, do-fork, wipe-on-fork, keep-on-fork, don't-dump, do-dump, huge page, no huge page, populate-read, populate-write |
| `CREATE` with a vDSO | Maps the vDSO image once at the named page; at most 8 mappings, the lowest at that page; the overlap rule runs after the new mm's lock is dropped |
| `SET_EXE` | A regular file (`EACCES`); deny writes (`ETXTBSY`); set once under the mmap write lock (`EBUSY` for a second) |
| `STAT` | `get_mm_counter_sum` of the anonymous, file and shared-memory page counters, their total, the swap entries, and `mm_pgtables_bytes` |
| `TASK_STATE` | `find_get_task_by_vpid` (`ESRCH`), the same thread group (`EPERM`), one `READ_ONCE` of the task state, mapped to the five values of [switcher.md](switcher.md#thread-states) |
| Path requests | `filename_lookup` with the `RESOLVE_*` flags translated (`RESOLVE_CACHED`, and `BENEATH` with `IN_ROOT`, refused), retried once on `ESTALE`; open-with-statx installs its descriptor only after `statx` and its copy succeed |

## How requests reach the kernel

Every memory request adopts the application's mm, calls the kernel's own code, and restores the mm.

| Request | Kernel entry | Checks before it |
|---|---|---|
| `MMAP` | `vm_mmap(file, addr, length, prot, flags, offset)`; the address written back | Padding, unknown flags or protection bits `EINVAL`; not `FIXED` `EOPNOTSUPP`; the overlap rule `EPERM`; a file mapping takes `fget(fd)` (`EBADF`); an anonymous one ignores `fd` |
| `MPROTECT` | `x64_sys_call` of `mprotect` with a built `pt_regs` (`di`, `si`, `dx`) | Padding or protection bits `EINVAL`. No overlap rule: a protect makes no mapping, and no mapping of the space lies on the sentry's code |
| `MUNMAP` | `vm_munmap` | None |
| `MADVISE` | `do_madvise(current->mm, ...)` | An allow-list of 18: `NORMAL RANDOM SEQUENTIAL WILLNEED DONTNEED FREE COLD PAGEOUT DONTFORK DOFORK WIPEONFORK KEEPONFORK DONTDUMP DODUMP HUGEPAGE NOHUGEPAGE POPULATE_READ POPULATE_WRITE`, else `EINVAL` |
| `MREMAP` | `x64_sys_call` of `mremap` (flags `MREMAP_MAYMOVE \| MREMAP_FIXED` with may-move, else 0; the new address as the fifth argument); answers 0 | The overlap rule on the new address with may-move, else the old one, with the new length |

**The overlap rule**: the instruction-pointer check must never accept an instruction from application memory, so a range, and
the page after it, must touch no executable mapping of the sentry. The rule looks for `VM_EXEC` among the mappings of the owner's (the
sentry's) mm in `[start, page_align(start + length) + 4096)`, and refuses a range it cannot check (zero length, or within a page of the top
of user space). Every sentry thread shares the lock of the sentry's mm, and a map request of each application would write it twice. So the
rule walks under RCU first ([Lockless reads](#lockless-reads)) and takes the read lock only where a writer of that mm is at work or came
between. The answer is the same either way. `CREATE` drops the new mm's lock before this check: the sentry's lock must not nest inside an
application mm's. Evidence (sandbox-lab): historical measurement, one map and unmap of a page from eight processes at once took 3,466 ns
against 3,856 ns with the lock, and from one process the same 3,390 ns (M-121).

**Carried calls** build a `pt_regs` whose `di`, `si`, `dx`, `r10`, `r8`, `r9` are the six arguments and every other field 0, in the
application's mm with the sentry thread's credentials and descriptor table:

| Calls | How they run |
|---|---|
| `read` 0, `write` 1, `pread64` 17, `pwrite64` 18, `readv` 19, `writev` 20, `lseek` 8, `getrandom` 318, `mincore` 27, `getdents64` 217 | `x64_sys_call(&regs, nr)`: the guest's own handlers |
| `recvfrom` 45, `sendto` 44 | Not run (`-ENOSYS`) when an address argument (`r8`, `r9`) is nonzero or the flags hold `MSG_ZEROCOPY`; else `x64_sys_call`; `-ENOTSOCK` (the placeholder) counts as not run |
| `fstat` 5 | The switcher's own: `fdget` (not `fdget_raw`, so an `O_PATH` descriptor answers `EBADF`), the placeholder check, `vfs_getattr(STATX_BASIC_STATS)`, `cp_new_stat` |
| Any other number | Not run |

The pass test is `result > -512 && (pass == 0xFFFFFFFF || pass == -result)` for an error, and `result >= least` for a count. The least is
compared as an unsigned 64-bit value and used for nothing else.

**The pages of numbers.** The space keeps a pointer to the first page and a pointer to a page of 512 pointers, entry `k` for page `k`
(entry 0 is unused: the first page has its own pointer). A mapping makes what it needs:

1. Refuse a size other than one page, a private mapping or an executable one (`EINVAL`).

2. For `k` above 0 with no pointer page: allocate a zeroed page charged to the memory cgroup, and publish it with a compare-exchange on
the space's pointer. The loser of a race frees its page and uses the winner's.

3. Read the page pointer of `k` once. If none: allocate a zeroed, charged page and publish it with a compare-exchange, as above.

4. Mark the mapping not copied by fork, not expandable and not dumped, clear its may-execute right, and insert the page.

A published page stays until the space's last reference goes, and a run holds a reference to its space, so the answer path reads the
pointers with `READ_ONCE` and no lock. The slot lookup refuses a number of 262,144 or more, clamps the number against speculation, and
reads the first-page pointer or the pointer page and its entry. The file lookup is steps 2 to 4 of
[switcher.md](switcher.md#the-pages-of-numbers): one read of the number slot, `fget` of the descriptor in bits 0 to 19 less one (which refuses an
`O_PATH` file), a barrier after the reference count's increment (`smp_mb__after_atomic`, free on x86), the second read, and the
regular-file test; a mismatch puts the file. The sink lookup reads the slot once, tests bits 0 to 19 against `0xFFFFF`, and runs
`access_ok` on the buffer and count.

**The file answer** runs the call as the system call runs it on the file of a descriptor. `read`: where the file has `FMODE_ATOMIC_POS`
and is not a stream, take `f_pos_lock` with `mutex_lock`, as `fdget_pos` does (an uninterruptible wait: `TASK_STATE` 3); a stream passes no position; any other file reads at a copy of `f_pos`, which is stored back only
on a result of 0 or more; the call is `vfs_read`, which does the task's accounting. `pread64`: a negative position `EINVAL`, no
`FMODE_PREAD` `ESPIPE`, else `vfs_read` at the position. `lseek`: a `whence` above `SEEK_MAX` `EINVAL`, else `vfs_llseek` under the same
lock rule. `fstat`: `vfs_getattr(STATX_BASIC_STATS)` then `cp_new_stat`. After the put of the file, a restart code or `-EINTR` leaves the
call unanswered. The answer adds nothing to the task's counters itself.

**The answer counts**: after an answered `read` or `pread64`, and after a sink `write`, the switcher adds to the page. A result of
`-EBADF` or `-EINVAL` adds nothing. Otherwise the call count rises by one, and a result above 0 is added to the byte count. Each update is
a `READ_ONCE` and a `WRITE_ONCE` of a 64-bit field: one writer, the thread itself, and lockless readers.

**Argument copies** (at an application call's exit): the count starts at 0, and a number of 512 or more copies nothing; fault, signal
and kick exits also write the count 0. An address below 4096 is not copied. A string copies with `strncpy_from_user` into the room left
(2,048 bytes less what is used): a string as long as the room, or a fault, is not copied. A sized copy takes its length from the next
argument (an argument at index 5 or the stack slot cannot be sized): a length of 0 or above 256 is not copied. A fixed copy of `8 << size`
bytes larger than the room is not copied. A partial copy is not copied (its bytes may stay in the page; the room does not advance).
Every slot records its address and offset; the room advances by the length plus one, rounded up to 8.

**Smaller rules**: the waiter page is the space descriptor's `mmap` at page offset 16 (`0x10000`), needing no run: exactly 4,096 bytes,
shared and not executable, made once (later maps share it), not copied, expanded or dumped; `FUTEX_TABLE` with a nonzero argument answers
`EINVAL`, with no page yet `ENXIO`, else publishes it (repeatable). The pages of numbers are the `mmap` at page offsets 32 to 543
(`0x20000` and up). A second `ATTACH` answers `EBUSY`. `BIND`'s only `EINVAL` is a nonzero
argument. `OPEN_STATX` takes openat2's flag rules (adding `O_LARGEFILE` unless `O_PATH`) and its descriptor is close-on-exec only with
`O_CLOEXEC`. `PATH_ACCESS` checks the caller's current credentials (the worn filesystem IDs and effective capabilities, as `AT_EACCESS`);
a mode outside the other bits answers `EINVAL`; its answer copies out only the kind and the denial. A `TIF_NOTIFY_SIGNAL` with no kick request exits as `SIGNAL`. The answered count is
cumulative; the sentry resets it when it reuses a thread. `IO` keeps a range array of up to 4 ranges on the stack, else copies it
to the heap; it keeps the page and vector arrays on the stack while the ranges span up to 8 pages, else allocates them for 384 pages. The
two choices are independent. `READ` and `WRITE` have no length bound but the addresses; from the second page they
stop at a fatal signal (`EINTR`) and reschedule. A space's `mm->owner` is its creating task, held by the space until its last put: after that
thread ends, the application's pages still charge the creator's cgroup.

## The placeholder

The device's `PLACEHOLDER` request ([switcher.md](switcher.md#the-placeholder)) makes a file with `anon_inode_getfile`, on the kernel's
**shared** anonymous inode (not `anon_inode_create_getfile`, which makes an inode that a security module labels), with its own file
operations: `read_iter`, `write_iter`, `llseek` and `iterate_shared`. The shared inode is private (`S_PRIVATE`), so no security module
checks a call of the file before its operation runs, and it has no file type bits. The descriptor is installed last
(`get_unused_fd_flags(O_CLOEXEC)`, the file, the mode bits below, then `fd_install`). It is opened **`O_RDWR`** (a read-only placeholder
would fail a carried write with `EBADF` in the VFS before its operation runs, so the call would not be marked not run, and the SN-16 race
would return), and its mode adds positioned read and write (`FMODE_PREAD | FMODE_PWRITE`), so a
positioned call reaches the operations instead of failing `ESPIPE`. Each operation sets the calling thread's "not run" mark when the
thread has a run, and answers `EBADF`; the enter's `fstat` compares the file's operations and does the same. A `recvfrom` or `sendto`
that answers `ENOTSOCK` also counts as not run. The enter then writes state 4 with `-ENOSYS` and returns `ENTER_CALL`. Because
`S_ISREG` is false for the shared anonymous inode, a slot of the pages of numbers that names a placeholder's descriptor answers nothing,
and `SET_EXE` refuses it with `EACCES` ([Repeated upstream functions](#repeated-upstream-functions) names the line a tag move reads).

## Lockless reads

Five reads on the hot paths take no lock. Each has one rule that makes it safe, and a rebuild must keep each rule.

| Read | Rule that makes it safe | What breaks it |
|---|---|---|
| The page tables of a foreign mm (the gup-fast walk) | Interrupts stay off across the walk, and every page-table free on x86 waits for an RCU grace period or interrupts every CPU (`MMU_GATHER_RCU_TABLE_FREE`, asserted at build). The walk reads tables through the kernel's own mapping, so it walks any mm alike. A pin samples the mm's write-protect sequence around the walk and marks the mm as pinned, so a concurrent fork fails the pin or copies the page | A kernel that frees a table with no grace period; a huge-page collapse that stops interrupting every CPU |
| The mappings of the sentry's mm (the overlap rule) | `rcu_read_lock`, then `mmap_lock_speculate_try_begin(mm, &seq)`; walk the mappings in range and read each one's flags once; then `mmap_lock_speculate_retry(mm, seq)`. A walk with no writer between the two reads of the writer count is exact. If the begin fails or a writer came between, drop RCU and repeat the walk under `mmap_read_lock`. A mapping that a writer changes or frees during a speculative walk counts for nothing, because that walk is thrown away | A kernel whose mapping structures are not freed through RCU, or that lacks the writer count |
| A slot of the pages of numbers (the file answer) | Two reads of the slot around a counted take of the file. The sentry's serial numbers and its clear-before-close make two equal reads prove the file ([switcher.md](switcher.md#the-pages-of-numbers)). The kernel's own safety needs none of that: the file comes through the caller's descriptor table with a reference | Nothing in the kernel. A sentry that skips a clearing gets an answer from another regular file of its own |
| The waiter count (the futex answer) | A full barrier (`smp_mb`) between the application's store to its futex word and the read of the count; the sentry raises the count with a locked instruction before it compares the word. Either the wake sees the count, or the waiter sees the new word | A sentry that compares before it counts |
| The fields of page 0 | Each field is read once into a local with `READ_ONCE` and checked as read. The registers are a snapshot. No field is a pointer the kernel follows without a check, and each count is clamped | A second read of a field after its check |

A kick is the one cross-thread read of task state. It reads the target's mm and state under the target's `task_lock`, which every mm
switch holds; this keeps the target's run alive while the application mm is installed. The exit restores the mm before it clears the
request, so a kick never attaches to a later enter.

## Locks

| Lock | Use |
|---|---|
| `task_lock`, interrupts off | Every mm switch. A kick reads the target's mm and state under it |
| `fpregs_lock` | The FPU swap |
| The application's `mmap_lock` | Not on the fast paths; read for `pin_user_pages_remote` and the vDSO walk; write for the executable |
| The owner's `mmap_lock` (read) | The overlap rule, only after its RCU walk failed; never nested inside the application's |
| RCU | The overlap rule's first walk |
| The file position lock | The `read` and `lseek` file answers, for a file with an atomic position that is not a stream |
| None | The waiter page pointer and the pointers of the pages of numbers (`cmpxchg` at the first mapping, then `READ_ONCE`); the slots (`READ_ONCE`); the `ENTERING`, `ACTIVE` and kick writes (`WRITE_ONCE`); page fields are read once; the answer counts have one writer; the "not run" mark and the early-swap mark belong to their thread |

The switcher adds no lock of its own. Hooks that run before instrumentation is allowed bracket their bodies with
`instrumentation_begin` and `instrumentation_end`.

## Speculation

| Measure | Since |
|---|---|
| `array_index_nospec` on the call number before the argument-copy and answer tables, on the answer slot, and on the result copy count | Revisions 23 and 24 |
| `array_index_nospec` on the descriptor number before the pages of numbers (bound 262,144) | Revision 30 |
| A return stack buffer fill after each mm switch (a same-task switch does not pass the context switch's own fill); gated on `X86_FEATURE_RSB_CTXSW`, so it does nothing under `mitigations=off` | Revision 1 |
| IBPB: the kernel's conditional barrier in `switch_mm_irqs_off`; a sentry started with the indirect branch barrier option forces it for itself ([README.md](README.md#when-a-guest-runs-it)) | Revision 1 |
| No 32-bit entry: `int $0x80`, `sysenter` and compat calls bypass the hook, so `CREATE` refuses while `ia32_enabled()` and guests boot `ia32_emulation=off` | Revision 23 |
| No zero copy in `IO` or a carried call | Revision 23 |
| The page enter's text check stands alone: page calls run before seccomp and LSM hooks | Revision 13 |

A guest that boots with `mitigations=off` gets no IBPB and no return stack buffer fill at a switch. In such a guest the sentry is no
boundary against an attack through the branch predictor; the virtual machine is.

## Tests

**Self-tests**: 13 static programs (no kselftest harness: each has its own `main`, a `CHECK` that prints `FAIL line N` and exits 1, and
`PASS` lines). They need root (the device is mode 0600), `aspace=on`, FSGSBASE and `ia32_emulation=off`. The test guest, its three boots
and their command lines, the build of the programs, the init, the configuration the programs need and the pass rule of a run are the
gate's, in [gates.md](gates.md#the-fuzzers). The KASAN and lockdep kernel boots with the same words as the default one: a report fails the
run by the gate's scan of the log. Beyond that table, teardown and pressure mount cgroup2 themselves (an `EBUSY` tolerated) and enable
`+memory`, and pressure sets its cgroup's `memory.max` to 32 MiB and `memory.swap.max` to 0. Two programs take a word: `page kick` runs
the filter case and then only the kick during a carried call, for a kernel that fails an earlier case; `hardening --snapshot` and
`hardening --injected` are described in its row below.

Each new case must fail on the build before it. In a first build, with no build before it, a case of a request must fail with that
request answering `ENOTTY`, and a case of a page field that has no request (argument and result copies, the carried call, the FPU frame
operation, the answers) must fail on a kernel that does not act on that field ([What each test needs](#what-each-test-needs)).
**A missing CPU feature**: the AVX-512 and AMX cases print `SKIP: AVX-512 unavailable` and `SKIP: AMX unavailable`, the PKU case
`SKIP case 14: OSPKE unavailable`, and each passes; the UMIP case accepts trap 14 without UMIP; the rseq case skips with no rseq area or
one CPU; FSGSBASE is required (without it the device does not register and every program fails). A `SKIP` line never fails a program.
**The CPU vendor**: the two `sysenter` cases of `hardening` expect `SIGSEGV` trap 13, which an Intel CPU gives. On an AMD CPU a `sysenter`
in 64-bit mode is an invalid opcode, so a rebuild's case expects `SIGILL` trap 6 there and reads the vendor from `cpuid`
([switcher.md](switcher.md#exits)).

**Test kernels**, each the default recipe plus: for the self-tests, `KASAN` (generic, inline, with stack instrumentation), `PROVE_LOCKING`
and `X86_DEBUG_FPU`; for syzkaller, `KASAN` (generic, inline), `KCOV` with `KCOV_ENABLE_COMPARISONS` and `KCOV_INSTRUMENT_ALL`,
`PROVE_LOCKING`, `FAULT_INJECTION`, `FAULT_INJECTION_DEBUG_FS`, `FAILSLAB`, `FAIL_PAGE_ALLOC`. Both also set `DEBUG_KERNEL`, `DEBUG_INFO`,
`FRAME_POINTER`, `SLUB_DEBUG` with `SLUB_DEBUG_ON`, `DEBUG_VM`, `DEBUG_LIST`, `BUG_ON_DATA_CORRUPTION`, the soft, hard and hung-task
detectors (120 s), `DEBUG_FS`, `MAGIC_SYSRQ` and `MEMCG`. These test recipes are listed deltas of the default recipe, never shipped. The programs install a filter that kills a call from outside
their own text (`PR_SET_NO_NEW_PRIVS`, then a filter: wrong architecture or the x32 bit kill the process; an instruction pointer outside
the first executable segment kills; else allow).

**The enter helper.** Every enter of a test comes through the page. Eight programs (smoke, hardening, elf, memory, abi, teardown,
control, lifecycle) share one helper; `page` makes the calls itself; fuzz, io, atomic and pressure never enter. At a thread's first
enter the helper attaches the pages with the program's text range (an `EBUSY` tolerated), maps them, and remembers the mapping's
address and the thread ID in thread-local variables. The child of a fork inherits those variables but not the mapping, which fork does
not copy, so the remembered address is unmapped in the child. A thread ID that differs from the remembered one makes the helper attach
and map again, so a child never uses its parent's address. For each enter it
binds the space, copies the registers into the page, makes the call `0x21535001`, and copies the registers and the exit fields back. The
cases that hold a vector register across the enter make the call in their own assembly, between the helper's prepare and finish steps.
So a program that enters needs `ATTACH`, `BIND`, the page map and the enter call beside the requests the table names.

| Program | Enters | Requests it uses | Cases |
|---|---|---|---|
| smoke | Yes | `CREATE`, `REVISION`, `MMAP`, `WRITE` | With `aspace` off, `open` answers `ENOENT`; with 32-bit entry on, `REVISION` is 30 and `CREATE` `EOPNOTSUPP`; `CREATE` into a read-only argument 64 times answers `EFAULT` and leaks no descriptor; request number `0x07` answers `ENOTTY`; an enter exits `SYSCALL 39` at `0x100002`; 32 enters at `0xdead0000` exit `FAULT` there |
| hardening | Yes | `CREATE`, `MMAP`, `READ`, `WRITE`, `STAT` | `MMAP` at the filter's text or the page below `EPERM`; an enter before the filter `EPERM`; `syscall` exits `SYSCALL`; `int $0x80` and `sysenter` exit SIGSEGV trap 13 (`sysenter`: on Intel, see the CPU vendor above); an x32 number exits `SYSCALL`; `ud2` SIGILL trap 6; a divide error SIGFPE trap 0; `int3` SIGTRAP 3; `TF` SIGTRAP 1; vsyscall SIGSEGV 14 at its address; a loop ends by SIGKILL; a loop and SIGUSR1 exit `SIGNAL` with the sentry's handler run; over 10,000 enters the sentry's `xmm15` holds the application's value after each exit (the enter is a C-ABI call), and the application's store of it shows its value of the run before; `cli` with IOPL bits in the flags SIGSEGV 13; 1,000 runs keep the sentry's PKRU and the application's apart; `sgdt` SIGSEGV 13 (trap 14 without UMIP); `STAT` from a fork child `EPERM`; four threads of the `xmm15` case at once. Two modes run apart, outside the runner. `--injected` runs case 0 alone (an application's `syscall`) and expects its child to die by `SIGSYS` from the program's own filter: it needs a private test kernel whose hook's test of an active task is made false (one changed condition in the intercept), built by hand for that run, never by a recipe and never in the patch. No gate runs it; it proves once that the sentry's filter holds where the hook misses a call. `--snapshot` prints `SNAPSHOT_ENTER` in a loop that a VM snapshot and restore must cross, then `SNAPSHOT_PASS`; the person who runs it pauses, snapshots and restores the guest by hand, and no gate runs it either |
| elf | Yes | `CREATE`, file `MMAP`, `READ` | A static ELF's segments mapped from its file; its `write` and `exit` exit as `SYSCALL`, exactly one write |
| memory | Yes | `CREATE`, `MMAP`, `MPROTECT`, `READ`, `WRITE`, `CLONE`, `STAT` | Padding and flag bits `EINVAL`, out-of-range `READ`/`WRITE` `EFAULT`; a copy across untouched pages; `STAT` by kind after writes to two private pages and one shared page (the total equals the three kinds; at least 2 anonymous and 1 shared-memory page; file pages below the total; no swap; page-table bytes at least 4,096 and a multiple of it); protection at run time; 128 clones close-on-exec, private copy-on-write, shared, separate protections; a clone at the descriptor limit leaves the parent usable; copies keep the application's protection; 200 clones racing a writer; the space usable after the creating thread ends |
| abi | Yes | `CREATE`, `MMAP`, `MUNMAP`, `MADVISE`, `MREMAP`, `READ`, `WRITE`, `CLONE`, `FPU_GET`/`FPU_SET`, `SET_EXE`, `HANDLE`, every path request, `OPEN_STATX` | FPU get, set and reset (MXCSR `0x1f80`); x87 and SIMD faults as traps 16 and 19; ZMM cleared by a reset (the state is the thread's, whatever space it enters, so each case that needs the initial one asks for it); the sentry's MXCSR and control word kept; preemption by a rival thread; AMX without permission SIGILL `ILL_ILLOPC`; FPU state per thread; `rcx` and `r11` reach the application; advise: a don't-need drops the pages, and an advice of -1, `MADV_HWPOISON`, `MADV_REMOVE` or a nonzero pad answers `EINVAL` (advise has no overlap rule); remap: a may-move remap moves the pages and leaves the old range unmapped, a destination at the text or the page below it answers `EPERM`, and flags `0x80` answer `EINVAL`; `SET_EXE` gives `ETXTBSY` and `EBUSY` and returns write access after the last close; handles; each path request answers as the native call, installs no descriptor and follows the resolve rules |
| teardown | Yes | `CREATE`, `MMAP`, `MPROTECT`, `MADVISE`, `WRITE`, `CLONE` | A cgroup move: 256 pages raise the first cgroup by at least 200 pages; after the process moves, 128 new pages raise the second by at least 100; 150 forks of enter loops, a churner and a closer, then SIGKILL ends each by SIGKILL |
| fuzz | No | `CREATE`, `MMAP`, `MPROTECT`, `MUNMAP`, `READ`, `WRITE`, `CLONE`, `STAT`, `ATOMIC` | 4 threads of 100 batches of 100 random operations, each batch on a new space, with fixed seeds; its nine operations, its tables of edge addresses and lengths and the order of its draws are in [gates.md](gates.md#the-fuzzers) |
| io | No | `CREATE`, `MMAP`, `MPROTECT`, `MUNMAP`, `READ`, `WRITE`, `IO` | File read, pread, pwrite and write positions; stack-sized and heap-sized range arrays give the same bytes; protection (partial or `EFAULT`); bounds (the `EINVAL` list, the 1 MiB cap); pipes (`EPIPE`, `EAGAIN`); sockets (zero copy `EINVAL`; a receive of one `SCM_RIGHTS` descriptor answers the control length `CMSG_SPACE(4)`, 24, the bytes written; the name and its length as received); zero-byte transfers make no event; a partial socket send `EFAULT`; an unmap during a blocked read |
| atomic | No | `CREATE`, `MMAP`, `READ`, `WRITE`, `ATOMIC`, `CLONE` | Each operation's old value and final word; alignment, operation and protection errors; copy-on-write across a clone; 600,000 racing additions against a memfd lose none |
| page | Yes | All of the page path: `ATTACH`, `BIND`, `FUTEX_TABLE`, `PLACEHOLDER`, `TASK_STATE`, `KICK`, `CLONE`, `STAT`, `SET_EXE`, `FPU_GET`/`FPU_SET`, the page, waiter and number maps, both call numbers, and every request the request call serves | The rows of the next table |
| control | Yes | `CREATE` with a vDSO, `MMAP`, `READ`, `WRITE`, `CLONE`, `KICK` | Kick errors and 1,000 rounds; `clock_gettime` through the vDSO makes no exit (skipped where the guest's own vDSO makes the call, as with a kvm-clock that the host does not call stable); the vDSO place's `EPERM` and `EINVAL` cases |
| lifecycle | Yes | `CREATE`, `MMAP`, `WRITE`, `KICK` | 12 group core dumps with SIGSYS, with active and blocked sibling threads; 32 ptrace rounds; readers of the threads' mm and kicks beside the runs of 200 threads through 3,200 spaces |
| pressure | No | `CREATE`, `MMAP`, `WRITE` | After the creating thread ends, writes still charge its cgroup, an OOM kills at `memory.max`, and the cgroup can then be removed |

**The `page` program**, in its order:

| Group | What it asserts |
|---|---|
| The basics | An enter needs a filter; no page `ENOSYS` and no mapping; `ATTACH` `EINVAL`, `EFAULT`, `EBUSY`; the pages map shared, whole, never executable; an enter needs a bound space; 200,000 enters; register preservation; bad registers `EINVAL` and a fault in the page; the GS base left to the caller; the application's own use of the enter number exits; an enter from outside the text `EPERM`; a thread that scribbles on the page during enters; a mapping keeps the pages of an ended thread; a kick ends a run |
| Copies | Argument copies of each kind and the not-copied cases; result copies in, and a result that cannot land ends the enter |
| Frames | Each `ENTER_FPU` case; the save layout's magic at 464 and at the end; a restore; a frame with no valid state; the bytes at the stack pointer |
| Requests | Every request of the list served; one off the list `ENOTTY`; no page or no bind refused |
| The overlap rule under change | One thread maps and unmaps an executable page of the test's own mm for 3 s while another makes map requests at that place: each answers 0 or `EPERM`. With the mm at rest: the place and the page below it `EPERM`, two pages below 0 |
| Carried calls | Done, failed and not run with the pass field; a write of 7 bytes with a least of 8 ends the enter failed with result 7 and the application not run, a least of 7 passes, and an error still follows the pass field; seek, random bytes, `fstat`, `mincore`, `getdents64`, `recvfrom` and `sendto`, vectored calls, a call above 1 MiB |
| The placeholder | Each operation `EBADF`; a call that meets it not run; a file's own error is the call's; a 200,000-round `dup3` race |
| Answers | Slot values, the yield, the futex wake and the table's rules; a clone has no waiter table; a kick ends a run of answered calls |
| The pages of numbers | A page of numbers maps as one shared page of the 512 (two pages, a private map, an executable map and page 512 fail); requests `0x1c`, `0x1d` and `0x1f` answer `ENOTTY`; a slot that names a directory, a pipe, an `O_PATH` descriptor, a closed descriptor or a sink answers no `fstat`; a number of a later page (1,000) answers; a number with no slot and one above `INT_MAX` exit; `read`, `pread64`, `lseek` and `fstat` answer as the calls do, with the position; the kernel's errors (`EINVAL`, `EFAULT`, `EBADF`); the page counts 6 reads and 14 bytes of a known sequence; the task's own `syscr` rises by 3 and `rchar` by the exact bytes across two answered reads and the look itself; after the descriptor's close the number exits, and a second store names another descriptor; a clone has no slot; with answers off nothing is answered |
| A FUSE file | A daemon thread serves one file. A read that the daemon holds until a kick's interrupt and then answers `-EINTR` exits to the test (the answered count does not move, exactly one interrupt arrives), and the next read is answered. Three reads of a stream reach the daemon at offset 0 each; a seek and a positioned read of it answer `ESPIPE` |
| Races of the slots | Two threads clear every slot and one names two numbers, while 400,000 `fstat` calls of those numbers run: each answers 0 or exits, some are answered, the file's descriptor still works, and the kernel gains no warning taint |
| Sinks | No slot at number 262,144, one at 262,143; a write of 4, of 0 and of 2 GiB answers 4, 0 and `0x7ffff000`, with 3 writes and their bytes counted; a buffer outside the user half and a read of a sink exit; a file and a sink take turns on one number; a clone has no sink; 131,072 numbers named and then cleared answer nothing |
| rseq | The thread is pinned to CPU 0, enters a spinning application, and is moved to CPU 1 and kicked: the first read of its rseq area after the exit names CPU 1 |
| Thread states | `EFAULT`, `EINVAL` (thread ID 0, a state on input), `ESRCH`, `EPERM` for a thread of a child process; the caller is running; a thread that reads an empty pipe shows a sleep a signal ends; a thread whose `vfork` waits shows one only a fatal signal ends |
| A kick during a call | A kick lands during a long `getrandom` and ends it early |
| Tracing | A child with pages, traced by system-call stops, makes a request, an enter and an application call, then one `getppid`: the tracer sees no stop with either switcher number or with the application's call number, every entry stop is followed by its exit stop, and `getppid` stops once |
| A fork | A fork inherits no page |

Evidence (sandbox-lab): at revision 30 the 13 programs passed on a default kernel and on a KASAN and lockdep kernel (M-127).

**A race detector run.** A kernel of the default configuration with `KCSAN` and `KCSAN_STRICT` runs the self-tests, a set of census
workloads in the sentry and the dispatch fuzzer. The rule: no report names an access of the switcher's own data (the state of a run, a
field of a page, a slot). A report whose access is a copy of tenant memory that the tenant writes at the same time, or lies in the
kernel's own code under a switcher frame, is the design. Evidence (sandbox-lab): 173 reports at revision 27, none in the switcher's own
data (M-128). The detector samples, so a clean run is no proof.

**syzkaller** at commit 5cecaf1f6fc71be2d4f1998a5356a17869ac766e, with an integration patch for that commit: a description of the device
(every request, the placeholder's I/O, the page, waiter and number maps) and four pseudo-calls with an executor helper.

| Pseudo-call | What it does |
|---|---|
| `syz_aspace_prepare(fd)` | Installs the text filter with `SECCOMP_FILTER_FLAG_TSYNC` after no-new-privileges and returns a duplicate of the descriptor (-1 with `EOVERFLOW` when the executor has no executable segment or its text crosses a 4 GiB boundary, which the filter's one comparison of the high word cannot hold) |
| `syz_aspace_page_enter(fd, regs, tail)` | Attaches the executor's own text (from its ELF header, position-independent aware, to `etext`; `EBUSY` ignored), maps the pages, copies the registers and the optional tail into them, binds, makes the enter call, and unmaps. Returns the call's own answer, or a failed `BIND`'s |
| `syz_aspace_page_request(fd, cmd, arg)` | Attaches, maps and binds the same way, then makes the request call |
| `syz_aspace_number(fd, number, real, kind)` | Maps the page of numbers of `number` (-1 to 1,040 in the description) and stores a slot as the sentry does, under a serial number of its own: kind 0 names the descriptor `real`, kind 1 a sink, kind 2 nothing. The store stays after the mapping ends |

The fourth exists because a slot is a store in a mapped page, which no description makes. Evidence (sandbox-lab): without it a fuzz run
covered 8 of the 50 addresses of the file answer; with it, and seeds that call it before an enter with the file mark, 45 of 50 (M-129).

The description has 59 calls: `openat$aspace`; `ioctl$ASPACE_` of `CREATE MMAP MPROTECT MUNMAP READ WRITE CLONE STAT KICK MADVISE MREMAP FPU_GET FPU_SET IO IO_RW IO_POS IO_MSG ATOMIC SET_EXE HANDLE PATH_STATX OPEN_STATX PATH_ACCESS PATH_READLINK PATH_LISTXATTR ATTACH BIND FUTEX_TABLE REVISION PLACEHOLDER TASK_STATE`; `read`, `write`, `pread64`, `lseek`, `getdents64` and
`dup3` of `$aspace_placeholder`; `mmap$aspace_page`, `mmap$aspace_waiters`, `mmap$aspace_numbers`; `syz_aspace_prepare`;
`syz_aspace_page_enter`; `syz_aspace_number`; and
`syz_aspace_page_request$` of `READ WRITE MMAP MUNMAP MPROTECT MADVISE MREMAP IO ATOMIC PATH_STATX OPEN_STATX PATH_ACCESS PATH_READLINK PATH_LISTXATTR` plus a plain form. `syz_aspace_page_enter`'s third argument is an optional 256-byte **tail**, a C structure of the
helper with the natural alignment of its fields:

| Offset | Size | Field | Range in the description | What the helper does with it |
|---|---|---|---|---|
| 0 | 4 | Result copy count | 0 to 5 | Written to the page's result copy count |
| 4 | 4 | Argument call | `0 1 4 5 8 15 17 24 39 186 202 262 511 600` | The call number whose descriptor the next field sets, taken modulo 512 |
| 8 | 64 | 4 result copy slots (`copy`) | Address from the description's address list; length and offset up to 5,000 | Copied to the page's 4 result slots |
| 72 | 2 | Argument descriptor | `0 0x1 0x9 0x2a 0x12 0x2f 0xcf 0xef 0x700 0xf00 0x3f00 0x4700 0x4f00 0x4f01 0x5700 0xff00` | Written to the descriptor of the argument call |
| 74 | 64 | Data bytes | Any | Copied to page 1 at offset 2,048, where the sentry's results lie |
| 138 | 2 | Hole |  |  |
| 140 | 4 | Call state | 0 to 3 | Written to the page's call state, after every other call field |
| 144 | 4 | Call number | `0 1 17 18 19 20 3 5 8 27 39 44 45 217 295 318` | Written to the page's call number |
| 148 | 4 | Hole | 0 |  |
| 152 | 48 | Six call arguments | A descriptor and a zero high word, a buffer from the address list, a length up to 2 MiB, an offset, two more `u64` | Copied to the page's six arguments |
| 200 | 4 | Answers enabled | 0 or 1 | Written to the page's field |
| 204 | 4 | Futex table | 0 to 2 | 0: nothing. 1: map the waiter page and write the count below into the slot of the waiter address. 2: that, then `FUTEX_TABLE` |
| 208 | 8 | Answer value | Any | Written to **all eight** answer slots |
| 216 | 8 | Waiter address | From the address list | The address whose waiter slot the count goes to |
| 224 | 4 | Waiter count | 0 to 2 | The count written |
| 228 | 4 | FPU operation | 0 to 4 | Written to the page's field |
| 232 | 8 | FPU address | From the address list | Written to the page's field |
| 240 | 4 | FPU size | 0 to 16,384 | Written to the page's field |
| 244 | 4 | Call pass | `0 4 9 11 14 29 0xffffffff` | Written to the page's field |
| 248 | 8 | Least count | 0 to 4,096 | Written to the page's field |

The description names each hole as a constant field, and the helper asserts four offsets and the size at its build (the call arguments at
152, the answers at 200, the FPU operation at 228, the least at 248, 256 bytes): a missing hole once moved every later field by 8 bytes for
a whole run. Seeds: a native program (open, create, map, write a
`syscall` instruction, prepare, enter) packed into the corpus, plus one seed program for each revision's new code. An answered call needs a
`syscall` instruction at the application's `rip`, so a seed of answered calls maps a code page first. Every call of the
description is enabled, on a kernel with `PROVE_LOCKING` and fault injection ([decisions/register.md](../decisions/register.md), D-43). **All four
pseudo-calls must be in the supported list** of the integration patch: a manager without one stops at its start. Manager:
`target linux/amd64`, `procs 2`, `sandbox none`, `type qemu`, `cover true`, `reproduce false`; `enable_syscalls` every call of the description
(`openat$aspace`, `ioctl$ASPACE*`, the placeholder's six calls, the three `mmap$aspace_*`, the four pseudo-calls) plus `gettid`, `close`, `dup`; VMs of 4 CPUs and 4 GiB; focus areas `^aspace_` weight 10, the rest
1; the executor runs as root. The guest line holds `aspace=on ia32_emulation=off spectre_v2_user=on kasan.fault=panic panic_on_warn=1 tsc=reliable`.

**When a fuzz run counts** is a rule of the gate. The effective run (the four functions it must cover, named by role: the page enter,
the load of the application's state, the exit to the sentry and the forced-signal hook), the stop, the verdict, and the functions a first
build exempts with the self-test that reaches each (the dying and exit hooks, the fork hook, the init functions) are in
[gates.md](gates.md#the-fuzzers).

### What each test needs

The 12 programs other than `page` use only the device's requests, the space's requests by `ioctl`, `ATTACH`, `BIND`, the thread's pages
and the enter through the page; none touches another field of page 0 or the request call. The `page` groups need these parts:

| Kernel part beyond the enter through the page | `page` groups that need it |
|---|---|
| None | The basics, rseq, Thread states, A fork |
| The request call `0x21535002` | Requests, The overlap rule under change, Tracing |
| Argument and result copies | Copies |
| The FPU frame operation | Frames |
| The carried call with its pass and least | Carried calls, The placeholder (all but its first case, each operation's `EBADF`), A kick during a call |
| Answers, the waiter page and `FUTEX_TABLE` | Answers |
| The pages of numbers, file answers, sinks and answer counts | The pages of numbers, A FUSE file, Races of the slots, Sinks |

`page` stops at its first failed check, and the groups run in the order of the `page` table. A kernel without a part runs the groups
before the first that needs it; `page kick` runs the filter case and the kick during a carried call alone.

## Known gaps

| Gap | State |
|---|---|
| Whether `vfs_statx_path` runs `security_inode_getattr` at the pinned tag (it does through `vfs_getattr` in the kernels read; the 6.18 source must be checked at each tag move, and an LSM must see every path request's stat) | Check at each tag move |
| Kernel paths that assume one mm a thread group, which a foreign mm under a running thread meets: OOM badness through `find_lock_task_mm`, the core dump, readers that take `get_task_mm`, `membarrier`'s registration by mm; the foreign gup-fast walk relies on `MMU_GATHER_RCU_TABLE_FREE` (asserted at build) and on khugepaged interrupting every CPU after a collapse (not asserted) | Rechecked by the tag-move procedure; the self-tests cover `/proc` readers and core dumps |
| No person has reviewed the patch | Code reviews by models only. The smallest range that changes that statement is the code a tenant reaches with no decision of the sentry: the hook, the answers, the exit, the fault diversion and the values an enter passes on, about 600 lines |
| The path requests and `OPEN_STATX` run before the kernel's entry work, so no system call audit records them; they run the LSM hooks of the kernel functions they call (`vfs_getattr`, `inode_permission`, `security_inode_getattr`, `security_inode_readlink`). An audit record of the open cannot be added: a page request has no audit context in use | Accepted: no guest loads an audit rule |
| A kick does not end an answered or carried read that sleeps in a wait only a fatal signal ends, or behind the position lock of such a read, or that copies a long range out of the page cache | The sentry's own call waits as long. `TASK_STATE` names such a thread to the sentry. Open: a drill with a stopped NFS or FUSE server |
| The exit of a fault rests on the notify-resume flag, which the exit loop clears without a look at the request. A signal the kernel forces after the hook ran in the same pass of the loop waits for the next pass | Accepted: only a uprobe or a perf event of the guest's administrator forces one there |
| The kernel prints its line of an unhandled signal before the hook diverts a fault, where the sentry keeps the default action of that signal | Not live: the sentry installs a handler for each of the five signals |
| A CPU with FRED, split-lock detection in a guest, a machine check in an application | Not read against a run |
| The count of TLB flushes with many processes on one CPU (the kernel keeps six PCIDs a CPU) | Not measured |
| The attached text range is not tied to an executable mapping | Accepted |
| An `IO` pin has no time bound | Accepted |
| A switch without `task_lock` | Not taken until its readers are audited, with syzkaller, a race detector and a person's review |
| The switcher's own IBPB at an exit only; with the barrier forced for a thread, each map, unmap, protect, advise and remap request pays two barriers with no application instruction between | Proposed, not built |
