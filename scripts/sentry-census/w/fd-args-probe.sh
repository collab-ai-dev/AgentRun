# census: compare=output
# The argument checks of the calls on a descriptor that are not the data path, each a raw call
# through the C library's syscall with every integer passed as a 64-bit long, so a value above 32
# bits reaches the kernel whole and the exact errno shows: a descriptor of access mode 3 takes no
# lock, F_DUPFD looks the descriptor up before it reads its argument, FIONREAD on the kernel's own
# files, a sync of an O_PATH descriptor, getdents64 of a file that is no directory, the mask of
# inotify_add_watch, the order of timerfd_settime's checks, the name of memfd_create, and the
# terminal requests that answer with no job control. The probe is not root, so a controlling
# terminal taken through a write-only descriptor answers EPERM.
echo "== the descriptor and terminal argument checks"
python3 - <<'PY'
import ctypes, errno, os, shutil, sys, tempfile

libc = ctypes.CDLL(None, use_errno=True)
libc.syscall.restype = ctypes.c_long

NR = dict(open=2, ioctl=16, fcntl=72, flock=73, fsync=74, fdatasync=75, getdents64=217,
          inotify_add_watch=254, timerfd_settime=286, inotify_init1=294, memfd_create=319)
O_RDONLY, O_WRONLY, O_RDWR, O_NOCTTY = 0, 1, 2, 0o400
O_DIRECTORY, O_PATH = 0o200000, 0o10000000
FIONREAD, TIOCGPTN, TIOCSPTLCK, TIOCGPTPEER = 0x541B, 0x80045430, 0x40045431, 0x5441
TIOCSPGRP, TIOCSCTTY, F_DUPFD, F_SETLK, F_GETFL = 0x5410, 0x540E, 0, 6, 3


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


def ename(e):
    return errno.errorcode.get(e, "E%d" % e)


def rp(res):
    r, e = res
    return "ok" if r >= 0 else ename(e)


def close(fd):
    if fd >= 0:
        try:
            os.close(fd)
        except OSError:
            pass


def show(label, verdict):
    print("%s: %s" % (label, verdict), flush=True)


class Flock(ctypes.Structure):
    _fields_ = [("l_type", ctypes.c_short), ("l_whence", ctypes.c_short), ("l_start", ctypes.c_long),
                ("l_len", ctypes.c_long), ("l_pid", ctypes.c_int)]


class Timespec(ctypes.Structure):
    _fields_ = [("tv_sec", ctypes.c_long), ("tv_nsec", ctypes.c_long)]


class Itimerspec(ctypes.Structure):
    _fields_ = [("it_interval", Timespec), ("it_value", Timespec)]


base = tempfile.mkdtemp(prefix="fdargs-", dir="/tmp")
reg = base + "/reg"
open(reg, "w").close()
close(400)  # descriptor 400 stays closed for every check that names it
n = ctypes.c_int(0)  # one count serves the five FIONREAD checks
try:
    # Descriptors
    m3 = sc("open", reg, 3, 0)
    show("open with access mode 3", rp(m3))
    m3 = m3[0]
    show("flock on an access mode 3 descriptor", rp(sc("flock", m3, 2)))
    lock = Flock(0, 0, 0, 0, 0)
    show("F_SETLK read lock on access mode 3", rp(sc("fcntl", m3, F_SETLK, ctypes.byref(lock))))
    lock.l_type = 1
    show("F_SETLK write lock on access mode 3", rp(sc("fcntl", m3, F_SETLK, ctypes.byref(lock))))
    close(m3)
    show("F_DUPFD of a closed descriptor, huge arg", rp(sc("fcntl", 400, F_DUPFD, 0x100000000)))
    dup = sc("fcntl", 1, F_DUPFD, 0x100000000)
    show("F_DUPFD, an arg whose low half is zero", rp(dup))
    close(dup[0])
    for path, flags in (("/dev/null", O_RDONLY), ("/dev/zero", O_RDONLY), ("/dev/full", O_WRONLY),
                        ("/proc/self/status", O_RDONLY)):
        fd = sc("open", path, flags, 0)[0]
        r, e = sc("ioctl", fd, FIONREAD, ctypes.byref(n))
        show("FIONREAD of %s" % path, ename(e) if r < 0 else n.value)
        close(fd)
    fd = sc("open", base, O_DIRECTORY, 0)[0]
    show("FIONREAD of a directory", rp(sc("ioctl", fd, FIONREAD, ctypes.byref(n))))
    close(fd)
    fd = sc("open", reg, O_PATH, 0)[0]
    show("fsync of an O_PATH descriptor", rp(sc("fsync", fd)))
    show("fdatasync of an O_PATH descriptor", rp(sc("fdatasync", fd)))
    close(fd)
    fd = sc("open", "/dev/null", O_RDWR, 0)[0]
    show("fsync of /dev/null", rp(sc("fsync", fd)))
    close(fd)
    fd = sc("open", reg, O_RDONLY, 0)[0]
    buf = ctypes.create_string_buffer(1024)
    show("getdents64 of a regular file, count 0", rp(sc("getdents64", fd, buf, 0)))
    show("getdents64 of a regular file, a count", rp(sc("getdents64", fd, buf, 1024)))
    close(fd)
    ifd = sc("inotify_init1", 0)[0]
    show("inotify_add_watch, empty mask", rp(sc("inotify_add_watch", ifd, base, 0)))
    show("inotify_add_watch, IN_MASK_ADD|IN_MASK_CREATE",
         rp(sc("inotify_add_watch", ifd, base, 0x20000000 | 0x10000000)))
    close(ifd)
    show("timerfd_settime of a closed fd, NULL new", rp(sc("timerfd_settime", 400, 0, None, None)))
    good = Itimerspec()
    show("timerfd_settime of a closed fd, a bad flag", rp(sc("timerfd_settime", 400, 0x8, ctypes.byref(good), None)))
    bad = Itimerspec(Timespec(0, 0), Timespec(0, 2000000000))
    show("timerfd_settime of a closed fd, an invalid time", rp(sc("timerfd_settime", 400, 0, ctypes.byref(bad), None)))
    mfd = sc("memfd_create", b"a" * 250, 0)
    show("memfd_create of a 250-byte name", rp(mfd))
    close(mfd[0])
    mfd = sc("memfd_create", "probe", 0)
    show("memfd_create of a short name", rp(mfd))
    close(mfd[0])

    # Terminals
    def ptmx():
        r, e = sc("open", "/dev/ptmx", O_RDWR | O_NOCTTY, 0)
        if r < 0:
            return r, e, None
        number = ctypes.c_uint(0)
        sc("ioctl", r, TIOCGPTN, ctypes.byref(number))
        return r, 0, "/dev/pts/%d" % number.value

    mfd, e, slave = ptmx()
    if mfd < 0:
        show("open /dev/ptmx", ename(e))
    else:
        locked = sc("open", slave, O_RDWR | O_NOCTTY, 0)
        show("slave open while the pty is locked", rp(locked))
        close(locked[0])
        show("TIOCSPTLCK with a NULL pointer", rp(sc("ioctl", mfd, TIOCSPTLCK, None)))
        zero = ctypes.c_int(0)
        sc("ioctl", mfd, TIOCSPTLCK, ctypes.byref(zero))
        sfd = sc("open", slave, O_RDWR | O_NOCTTY, 0)
        show("slave open after the unlock", rp(sfd))
        sfd = sfd[0]
        peer, e = sc("ioctl", mfd, TIOCGPTPEER, O_NOCTTY | O_RDONLY)
        if peer < 0:
            show("TIOCGPTPEER", ename(e))
        else:
            mode = sc("fcntl", peer, F_GETFL, 0)[0] & 3
            show("TIOCGPTPEER access mode", {0: "O_RDONLY", 2: "O_RDWR"}.get(mode, mode))
            close(peer)
        other = sc("ioctl", sfd, TIOCGPTPEER, O_RDWR | O_NOCTTY)
        show("TIOCGPTPEER through a slave", rp(other))
        close(other[0])
        close(sfd)
        close(mfd)
    fd = sc("open", "/dev/null", O_RDONLY, 0)[0]
    group = ctypes.c_int(os.getpgrp())
    show("TIOCSPGRP on /dev/null", rp(sc("ioctl", fd, TIOCSPGRP, ctypes.byref(group))))
    close(fd)
    sys.stdout.flush()
    mfd, e, slave = ptmx()
    if mfd >= 0:
        zero = ctypes.c_int(0)
        sc("ioctl", mfd, TIOCSPTLCK, ctypes.byref(zero))
    pid = os.fork()
    if pid == 0:
        try:
            # A session leader with no terminal, through a descriptor that does not read.
            os.setsid()
            fd = sc("open", slave or "/dev/pts/none", O_WRONLY | O_NOCTTY, 0)[0]
            show("TIOCSCTTY through a write-only descriptor", rp(sc("ioctl", fd, TIOCSCTTY, 0)))
        finally:
            os._exit(0)  # never the parent's cleanup
    os.waitpid(pid, 0)
    close(mfd)
finally:
    shutil.rmtree(base, ignore_errors=True)
PY
echo "rc=$?"
