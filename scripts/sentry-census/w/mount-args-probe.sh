# census: user=root compare=output
# The argument checks of the mount, namespace and /proc write calls, made as root. Each check makes
# one raw call (or one write through Python) and prints its label, a colon and "ok", the errno's
# name or a fact the kernel fixes:
#   - fsconfig's create asks CAP_SYS_ADMIN over the context's user namespace at the call, not at
#     the open, so a context opened with the capability and created without it is refused;
#   - the kernel keeps a group list sorted;
#   - a forced unmount asks the capability over the user namespace of the mount's superblock: a
#     tmpfs that a new user namespace mounted is its own, a bind of the first namespace's file
#     system is not;
#   - a mount that refuses to follow links (the sentry refuses MS_NOSYMFOLLOW: a known difference);
#   - a mount whose root is a directory does not move onto a file;
#   - an expiry of a path that is no mount point is refused;
#   - unshare of CLONE_THREAD, CLONE_SIGHAND and CLONE_VM is a no-op for a lone thread;
#   - setns refuses an O_PATH descriptor;
#   - a field of an id map is a number with no sign;
#   - a write of comm stops at its first NUL, and oom_score_adj parses with base 0: no sign after
#     another sign or after the 0x prefix, no lone sign, and a value past an int is out of range.
# A new namespace is a new user and mount namespace with no id map, its mounts made private. Each
# check that changes a namespace or a capability runs in a child, which flushes and ends with
# _exit(0). The directories and files of the checks are new ones in /tmp, made by the parent before
# the child starts (a user namespace without a map makes no inode) and removed by it at the end.
# The program prints no header and no status line.
python3 - <<'PY'
import ctypes
import errno
import os
import sys
import tempfile

libc = ctypes.CDLL(None, use_errno=True)
libc.syscall.restype = ctypes.c_long
MASK64 = (1 << 64) - 1

# x86-64 call numbers.
GETGROUPS, SETGROUPS, CAPGET, CAPSET = 115, 116, 125, 126
MOUNT, UMOUNT2, UNSHARE, SETNS, FSOPEN, FSCONFIG = 165, 166, 272, 308, 430, 431

CAP_V3 = 0x20080522
CAP_SYS_ADMIN = 21
FSCONFIG_CMD_CREATE = 6
CLONE_VM, CLONE_SIGHAND, CLONE_THREAD = 0x100, 0x800, 0x10000
CLONE_NEWNS, CLONE_NEWUSER = 0x20000, 0x10000000
MS_NOSYMFOLLOW, MS_BIND, MS_MOVE, MS_REC, MS_PRIVATE = 0x100, 0x1000, 0x2000, 0x4000, 0x40000
MNT_FORCE, MNT_EXPIRE = 1, 4


def arg(a):
    if isinstance(a, int):
        return ctypes.c_ulong(a & MASK64)
    if isinstance(a, str):
        return a.encode()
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


made = []


def new_dir():
    path = tempfile.mkdtemp(prefix="margs-", dir="/tmp")
    made.append(path)
    return path


def new_file():
    fd, path = tempfile.mkstemp(prefix="margs-", dir="/tmp")
    os.close(fd)
    made.append(path)
    return path


def child(check, *args):
    """Run one check in a child of its own, which flushes and ends with _exit(0)."""
    sys.stdout.flush()
    pid = os.fork()
    if pid == 0:
        try:
            check(*args)
        except Exception as exc:  # a failure of the probe itself, not of a call
            print("child error:", type(exc).__name__, flush=True)
        sys.stdout.flush()
        os._exit(0)
    os.waitpid(pid, 0)


def new_namespace(label):
    """A new user and mount namespace, no id map, every mount private."""
    r, e = call(UNSHARE, CLONE_NEWUSER | CLONE_NEWNS)
    if r < 0:
        line(label, "unshare " + name(e))
        return False
    call(MOUNT, 0, b"/", 0, MS_REC | MS_PRIVATE, 0)
    return True


def fsconfig_create():
    label = "fsconfig create no cap"
    fd, e = call(FSOPEN, b"tmpfs", 0)
    if fd < 0:
        line(label, "fsopen " + name(e))
        return
    hdr = (ctypes.c_uint32 * 2)(CAP_V3, 0)
    data = (ctypes.c_uint32 * 6)()
    call(CAPGET, hdr, data)
    data[0] &= ~(1 << CAP_SYS_ADMIN) & 0xFFFFFFFF  # the effective set's low word
    call(CAPSET, hdr, data)
    line(label, rp(call(FSCONFIG, fd, FSCONFIG_CMD_CREATE, 0, 0, 0)))


def groups_sorted():
    label = "setgroups sorted"
    given = (ctypes.c_uint32 * 5)(5, 3, 1, 4, 2)
    r, e = call(SETGROUPS, 5, given)
    if r < 0:
        line(label, name(e))
        return
    back = (ctypes.c_uint32 * 64)()
    count, e = call(GETGROUPS, 64, back)
    if count < 0:
        line(label, name(e))
        return
    print(label + ":", *back[:count], flush=True)


def forced_umounts(target, src):
    if not new_namespace("umount MNT_FORCE of its own tmpfs"):
        return
    r, e = call(MOUNT, b"none", target, b"tmpfs", 0, 0)
    if r < 0:
        print("umount MNT_FORCE in userns: mount failed", flush=True)
    else:
        line("umount MNT_FORCE of its own tmpfs", rp(call(UMOUNT2, target, MNT_FORCE)))
        line("umount plain after it", rp(call(UMOUNT2, target, 0)))
    r, e = call(MOUNT, src, target, 0, MS_BIND, 0)
    if r < 0:
        print("umount MNT_FORCE of a bind: mount failed", flush=True)
        return
    line("umount MNT_FORCE of a bind", rp(call(UMOUNT2, target, MNT_FORCE)))
    line("umount plain of the bind", rp(call(UMOUNT2, target, 0)))


def nosymfollow(target):
    label = "mount MS_NOSYMFOLLOW"
    if not new_namespace(label):
        return
    r, e = call(MOUNT, b"none", target, b"tmpfs", MS_NOSYMFOLLOW, 0)
    line(label, rp((r, e)))
    if r >= 0:
        call(UMOUNT2, target, 0)


def move_onto_file(src, dst):
    label = "mount MS_MOVE dir onto file"
    if not new_namespace(label):
        return
    r, e = call(MOUNT, b"none", src, b"tmpfs", 0, 0)
    if r < 0:
        line(label, "mount failed")
        return
    line(label, rp(call(MOUNT, src, dst, 0, MS_MOVE, 0)))


def expire_non_mount(target):
    label = "umount MNT_EXPIRE non-mount"
    if not new_namespace(label):
        return
    line(label, rp(call(UMOUNT2, target, MNT_EXPIRE)))


def lone_thread():
    line("unshare CLONE_THREAD lone", rp(call(UNSHARE, CLONE_THREAD)))
    line("unshare CLONE_SIGHAND lone", rp(call(UNSHARE, CLONE_SIGHAND)))
    line("unshare CLONE_VM lone", rp(call(UNSHARE, CLONE_VM)))


def setns_opath():
    label = "setns O_PATH uts"
    try:
        fd = os.open("/proc/self/ns/uts", os.O_PATH)
    except OSError as exc:
        line(label, "open " + name(exc.errno))
        return
    line(label, rp(call(SETNS, fd, 0)))


def write_once(path, text):
    """One open and one write: ok or the write's errno name; a failed open raises."""
    fd = os.open(path, os.O_WRONLY)
    try:
        os.write(fd, text)
        return "ok"
    except OSError as exc:
        return name(exc.errno)
    finally:
        os.close(fd)


def uid_map_sign():
    label = "uid_map +5"
    r, e = call(UNSHARE, CLONE_NEWUSER)
    if r < 0:
        line(label, "unshare " + name(e))
        return
    try:
        verdict = write_once("/proc/self/uid_map", b"0 +5 1")
    except OSError as exc:
        verdict = "open " + name(exc.errno)
    line(label, verdict)


def comm_nul():
    label = "comm after NUL"
    try:
        verdict = write_once("/proc/self/comm", b"ab\0cd")
        with open("/proc/self/comm", "rb") as f:
            got = f.read().strip()
        verdict = got.decode("latin-1").encode("unicode_escape").decode() if verdict == "ok" else verdict
    except OSError as exc:
        verdict = name(exc.errno)
    line(label, verdict)


def oom(label, text):
    """A write to oom_score_adj through a new open."""
    try:
        verdict = write_once("/proc/self/oom_score_adj", text)
    except OSError as exc:
        line(f"oom_score_adj {label}", "open " + name(exc.errno))
        return
    line(f"oom_score_adj {label}", verdict)


child(fsconfig_create)
child(groups_sorted)
child(forced_umounts, new_dir().encode(), new_dir().encode())
child(nosymfollow, new_dir().encode())
child(move_onto_file, new_dir().encode(), new_file().encode())
child(expire_non_mount, new_dir().encode())
child(lone_thread)
child(setns_opath)
child(uid_map_sign)
child(comm_nul)
oom("overflow", b"99999999999999999999")
oom("sign -+5", b"-+5")
oom("hex sign 0x-5", b"0x-5")
# Two more texts of the base-0 parser: a sign before another, and a sign with no digit.
oom("sign +-5", b"+-5")
oom("lone sign -", b"-")

for path in reversed(made):
    try:
        if os.path.isdir(path):
            os.rmdir(path)
        else:
            os.unlink(path)
    except OSError:
        pass
PY
