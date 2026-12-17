# census: compare=output
# The argument checks of System V IPC and of the POSIX message queue calls. Each check makes one
# raw call with one refused or edge argument and prints one line: its label, a colon, and the
# result as "ok", the errno's name or a fact the kernel fixes, never an id, a key or an address.
#   - msgrcv with MSG_COPY reads its type as the index of a message, and no message has index -1;
#   - semop reads its count as a 32-bit value, and bounds it at SEMOPM before it reads the pointer;
#   - mq_timedsend reads its priority as a 32-bit value and refuses MQ_PRIO_MAX;
#   - a queue name reaches the raw call with its leading slash, which the C library would strip:
#     the kernel looks the name up as one entry of the queue directory and refuses the slash with
#     EACCES before it reads the attributes and before any lookup, so the first queue never opens;
#   - shmat with SHM_RND rounds a small address down to a fixed mapping at 0;
#   - SHM_STAT keeps only the low 15 bits of an index;
#   - shmget and semget of an existing key check the size or the count before the access.
# Every call goes through the C library's syscall() with each integer as a 64-bit value, so the
# kernel reads each register at its own width. The probe runs as an unprivileged user: the attach
# at 0 and the two keys of mode 0 answer as a caller with no capability. The program prints 15
# lines, no header and no status line.
python3 - <<'PY'
import ctypes
import errno
import os

libc = ctypes.CDLL(None, use_errno=True)
libc.syscall.restype = ctypes.c_long
MASK64 = (1 << 64) - 1

# x86-64 call numbers.
CLOSE = 3
SHMGET, SHMAT, SHMCTL = 29, 30, 31
SEMGET, SEMOP, SEMCTL, SHMDT = 64, 65, 66, 67
MSGGET, MSGSND, MSGRCV, MSGCTL = 68, 69, 70, 71
MQ_OPEN, MQ_UNLINK, MQ_TIMEDSEND = 240, 241, 242

IPC_PRIVATE = 0
IPC_CREAT = 0o1000
IPC_NOWAIT = 0o4000
MSG_COPY = 0o40000
SHM_RND = 0o20000
IPC_RMID = 0
SHM_STAT = 13
O_RDWR = 0o2
O_CREAT = 0o100
PAGE = 4096
TWO32 = 1 << 32


def arg(a):
    if isinstance(a, int):
        return ctypes.c_ulong(a & MASK64)
    return a  # bytes (a pointer to them and a NUL) or a ctypes buffer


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


def line(label, verdict):
    print(f"{label}: {verdict}", flush=True)


B = ctypes.create_string_buffer(512)  # every answer that a call writes
pid = os.getpid()

# MSG_COPY: the type is the index of a message, and the queue holds message 0 alone.
q, e = call(MSGGET, IPC_PRIVATE, IPC_CREAT | 0o600)
if q < 0:
    line("msgrcv MSG_COPY type -1", name(e))
else:
    m = ctypes.create_string_buffer(64)
    ctypes.c_long.from_buffer(m, 0).value = 1  # the message's type
    call(MSGSND, q, m, 8, IPC_NOWAIT)
    line("msgrcv MSG_COPY type -1", rp(call(MSGRCV, q, B, 64, -1, MSG_COPY | IPC_NOWAIT)))
    call(MSGCTL, q, IPC_RMID, 0)

# semop: the count is an unsigned int, bounded before the operations are read.
s, e = call(SEMGET, IPC_PRIVATE, 2, IPC_CREAT | 0o600)
if s >= 0:
    line("semop nsops 100000", rp(call(SEMOP, s, 0, 100000)))
    line("semop nsops 2^32", rp(call(SEMOP, s, 0, TWO32)))
    call(SEMCTL, s, 0, IPC_RMID, 0)

# A queue of 10 messages of 64 bytes, its name given to the raw call with its slash.
attr = ctypes.create_string_buffer(64)
ctypes.c_long.from_buffer(attr, 8).value = 10  # mq_maxmsg
ctypes.c_long.from_buffer(attr, 16).value = 64  # mq_msgsize
qname = b"/sentry-ipargs-%d" % pid
q, e = call(MQ_OPEN, qname, O_CREAT | O_RDWR, 0o600, attr)
if q < 0:
    line("mq_timedsend prio 2^32", name(e))
else:
    msg = ctypes.create_string_buffer(b"x", 8)
    line("mq_timedsend prio 2^32", rp(call(MQ_TIMEDSEND, q, msg, 1, TWO32, 0)))
    line("mq_timedsend prio 32768", rp(call(MQ_TIMEDSEND, q, msg, 1, 32768, 0)))
    line("mq_timedsend prio 5", rp(call(MQ_TIMEDSEND, q, msg, 1, 5, 0)))
    call(CLOSE, q)
    call(MQ_UNLINK, qname)

# The attributes of no message: the name is checked first.
zero = ctypes.create_string_buffer(64)
bad = b"/sentry-ipargs-bad-%d" % pid
q, e = call(MQ_OPEN, bad, O_CREAT | O_RDWR, 0o600, zero)
line("mq_open maxmsg 0", "ok" if q >= 0 else name(e))
if q >= 0:
    call(CLOSE, q)
    call(MQ_UNLINK, bad)

line("mq_unlink missing", rp(call(MQ_UNLINK, b"/sentry-ipargs-none-%d" % pid)))
line("mq_unlink empty", rp(call(MQ_UNLINK, b"")))
q, e = call(MQ_OPEN, b"", O_RDWR, 0, 0)
line("mq_open empty", "ok" if q >= 0 else name(e))
if q >= 0:
    call(CLOSE, q)

# SHM_RND of an address below the attach granule rounds it to a fixed 0.
sid, e = call(SHMGET, IPC_PRIVATE, PAGE, IPC_CREAT | 0o600)
if sid >= 0:
    r, e = call(SHMAT, sid, 0x10, SHM_RND)
    line("shmat SHM_RND addr 0x10", "ok" if r != -1 else name(e))
    if r != -1:
        call(SHMDT, r)
    call(SHMCTL, sid, IPC_RMID, 0)

# SHM_STAT takes an index: the low 15 bits of an id, and an index keeps only those bits.
t, e = call(SHMGET, IPC_PRIVATE, PAGE, IPC_CREAT | 0o600)
if t >= 0:
    idx = t & 0x7FFF
    r, e = call(SHMCTL, idx, SHM_STAT, B)
    line("SHM_STAT index", "ok" if r == t else name(e))
    r, e = call(SHMCTL, idx + 0x8000, SHM_STAT, B)
    line("SHM_STAT index +2^15", "same" if r == t else name(e))
    call(SHMCTL, t, IPC_RMID, 0)

# An existing key of mode 0: the size check runs before the access check.
key = 0x5E000000 | (pid & 0xFFFF)
old, e = call(SHMGET, key, 1, 0)
if old >= 0:
    call(SHMCTL, old, IPC_RMID, 0)
k, e = call(SHMGET, key, PAGE, IPC_CREAT | 0o000)
if k >= 0:
    line("shmget larger size, no access", rp(call(SHMGET, key, 2 * PAGE, 0o600)))
    line("shmget right size, no access", rp(call(SHMGET, key, PAGE, 0o600)))
    call(SHMCTL, k, IPC_RMID, 0)

# The same order for the count of a semaphore set.
key = 0x5E100000 | (pid & 0xFFFF)
old, e = call(SEMGET, key, 1, 0)
if old >= 0:
    call(SEMCTL, old, 0, IPC_RMID, 0)
k, e = call(SEMGET, key, 2, IPC_CREAT | 0o000)
if k >= 0:
    line("semget more nsems, no access", rp(call(SEMGET, key, 5, 0o600)))
    line("semget right nsems, no access", rp(call(SEMGET, key, 2, 0o600)))
    call(SEMCTL, k, 0, IPC_RMID, 0)
PY
