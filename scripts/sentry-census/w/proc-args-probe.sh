# census: compare=output
# The argument checks of the process and identity calls, made with the arguments of a plain
# caller. Each check makes one raw call and prints its label, a colon and "ok", the errno's name or
# a fact the kernel fixes, never a pid, an address or a time:
#   - capset masks the capability bits past the last one and takes the call;
#   - setgroups checks the right to set groups before the size and the list;
#   - clone3 refuses a nonzero byte past the structure it knows, a size past a page, and one
#     address for both the pidfd and the parent's tid; clone takes CLONE_PTRACE, and any exit
#     signal in the low byte (the sentry refuses one past the last signal: a known difference);
#   - PR_SET_SECUREBITS refuses an unknown bit before the capability check;
#   - pidfd_getfd's flags, seccomp's operation and sethostname's length are 32-bit values;
#   - seccomp refuses the killable wait without a listener before it checks no_new_privs, refuses
#     a classic program that shifts by 32, and copies the program's header first;
#   - syslog checks permission before the action;
#   - a host name is its caller's bytes, and /proc shows it up to its first NUL;
#   - personality keeps a bit it does not act on;
#   - user namespaces nest to a fixed depth (the sentry's is one level less: a known difference).
# A check that changes a namespace, a capability or a filter runs in a child, which flushes and
# ends with _exit(0), so the next check starts from the state before it. Each level of the nested
# user namespaces maps the caller's own ids: a level that maps nothing could make no child. The
# program prints no header and no status line.
export LC_ALL=C
python3 - <<'PY'
import ctypes
import errno
import os
import struct
import sys

libc = ctypes.CDLL(None, use_errno=True)
libc.syscall.restype = ctypes.c_long
MASK64 = (1 << 64) - 1

# x86-64 call numbers.
CLONE, UNAME, SYSLOG, SETGROUPS, CAPGET, CAPSET = 56, 63, 103, 116, 125, 126
PERSONALITY, PRCTL, SETHOSTNAME, UNSHARE, SECCOMP = 135, 157, 170, 272, 317
PIDFD_OPEN, CLONE3, PIDFD_GETFD = 434, 435, 438

CAP_V3 = 0x20080522
SIGCHLD = 17
WALL = 0x40000000
CLONE_PTRACE, CLONE_PIDFD, CLONE_PARENT_SETTID = 0x2000, 0x1000, 0x100000
CLONE_NEWUTS, CLONE_NEWUSER = 0x04000000, 0x10000000
PR_SET_SECUREBITS, PR_SET_NO_NEW_PRIVS = 28, 38
SECCOMP_SET_MODE_FILTER = 1
SECCOMP_FILTER_FLAG_WAIT_KILLABLE_RECV = 1 << 5
ALLOW = struct.pack("<HBBI", 0x06, 0, 0, 0x7FFF0000)  # BPF_RET + BPF_K, SECCOMP_RET_ALLOW
SHIFT_32 = struct.pack("<HBBI", 0x64, 0, 0, 32)  # BPF_ALU + BPF_LSH + BPF_K, by 32

BUF = ctypes.create_string_buffer(16384)
W = ctypes.c_uint64(0)


def arg(a):
    if isinstance(a, int):
        return ctypes.c_ulong(a & MASK64)
    return a  # bytes (a pointer to them and a NUL), a ctypes buffer or a reference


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


def child(check):
    """Run one check in a child of its own, which flushes and ends with _exit(0)."""
    sys.stdout.flush()
    pid = os.fork()
    if pid == 0:
        try:
            check()
        except Exception as exc:  # a failure of the probe itself, not of a call
            print("child error:", type(exc).__name__, flush=True)
        sys.stdout.flush()
        os._exit(0)
    os.waitpid(pid, 0)


def forked(res):
    """A clone that should have been refused but made a process: end the copy, reap it."""
    r, _ = res
    if r == 0:
        os._exit(0)
    if r > 0:
        os.waitpid(r, WALL)
    return res


def program(*insns):
    """A struct sock_fprog over the instructions; the buffers stay alive with the result."""
    code = b""
    for insn in insns:
        code += insn
    body = ctypes.create_string_buffer(code)
    fprog = ctypes.create_string_buffer(16)
    struct.pack_into("<H6xQ", fprog, 0, len(insns), ctypes.addressof(body))
    return fprog, body


def capset_unknown():
    hdr = (ctypes.c_uint32 * 2)(CAP_V3, 0)
    data = (ctypes.c_uint32 * 6)()
    r, e = call(CAPGET, hdr, data)
    if r < 0:
        line("capset unknown bits", name(e))
        return
    for word in (3, 4, 5):  # capability 63 in the effective, permitted and inheritable sets
        data[word] |= 0x80000000
    line("capset unknown bits", rp(call(CAPSET, hdr, data)))


child(capset_unknown)

line("setgroups bad size unpriv", rp(call(SETGROUPS, 0x7FFFFFFF, ctypes.byref(W))))
line("setgroups null list unpriv", rp(call(SETGROUPS, 1, 0)))

# clone3: the bytes past struct clone_args (88 bytes) must be 0, and the size at most a page.
ctypes.memset(BUF, 0, len(BUF))
struct.pack_into("<Q", BUF, 32, SIGCHLD)  # exit_signal
struct.pack_into("<B", BUF, 88, 1)
sys.stdout.flush()
line("clone3 trailing nonzero", rp(forked(call(CLONE3, BUF, 96))))
struct.pack_into("<B", BUF, 88, 0)
sys.stdout.flush()
line("clone3 over a page", rp(forked(call(CLONE3, BUF, 8192))))
ctypes.memset(BUF, 0, len(BUF))
struct.pack_into("<Q", BUF, 0, CLONE_PIDFD | CLONE_PARENT_SETTID)  # flags
struct.pack_into("<Q", BUF, 8, ctypes.addressof(W))  # pidfd
struct.pack_into("<Q", BUF, 24, ctypes.addressof(W))  # parent_tid
sys.stdout.flush()
line("clone3 pidfd==parent_tid", rp(forked(call(CLONE3, BUF, 88))))


def clone_with(label, flags):
    """A fork through the raw clone: the copy ends at once, the parent waits with __WALL."""
    sys.stdout.flush()
    r, e = call(CLONE, flags, 0, 0, 0, 0)
    if r == 0:
        os._exit(0)
    if r > 0:
        os.waitpid(r, WALL)
        line(label, "ok")
    else:
        line(label, name(e))


clone_with("clone CLONE_PTRACE", CLONE_PTRACE | SIGCHLD)
clone_with("clone exit signal 100", 100)

line("prctl securebits unknown bit", rp(call(PRCTL, PR_SET_SECUREBITS, 1 << 16, 0, 0, 0)))
line("prctl securebits valid bit unpriv", rp(call(PRCTL, PR_SET_SECUREBITS, 1, 0, 0, 0)))

# pidfd_getfd of the probe's own descriptor 0, with bit 32 of the flags set.
label = "pidfd_getfd high flags"
pidfd, e = call(PIDFD_OPEN, os.getpid(), 0)
if pidfd < 0:
    line(label, name(e))
else:
    r, e = call(PIDFD_GETFD, pidfd, 0, 1 << 32)
    line(label, rp((r, e)))
    if r >= 0:
        os.close(r)
    os.close(pidfd)

line("seccomp wait_killable no listener",
     rp(call(SECCOMP, SECCOMP_SET_MODE_FILTER, SECCOMP_FILTER_FLAG_WAIT_KILLABLE_RECV, 0)))


def seccomp_shift():
    call(PRCTL, PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0)
    fprog, _body = program(SHIFT_32, ALLOW)
    line("seccomp shift ge 32", rp(call(SECCOMP, SECCOMP_SET_MODE_FILTER, 0, fprog)))


def seccomp_null():
    call(PRCTL, PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0)
    line("seccomp null program", rp(call(SECCOMP, SECCOMP_SET_MODE_FILTER, 0, 0)))


def seccomp_high_op():
    call(PRCTL, PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0)
    fprog, _body = program(ALLOW)
    line("seccomp op high bits", rp(call(SECCOMP, (1 << 32) + SECCOMP_SET_MODE_FILTER, 0, fprog)))


child(seccomp_shift)
child(seccomp_null)
child(seccomp_high_op)

line("syslog unknown action", rp(call(SYSLOG, 99, 0, 0)))


def host_name():
    r, e = call(UNSHARE, CLONE_NEWUSER | CLONE_NEWUTS)
    if r < 0:
        line("sethostname high length", name(e))
        return
    line("sethostname high length", rp(call(SETHOSTNAME, b"sentryprobe", (1 << 32) + 4)))
    raw = ctypes.create_string_buffer(b"\x61\xff\xfe\x62\x00\x63", 6)
    line("sethostname of bytes that are no text", rp(call(SETHOSTNAME, raw, 6)))
    uts = ctypes.create_string_buffer(390)  # six fields of 65 bytes
    r, e = call(UNAME, uts)
    line("uname's node name after it", uts.raw[65:73].hex() if r >= 0 else name(e))
    try:
        with open("/proc/sys/kernel/hostname", "rb") as f:
            text = f.read().hex()
    except OSError as exc:
        text = name(exc.errno)
    line("/proc/sys/kernel/hostname after it", text)


child(host_name)

# personality: an undefined bit is kept, then the old persona is put back.
old, _ = call(PERSONALITY, 0xFFFFFFFF)
call(PERSONALITY, 0x10000000)
back, _ = call(PERSONALITY, 0xFFFFFFFF)
call(PERSONALITY, old)
line("personality unknown bit kept", "yes" if back >= 0 and back & 0x10000000 else "no")


def nesting():
    uid, gid = os.getuid(), os.getgid()
    depth, stop = 0, "none"
    for _ in range(40):
        r, e = call(UNSHARE, CLONE_NEWUSER)
        if r < 0:
            stop = name(e)
            break
        depth += 1
        try:
            for leaf, text in (("setgroups", "deny"), ("uid_map", f"{uid} {uid} 1"),
                               ("gid_map", f"{gid} {gid} 1")):
                with open(f"/proc/self/{leaf}", "w") as f:
                    f.write(text)
        except OSError as exc:
            stop = "map " + name(exc.errno)
            break
    line("userns nesting", f"depth={depth} stop={stop}")


child(nesting)
PY
