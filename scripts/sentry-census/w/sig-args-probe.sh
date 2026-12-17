# census: compare=output
# The checks of the signal, futex and robust-list calls that have one fixed answer, made through
# raw calls and printed under five section headers as booleans, counts, "ok" or errno names:
#   - setting an action that ignores a signal takes the signal out of the pending set;
#   - sigaltstack takes SS_ONSTACK as a mode on input and reads SS_AUTODISARM back;
#   - futex refuses an unaligned address, an empty bitset of a wake, and a clock flag on a wake;
#   - rt_sigqueueinfo with a kernel code compares the pid argument with the calling thread's id,
#     so the leader may queue it and a second thread may not;
#   - rt_sigpending refuses a set larger than the kernel's, and get_robust_list reports the size of
#     a list head.
# The first section blocks SIGUSR1 and ignores it for the rest of the run, so a signal that the
# probe queues to itself is discarded. The delivery of signals and the frame of a handler, which
# depend on timing, belong to another workload. The program holds the call numbers of x86-64 and
# aarch64 and stops with status 0 on another machine.
export LC_ALL=C
set -e
python3 -u - <<'PY'
import ctypes
import errno
import os
import struct
import sys
import threading

NUMBERS = {
    "x86_64": dict(rt_sigaction=13, rt_sigprocmask=14, rt_sigpending=127, rt_sigqueueinfo=129,
                   sigaltstack=131, futex=202, get_robust_list=274),
    "aarch64": dict(rt_sigaction=134, rt_sigprocmask=135, rt_sigpending=136, rt_sigqueueinfo=138,
                    sigaltstack=132, futex=98, get_robust_list=100),
}
machine = os.uname().machine
if machine not in NUMBERS:
    print("unsupported arch", machine)
    sys.exit(0)
NR = NUMBERS[machine]

libc = ctypes.CDLL(None, use_errno=True)
libc.syscall.restype = ctypes.c_long
MASK64 = (1 << 64) - 1
SIGUSR1 = 10
SIG_BLOCK = 0
USR1_BIT = 1 << (SIGUSR1 - 1)


def arg(a):
    if isinstance(a, int):
        return ctypes.c_ulong(a & MASK64)
    return a  # a ctypes buffer or a reference


def call(nr, *args):
    """A raw call: (result, errno)."""
    ctypes.set_errno(0)
    r = libc.syscall(ctypes.c_long(NR[nr]), *[arg(a) for a in args])
    return r, ctypes.get_errno()


def rp(res):
    r, e = res
    return "ok" if r >= 0 else errno.errorcode.get(e, str(e))


def pending():
    p = ctypes.c_uint64(0)
    call("rt_sigpending", ctypes.byref(p), 8)
    return bool(p.value & USR1_BIT)


print("== an action that ignores a signal drops it")
block = ctypes.c_uint64(USR1_BIT)
call("rt_sigprocmask", SIG_BLOCK, ctypes.byref(block), 0, 8)
libc.kill(os.getpid(), SIGUSR1)
after_send = pending()
act = (ctypes.c_uint64 * 4)(1, 0, 0, 0)  # SIG_IGN, no flags, no restorer, an empty mask
call("rt_sigaction", SIGUSR1, act, 0, 8)
print("pending after send:", after_send, "after SIG_IGN:", pending())


class StackT(ctypes.Structure):
    _fields_ = [("sp", ctypes.c_void_p), ("flags", ctypes.c_uint32), ("size", ctypes.c_size_t)]


print("== sigaltstack modes")
mem = ctypes.create_string_buffer(65536)
ss = StackT(ctypes.addressof(mem), 1, 65536)  # SS_ONSTACK
print("SS_ONSTACK accepted:", rp(call("sigaltstack", ctypes.byref(ss), 0)))
ss = StackT(ctypes.addressof(mem), 0x80000000, 65536)  # SS_AUTODISARM
call("sigaltstack", ctypes.byref(ss), 0)
old = StackT()
call("sigaltstack", 0, ctypes.byref(old))
print("SS_AUTODISARM read back:", bool(old.flags & 0x80000000))
off = StackT(None, 2, 0)  # SS_DISABLE
call("sigaltstack", ctypes.byref(off), 0)

print("== futex argument checks")
w = ctypes.c_uint64(0)
wa = ctypes.addressof(w)
print("futex unaligned address:", rp(call("futex", wa + 1, 1, 1, 0, 0, 0)))
print("futex WAKE_BITSET bitset 0:", rp(call("futex", wa, 10, 1, 0, 0, 0)))
print("futex CLOCK_REALTIME on FUTEX_WAKE:", rp(call("futex", wa, 1 | 256, 1, 0, 0, 0)))

print("== rt_sigqueueinfo compares the caller thread")
info = ctypes.create_string_buffer(128)
struct.pack_into("<iii", info, 0, SIGUSR1, 0, 0)  # signal, errno, SI_USER
print("rt_sigqueueinfo from the leader, si_code 0:",
      rp(call("rt_sigqueueinfo", os.getpid(), SIGUSR1, info)))
answers = []
second = threading.Thread(
    target=lambda: answers.append(rp(call("rt_sigqueueinfo", os.getpid(), SIGUSR1, info))))
second.start()
second.join()
print("rt_sigqueueinfo from a non-leader thread, si_code 0:", answers[0] if answers else "no-thread")

print("== rt_sigpending and get_robust_list sizes")
buf = ctypes.create_string_buffer(16)
print("rt_sigpending sigsetsize 16:", rp(call("rt_sigpending", buf, 16)))
print("rt_sigpending sigsetsize 8:", rp(call("rt_sigpending", buf, 8)))
head = ctypes.c_void_p(0)
length = ctypes.c_size_t(0)
r, e = call("get_robust_list", 0, ctypes.byref(head), ctypes.byref(length))
print("get_robust_list length:", length.value if r >= 0 else errno.errorcode.get(e, str(e)))
PY
