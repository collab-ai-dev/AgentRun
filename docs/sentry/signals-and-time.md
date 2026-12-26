# Sentry signals, time, ptrace and futexes

| Field | Value |
|---|---|
| Status | Normative. Target design, implemented in this repository; known gaps are open in `issues/`. |
| Scope | How the sentry serves signals (state, queues, sending, permission, delivery, restarts, the x86_64 frame, `rt_sigreturn`, siginfo, defaults, faults, job control, the `SIGKILL` of a thread in a killable sleep, the signal calls), ptrace (requests, stops, events, register access), time (clocks, sleeps, POSIX timers, itimers, the CPU tick, usage) and futexes (keys, the table, every operation, PI, robust lists) |
| Owner area | sentry |
| Depends on | [sentry/architecture.md](architecture.md), [sentry/platform.md](platform.md), [sentry/switcher.md](switcher.md), [sentry/memory-and-processes.md](memory-and-processes.md) |

## Signal state

| Owner | State |
|---|---|
| Process | A shareable table of 64 actions (handler, flags, restorer, mask), behind a sharing slot (`CLONE_SIGHAND` shares it); a pending queue with its atomic mirror; the stop state (running, stopping with a count, stopped, continued) and a continue sequence that every `SIGCONT` and `SIGKILL` raises; "exiting" and the thread that execs; an attention flag (exiting, an exec, or a stop), stored under the state lock before any interrupt; timers; signalfds; tracees; child waiters; the parent-death and exit signals; the parent's exec count at the child's start; `RLIMIT_SIGPENDING`; a credential guard (a mutex an exec, an attach and a memory access of another process take); the later-look flag of the end in a thread's place ([platform.md](platform.md#the-end-in-a-threads-place)) |
| Thread | Its blocked mask; the set `rt_sigtimedwait` waits for (0 outside it); its pending queue; the alternate stack as (base, flags, size), `(0, SS_DISABLE, 0)` at first; the interrupted flag; "stop pending" (changed under the process state lock); the park word; the work word; its trace; `clear_child_tid` and the robust list; the **end word** (free 0, held 1, elsewhere 2, claiming 3); the last read of its user and system time; "traces released"; "exit begun" |
| Thread context | A saved mask (`rt_sigsuspend`, `pselect6`, `ppoll`, `epoll_pwait`, `epoll_pwait2`, `io_pgetevents`); the restart code; the restart block; the original `rax`; the tracer's siginfo |
| A queued siginfo | Beside its fields, three marks that never reach the application: **queued** (a process wrote the info itself), **traced** (a tracer saw the signal at a signal-delivery stop already), **timer** (a POSIX timer of the process sent it) |

A clone copies the blocked mask, and the alternate stack unless the flags are `CLONE_VM` without `CLONE_VFORK`; a new thread's queue is
empty. Exec disables the alternate stack, clears `clear_child_tid` and the robust list, and keeps the blocked mask and pending signals.
It gives the process a private copy of the action table, so a process that shared the table keeps the old actions, and then resets the
copy: an action whose handler is not `SIG_IGN` becomes the default, and an ignoring one keeps `SIG_IGN` with its flags, mask and
restorer cleared.

### Queues

1. A standard signal (below 32) is queued only when its bit is clear; the push always succeeds.

2. A real-time signal is refused when the queue holds `min(limit, 16,384)` entries of any kind. The limit is the target process's soft
`RLIMIT_SIGPENDING` for a real-time signal with a negative code (`sigqueue`, `tgkill`, an info of `pidfd_send_signal`), unbounded
otherwise; it counts this queue, not the user's signals. A refused send answers `EAGAIN` (also for a real-time `kill` past 16,384).

3. A timer's signal always queues: it has an entry of its own beside a pending standard signal of the same number.

4. A take returns the lowest permitted number, its first entry, and clears the bit when no entry of it is left. Synchronous signals get no
priority.

5. The guard of a queue's lock stores the queue's set into the atomic mirror before it unlocks. A sender queues, then interrupts, so
the interrupted thread never reads a stale mirror.

## Sending

A send to a process runs these steps in order.

1. Translate the sender's PID and uid into the target's namespaces (0 when not visible there). An info with the **queued** mark keeps
the IDs that its sender wrote: they are the sender's words, not sentry IDs.

2. A number outside 1 to 64 is dropped and counts as sent. Each call checks its own argument first (below).

3. **Job control at send**: a stop signal discards `SIGCONT` from every queue of the process; `SIGCONT` discards `SIGSTOP`, `SIGTSTP`,
`SIGTTIN` and `SIGTTOU`; `SIGCONT` and `SIGKILL` raise the continue sequence, and when the process is stopping or stopped clear every
"stop pending", set the state to running (`SIGKILL`) or continued (`SIGCONT`), and wake every thread; `SIGKILL` wakes the parent's
waiters silently; `SIGCONT` tells the parent `CLD_CONTINUED` with status `SIGCONT` (from stopped) or `CLD_STOPPED` with status 0
(from stopping). `SIGKILL` takes this step after step 5, once it waits in the queue: a stopped thread it wakes finds it there
and does not return to the application.

4. A process-directed signal that is ignored (`SIG_IGN`, or the default with an ignore or continue action, never `SIGKILL` or
`SIGSTOP`), not blocked in every thread, and not traced is dropped and counts as sent. A thread-directed one is dropped when ignored,
not blocked by that thread, and that thread is not traced. A timer's signal does not check tracing.

5. Queue it (a refused real-time signal ends the send: not sent); write 1 to the eventfd of every signalfd whose mask holds it.

6. Interrupt one thread: the first that does not block it or waits for it in `rt_sigtimedwait`. **A signal that every thread blocks
interrupts none**: it waits until a thread unblocks it. A kick here would end a sleep that the native signal leaves, for example a
read that a FUSE daemon then answers `EINTR`. `SIGKILL` interrupts every thread
([architecture.md](architecture.md#waiting-waking-and-interruption)). A thread-directed signal interrupts its thread.

**Permission** (per target, with the credentials of the target: the first thread's for a process, the thread's own for a thread):

1. The target is the caller's own process: allowed, whatever the credentials of either thread.

2. `SIGCONT` to a process of the caller's session: allowed.

3. The sender holds `CAP_KILL` over the target's user namespace, or its effective or real uid equals the target's saved or real uid.

**A namespace's init** (process 1 of a PID namespace that a tenant made; the first namespace has none). Every call that sends applies
one rule, after the permission check. The signal is dropped, and the call answers 0, when all of these hold:

1. The action of the signal is the default.

2. The signal is not `SIGKILL` or `SIGSTOP` from a sender in an ancestor PID namespace.

3. The target thread (for a process send, the first thread) does not block the signal, and it is not traced (a traced target keeps
every signal but `SIGKILL` for its tracer).

A signal that the init blocks is queued whatever its action: the action can change before the init takes it, and an init that takes its
signals with `rt_sigtimedwait` or a signalfd gets each. The delivery then drops what the init would take by default
([Delivery](#delivery), step 5.8). The sentry's own sends (a timer, `SIGPIPE`, the control channel) skip the rule and meet only the
delivery's.

| Call | Checks, in order |
|---|---|
| `kill`, per target | The lookup (`ESRCH`); a signal other than 0 outside 1 to 64 `EINVAL` (a missing target answers `ESRCH` first); the permission `EPERM`; the namespace-init rule (answers 0); signal 0 sends nothing; the queue limit of a real-time signal `EAGAIN`. Code `SI_USER` with the caller's process ID and real uid |
| `kill(pid > 0)` | A process ID, or any thread ID, which names its process; none `ESRCH` |
| `kill(0)`, `kill(-pgid)` | `-INT_MIN` names no group (`ESRCH`); a group the caller's namespace does not show `ESRCH`; an empty group `ESRCH`; every member; success if any send succeeded, else the last error |
| `kill(-1)` | Every process that the caller's PID namespace shows, but the caller, the namespace's init and zombies. No such process: `ESRCH`. A target that refuses the caller (`EPERM`) counts as found and gives no error; the answer is the last other result, so a call that every target refused answers 0 |
| `tkill`, `tgkill` | `tgkill`: a group ID of 0 or less `EINVAL`. A thread ID of 0 or less `EINVAL`; no such thread `ESRCH`; a thread outside the named group `ESRCH`; a bad signal `EINVAL`; the permission against the thread's credentials `EPERM`; the namespace-init rule; the queue limit `EAGAIN`. Code `SI_TKILL` |
| `rt_sigqueueinfo`, `rt_tgsigqueueinfo` | Read 128 bytes of info (`EFAULT`); thread form: an ID of 0 or less `EINVAL`; a code of 0 or more, or `SI_TKILL`, when the named ID (the group ID in the process form, the thread ID in the thread form) is not **the calling thread's own ID** `EPERM`; process form: a group ID of 0 or less `ESRCH`; the lookup `ESRCH` (thread form: also a thread outside the group); a bad signal `EINVAL`; the permission `EPERM`; the namespace-init rule; the queue limit `EAGAIN`. The info keeps errno (offset 4), code (8), pid (16), uid (20) and value (24, 8 bytes) as written, takes the call's signal number, and carries the **queued** mark |
| `pidfd_send_signal` | Flags `PIDFD_SIGNAL_THREAD` 1, `THREAD_GROUP` 2, `PROCESS_GROUP` 4: an unknown bit or more than one `EINVAL`. The descriptor (`EBADF`): a pidfd (its process gone `ESRCH`) or a `/proc/<pid>` directory, else `EBADF`. Flags 0 on a pidfd of a thread mean thread scope. A target outside the caller's PID namespace and its descendants `EINVAL`. With an info: read 128 bytes (`EFAULT`); its signal differs from the call's `EINVAL`; a code of 0 or more, or `SI_TKILL`, unless the target is the calling thread itself and the scope is not the process group `EPERM`. A reaped target, outside group scope, `ESRCH`. A bad signal `EINVAL`. Then per scope (below) |
| `pidfd_send_signal`, a pidfd of a thread that leads no process | Any scope but the thread `ESRCH`; the thread gone, or ended and no trace holds it, `ESRCH`; the permission `EPERM`; an ended thread that a trace holds takes nothing and answers 0; the namespace-init rule; the queue limit `EAGAIN` |
| `pidfd_send_signal`, thread scope of a process | The first thread. None left: 0, or `EPERM` by the process's credentials. Else the permission against the thread's credentials `EPERM`; a zombie answers 0; the namespace-init rule; `EAGAIN` |
| `pidfd_send_signal`, process scope | The permission `EPERM`; a zombie answers 0 (only a reaped process is none); the namespace-init rule; `EAGAIN` |
| `pidfd_send_signal`, group scope | The group whose ID is the process's ID; empty `ESRCH`; each member takes the permission, the init rule and the send; success if any member succeeded, else the last error |
| The sentry's own | `SIGPIPE` and `SIGXFSZ` go to the calling thread as `SI_USER` with the caller's process ID and uid 0; a terminal hang-up sends `SIGHUP` then `SIGCONT` to the foreground group (pid 0); a session leader's end sends `SIGHUP` only; an orphaned group with a stopped member takes `SIGHUP` then `SIGCONT` with `SI_KERNEL` ([Orphaned process groups](#orphaned-process-groups)) |

A `SIGKILL` that a call of the tenant sends also runs the end in a thread's place, after the send
([below](#a-kill-of-a-thread-that-sleeps-on-in-its-application)).

### A kill of a thread that sleeps on in its application

An interrupt reaches a thread inside its application as a kick ([platform.md](platform.md#guarded-enters-and-kicks)), which is no
fatal signal for the guest kernel. So a thread in a killable sleep (a read of NFS, or a fault of a mapping of an NFS file, whose server
does not answer) sleeps on, where a native `SIGKILL` ends the sleep at once. After a `SIGKILL` send that succeeded (a `SIGKILL` to one
thread counts as its process's), and after a group exit of a process with more than one thread, the sender runs the **end in a
thread's place**: another sentry thread makes the end of each such thread of the process while it sleeps. The callers, the looks, the
claim, the thread's side, the end itself, the process's status and the evidence are in
[platform.md](platform.md#the-end-in-a-threads-place). Delivery reads the end word at its first step ([Delivery](#delivery)); an
attach reads it after it sets the traced bit ([ptrace](#ptrace)).

## Delivery

Before every enter ([architecture.md](architecture.md#the-run-loop)):

1. Clear the interrupted flag. When it was set and another thread ended this thread in its place, the thread ends here.

2. **Fast path** (atomic loads only): not traced, no attention, no stop pending, and nothing pending that the thread may take (the
thread's and the process's pending sets against `!blocked | SIGKILL | SIGSTOP`). The process's **attention** flag equals "the
process is exiting, or another thread's exec is in progress, or its stop state is stopping or stopped"; every change of one of the
three stores it again (sequentially consistent) under the state lock, before the change interrupts the threads. So it clears at the
`SIGCONT` or `SIGKILL` that ends a stop and at the end of an exec, and stays set once the process exits. Apply the restart and the saved mask, and return. A
carried call stays armed and the argument copies stay.

3. A carried call is cancelled and **served now, with the thread marked interrupted**, so a call that would block answers interrupted
instead of sleeping through a kill ([platform.md](platform.md#carried-calls)).

4. Flush the deferred writes: a failure with a pending FPU frame fails the frame (`SIGSEGV`, core); otherwise `rax = -EFAULT`. Drop the
argument copies.

5. Loop:

   1. Clear the interrupted flag.

   2. Under the state lock only: if the process exits or another thread execs, the thread ends; note a stop that arrived for this
thread, the stop signal, and the continue sequence. Release the lock. The lock is taken only when the process wants attention (an
exit, an exec, a stop) or the thread owes a stop; otherwise the sequence is read with no lock, and nothing the lock guards can hold
the thread. Where the lock is taken, the sequence noted is the one read under it, so a `SIGCONT` and then a `SIGSTOP` that land
while the thread waits for the lock stop the process, as in Linux.

   3. A stop that arrived tells the parent `CLD_STOPPED` (unless `SA_NOCLDSTOP`).

   4. Traced: a group stop not yet reported for this sequence takes the ptrace group stop; a ptrace interrupt takes the trap; continue.
Not traced and stopped: wait while stopped (a pending `SIGKILL` ends the wait); continue.

   5. Take a signal: the thread's queue first, then the process's, each under its own lock. None: apply the restart and the saved mask,
and return.

   6. Traced, not `SIGKILL`, and without the **traced** mark: the signal-delivery stop decides ([ptrace](#ptrace)).

   7. **Read the action once**; a handler with `SA_RESETHAND` is reset to the default in the same hold. An action that changed between
the choice and the frame once made a handler jump to address 1.

   8. Ignored: continue. Default: ignore and continue go on. **A namespace's init takes no default action but that of `SIGKILL` and
`SIGSTOP`**: any other signal is dropped here, so a signal that the init blocked while it was queued, a timer's signal or a
`SIGPIPE` ends no namespace. Stop takes a group stop; terminate ends the process; core ends it "with a core" (no core file is
ever written; the status never has the 0x80 bit).

   9. A handler: apply the restart with the action's flags, build the frame, and return. **One frame a return**; another signal waits for
the next return.

### Restarts

A call's errno from 512 to 516 is recorded as its restart code.

| Code | Value | Restarts when |
|---|---|---|
| `ERESTARTSYS` | 512 | No handler runs, or the handler has `SA_RESTART` |
| `ERESTARTNOINTR` | 513 | Always |
| `ERESTARTNOHAND` | 514 | No handler runs |
| `ERESTART_RESTARTBLOCK` | 516 | No handler runs; resumes as `restart_syscall` |

A restart moves `rip` back 2 bytes and sets `rax` to the call number (`restart_syscall`, 219, for 516); otherwise `rax = -EINTR`. 515 never
restarts. After a tracer changed the registers at a stop inside a call (an original `rax` other than -1), the restart code is computed
again from `-rax`: a value from 512 to 516 is the new code, any other clears it. `rt_sigreturn` clears the block.

| Call | An interrupted wait answers |
|---|---|
| `futex` wait with no timeout | 512 |
| `futex` wait with a timeout | 516, with a block (word, value, bitset, private, deadline) |
| `FUTEX_LOCK_PI`, `FUTEX_LOCK_PI2` | 513 |
| `nanosleep`, a relative `clock_nanosleep` | 516, with a block (monotonic deadline, the address for the time left); the time left is written first when the address is not 0, and a fault of that write answers `EFAULT` with no restart; with no time left the call answers 0. A relative sleep on a CPU clock gives the block the wall time of its current piece, so its restart waits that time and ends |
| An absolute `clock_nanosleep` (also on a CPU clock) | 514 |
| `poll` | 516, with a block (array, count, deadline) |
| `ppoll`, `select`, `pselect6` | 514; `EINTR` when the time left cannot be written. `ppoll` and `pselect6` keep the caller's mask as the saved mask when the answer is 514 or `EINTR` |
| `epoll_wait`, `epoll_pwait`, `epoll_pwait2` | `EINTR`, also under `SA_RESTART`. `epoll_pwait` and `epoll_pwait2` keep the caller's mask as the saved mask when the answer is `EINTR` |
| `rt_sigsuspend`, `pause`, `rt_sigtimedwait` | 514 |
| `wait4`, `waitid` | 512 |
| A read, a write, a `connect`, an `accept` or a transfer (`splice`, `tee`, `sendfile`) that waits on a pipe, a terminal or a socket with no timeout | 512 |
| A socket wait under `SO_RCVTIMEO` or `SO_SNDTIMEO` | `EINTR` |
| A signalfd read | 512 |
| A background terminal read or write that sent `SIGTTIN` or `SIGTTOU` | 512 |
| The open of a FIFO that waits for its other end | 512 |
| `flock`, `fcntl` record locks that wait | 512 |
| `mq_timedsend`, `mq_timedreceive` | 512 |
| `msgsnd`, `msgrcv` | 514 |
| `semop`, `semtimedop` | `EINTR` |
| `io_pgetevents` | 514 |
| `io_getevents` | `EINTR` |
| A second exec while one runs; an exec whose wait for its other threads meets the process's end or a pending `SIGKILL` | 513 |
| `restart_syscall` | Resumes the block's sleep, poll or futex wait with its deadline; `EINTR` with no block |

### The frame

1. An action without `SA_RESTORER` gets no frame: the frame fails (step 6).

2. `sp = rsp - 128` (the red zone). The thread is **on** its alternate stack when the stack has no `SS_AUTODISARM`, is not disabled,
and `ss_sp < rsp` and `rsp - ss_sp <= ss_size` (no sum that a huge size overflows). The alternate stack is entered when the action
has `SA_ONSTACK`, the stack is not disabled, and the thread is not on it; then `sp = ss_sp + ss_size`.

3. The FPU image: `fpstate = (sp - (fpu_size + 4)) & !63`, where `fpu_size` is the guest's user XSAVE size.

4. `frame = ((fpstate - 440) & !15) - 8`. Each subtraction that would pass below 0 fails the frame.

5. A frame on or entering the alternate stack whose address is not on it (`ss_sp < frame`, `frame - ss_sp <= ss_size`) fails.

6. **A failed frame** ends the process by `SIGSEGV` with a core. No handler catches it.

| Offset | Bytes | Content |
|---|---|---|
| 0 | 8 | Return address: `sa_restorer` |
| 8 | 8 | `uc_flags` = 7 (`UC_FP_XSTATE` 1, `UC_SIGCONTEXT_SS` 2, `UC_STRICT_RESTORE_SS` 4) |
| 16 | 8 | `uc_link` = 0 |
| 24 | 24 | `uc_stack`: `ss_sp` (8 bytes at 24), flags (4 bytes at 32: `SS_ONSTACK` when the interrupted `rsp` is on the alternate stack, else the stored flags), `ss_size` (8 bytes at 40) |
| 48 | 144 | `r8` to `r15`, `rdi`, `rsi`, `rbp`, `rbx`, `rdx`, `rax`, `rcx`, `rsp`, `rip`, `eflags`, 8 bytes each |
| 192 | 8 | `cs`, `gs`, `fs`, `ss`: `0x33 \| 0x2b << 48` |
| 200 | 40 | `err` (200), `trapno` (208), `oldmask` (216, the old mask), `cr2` (224), the `fpstate` pointer (232) |
| 240 | 64 | Reserved, 0 |
| 304 | 8 | `uc_sigmask`: the old mask (the saved mask when set, else the blocked one) |
| 312 | 128 | The siginfo |
| `fpstate` | `fpu_size + 4` | The XSAVE image; at its offset 464 the software frame: `0x46505853` (4 bytes at 464), the extended size `fpu_size + 4` (4 bytes at 468), the feature mask (8 bytes at 472), the size `fpu_size` (4 bytes at 480); then `0x46505845` in the 4 bytes after the image |

The fixed part is 440 bytes (8 + 304 + 128). The FPU part and the frame land at the next enter when the thread has its pages
([platform.md](platform.md#fpu-work-that-lands-at-the-enter)); otherwise the sentry gets the state, writes the image and resets the
state at once. A pending FPU part is made at once before a second frame or before a tracer reads the registers. The handler runs with
`blocked = (old | sa_mask | the signal unless SA_NODEFER) & !(SIGKILL | SIGSTOP)`, `rsp = frame`, `rip` the handler, `rdi` the signal,
`rsi = frame + 312`, `rdx = frame + 8`, `rax = 0`, and `TF`, `DF` and `RF` clear (`rflags & !0x10500`). After the frame, a stack with
`SS_AUTODISARM` is disabled for the thread (`(0, SS_DISABLE, 0)`): it serves this handler alone, and the handler's return restores it
from `uc_stack`.

**`AT_MINSIGSTKSZ`.** The auxiliary vector of each exec holds `AT_MINSIGSTKSZ` (51) with the value that the guest kernel gave the
sentry's own process. The sentry computes no value: its frame has the guest kernel's layout and the guest's XSAVE size. When the
guest kernel names none, the vector holds no such entry. `sigaltstack` checks a new stack against the constant 2,048, not against
this value.

**`rt_sigreturn`**, in order:

1. Clear the restart block.

2. A stack pointer below 8 names no frame: the process ends by `SIGSEGV` with a core.

3. Read the 304-byte context at `rsp` (from the 512-byte argument copy, or a read; a failure ends the process by `SIGSEGV` with a core).

4. Restore the general registers (not the segments, `err`, `trapno`, `oldmask` or `cr2`), the mask (never `SIGKILL` or `SIGSTOP`), and
`rflags = (rflags & 0x250dd5) | 0x202`; keep the FS and GS bases.

5. Set the alternate stack from `uc_stack` with the rules of `sigaltstack` and the restored `rsp`. A refusal is no error: a frame taken
on the stack names a stack that is in use, and the stack stays.

6. Restore the FPU image, or reset it for an image address of 0, at the enter or at once (a failure ends the process by `SIGSEGV` with a
core).

### siginfo

Every form carries the signal at 0, errno at 4 and code at 8.

| Form | Fields |
|---|---|
| I/O (a poll event) | Band (`i64`) at 16, descriptor at 24 |
| A signal with the **timer** mark | Timer ID at 16, overrun at 20, value at 24. The code is `SI_TIMER` (-2). An info that a process or a tracer wrote with that code is never a timer's: it shows its words as written |
| `SIGSEGV`, `SIGBUS`, `SIGILL`, `SIGFPE`, `SIGTRAP` with a code above 0 | Address at 16 |
| `SIGSYS` with `SYS_SECCOMP` (1) | The call's address at 16; `nr \| AUDIT_ARCH_X86_64 << 32` at 24; errno is the filter's data |
| `SIGCHLD` | PID at 16, uid at 20, status (`i32`) at 24, user and system time at 32 and 40 (always 0) |
| Otherwise | PID at 16, uid at 20, value (`i64`) at 24 |

### Defaults and faults

| Default | Signals |
|---|---|
| Ignore | `SIGCHLD`, `SIGURG`, `SIGWINCH` |
| Continue | `SIGCONT` |
| Stop | `SIGSTOP`, `SIGTSTP`, `SIGTTIN`, `SIGTTOU` |
| Core | `SIGQUIT`, `SIGILL`, `SIGTRAP`, `SIGABRT`, `SIGBUS`, `SIGFPE`, `SIGSEGV`, `SIGXCPU`, `SIGXFSZ`, `SIGSYS` |
| Terminate | Every other |

A **fault** exit carries the signal the guest kernel was about to force, its trap number, `si_code`, address and error code
([switcher.md](switcher.md#exits)). The siginfo takes the code and the address (errno 0); the frame takes `trapno`, the error code, and
`cr2` = the address for trap 14 only. The sentry forces the signal in this order:

1. Note whether the thread blocks the signal.

2. **A traced thread stops first.** The sentry unblocks the signal and takes the signal-delivery stop ([ptrace](#ptrace)). The tracer
takes the signal away (the thread goes on at its registers), keeps it (step 3), or names another signal. Another signal is queued
for the thread with the **traced** mark, so its delivery stops the tracee no second time. A debugger's breakpoint is such a fault.

3. Read the action once. A default action, an ignored signal, or a signal that was blocked at step 1 ends the process by that signal.

4. Otherwise build the frame. A frame failure ends the process (no handler catches it).

A seccomp filter's `RET_TRAP` forces `SIGSYS` the same way, with no trap number. **An enter that the switcher refuses** because of the
registers: with `rip` in the user half and `rsp` not canonical, the sentry forces `SIGBUS` (code `SI_KERNEL`, address 0, trap 12), as
the first use of that stack faults natively. Any other refusal ends the process by `SIGSEGV`.

**Group stops**: the taker (under the state lock, unless the continue sequence moved or the process is exiting or execing) marks "stop
pending" on every other thread and sets stopping with their count (stopped when there are none), then interrupts them; each counts itself
at its next look, and a thread that ends counts too; the last one sets stopped and tells the parent. A `SIGCONT` between the take and the
arrival cancels the stop. A stopped thread that is not traced waits until the process continues or exits. The first stop of any process
sets a sentry-wide flag "a process stopped", which the orphan rule reads.

### Orphaned process groups

A process group is **orphaned** when no live member has a parent in another group of the member's session. A member that ended and a
child of the sentry's init count for nothing.

| Where | Rule |
|---|---|
| The end of a process, only when the "a process stopped" flag is set (any other sentry pays one load) | Candidate groups: the group of each child that is in another group of the ending process's session, and the process's own group when its parent is in another group of the session. A candidate that is orphaned and has a stopped member gets `SIGHUP` then `SIGCONT` (code `SI_KERNEL`) for every member |
| A background read of a terminal | `SIGTTIN` ignored or blocked, or the group orphaned: `EIO`. Else `SIGTTIN` to the group and a restart |
| A background write of a terminal with `TOSTOP`, and a call that changes the terminal | `SIGTTOU` ignored or blocked: the call goes on. The group orphaned: `EIO`. Else `SIGTTOU` to the group and a restart ([io-and-pseudo-files.md](io-and-pseudo-files.md)) |

The default action of `SIGTSTP`, `SIGTTIN` and `SIGTTOU` stops a member of an orphaned group (a known difference).

### Signal calls

| Call | Checks, in order |
|---|---|
| `rt_sigaction` | A size other than 8 `EINVAL`. Read the new action (32 bytes: handler, flags, restorer, mask; `EFAULT`) **before** the number is checked. A number outside 1 to 64, or a new action for `SIGKILL` or `SIGSTOP`, `EINVAL`. The action keeps only the known flags (`SA_NOCLDSTOP` 1, `SA_NOCLDWAIT` 2, `SA_SIGINFO` 4, `SA_EXPOSE_TAGBITS` 0x800, `SA_RESTORER` 0x04000000, `SA_ONSTACK` 0x08000000, `SA_RESTART` 0x10000000, `SA_NODEFER` 0x40000000, `SA_RESETHAND` 0x80000000), so an unknown flag reads back clear; the mask loses `SIGKILL` and `SIGSTOP`. **An action that ignores the signal** (`SIG_IGN`, or the default of a signal whose default ignores or continues) discards the signal from the process's queue and every thread's, blocked or not. The old action is written after the new one is set, at the thread's return |
| `rt_sigprocmask` | A size other than 8 `EINVAL`; with a set: read it (`EFAULT`), then `how` (0 block, 1 unblock, 2 set; else `EINVAL`); without a set `how` is not checked; `SIGKILL` and `SIGSTOP` removed; the old mask is written after the change, at the thread's return |
| `rt_sigpending` | A size above 8 `EINVAL`; writes `size` bytes of `(thread \| process pending) & blocked` |
| `rt_sigtimedwait` | Size 8 (`EINVAL`); the set (`EFAULT`), less `SIGKILL` and `SIGSTOP`; the 16-byte timeout when given (`EFAULT`): a negative second or a nanosecond outside 0 to 999,999,999 `EINVAL`. The set and the timeout come from the argument copy ([platform.md](platform.md#argument-copies)). Marks the waited set before the first look; takes the thread's queue, then the process's; a timeout of 0 looks once, another one sleeps the slack when its end passed before a sleep ([Time](#time)); a timeout `EAGAIN`; an interrupt `ERESTARTNOHAND` (Linux answers `EINTR`); the info is written after the take |
| `rt_sigsuspend` | Size 8 (`EINVAL`); the set (`EFAULT`); saves the mask, waits for a signal the new mask lets through, and answers `ERESTARTNOHAND`. `pause` saves no mask |
| `sigaltstack` | Read the new stack (24 bytes) first (`EFAULT`). With a new stack: the thread runs on its alternate stack now (the rule of the frame's step 2, at the call's `rsp`) `EPERM`; a mode (the flags without `SS_AUTODISARM`) other than 0, `SS_ONSTACK` (1) and `SS_DISABLE` (2) `EINVAL`; `SS_DISABLE` stores `(0, flags, 0)`; a size below 2,048 `ENOMEM`; else the stack keeps its flags, `SS_AUTODISARM` among them. The old stack is written last, at the thread's return, and not at all after a refusal: its flags are `SS_DISABLE` for size 0, `SS_ONSTACK` when the thread is on it, else 0, with the stored `SS_AUTODISARM` |
| `signalfd`, `signalfd4` | Size 8, and flags within `SFD_CLOEXEC` and `SFD_NONBLOCK` (`EINVAL`); the mask (`EFAULT`), less `SIGKILL` and `SIGSTOP`. A descriptor other than -1: `EBADF`, not a signalfd `EINVAL`; the signalfd takes the new mask, and its mirror is set when a signal of the new mask waits for the thread, the process or any thread of it. A new file holds an eventfd mirror, set at creation when a signal of the mask is pending, and opens read-write |
| A signalfd read | A buffer below 128 bytes `EINVAL`; takes **one** record (the caller's queue, then the process's); nothing pending: `EAGAIN` when non-blocking, else a wait until the thread's or the process's pending set meets the mask, which an interrupt ends with `ERESTARTSYS`. After a take, and before the `EAGAIN`, a reader of the process that made the signalfd settles the mirror: drain it when nothing of the mask waits for the process or any of its threads, look again, and set it back when a send crossed the drain. A reader of another process leaves the mirror set |

Evidence (sandbox-lab): historical measurement, switcher revision 30, one lab guest, shared host. `rt_sigtimedwait` with no wait takes 839 ns with
its set and timeout from the argument copy, 1,337 ns with two read requests, 154 ns natively (M-180). One request that reads the
application's memory costs about 300 ns (M-182); this is why small arguments come from the copy and answers land at the return
([platform.md](platform.md#results-that-land-at-the-enter)).

**The signalfd record** is 128 bytes; the fields a kind does not fill are 0.

| Offset | Field | Filled for |
|---|---|---|
| 0, 4, 8 | `ssi_signo` (`u32`), `ssi_errno`, `ssi_code` | Every signal |
| 12, 16 | `ssi_pid`, `ssi_uid` | A child's `SIGCHLD` (code above 0); every signal no other row names |
| 20, 28 | `ssi_fd`, `ssi_band` (`u32`) | An I/O event |
| 24, 32 | `ssi_tid` (the timer ID), `ssi_overrun` | A timer's signal (no sender) |
| 40 | `ssi_status` (`i32`) | A child's `SIGCHLD` |
| 44, 48 | `ssi_int` (`i32`), `ssi_ptr` (`u64`): the value | A timer's signal; every signal no other row names |
| 56, 64 | `ssi_utime`, `ssi_stime` | A child's `SIGCHLD` (always 0) |
| 72 | `ssi_addr` | `SIGSEGV`, `SIGBUS`, `SIGILL`, `SIGFPE`, `SIGTRAP` with a code above 0 |
| 84, 88, 96 | `ssi_syscall` (`i32`), `ssi_call_addr` (`u64`), `ssi_arch` (`u32`) | `SIGSYS` with `SYS_SECCOMP` |

## ptrace

ptrace runs only between the sentry's own threads; the guest kernel's `ptrace` is refused by the sentry's filter. The trace bits live in
the thread's work word (traced `0x100`, syscall stops `0x200`, `SYSEMU` `0x400`, interrupt `0x800`), so a thread nobody traces pays one
load. Attaching sets the bits and kicks the tracee out of its address space; while any bit is set the switcher's answers are withdrawn
([platform.md](platform.md#published-answers)), no call is carried, and a result that would land at the return is written at once, so
the tracer reads it at the exit stop.

A trace holds the tracer (weak), its process, "seized", the options, **the tracer's credentials when the trace began** (user
namespace, effective uid, effective capabilities), the current stop (kind, code, siginfo, a copy of the registers, the original `rax`,
the XSAVE image, what the tracer changed, reported), the resume (run with a signal, detach with a signal, listen), the event message,
the group sequence, "listening", the exit status and "held". A stopped tracee's sentry thread waits holding the copy; the tracer reads
and changes the copy, and the tracee takes the changes when it resumes.

**Checks first**: the tracee must exist and be traced by the **calling thread** and not have ended, else `ESRCH`, except for `TRACEME`,
`ATTACH` and `SEIZE`; every request but `KILL` and `INTERRUPT` needs a stop with no resume yet (`ESRCH`).

| Request | Rule |
|---|---|
| `PTRACE_TRACEME` (0) | Already traced, or the parent is gone, the sentry's init, a zombie or exiting: `EPERM`. The tracer is the parent's creator thread, else its first thread (none `EPERM`). The tracer's thread must be in the child's user namespace with the child's permitted set within its own, or hold `CAP_SYS_PTRACE` over the child's namespace (`EPERM`). No check of dumpability. A tracer thread whose end released its traces links nothing, and the call answers 0: the caller runs on untraced |
| `PTRACE_ATTACH` (16), `PTRACE_SEIZE` (0x4206) | `SEIZE` with an address, or options that do not fit 32 bits or lie outside `0x1000ff`, `EIO`. No such thread `ESRCH`. Own process `EPERM`. **Under the target's credential guard**: a zombie or exiting target `EPERM`; no attach right against the thread's credentials `EPERM`; traced already `EPERM`; record the trace with the caller's credentials. Then set the traced bit; a target that was ended in its place undoes the attach (`EPERM`). Kick the target and add it to the caller's process's tracee list. `ATTACH` queues `SIGSTOP` (`SI_KERNEL`) for the thread; both interrupt it |
| The attach right | Own process; else `CAP_SYS_PTRACE` in the target's user namespace, or the target's real, effective and saved uid all equal the caller's real uid and its three gids the caller's real gid; an undumpable target needs the capability over its memory's user namespace; finally the same user namespace with the target's permitted set within the caller's, or the capability. No Yama: `PR_SET_PTRACER` answers `EINVAL` |
| The read right | **With real IDs** (`get_robust_list`, `setns` by a pidfd): the same rule as the attach right, against the credentials of the thread the call names; the guest has no security module, so Linux's read and attach modes decide alike. **With filesystem IDs** (the files of `/proc/<pid>` that [io-and-pseudo-files.md](io-and-pseudo-files.md#proc) lists, `mem` among them, at their lookup): own process; else `CAP_SYS_PTRACE` over the target's user namespace, or the caller's filesystem uid equal to the target's real, effective and saved uid and its filesystem gid equal to the target's three gids, the target being the process's first thread's credentials; an undumpable target needs the capability over its memory's user namespace; finally the same user namespace with the target's permitted set within the caller's **effective** set, or the capability |
| `PEEKTEXT` (1), `PEEKDATA` (2), `POKETEXT` (4), `POKEDATA` (5) | 8 bytes through the tracee's address space; a peek writes the word at the tracer's address in `data` and answers 0. **The access asks the trace's credentials**: an undumpable target needs the tracer's recorded credentials to hold `CAP_SYS_PTRACE` over the user namespace of the target's memory **as it is at this access**, else `EIO`; a fault `EIO`. **A poke keeps the application's protection**, so a write into read-only text answers `EIO` |
| `PEEKUSR` (3) | An unaligned offset or one at 912 or above `EIO`; below 216 the registers; other offsets read 0; the word is written at `data` |
| `POKEUSR` (6) | An unaligned offset or one at 912 or above `EIO`; below 216 a register with the checks of `SETREGS`. Past the registers only a debug register (offsets 848 to 904, but DR4 and DR5 at 880 and 888) takes a word, and only 0; anything else `EIO` |
| `GETREGS` (12), `SETREGS` (13) | 216 bytes: `r15 r14 r13 r12 rbp rbx r11 r10 r9 r8 rax rcx rdx rsi rdi orig_rax rip cs eflags rsp ss fs_base gs_base ds es fs gs`. A set: `cs` must be `0x33` and `ss` `0x2b`, `eflags` merges under `0x50dd5`, the bases must lie below the top of user space (`2^47 - 4096`), `ds`, `es`, `fs`, `gs` must be 0. A bad word answers `EIO` and the set changes nothing |
| `GETFPREGS` (14), `SETFPREGS` (15) | The first 512 bytes of the image (zeros with none). A set: a shorter image `EIO`; an MXCSR (bytes 24 to 28) with a bit outside the CPU's mask (bytes 28 to 32 of the tracee's own image, `0xffbf` when 0) `EINVAL`; then the XSAVE header marks x87 and SSE in use (bits 0 and 1 of the word at 512) |
| `GETREGSET` (0x4204), `SETREGSET` (0x4205) | Read the base and the length of the `iovec` at `data` (`EFAULT`). The type is the low 32 bits of `addr`: `NT_PRSTATUS` 1 (216 bytes), `NT_PRFPREG` 2 (512), `NT_X86_XSTATE` 0x202 (the whole image); another type `EINVAL`; a length not a multiple of 8, or an empty image, `EINVAL`. Each moves the smaller of the two lengths. A set of `NT_PRSTATUS` sets the words it holds, in order, with the checks of `SETREGS`. A set of `NT_PRFPREG` with a length other than 512 `EINVAL`; of `NT_X86_XSTATE` with a length other than the image's `EFAULT`, and its header (64 bytes at 512) must name no feature outside the host's, hold 0 in its second word and its last 48 bytes, and carry a valid MXCSR when it names SSE or AVX state (`EINVAL`). The moved length is written back |
| `CONT` (7), `SYSCALL` (24), `SYSEMU` (31) | A signal above 64 `EIO`; sets the stop bits and resumes with the signal |
| `SINGLESTEP` (9), `SYSEMU_SINGLESTEP` (32) | `EIO` (the owner's decision: no single-step) |
| `KILL` (8) | Queues `SIGKILL` for the thread; no stop needed |
| `DETACH` (17) | A signal above 64 `EIO`; leaves the tracer's list, clears the bits, resumes with the signal |
| `INTERRUPT` (0x4207), `LISTEN` (0x4208) | `INTERRUPT` on a seized tracee sets the interrupt bit and interrupts it (else `EIO`); `LISTEN` on a seized tracee in a group stop with `EVENT_STOP` (else `EIO`) |
| `SETOPTIONS` (0x4200) | A value that does not fit 32 bits, or bits outside `0x1000ff`, `EINVAL` (`PTRACE_O_SUSPEND_SECCOMP` refused); `EXITKILL` and the event options |
| `GETEVENTMSG` (0x4201), `GETSIGINFO` (0x4202), `SETSIGINFO` (0x4203) | The message as `u64`. Siginfo `EINVAL` when the stop has none (a group stop not seized); a get translates the PID for the tracer when the code is 0 or below. A set reads 128 bytes (signal, errno, code, then the fields of the signal's kind); the result is never a timer's signal |
| `GETSIGMASK` (0x420a), `SETSIGMASK` (0x420b) | A size (`addr`) other than 8 `EINVAL`; the tracee's blocked mask; a set strips `SIGKILL` and `SIGSTOP` |
| `GET_SYSCALL_INFO` (0x420e) | `op` (1 byte at 0), the architecture `0xc000003e` (at 4), `ip` (8), `sp` (16); at entry (op 1) the number and 6 arguments from 24 (80 bytes); at exit (op 2) the value at 24 and an error flag at 32 (33 bytes); at a seccomp stop (op 3) the entry fields and the filter's data at 80 (84 bytes); otherwise op 0 (24 bytes); copies the smaller size and answers the full one |
| `ARCH_PRCTL` (30) | The code is in `data`: `ARCH_GET_FS` 0x1003 and `ARCH_GET_GS` 0x1004 write the base at `addr`; `ARCH_SET_FS` 0x1002 and `ARCH_SET_GS` 0x1001 take `addr` below the top of user space (else `EPERM`); another code `EINVAL` |
| Any other | `EIO` |

**Stops**: take a copy of the FPU state (after settling a pending FPU part), install the stop, tell the tracer (`SIGCHLD` with
`CLD_TRAPPED`, unless it ignores `SIGCHLD` or set `SA_NOCLDSTOP`) and wake its waiters, then wait until the trace ends or a resume comes;
an interrupt ends the wait only for a pending `SIGKILL`, the process's end, or an exec of another thread of the process (only `SIGKILL`
and that exec at the exit stop). Then apply the tracer's changes. The wait status is `0x7f | code << 8`.

| Stop | Code | siginfo |
|---|---|---|
| Signal delivery (every taken signal but `SIGKILL`, and every fault) | The signal | The signal's own |
| Group, not seized | The stop signal | None |
| Group, seized | `signal \| 128 << 8` | A trap info |
| Syscall entry and exit | `SIGTRAP \| 0x80` with `TRACESYSGOOD`, else `SIGTRAP` | A trap info |
| Event n | `SIGTRAP \| n << 8` | A trap info |
| `EVENT_STOP` (an interrupt, the end of a listen, a new seized child) | `SIGTRAP \| 128 << 8`, or the stop's signal while stopped | A trap info |

A trap info is `SIGTRAP` with the stop's code, the tracee's thread ID and its uid. At a signal-delivery stop, a resume with signal 0
delivers nothing; another signal is delivered as `SI_USER` from the tracer; the tracer's `SETSIGINFO` is used otherwise; a signal now
blocked is queued again; a tracer that went delivers the original. At the entry stop `rax` is `-ENOSYS`; a pending `SIGKILL` ends the
call; `SYSEMU`, or an original `rax` of -1, skips the call, whose result is the `rax` the tracer left. A call that an original `rax`
of -1 skipped still takes its exit stop while syscall stops are on; a `SYSEMU` call takes none. Otherwise the original `rax` is the
call that runs. The exit stop comes at the finish of a call. A resume of a syscall stop with a signal sends that signal to the thread. A call a seccomp
filter decided takes **no** exit stop.

| Event | Option | When | Message |
|---|---|---|---|
| `FORK` 1 | `TRACEFORK` | A clone with exit signal `SIGCHLD` and no `CLONE_VFORK` | The child's ID as the tracer sees it |
| `VFORK` 2 | `TRACEVFORK` | `CLONE_VFORK` | The child's ID |
| `CLONE` 3 | `TRACECLONE` | Another exit signal | The child's ID |
| `EXEC` 4 | `TRACEEXEC` | An exec, after the new image stands, its POSIX timers ended and a `vfork` parent released | The old thread ID |
| `VFORK_DONE` 5 | `TRACEVFORKDONE` | The vfork child released its parent | The child's ID |
| `EXIT` 6 | `TRACEEXIT` | A thread's end (not one made in the thread's place) | The wait status |
| `SECCOMP` 7 | `TRACESECCOMP` | A filter's `RET_TRACE` | The filter's data |

**A new child's trace.** A traced creator gives the child a trace when the matching option is set or the clone has `CLONE_PTRACE`,
unless `CLONE_UNTRACED`. The child's trace copies "seized", the options and the tracer's recorded credentials. A seized child gets an
interrupt, another child a queued `SIGSTOP` (`SI_KERNEL`). The creator stops at the event only when the option is set.

**Exec.** An exec without `TRACEEXEC` by a tracee that is not seized queues `SIGTRAP` (`SI_KERNEL`). **An exec decides its credentials
under the credential guard**, after its other threads ended, and commits them, the dump flag and the address space before it lets the
guard go. An attach and `process_vm_readv` or `process_vm_writev` take the same guard over their check, so a check sees the old image
or the new one, never a mix. No holder waits for anything while it holds the guard. The exec is **unsafe** when the thread is traced
and the tracer's recorded credentials do not hold `CAP_SYS_PTRACE` over the process's user namespace. An unsafe exec that would change
an ID or gain a capability keeps its capabilities within the old ones, and its effective IDs go back to the real ones unless the old
credentials hold `CAP_SETUID` and `no_new_privs` is clear ([memory-and-processes.md](memory-and-processes.md#exec)).

**The tracer's end** (also when the tracer is ended in its place). Under the lock of the tracer process's tracee list:

1. Mark the tracer thread "traces released". Every link of a trace takes this lock and reads the mark, so **no trace takes the thread
as its tracer after the release**: a `TRACEME` answers 0 untraced, and a clone of a tracee makes an untraced child. A trace linked
after the release waits for a tracer that never comes, and only `SIGKILL` ends its stop.

2. Take the thread's tracees off the list. For each: a tracee in a **reported** signal-delivery stop with no resume is detached with
its signal dropped; any other trace ends at once and keeps its signal. `EXITKILL` sends `SIGKILL`. A traced zombie that the trace
held is released to its parent. Clear the trace bits and wake the tracee.

**Traced ends and their bound.**

| Tracee | Rule |
|---|---|
| A thread other than the first | Its trace keeps the exit status for the tracer's wait. The thread holds no ID of the table. It counts as **held**: the IDs in use plus the held threads are bounded at 65,536, and a clone past the bound answers `EAGAIN`. So a tracer that never waits holds no more than the bound. The count falls when the trace ends (the tracer's wait reaps it, or the tracer ends) |
| The first thread, replaced by another thread's exec | Its trace ends with no report |
| The first thread, at the process's end | A tracer in another process than the parent hears first (`SIGCHLD` with the exit code). The process is marked "held for tracer"; the parent hears when the tracer's wait reaps it or the tracer ends. The mark is set first; then, under the tracer's list lock and the trace's lock, the sentry checks that the tracer still lists the thread and records the exit. Not listed: the mark is cleared and the parent hears at once. A parent that traces its child hears as a parent |

A tracer's wait reports its tracees from the process's tracee list: `__WNOTHREAD` keeps only the calling thread's; an ended tracee needs
`WEXITED`; a stop is reported once (not marked with `WNOWAIT`).

`process_vm_readv` and `process_vm_writev`, in order: flags, or more than 1,024 local vectors, `EINVAL`; the local vectors as `readv`
reads them (a length below 0 `EINVAL` once every entry is read; a range past user space `EFAULT`, an empty one too; the total cut at
`MAX_RW_COUNT`); an empty local transfer answers 0; more than 1,024 remote vectors `EINVAL`; the remote vectors (a length below 0
`EINVAL`; no range is checked, a bad one faults at its piece); an empty remote transfer answers 0; the target by process or thread ID
(`ESRCH`, also for a zombie); under the target's credential guard the attach right (`EPERM`) and the address space. The copy walks both
lists at once in pieces of at most 4,096 bytes, none across a page of either side, to the first fault; a `SIGKILL` pending for the
caller ends it between two pieces; nothing moved answers `EFAULT`, or `ESRCH` when the target ended. No allocation follows a length the
application gives: a call holds its two lists of vectors and one 4,096-byte buffer, at most 36 KiB (issue 0211).

## Time

| Clock | `clock_gettime` | `timer_create` | `clock_nanosleep` |
|---|---|---|---|
| `CLOCK_REALTIME` (0) | The guest's | A guest timer | Relative: a monotonic wait. Absolute: converted to a monotonic deadline once |
| `CLOCK_MONOTONIC` (1) | The guest's | A guest timer | As is |
| `CLOCK_PROCESS_CPUTIME_ID` (2) | The sentry's sum ([architecture.md](architecture.md#accounting)) | A CPU timer on the tick | Relative: a loop on the process clock. Absolute: waits until the process clock reaches it |
| `CLOCK_THREAD_CPUTIME_ID` (3) | The calling sentry thread's clock less its reuse base | A guest timer; **stops thread reuse** | `EOPNOTSUPP` |
| `MONOTONIC_RAW`, `REALTIME_COARSE`, `MONOTONIC_COARSE` (4 to 6) | The guest's | `EOPNOTSUPP` | `EOPNOTSUPP` (these clocks have no sleep in Linux) |
| `CLOCK_BOOTTIME` (7), `CLOCK_TAI` (11) | The guest's | A guest timer | Absolute: converted to a monotonic deadline once |
| `REALTIME_ALARM`, `BOOTTIME_ALARM` (8, 9) | The guest's | A guest timer (the guest decides the right) | As their base clocks, after the alarm checks (below) |
| 10, 12 and up | `EINVAL` | `EINVAL` | `EINVAL` |
| A process CPU clock (negative) | Any process the caller can name; by descriptor `EINVAL`; profiling (user + system), virtual (user), scheduling (runtime: by pid or ID 0, the same sum as `CLOCK_PROCESS_CPUTIME_ID`, as Linux's `clock_getcpuclockid` clock) | The caller's own process only, else `EINVAL` | A sleep on that clock; a clock that names no process `EINVAL`; by descriptor `EOPNOTSUPP` |
| A thread CPU clock (negative, bit 2) | Threads of the caller's process only, else `EINVAL` | Threads of the caller's process only (`EINVAL`): ID 0 is the caller's sentry thread, another thread's clock becomes its sentry thread's clock (a thread that has none yet `EINVAL`); stops thread reuse | The calling thread's own clock `EINVAL` (it does not move while the thread sleeps); another thread of the process: a sleep on that clock; a thread outside the process `EINVAL` |

A negative clock ID encodes `!(id) << 3 | bits`: the low two bits are the kind (0 profiling, 1 virtual, 2 scheduling, 3 a clock by
descriptor), bit 2 marks a thread's clock, and ID 0 means the caller. Kind 3 with bit 2 names no clock: its read answers `EINVAL`.
A clock ID is the argument's low 32 bits, as Linux's `clockid_t`: the upper half, zero-extended, sign-extended or anything else, is
ignored.

`clock_nanosleep` checks its clock as Linux does and converts an absolute value on a wall or boot clock (`CLOCK_REALTIME`, `CLOCK_TAI`,
`CLOCK_BOOTTIME` and the alarm clocks; a CPU clock's absolute value waits on that clock, as the table says) to a monotonic
deadline once, so an absolute `CLOCK_TAI` or `CLOCK_BOOTTIME` sleep ends when it should. `clock_getres` of a CPU clock answers 1 ns. The application has the guest
kernel's vDSO ([platform.md](platform.md#the-spare-space-and-the-vdso-place)): its clock reads never exit. `gettimeofday` answers the real
time with a zero time zone; `time` the seconds. `settimeofday` and `clock_settime` answer `EPERM`.

**`clock_nanosleep`, in order:**

1. The clock exists and can sleep, **before the time is read**: a negative ID whose low three bits are 3 `EOPNOTSUPP`; any other
negative ID passes; 3 to 6 `EOPNOTSUPP`; 10 `EINVAL`; 0, 1, 2, 7, 8, 9 and 11 pass; 12 and up `EINVAL`.

2. Read the 16-byte time (`EFAULT`); a negative second or a nanosecond outside 0 to 999,999,999 `EINVAL`.

3. The clock's own checks. An alarm clock: `EOPNOTSUPP` where the guest answers no resolution for it (no real-time clock device);
flags other than `TIMER_ABSTIME` `EINVAL`; no `CAP_WAKE_ALARM` `EPERM`; then it measures as its base clock. A negative ID: the
calling thread's own CPU clock `EINVAL`; a clock whose read fails `EINVAL`.

4. A relative sleep waits `now + value` on the monotonic clock. An absolute one on the monotonic clock uses the value; on another
clock the deadline is `now + (value - that clock's time)`, computed once: a later change of the clock does not move it.

5. A sleep on a CPU clock loops: read the clock; at or past its end answer 0; else wait the remaining amount of wall time and read
again. So it never ends early; a process whose threads run at once sleeps longer than natively. A relative one waits each piece
as a relative monotonic sleep: an interrupt answers `ERESTART_RESTARTBLOCK` with that piece's deadline, so its restart waits the
rest of that piece by the wall clock and reads the CPU clock no more. An absolute one restarts as itself (`ERESTARTNOHAND`).

**`adjtimex` and `clock_adjtime`.** `clock_adjtime` of `CLOCK_REALTIME` is `adjtimex`; clocks 1 to 11 but 10 answer `EOPNOTSUPP`,
others `EINVAL`. `adjtimex` reads the 208-byte record (`EFAULT`). With `ADJ_ADJTIME` (0x8000) set: without `ADJ_OFFSET_SINGLESHOT`
(0x0001) `EINVAL`; a read needs `ADJ_OFFSET_READONLY` (0x2000). Without it a read is modes 0. Any other mode answers `EPERM` (no
process holds `CAP_SYS_TIME`). A read asks the guest with the sentry's own copy of the record, writes it back and answers the
guest's clock state.

**Sleeps**: a timespec with a negative second or a nanosecond outside 0 to 999,999,999 `EINVAL`. A wait with a deadline gives the
thread's timer slack (50 us by default; a clone inherits the calling thread's slack as its slack and its default) to its sentry
thread, only when it differs from the slack that thread holds. An interrupted relative sleep writes the time left (when not zero) and
answers `ERESTART_RESTARTBLOCK`; with no time left it answers 0; an interrupted absolute sleep `ERESTARTNOHAND`. `nanosleep` is a
relative monotonic sleep.

**A timed wait whose end has passed sleeps for the slack.** Linux arms the timer of most timed waits with a range: the end, then the
end plus the thread's slack, and the interrupt comes at the second. So a wait whose end has passed before it sleeps still sleeps until
the end plus the slack and gives its CPU up; one whose end plus slack has passed too sleeps no time. Programs count on it: a loop of
`nanosleep(0)`, Python's `time.sleep(0)` (an absolute `clock_nanosleep` to now) or a JVM's `parkNanos(100)` lets another thread run.
The sentry's wait keeps this rule, for the waits whose Linux call arms the slack:

| Wait | Sleeps the slack when its end has passed |
|---|---|
| `nanosleep`, `clock_nanosleep` on a wall, monotonic or boot clock, relative or absolute | Yes, a timeout of 0 too |
| `FUTEX_WAIT`, `FUTEX_WAIT_BITSET` with a timeout ([Futexes](#futexes)) | Yes, a timeout of 0 too |
| `semtimedop` with a timeout ([network-and-ipc.md](network-and-ipc.md#semaphores)) | Yes, a timeout of 0 too |
| `poll`, `ppoll`, `select`, `pselect6`, `rt_sigtimedwait`, `io_getevents`, `io_pgetevents` | Only with a timeout other than 0: a timeout of 0 looks once and never sleeps |
| The `epoll` waits, `mq_timedsend`, `mq_timedreceive`, the PI futex locks, a socket's `SO_RCVTIMEO` and `SO_SNDTIMEO`, every retry of the sentry's own | No: their Linux calls arm no slack, and the wait ends at its first look past its end |
| A sleep on a CPU clock | No: it reads the clock first and answers 0 at once when the clock is at or past the end |

The wait's loop, for a wait of the first four rows: at each look, while the end has not passed, the thread sleeps the time left and
marks the wait **timed**. Where the end has passed, the wait is not timed yet, and the end plus the thread's slack has not passed, the
thread marks it timed and sleeps once in the guest kernel for **1 ns**: the guest kernel stretches that sleep by the slack that the
sentry thread holds, which is the tenant thread's own. A later look past the end ends the wait (`ETIMEDOUT`, `EAGAIN` or 0, as the
call answers a timeout). A wake during the slack ends the sleep, and a futex wait then answers 0. A signal ends it as an interrupt
ends any wait: a relative sleep with no time left answers 0, a futex wait its restart code ([Futexes](#futexes)). A wait that
slept its time left is timed by that sleep and takes no second slack. A wait whose end has not passed pays one store of the mark
more. The rule changes no answer, only when it comes: a wait never sleeps past its end plus one slack for it, and with a slack of
1 ns (`PR_SET_TIMERSLACK`) the end plus the slack has passed by the first look, so the wait takes no sleep, as natively.

Evidence (sandbox-lab): historical measurement, switcher revision 30, one guest of 4 vCPUs: each such case took 54 to 56 us and
left a busy thread on the same CPU 0.76 to 0.89 of it, against native's 53 us and 0.89 to 0.90; before the rule 0.75 to 1.7 us and
0.51, a whole CPU for a loop of `nanosleep(0)` (M-268). A futex wait keeps 0.76 to 0.86 where native keeps 0.90: its waiter looked
for 3 us before it slept (step 4 of the wait, 5 us since).

### POSIX timers

`timer_create`, in order:

1. Read the whole 64-byte `sigevent` when one is given (`EFAULT`): value (8 bytes at 0), signal (at 8), notification (at 12), thread ID
(at 16).

2. The clock (the table above): `EINVAL` or `EOPNOTSUPP`. A thread CPU clock of another thread of the process becomes the CPU clock of
that thread's sentry thread.

3. **Charge the timer to the caller's real uid** ([The timer quota](#the-timer-quota)): `EAGAIN` at the limit. Any later failure
gives the charge back.

4. Notification `SIGEV_SIGNAL` (0), `SIGEV_NONE` (1) and `SIGEV_THREAD` (2, as a signal) target the process; `SIGEV_THREAD_ID` (4)
must name a thread of the caller's process; others `EINVAL`. Without `SIGEV_NONE` the signal must be 1 to 64 (`EINVAL`). No
`sigevent` means `SIGALRM` with the timer ID as value.

5. Ask for the watcher before taking the process's timers ([platform.md](platform.md#the-asynchronous-event-watcher)).

6. At most 4,096 timers a process (`EAGAIN`); the ID is the next free one from 0, wrapping at `INT_MAX`.

7. A guest timer gets a watcher key (from 1; key 0 is the tick) and signals the watcher (signal 61, `SIGEV_THREAD_ID`); a `SIGEV_NONE`
timer is a guest timer with no notification. A CPU timer is run by the tick.

8. A fault writing the ID drops the timer (`EFAULT`).

| Call | Checks, in order |
|---|---|
| `timer_settime` | No new value `EINVAL`; read 32 bytes (`EFAULT`); the interval and the value are valid times (`EINVAL`), **before the timer is looked up**, so an invalid time never reaches the guest; an unknown ID `EINVAL`. A guest timer passes `TIMER_ABSTIME` alone of the flags; an absolute thread-clock time is shifted by the reuse base. A CPU timer: the base is the **process's** CPU time of the timer's kind; value 0 disarms; an absolute value is at least 1; a relative one is the base plus the value; an armed timer puts the process on the tick. The old setting is written when asked |
| `timer_gettime` | An unknown ID `EINVAL`; a CPU timer answers the time left (at least 1 ns while armed) and the interval |
| `timer_getoverrun` | An unknown ID `EINVAL`; the overrun that the last taken signal reported |
| `timer_delete` | An unknown ID `EINVAL`; the timer's end deletes the guest timer, forgets the watcher key and gives the charge back |

**Firing**: if the timer's signal is still queued, the overrun grows by the missed expirations plus 1; otherwise the overrun is the
missed count and the signal queues with the **timer** mark. The take puts the overrun in the siginfo, resets it, and keeps it for
`timer_getoverrun`, under the queue's lock. A timer whose target thread ended fires nothing. Exec drops POSIX timers and keeps the
three itimers; the process's end drops all.

**A CPU timer's expiry** at clock time `now`: nothing while disarmed or `now < next`. A one-shot timer disarms and reports 0 missed.
A periodic one reports `missed = (now - next) / interval` (at most `INT_MAX`) and sets `next += (missed + 1) * interval` with saturating
arithmetic: an interval past the clock's end fires once and never again, where a wrapped sum fired at every tick.

**itimers and `alarm`**: `ITIMER_REAL` (0) is a guest monotonic timer made at the first arming, sending `SIGALRM` (`SI_KERNEL`); it is
not charged to the quota. `ITIMER_VIRTUAL` (1) and `ITIMER_PROF` (2) run on the tick.

| Call | Checks, in order |
|---|---|
| `setitimer` | With a new value: read 32 bytes (`EFAULT`); the value, then the interval: a negative second or a microsecond outside 0 to 999,999 `EINVAL`. **Then** the kind: another `which` `EINVAL`. No new value disarms. A disarm of an `ITIMER_REAL` that was never made answers zeros and makes no timer. The old setting is written in microseconds |
| `getitimer` | Another `which` `EINVAL`; `ITIMER_REAL` never made answers zeros |
| `alarm` | Takes the whole unsigned 32-bit count of seconds; answers the old value rounded up when it has under a second left, or a remainder of half a second or more |

### The timer quota

Each POSIX timer and each `ITIMER_REAL` is a real timer of the guest kernel, which the guest kernel counts against the sentry's one
user and the sentry's own `RLIMIT_SIGPENDING`. That limit bounds no tenant user by itself. The rule:

1. The sentry keeps one count of POSIX timers for each uid, shared by every user namespace; a user with no timer has no entry.

2. `timer_create` compares the caller's count with the soft `RLIMIT_SIGPENDING` of the **caller's process** and answers `EAGAIN` at
the limit. The timer's end gives the charge back.

3. At its start the sentry raises its own soft `RLIMIT_SIGPENDING` to its hard one. This needs no privilege.

4. **The sentry takes no privilege to raise the hard limit** (the owner's decision). All users of a sandbox share the sentry's hard
limit for every POSIX timer, every `ITIMER_REAL`, the tick's timer and the signal of asynchronous I/O.

What this leaves: a user that makes timers up to its own limit can fill the shared budget. Then another user's `timer_create`, first
`alarm` or first `setitimer(ITIMER_REAL)` answers `EAGAIN` (Linux's `alarm` never fails), and a watcher that has not started can
fail to start. Nothing of this leaves the sandbox or ends the sentry.

### The CPU tick

One guest monotonic timer of the watcher with key 0, period 4 ms, armed at the first watch and disarmed when no process is watched. A
process is watched while it has a CPU POSIX timer, a CPU itimer, or a finite `RLIMIT_CPU` soft limit (set by `setrlimit`, or inherited at
fork). At each tick, for each watched process:

1. A zombie leaves the watch.

2. A process none of whose threads is in its application at the tick fires nothing, as the kernel's tick looks only at the task it
interrupts: a process blocked in a call hears of its time once it runs. Read its usage. A process that did not run since the last
tick fires nothing (the first tick only records).

3. Each armed timer that expired fires with its missed count: virtual on user time (`SIGVTALRM`), profiling on user plus system time
(`SIGPROF`), a POSIX CPU timer on its kind (the scheduling time is read only when a timer of that kind exists).

4. `RLIMIT_CPU`: at the hard limit `SIGKILL`; at the soft limit `SIGXCPU`, and the soft limit rises by one second while below the hard.

The CPU signals use `SI_KERNEL` and go round-robin to a running thread that does not block them, else to the process; `SIGKILL` goes to the
process. **Thread reuse stops** only for a timer on a thread CPU clock ([platform.md](platform.md#thread-reuse)).

### Usage

| Call | Rule |
|---|---|
| `times` | Writes four 8-byte counts of ticks (100 a second): the process's user and system time, then those of its waited children; no buffer writes nothing; answers the monotonic time in ticks |
| `getrusage` | `RUSAGE_SELF` (0): the process; `RUSAGE_CHILDREN` (-1): the waited children; `RUSAGE_THREAD` (1): **one** read of the calling thread's own usage and the process's most memory, with no read of another thread; another value `EINVAL`. The 144-byte record holds the user time (a `timeval` at 0), the system time (16), the most resident memory in KiB (32) and the voluntary and involuntary context switches (128, 136); the rest is 0. The record lands at the thread's return |
| The process's usage | The sum of its ended threads and, under the state lock, each live thread: the caller from one read of its own usage (which also gives its context switches), each other thread from a read of its sentry thread's CPU clocks. A thread's end adds its time under the same lock, so it counts once. Context switches of other live threads are not read |
| timerfd | The guest's own. `timerfd_create`: flags within `TFD_CLOEXEC` and `TFD_NONBLOCK` (`EINVAL`); the guest kernel checks the clock; the file opens read-write. `timerfd_settime`: read 32 bytes (`EFAULT`); flags outside `TFD_TIMER_ABSTIME` and `TFD_TIMER_CANCEL_ON_SET`, or an invalid time, `EINVAL`, **before** the descriptor is looked up (`EBADF`; not a timerfd `EINVAL`) |

Evidence (sandbox-lab): historical measurement, switcher revision 30, one lab guest, shared host. `getrusage(RUSAGE_THREAD)` takes 1,320 ns with
one read of the caller's usage and its record written at the return, 1,782 ns before, 181 ns natively (M-181).

### CPU time that never goes back

**No read of a thread's or a process's CPU time gives less user time or less system time than the read before.** A read of a
thread's time divides its run time into user and system by the guest's tick counts. A later tick of one kind can take a part of the
other back, and two readers (the thread's own usage, another thread's read of its clocks) divide the run time apart. A program that
subtracts two reads then sees a negative step.

Each thread keeps its last answer `(last_user, last_sys)` under a lock of its own. A read gives `(user, sys)`; the adjust rule:

1. `run = user + sys`.

2. If `last_user + last_sys >= run`, answer the last answer.

3. `sys = max(sys, last_sys)`; `user = run - sys`.

4. If `user < last_user`: `user = last_user`; `sys = run - user`.

5. Store `(user, sys)` as the last answer and answer it.

So the system time keeps at least its last value, the user time takes the rest of the run time, and keeps at least its last value in
turn. The sum of an answer is the largest run time that any read of the thread found so far: the run time read, or the last
answer's sum where a read found less (two readers can read in either order). **Every** read of a thread's user or system time passes the rule: the process's usage
(`getrusage`, `times`, `wait4`'s usage, the tick), the thread's files of `/proc`, the virtual and profiling CPU clocks of a thread,
`getrusage(RUSAGE_THREAD)`, and both forms of a thread's end (its own, and the end in a thread's place with the time read at the
claim). A process's time is the sum of its ended threads' final answers and its live threads' answers, so it does not go back either.
The scheduling clock (run time) does not pass the rule: it is monotonic already.

Evidence (sandbox-lab): historical observation, switcher revision 26, one lab guest. Without the rule one case of the Java 21 suite
failed in one final regression: a process CPU load of 1.003 (1 + 1/325) from two reads of `/proc/self/stat`, between which the
system time fell by one tick and the user time rose by one. The case had passed in 38 earlier lab runs. A probe that reads the
process's usage four ways while other threads run and end found reads below an earlier one in each of `ru_utime`, `ru_stime`,
`tms_utime` and the `utime` of `/proc/self/stat` before the rule, and none in 167,258 reads after it (M-183).

## Futexes

| Key | For |
|---|---|
| Private (address space, address) | `FUTEX_PRIVATE_FLAG` |
| Private-shared (address space, address) | A shared operation on private memory, or on an unmapped address (no `EFAULT`), kept apart from private ones |
| Shared file (device, inode, offset) | A shared file mapping |
| Shared anonymous (object, offset) | Shared anonymous memory |

An unaligned address answers `EINVAL`. The address space's identity is the same for every thread ([platform.md](platform.md#the-linux-address-space)).
The table is 64 cache-padded shards of hash maps from key to waiters, and 64 more for PI waiters, made at the first use; the shard of a key
is `(mix * 0x9e3779b97f4a7c15) >> 58`. The mix is `(address >> 2) ^ (space * 0x9e3779b97f4a7c15)` for the two private kinds,
`(offset >> 2) ^ rotl(inode, 24) ^ rotl(device, 48)` for a shared file and `(offset >> 2) ^ rotl(object, 32)` for shared anonymous
memory. A waiter holds its thread, its bitset, a token (woken, parked, its current key) and its counted space. A sentry-wide counter
holds the number of queued PI waiters; while it is 0 a wake pays one load for the PI rule and takes no PI lock.

**A word takes ordinary calls or PI calls, never both.** A wake or a requeue that would reach a PI waiter answers `EINVAL`; so does a
PI lock or unlock of a word whose first waiter is an ordinary one. The two kinds queue apart, and an ordinary waiter counts as ahead of
a PI waiter of the same word.

**Wait** (`FUTEX_WAIT`, `FUTEX_WAIT_BITSET`). A bitset of 0 answers `EINVAL` (`FUTEX_WAIT` uses all ones); then the timeout is read;
then:

1. Compute the key. For a private word, **raise the switcher's waiter count before the compare** ([platform.md](platform.md#the-futex-waiter-count)).

2. Lock the shard and read the word through the address space: a fault `EFAULT`; a mismatch `EAGAIN` (the count lowered).

3. Queue the token; unlock.

4. With more than one CPU, spin up to 5 us (reading the clock every 8 looks), stopping at an interrupt; then park. Evidence
(sandbox-lab): historical measurement, the look of 0, 3 and 30 us compared (M-112). sandbox-lab looks for 3 us; at 3 us this
sentry's waiters slept in 6.5 to 11.2 % of `gv_futex_roundtrip`'s round trips, each sleep putting the next hand-off out of phase,
and at 5 us in 0.03 %; 5 us over 3 us read 0.964 in one guest (floor 1.000) (issue 0213, D-66). A timed wait whose end has
passed by then, a timeout of 0 among them, still sleeps the thread's slack once ([Time](#time)); a wake in that time answers 0.

5. On a timeout or an interrupt, leave the queue (following a requeue to the key's current shard), and answer 0 if woken meanwhile; a
timeout `ETIMEDOUT`; an interrupt with no deadline `ERESTARTSYS`, with one `ERESTART_RESTARTBLOCK` through a restart block.

**`FUTEX_CLOCK_REALTIME`** serves only `FUTEX_WAIT_BITSET` and `FUTEX_LOCK_PI2`. With any other operation the call answers `ENOSYS`;
for `FUTEX_WAIT` and `FUTEX_LOCK_PI` the timeout is read and checked first (`EFAULT`, `EINVAL`), as Linux reads it before the refusal.
Timeouts (a negative second or a bad nanosecond `EINVAL`): `FUTEX_WAIT` relative on the monotonic clock; `FUTEX_WAIT_BITSET` absolute,
monotonic or real time with the flag, converted once; `FUTEX_LOCK_PI` absolute real time; `FUTEX_LOCK_PI2` absolute monotonic unless the
flag; `FUTEX_TRYLOCK_PI` reads none.

| Operation | Rule |
|---|---|
| `FUTEX_WAKE` (1), `FUTEX_WAKE_BITSET` (10) | The count is a signed 32-bit value: **0 or less wakes one** (-1 does not wake all). Wakes up to the count of waiters whose bitsets intersect; `WAKE_BITSET` with mask 0 `EINVAL`. When the ordinary waiters do not fill the count and a PI waiter waits for the word: `EINVAL`, after the ordinary ones were woken. The switcher answers an uncontended private one ([switcher.md](switcher.md#answered-calls)) |
| `FUTEX_REQUEUE` (3), `FUTEX_CMP_REQUEUE` (4) | A negative wake count or requeue count (as signed 32 bits) `EINVAL`. Both keys. **Under both shard locks**, the lower shard first: `CMP` reads the word (`EFAULT`) and compares it with `val3` (`EAGAIN`), so a waiter that queues after a change of the word comes before the check or after the requeue. Wakes the first `val` whatever their bitsets, then moves up to `val2` waiters: target count up before the move, source count down after. Answers woken plus moved; when that is below `val + val2` and a PI waiter waits for the source word, `EINVAL` |
| `FUTEX_WAKE_OP` (5) | Both keys. Decodes op `(e >> 28) & 7`, comparison `(e >> 24) & 15`, and the two 12-bit signed arguments (the shift flag, bit 31, makes `1 << (oparg & 31)`). Ops 0 set, 1 add, 2 or, 3 and-not, 4 xor run through the switcher's `ATOMIC` in one step (`EFAULT`); another op `ENOSYS` before the word changes. Comparisons 0 equal, 1 not equal, 2 less, 3 less or equal, 4 greater, 5 greater or equal, on the signed old value; another `ENOSYS` after the word changed, as in Linux. Wakes `val` on the first word, and `val2` on the second when the comparison holds |
| `FUTEX_LOCK_PI` (6), `FUTEX_LOCK_PI2` (13), `FUTEX_TRYLOCK_PI` (8) | Under the PI shard, one look at the word (`EFAULT`): the owner is the caller `EDEADLK`; only ordinary waiters wait for the word `EINVAL` (before a trylock's answer); owner 0 takes the lock by compare-and-swap (keeping owner-died, adding the waiters bit when PI waiters queue); a busy trylock `EAGAIN`; an owner that does not exist `ESRCH` when the word is unchanged, else look again; the waiters bit set: queue; else set it by compare-and-swap and queue. A waiter that the unlock hands the lock answers 0; one told to retry looks again; a timeout `ETIMEDOUT`; an interrupt `ERESTARTNOINTR`. The owner field holds the thread ID of the caller's PID namespace. No priority inheritance |
| `FUTEX_UNLOCK_PI` (7) | Under the PI shard: a word whose owner is not the caller `EPERM`; only ordinary waiters wait `EINVAL` (the word stays); else compare-and-swap the word to the first PI waiter's ID with the waiters bit, or to 0, and hand the lock to that waiter |
| `FUTEX_FD`, `FUTEX_WAIT_REQUEUE_PI`, `FUTEX_CMP_REQUEUE_PI`, unknown operations | `ENOSYS` |
| `futex_waitv`, `futex_wake`, `futex_wait`, `futex_requeue` | No handler (`ENOSYS`) |

**Robust lists and the child-TID address**: `set_robust_list` needs a head of 24 bytes (`EINVAL`). `get_robust_list`: thread 0 is the
caller; no such thread `ESRCH`; another process's thread needs the read right against **that thread's** credentials (`EPERM`): its real, effective
and saved uid equal to the caller's real uid and its three gids to the caller's real gid, or `CAP_SYS_PTRACE` over its user
namespace; a dumpable process or the capability over its memory's namespace; and its permitted set within the caller's in one user
namespace, or the capability. It writes the head (8 bytes) and the length 24 (8 bytes).

At a thread's end, after the trace release, through the address space of the thread's last enter (the thread itself, or the thread that
makes its end in its place):

1. Read the head: the first entry (8 bytes at 0), the offset of the lock word (signed, at 8), the pending entry (at 16). The walk
clears the low bit of every entry pointer before it follows it (the bit marks a PI lock). A failed read of the head ends the walk.

2. While the entry is not the head and fewer than 2,048 entries were walked: read the next pointer; handle the entry unless it is the
pending one (it is handled once, at the end); a failed read of the next pointer ends the walk, and the pending entry is then not
handled.

3. Handle the pending entry when it is not 0.

4. **Handle an entry**: the word is at `entry + offset`. Read it; an owner field (`0x3fffffff`) that is not the dying thread's ID ends
the step. Compare-and-swap it to `FUTEX_OWNER_DIED | (old & FUTEX_WAITERS)` through the switcher; a lost race reads again. Only when
the waiters bit was set, one ordinary waiter is woken and one PI waiter told to retry, on the shared key.

5. Then swap the child-TID address to 0; when it was set, write a 4-byte 0 there (errors ignored) and wake one waiter on the shared key.

## Lock order

| Order | Rule |
|---|---|
| A pending queue, then the process's timers | Taking a timer's signal |
| The watcher, then the timers | The watcher's start lock is never held through a dispatch |
| The timers, then a CPU setting, then the state lock | The tick reads a process's scheduling time under the timers and the setting; a timer call reads the CPU time (state lock) before it takes the setting |
| Two processes' state locks | Only a parent's, then its child's: the end of a process holds the new parent's state while it sets each adopted child's. Every other path takes one at a time |
| The state lock | Dropped before interrupts and before telling the parent |
| The state lock, then a thread's last CPU-time answer | The process's usage holds the state lock across its reads |
| A signal-action sharing slot, then its table | The sharing slot's reference is cloned and its lock dropped first |
| The credential guard, then the state lock, then a trace | An attach; no holder of the guard waits |
| A tracee list, then a trace | A link, the tracer's release, the hold of a traced zombie |
| Futex shards | Two ordinary shards in ascending order; a PI shard before an ordinary shard; a token's key inside a shard; the word read and the PI compare-and-swap under the shard |
| A thread's descriptor-table sharing slot | The end in a thread's place swaps the table out first and closes it with the sharing slot's lock free |

## Known differences

| Difference | Reason |
|---|---|
| `PTRACE_O_SUSPEND_SECCOMP` answers `EINVAL` from `SETOPTIONS` and `EIO` from `SEIZE` (Linux `EPERM` without the capability) | A tracer must never turn a tenant's filters off; the option needs `CAP_SYS_ADMIN` of the first user namespace, which no tenant holds |
| `kill(-1, sig)` answers `ESRCH` when only zombies are left (Linux answers 0) | Zombies are not counted as found |
| `PTRACE_SINGLESTEP` answers `EIO`; a poke into read-only text fails | The owner's decision; debuggers cannot set breakpoints |
| No syscall-exit stop for a call a seccomp filter decided | The filter ends the call before its finish |
| `rt_sigtimedwait` answers `ERESTARTNOHAND` when interrupted (Linux `EINTR`) | — |
| The lowest signal number is taken first; synchronous signals get no priority | — |
| A signalfd read returns one record; a `SIGCHLD`'s user and system time fields are always 0 (exit, stop, continue and ptrace reports alike) | Kept as the source has it |
| `RLIMIT_SIGPENDING` counts a queue, not a user; a real-time `kill` past 16,384 entries answers `EAGAIN`; POSIX timers count for each uid across user namespaces; all users share the sentry's hard limit of the guest | [The timer quota](#the-timer-quota) |
| The first `alarm` or `setitimer(ITIMER_REAL)` of a process can answer `EAGAIN` | It makes a guest timer, which the shared limit can refuse |
| Process CPU-clock timers only on the caller's own process | — |
| A sleep on a CPU clock of a process whose threads run at once lasts longer than natively | It waits the remaining amount as wall time, then reads again |
| A shared futex operation on an unmapped address does not fault; an ordinary waiter counts as ahead of a PI waiter of one word | — |
| A PI owner that ends without a robust entry leaves its waiters asleep (Linux hands the lock over with owner-died) | A stated limit: PI mutexes whose owner dies while holding them are rare |
| A failed frame cannot be caught by a `SIGSEGV` handler; no core file is ever written | — |
| The default action of `SIGTSTP`, `SIGTTIN` and `SIGTTOU` stops a member of an orphaned group | The orphan rule covers the end of a process and the terminal's background check. The look at the end of a process runs only after some process of the sentry stopped; this is no difference, since the hang-up needs a stopped member |
| A `SIGKILL` ends a thread in a sleep that only a fatal signal ends within the looks (1 ms, then up to 1 s apart), not at once; a call of a process that shares memory by `CLONE_VM` without `CLONE_VFORK` or `CLONE_THREAD` can write its result after the process's end | [The end in a thread's place](platform.md#the-end-in-a-threads-place); the owner left the second case as it is |
| `sigaltstack` checks the least size against 2,048, not against `AT_MINSIGSTKSZ` | — |

## Tests

| Test | Checks |
|---|---|
| Frames | The context round trip and offsets (`rip` at 40 + 16 x 8, `trapno`, `cr2`); the action read once; alternate-stack overflow ends by `SIGSEGV`; a handler without a restorer ends the process, and one with a restorer starts without `RF`; a stack pointer too low for a frame ends the process; a huge alternate stack is in use above its base; a stack that disarms itself serves one handler and comes back; a refused alternate stack leaves the old one unwritten; the FPU part left to the enter (576 + 4 bytes, 64-aligned, below the red zone); the fallback order; a second frame settles the first; a failed frame; a stack pointer that is not canonical ends by `SIGBUS` |
| Queues and sends | Kill of a thread ID; `SIGCONT` to its own group; queue codes; `RLIMIT_SIGPENDING` 4 answers `EAGAIN` while `kill` passes; a full queue keeps `SIGTERM` and `SIGKILL`; a missing target answers `ESRCH` before a bad number; a thread that changed its IDs signals its own process; `kill(-1)` answers 0 where each target refused; a queued info keeps the IDs its sender wrote and is no timer's; a kernel code only from the thread that names its own ID; a signal that every thread blocks kicks none; a signal wakes the thread that waits for it; pidfd scopes, info and a `/proc` directory |
| A namespace's init | Drops an unhandled signal of each call; keeps a signal that it blocks; ends only by `SIGKILL` of the default actions |
| Signal calls | An ignoring action drops the signal from every queue; `rt_sigaction` reads the action first and keeps only known flags; `rt_sigpending` writes its size and refuses a larger one; `signalfd4` refuses an unknown flag; a signalfd whose new mask holds a waiting signal sets its mirror; the signalfd record by kind |
| Job control | Every thread stops, then `SIGCONT`; a waiting thread stops at its next look; a `SIGCONT` after the take cancels; the discard rules; the parent told `CLD_CONTINUED` and `CLD_STOPPED`, `SIGKILL` silent; an end that orphans a group hangs up its stopped members; an orphaned background group gets `EIO` and no stop |
| Restarts | The relative sleep's block; a handler gives `EINTR` even with `SA_RESTART` where the code says; an absolute sleep `ERESTARTNOHAND`; timed and untimed futex waits; `poll` and `epoll`; time left |
| ptrace | Register order and refusals; flags under `0x50dd5`; a pokeuser past the registers; a register set named by 32 bits; the checks of a tracer's FPU image; stop statuses; seize, interrupt, wait, `GETREGS`, regsets, sigmask, `SYSCALL`; the tracer's end drops only a reported signal stop's signal; a `TRACEME` and a clone after the tracer's release make no trace; the tracer's capability over the memory follows the memory's namespace; an ended thread that a trace keeps counts while the trace lives; a tracee stops at its fault; a pending `SIGKILL` ends a copy between address spaces; a core-signal exit reports no dump |
| Time | A silent timer; timer errors; `timer_create` reads the whole `sigevent`; an invalid setting never reaches the guest; overrun absorption; a timer beside a standard signal; `SIGALRM` with the timer ID; a tracer's or a sender's info with a timer's code is no timer's signal; the timers of a user count against its limit; exec ends POSIX timers and keeps the alarm; alarm rounding and its full 32-bit count; `setitimer` checks both times before the kind; an interval past the clock's end expires once; CPU time through `getrusage`, `/proc`, `times`; a thread's and a process's user and system time never go back; a CPU timer from the tick; `ITIMER_PROF`; `RLIMIT_CPU` raises `SIGXCPU` then `SIGKILL`; `clock_nanosleep` checks its clock and converts an absolute end; `adjtimex` reads the state and refuses a change; the timer slack reaches the sentry thread at a timed wait; a `nanosleep` of 0, an absolute `clock_nanosleep` to now and a futex wait of 0 each make one sleep of the test host, and a `ppoll`, an `rt_sigtimedwait` and an `epoll_wait` of 0 make none (the test fails on a sentry that ends an ended wait at its first look) |
| Futexes | A wake of 0 or of a negative count wakes one; the realtime flag is refused where no absolute time is taken; a requeue refuses a negative count and compares under the locks; a word takes ordinary or PI calls, never both; the waiter count through compare, wake, dequeue and requeue; a wake costs no host call; no lost wake; the exhaustive model; a requeued waiter dequeues across shards; private-shared and shared-anonymous keys; PI; `WAKE_OP` with its sign extension and alignment; the robust walk follows past a PI lock; `get_robust_list` checks the named thread's credentials; one word in 8 spaces falls on at least 6 shards |
