# census: compare=output
# The argument checks of the wait, scheduling, timer and asynchronous I/O calls. Each check makes
# one raw call with one refused or edge argument and prints its label, a colon and "ok", a count
# the kernel fixes or the errno's name:
#   - select and pselect6 cut a count past the descriptor table to the table's size and read no
#     set, and poll reads its count as a 32-bit value;
#   - sched_getaffinity refuses a size that is no multiple of 8 before it looks the thread up, and
#     reads the size as a 32-bit value; sched_getattr reads its size as a 32-bit value and refuses
#     one below the first version of the structure;
#   - SCHED_EXT has the priority bounds 0 and 0;
#   - setitimer checks both times first, also where it arms no timer; clock_nanosleep checks its
#     clock before a sleep of no time; timer_settime refuses an invalid time;
#   - io_submit refuses an I/O priority whose class the kernel does not have;
#   - EPOLLEXCLUSIVE takes only its own set of bits, and a change cannot make an interest exclusive.
# A time is a pair of 64-bit words, seconds and fraction. The program prints no header and no
# status line; no line holds a time.
python3 - <<'PY'
import ctypes
import errno
import os
import struct

libc = ctypes.CDLL(None, use_errno=True)
libc.syscall.restype = ctypes.c_long
MASK64 = (1 << 64) - 1

# x86-64 call numbers.
CLOSE, POLL, SELECT, SETITIMER = 3, 7, 23, 38
SCHED_GET_PRIORITY_MAX, SCHED_GET_PRIORITY_MIN = 146, 147
SCHED_GETAFFINITY, IO_SETUP, IO_DESTROY, IO_SUBMIT = 204, 206, 207, 209
TIMER_CREATE, TIMER_SETTIME, TIMER_DELETE, CLOCK_NANOSLEEP = 222, 223, 226, 230
EPOLL_CTL, PSELECT6, EPOLL_CREATE1, SCHED_GETATTR = 233, 270, 291, 315

TWO32 = 1 << 32
ITIMER_REAL = 0
CLOCK_MONOTONIC = 1
SCHED_EXT = 7
EPOLL_CTL_ADD, EPOLL_CTL_MOD = 1, 3
EPOLLIN, EPOLLEXCLUSIVE, EPOLLONESHOT = 0x1, 1 << 28, 1 << 30
IOCB_FLAG_IOPRIO = 2


def arg(a):
    if isinstance(a, int):
        return ctypes.c_ulong(a & MASK64)
    return a  # a ctypes buffer or a reference


def call(nr, *args):
    """A raw call: (result, errno)."""
    ctypes.set_errno(0)
    r = libc.syscall(ctypes.c_long(nr), *[arg(a) for a in args])
    return r, ctypes.get_errno()


def name(e):
    return errno.errorcode.get(e, str(e))


def rp(res):
    r, e = res
    return "ok" if r >= 0 else name(e)


def n(res):
    r, e = res
    return str(r) if r >= 0 else name(e)


def line(label, verdict):
    print(f"{label}: {verdict}", flush=True)


def times(*words):
    """Pairs of 64-bit words: {seconds, fraction} each."""
    return (ctypes.c_int64 * len(words))(*words)


# The widths of the counts of the waits.
line("select nfds 2^21", n(call(SELECT, 1 << 21, 0, 0, 0, times(0, 0))))
line("pselect6 nfds 2^21", n(call(PSELECT6, 1 << 21, 0, 0, 0, times(0, 0), 0)))
line("poll nfds 2^32", n(call(POLL, 0, TWO32, 0)))

# The sizes of the scheduling calls.
mask = ctypes.create_string_buffer(256)
line("sched_getaffinity len 1025 bad pid", rp(call(SCHED_GETAFFINITY, 999999, 1025, mask)))
line("sched_getaffinity len 2^32|1025", rp(call(SCHED_GETAFFINITY, 0, TWO32 + 1025, mask)))
line("sched_getaffinity len 128", rp(call(SCHED_GETAFFINITY, 0, 128, mask)))
attr = ctypes.create_string_buffer(256)
line("sched_getattr size 48", rp(call(SCHED_GETATTR, 0, attr, 48, 0)))
line("sched_getattr size 2^32|48", rp(call(SCHED_GETATTR, 0, attr, TWO32 + 48, 0)))
line("sched_getattr size 0", rp(call(SCHED_GETATTR, 0, attr, 0, 0)))
line("sched_get_priority_max(7)", n(call(SCHED_GET_PRIORITY_MAX, SCHED_EXT)))
line("sched_get_priority_min(7)", n(call(SCHED_GET_PRIORITY_MIN, SCHED_EXT)))

# An interval timer: {interval, value}, and the value of no time arms nothing.
line("setitimer interval {-1,0}", rp(call(SETITIMER, ITIMER_REAL, times(-1, 0, 0, 0), 0)))
line("setitimer interval usec 1e6", rp(call(SETITIMER, ITIMER_REAL, times(0, 1000000, 0, 0), 0)))

line("clock_nanosleep clock -1", rp(call(CLOCK_NANOSLEEP, -1, 0, times(0, 0), 0)))
line("clock_nanosleep clock 42", rp(call(CLOCK_NANOSLEEP, 42, 0, times(0, 0), 0)))

# A POSIX timer, never armed: both times are refused.
tid = ctypes.c_int(0)
r, e = call(TIMER_CREATE, CLOCK_MONOTONIC, 0, ctypes.byref(tid))
if r < 0:
    line("timer_settime nsec 1e9", name(e))
else:
    line("timer_settime nsec 1e9", rp(call(TIMER_SETTIME, tid.value, 0, times(0, 0, 0, 1000000000), 0)))
    line("timer_settime sec -1", rp(call(TIMER_SETTIME, tid.value, 0, times(0, 0, -1, 0), 0)))
    call(TIMER_DELETE, tid.value)

# A read of /dev/null whose I/O priority has the class 4, which no kernel has.
label = "io_submit bad aio_reqprio"
ctx = ctypes.c_uint64(0)
r, e = call(IO_SETUP, 1, ctypes.byref(ctx))
if r < 0:
    line(label, name(e))
else:
    null = os.open("/dev/null", os.O_RDONLY)
    data = ctypes.create_string_buffer(8)
    iocb = ctypes.create_string_buffer(64)
    struct.pack_into("<HHI", iocb, 16, 0, 0x8000, null)  # opcode read, aio_reqprio, aio_fildes
    struct.pack_into("<QQ", iocb, 24, ctypes.addressof(data), 1)  # aio_buf, aio_nbytes
    struct.pack_into("<I", iocb, 56, IOCB_FLAG_IOPRIO)  # aio_flags
    pointer = ctypes.c_uint64(ctypes.addressof(iocb))
    r, e = call(IO_SUBMIT, ctx.value, 1, ctypes.byref(pointer))
    line(label, "submitted" if r >= 0 else name(e))
    os.close(null)
    call(IO_DESTROY, ctx.value)


def event(bits):
    """A packed struct epoll_event of 12 bytes."""
    ev = ctypes.create_string_buffer(12)
    struct.pack_into("<IQ", ev, 0, bits, 0)
    return ev


# An exclusive interest in the read end of a pipe.
ep, e = call(EPOLL_CREATE1, 0)
if ep >= 0:
    r_end, w_end = os.pipe()
    line("epoll_ctl EXCLUSIVE|ONESHOT add",
         rp(call(EPOLL_CTL, ep, EPOLL_CTL_ADD, r_end, event(EPOLLEXCLUSIVE | EPOLLONESHOT))))
    call(EPOLL_CTL, ep, EPOLL_CTL_ADD, r_end, event(EPOLLIN))
    line("epoll_ctl EXCLUSIVE mod",
         rp(call(EPOLL_CTL, ep, EPOLL_CTL_MOD, r_end, event(EPOLLEXCLUSIVE | EPOLLIN))))
    os.close(ep)
    os.close(r_end)
    os.close(w_end)
PY
