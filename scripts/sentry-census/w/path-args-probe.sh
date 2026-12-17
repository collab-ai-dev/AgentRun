# census: user=root compare=output
# The argument checks of the path calls, as root, each a raw call through the C library's syscall
# with every integer passed as a 64-bit long, so the exact errno shows and a value above 32 bits
# reaches the kernel whole: the flag bits that open drops and openat2 refuses, the rules of
# O_TMPFILE and of O_DIRECTORY|O_CREAT before the lookup, readlink's int-wide size and an O_PATH
# descriptor's empty name, the bounds and flags of an extended attribute's name, a trailing slash
# after a file, a NULL path to the stat calls, a truncate of a file that is not regular, the order of
# a create on a read-only bind mount in a private mount namespace (EEXIST and ENOENT before EROFS),
# and, in a child that drops to uid and gid 65534, the truncate checks of a caller who may not write.
echo "== the path calls' argument checks"
python3 - <<'PY'
import ctypes, errno, os, shutil, sys, tempfile

libc = ctypes.CDLL(None, use_errno=True)
libc.syscall.restype = ctypes.c_long

NR = dict(open=2, truncate=76, setxattr=188, getxattr=191, newfstatat=262, readlinkat=267, statx=332,
          openat2=437, unshare=272, mount=165, umount2=166, setgroups=116, setgid=106, setuid=105)
AT_FDCWD = -100
O_RDONLY, O_WRONLY, O_RDWR, O_CREAT, O_EXCL = 0, 1, 2, 0o100, 0o200
O_DIRECTORY, O_NOFOLLOW, O_PATH, __O_TMPFILE = 0o200000, 0o400000, 0o10000000, 0o20000000
O_TMPFILE = __O_TMPFILE | O_DIRECTORY
UNKNOWN = 0x80000000  # a bit that no open flag uses
MS_RDONLY, MS_REMOUNT, MS_BIND, MS_REC, MS_PRIVATE = 1, 32, 4096, 16384, 262144


def arg(a):
    if isinstance(a, int):
        return ctypes.c_long(a)
    if isinstance(a, str):
        return ctypes.c_char_p(a.encode())
    if isinstance(a, bytes):
        return ctypes.c_char_p(a)
    return a  # None, a ctypes buffer or a pointer


def sc(name, *args):
    """A raw call: (result, errno)."""
    ctypes.set_errno(0)
    r = libc.syscall(ctypes.c_long(NR[name]), *[arg(a) for a in args])
    return r, (ctypes.get_errno() if r < 0 else 0)


def rp(res):
    r, e = res
    return "ok" if r >= 0 else errno.errorcode.get(e, "E%d" % e)


def show(label, verdict):
    print("%s: %s" % (label, verdict), flush=True)


def opened(label, path, flags):
    """open(path, flags, 0o644), its verdict, and a descriptor it gets closed."""
    res = sc("open", path, flags, 0o644)
    show(label, rp(res))
    if res[0] >= 0:
        os.close(res[0])


base = tempfile.mkdtemp(prefix="path-", dir="/tmp")
os.chmod(base, 0o777)
reg, now, link = base + "/reg", base + "/now", base + "/lnk"
open(reg, "w").close()
os.chmod(reg, 0o666)
open(now, "w").close()
os.chmod(now, 0o644)  # root's: others may read it and not write it
ro = base + "/ro"
private = False
try:
    # Flags, sizes and names
    opened("open of an unknown flag bit", reg, O_WRONLY | UNKNOWN)
    how = (ctypes.c_uint64 * 3)(O_RDONLY, 0, 0)
    res = sc("openat2", AT_FDCWD, reg, how, 24)
    show("openat2 of a known flag", rp(res))
    if res[0] >= 0:
        os.close(res[0])
    how = (ctypes.c_uint64 * 3)(O_RDONLY | UNKNOWN, 0, 0)
    res = sc("openat2", AT_FDCWD, reg, how, 24)
    show("openat2 of an unknown flag bit", rp(res))
    if res[0] >= 0:
        os.close(res[0])
    opened("O_DIRECTORY|O_CREAT", base + "/nd", O_DIRECTORY | O_CREAT | O_WRONLY)
    opened("O_TMPFILE|O_RDONLY (no write)", base, O_TMPFILE | O_RDONLY)
    opened("O_TMPFILE|O_CREAT", base, O_TMPFILE | O_CREAT | O_WRONLY)
    opened("__O_TMPFILE without O_DIRECTORY", base, __O_TMPFILE | O_WRONLY)
    opened("O_TMPFILE|O_WRONLY on a writable dir", base, O_TMPFILE | O_WRONLY)
    os.symlink("0123456789", link)
    buf = ctypes.create_string_buffer(64)
    show("readlink, size with a high half set", sc("readlinkat", AT_FDCWD, link, buf, 0x100000005)[0])
    show("readlink, size that is zero as an int", rp(sc("readlinkat", AT_FDCWD, link, buf, 0x100000000)))
    lfd = sc("open", link, O_PATH | O_NOFOLLOW, 0)[0]
    show("readlinkat of an O_PATH symlink, empty name", sc("readlinkat", lfd, "", buf, 64)[0])
    if lfd >= 0:
        os.close(lfd)
    long_name = "user." + "a" * 251  # 256 bytes, one past the longest name
    show("getxattr, empty name, file present", rp(sc("getxattr", reg, "", None, 0)))
    show("getxattr, a 256-byte name, file present", rp(sc("getxattr", reg, long_name, None, 0)))
    show("getxattr, a valid unset name", rp(sc("getxattr", reg, "user.none", None, 0)))
    show("setxattr, empty name, missing path", rp(sc("setxattr", "/no/such/p", "", "v", 1, 0)))
    show("setxattr, a 256-byte name, missing path", rp(sc("setxattr", "/no/such/p", long_name, "v", 1, 0)))
    show("setxattr, a bad flag, missing path", rp(sc("setxattr", "/no/such/p", "user.x", "v", 1, 0x4)))
    opened('open("/dev/null/")', "/dev/null/", O_RDONLY)
    opened('open("/proc/self/status/")', "/proc/self/status/", O_RDONLY)
    rfd = sc("open", reg, O_RDONLY, 0)[0]
    st = ctypes.create_string_buffer(256)
    show("newfstatat, NULL path with AT_EMPTY_PATH", rp(sc("newfstatat", rfd, None, st, 0x1000)))
    show("newfstatat of a sync-type flag", rp(sc("newfstatat", AT_FDCWD, reg, st, 0x2000)))
    show("statx, NULL path, no AT_EMPTY_PATH", rp(sc("statx", AT_FDCWD, None, 0, 0x7FF, st)))
    if rfd >= 0:
        os.close(rfd)
    show("truncate of /dev/null", rp(sc("truncate", "/dev/null", 0)))
    show("truncate of /dev/ptmx", rp(sc("truncate", "/dev/ptmx", 0)))
    show("truncate of /proc", rp(sc("truncate", "/proc", 0)))

    # A create on a read-only mount: no result of the setup is checked.
    src = base + "/src"
    private = sc("unshare", 0x20000)[0] == 0  # CLONE_NEWNS
    if private:  # never change the propagation of the guest's own namespace
        sc("mount", None, "/", None, MS_REC | MS_PRIVATE, None)
    os.mkdir(src)
    os.mkdir(ro)
    open(src + "/f", "w").close()
    if private:
        sc("mount", src, ro, None, MS_BIND, None)
        sc("mount", None, ro, None, MS_BIND | MS_REMOUNT | MS_RDONLY, None)
    opened("ro open O_CREAT|O_EXCL of a name that exists", ro + "/f", O_CREAT | O_EXCL | O_WRONLY)
    opened("ro open O_CREAT in a missing directory", ro + "/none/x", O_CREAT | O_WRONLY)
    opened("ro open O_CREAT of an absent last name", ro + "/new", O_CREAT | O_WRONLY)
    opened("ro open for writing of a file that exists", ro + "/f", O_WRONLY)
    opened("ro open for reading", ro + "/f", O_RDONLY)
    opened("ro open O_CREAT for reading of a name that exists", ro + "/f", O_CREAT | O_RDONLY)

    # A caller who may not write the file: a child that drops its rights.
    sys.stdout.flush()
    pid = os.fork()
    if pid == 0:
        try:
            sc("setgroups", 0, None)
            sc("setgid", 65534)
            sc("setuid", 65534)
            show("truncate of a readable /proc file, len -1", rp(sc("truncate", "/proc/self/status", -1)))
            show("truncate of a readable /proc file, len 0", rp(sc("truncate", "/proc/self/status", 0)))
            show("truncate of a file with no write, len 0", rp(sc("truncate", now, 0)))
        finally:
            os._exit(0)  # never the parent's cleanup
    os.waitpid(pid, 0)
finally:
    if private:
        sc("umount2", ro, 0)  # the bind lives in this process's own namespace
    shutil.rmtree(base, ignore_errors=True)
PY
echo "rc=$?"
