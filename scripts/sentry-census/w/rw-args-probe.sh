# census: compare=output
# The refused and edge arguments of the read and write family, each printed as its errno name or a
# fact that the kernel fixes. Every call is a raw call through the C library's syscall with each
# integer passed as a 64-bit long, so a count, an offset or a flag word above 32 bits reaches the
# kernel whole; a few setup steps use Python's own calls. The checks, in order:
#  - a transfer that the sentry serves itself: the cut of a write at MAX_RW_COUNT (0x7FFFF000), a
#    count whose sign bit is set, a buffer that is not mapped;
#  - descriptors that read and write nothing: O_PATH and access mode 3 under every I/O call;
#  - a vector of no bytes to a datagram socket, and the offset check of preadv and pwritev on a pipe
#    before the kind check; preadv2 and pwritev2 of no bytes before their flags;
#  - the width of copy_file_range's flags, lseek of an unknown whence and of a descriptor that only
#    polls, a positioned read of an event, timer or inotify descriptor;
#  - the inputs that sendfile takes into a pipe and into a file (four of these lines differ on
#    purpose: the sentry takes a regular file alone as the input of sendfile);
#  - the bytes that splice leaves in its input when its output is full or short;
#  - the files of /proc as the input and the output of splice and sendfile;
#  - RLIMIT_FSIZE beside the refusals of copy_file_range, in a child that reports through a pipe.
# The program takes the temporary directory as its argument; the script removes it at the end.
d=$(mktemp -d)
trap 'rm -rf "$d"' EXIT
python3 - "$d" <<'PY'
import ctypes, errno, os, pty, resource, select, signal, socket, struct, sys

d = sys.argv[1]
libc = ctypes.CDLL(None, use_errno=True)
libc.syscall.restype = ctypes.c_long

NR = dict(read=0, write=1, open=2, lseek=8, pread64=17, pwrite64=18, writev=20, sendfile=40, recvfrom=45,
          socketpair=53, splice=275, timerfd_create=283, signalfd4=289, eventfd2=290, epoll_create1=291,
          pipe2=293, inotify_init1=294, preadv=295, pwritev=296, memfd_create=319, copy_file_range=326,
          preadv2=327, pwritev2=328, openat=257)
AT_FDCWD = -100
O_RDONLY, O_WRONLY, O_RDWR, O_CREAT, O_TRUNC, O_NONBLOCK = 0, 1, 2, 0o100, 0o1000, 0o4000
O_PATH = 0x200000
MSG_DONTWAIT = 0x40
RWF_HIPRI = 1
SPLICE_F_NONBLOCK = 2
SEEK_SET = 0
AF_UNIX, SOCK_DGRAM = 1, 2
CLOCK_MONOTONIC = 1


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
    """ok for a result of 0 or more, else the errno's name."""
    r, e = res
    return "ok" if r >= 0 else ename(e)


def num(res):
    """The result as a decimal when it is 0 or more, else the errno's name."""
    r, e = res
    return str(r) if r >= 0 else ename(e)


def line(label, verdict):
    print("%s: %s" % (label, verdict), flush=True)


def fd_of(res):
    return res[0]


def drain(fd):
    """Every byte a non-blocking descriptor holds now."""
    got = b""
    while True:
        try:
            chunk = os.read(fd, 65536)
        except (BlockingIOError, InterruptedError):
            return got
        if not chunk:
            return got
        got += chunk


def fill(fd, pages):
    """Writes of one page of x each to a non-blocking pipe, stopping where it is full."""
    for _ in range(pages):
        try:
            os.write(fd, b"x" * 4096)
        except BlockingIOError:
            return


def pipe(read_blocks=True, write_blocks=True):
    r, w = os.pipe()
    os.set_blocking(r, read_blocks)
    os.set_blocking(w, write_blocks)
    return r, w


class Iovec(ctypes.Structure):
    _fields_ = [("base", ctypes.c_void_p), ("len", ctypes.c_size_t)]


B = ctypes.create_string_buffer(64)
iov = Iovec(ctypes.addressof(B), 1)
IOV = ctypes.byref(iov)

# ---- A transfer that the sentry serves itself
z = fd_of(sc("open", "/dev/zero", O_RDWR, 0))
line("write of /dev/zero cut at MAX_RW_COUNT", num(sc("write", z, B, 0x100000000)))
line("read of /dev/zero, count sign bit set", rp(sc("read", z, B, -1)))
line("read of /dev/zero into an unmapped buffer", rp(sc("read", z, None, 16)))

# ---- Descriptors that read and write nothing
open(d + "/opath", "w").close()
open(d + "/mode3", "w").close()
res = sc("openat", AT_FDCWD, d + "/opath", O_PATH, 0)
line("O_PATH open", rp(res))
pf = fd_of(res)
line("read of an O_PATH descriptor", rp(sc("read", pf, B, 1)))
line("write of an O_PATH descriptor", rp(sc("write", pf, B, 1)))
line("lseek of an O_PATH descriptor", rp(sc("lseek", pf, 0, SEEK_SET)))
line("pread of an O_PATH descriptor", rp(sc("pread64", pf, B, 1, 0)))
line("preadv of an O_PATH descriptor", rp(sc("preadv", pf, IOV, 1, 0, 0)))
res = sc("openat", AT_FDCWD, d + "/mode3", 3, 0)  # neither read nor write
line("open with access mode 3", rp(res))
f3 = fd_of(res)
line("read of an access-mode-3 descriptor", rp(sc("read", f3, B, 1)))
line("write of an access-mode-3 descriptor", rp(sc("write", f3, B, 1)))

# ---- A vector of no bytes, and the order of the vectored calls
sv = (ctypes.c_int * 2)()
sc("socketpair", AF_UNIX, SOCK_DGRAM, 0, sv)
iov.len = 0
line("writev of 0 bytes to a datagram socket", rp(sc("writev", sv[0], IOV, 1)))
line("the datagram socket peer then reads", rp(sc("recvfrom", sv[1], B, 16, MSG_DONTWAIT, None, None)))
p = (ctypes.c_int * 2)()
sc("pipe2", p, 0)
iov.len = 1
# The low and the high half of the offset -1 are each the 32-bit 0xFFFFFFFF, passed as the int it is,
# so each register holds it sign-extended. On x86-64 the kernel takes the offset from the low
# register alone, which then reads -1: the offset check answers before the kind check of a pipe.
MINUS_ONE_HALF = -1  # 0xFFFFFFFF as a signed 32-bit int
line("preadv of a pipe at offset -1", rp(sc("preadv", p[0], IOV, 1, MINUS_ONE_HALF, MINUS_ONE_HALF)))
line("preadv of a pipe at offset 0", rp(sc("preadv", p[0], IOV, 1, 0, 0)))
line("pwritev of a pipe at offset -1", rp(sc("pwritev", p[1], IOV, 1, MINUS_ONE_HALF, MINUS_ONE_HALF)))
line("pwritev of a pipe at offset 0", rp(sc("pwritev", p[1], IOV, 1, 0, 0)))
v = fd_of(sc("openat", AT_FDCWD, d + "/v", O_RDWR | O_CREAT | O_TRUNC, 0o644))
iov.len = 0
line("preadv2 of a zero total, RWF_HIPRI", rp(sc("preadv2", v, IOV, 1, 0, 0, RWF_HIPRI)))
line("preadv2 of a zero total, unknown flag", rp(sc("preadv2", v, IOV, 1, 0, 0, 0x40000000)))
line("pwritev2 of a zero total, unknown flag", rp(sc("pwritev2", v, IOV, 1, 0, 0, 0x40000000)))

# ---- The flags of copy_file_range, and lseek
with open(d + "/src", "wb") as f:
    f.write(b"content")
open(d + "/dst", "wb").close()
s = fd_of(sc("openat", AT_FDCWD, d + "/src", O_RDONLY, 0))
t = fd_of(sc("openat", AT_FDCWD, d + "/dst", O_WRONLY, 0))
off_in, off_out = ctypes.c_int64(0), ctypes.c_int64(0)
line("copy_file_range with a high-bit flag",
     num(sc("copy_file_range", s, ctypes.byref(off_in), t, ctypes.byref(off_out), 7, 0x100000000)))
off_in.value, off_out.value = 0, 0
line("copy_file_range with flag bit 1",
     rp(sc("copy_file_range", s, ctypes.byref(off_in), t, ctypes.byref(off_out), 7, 1)))
line("lseek of /dev/zero with whence 99", rp(sc("lseek", z, 0, 99)))
os.close(z)
empty = ctypes.c_uint64(0)
sfd = fd_of(sc("signalfd4", -1, ctypes.byref(empty), 8, 0))
line("lseek of a signalfd", rp(sc("lseek", sfd, 0, SEEK_SET)))
epfd = fd_of(sc("epoll_create1", 0))
line("lseek of an epoll descriptor", rp(sc("lseek", epfd, 0, SEEK_SET)))
ev = fd_of(sc("eventfd2", 0, 0))
line("pread of an eventfd", rp(sc("pread64", ev, B, 8, 0)))
tf = fd_of(sc("timerfd_create", CLOCK_MONOTONIC, 0))
line("pread of a timerfd", rp(sc("pread64", tf, B, 8, 0)))
ino = fd_of(sc("inotify_init1", 0))
line("pread of an inotify descriptor", rp(sc("pread64", ino, B, 16, 0)))

# ---- The inputs of sendfile: each into a pipe whose write end does not block, then into a file
sock, peer = socket.socketpair()
peer.send(b"abcd")
zero_in = os.open("/dev/zero", os.O_RDONLY)
master, slave = pty.openpty()
os.write(master, b"line\n")
_, pipe_w = pipe(write_blocks=False)
with open(d + "/sendfile-in", "wb") as f:
    f.write(b"0123")
file_in = os.open(d + "/sendfile-in", os.O_RDONLY)
file_out = os.open(d + "/sendfile-out", os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
for label, fd in (("a socket", sock.fileno()), ("a terminal", slave), ("/dev/zero", zero_in)):
    line("sendfile of %s into a pipe" % label, num(sc("sendfile", pipe_w, fd, None, 4)))
    line("sendfile of %s into a file" % label, rp(sc("sendfile", file_out, fd, None, 4)))
line("sendfile of a regular file into a pipe", num(sc("sendfile", pipe_w, file_in, None, 4)))

# ---- The bytes that splice leaves in its input
master, slave = pty.openpty()
os.set_blocking(master, False)
os.set_blocking(slave, False)
os.write(master, b"abc\n")
select.select([slave], [], [], 5)
full_r, full_w = pipe(False, False)
fill(full_w, 16)
line("splice of a terminal into a full pipe",
     rp(sc("splice", slave, None, full_w, None, 64, SPLICE_F_NONBLOCK)))
try:
    kept = os.read(slave, 64) == b"abc\n"
except OSError:
    kept = False
line("the terminal then reads its line", "kept" if kept else "lost")
os.close(full_r)
os.close(full_w)

drain(master)  # the echo of the line
try:
    os.write(slave, b"d" * 6000)
except BlockingIOError:
    pass
select.select([master], [], [], 5)
room_r, room_w = pipe(False, False)
fill(room_w, 15)  # one page stays free
line("splice of a master into a pipe with room for a page",
     rp(sc("splice", master, None, room_w, None, 65536, SPLICE_F_NONBLOCK)))
total = drain(room_r).count(b"d")
while total < 6000:
    ready, _, _ = select.select([master], [], [], 5)
    if not ready:
        break
    try:
        chunk = os.read(master, 65536)
    except BlockingIOError:
        continue
    except OSError:
        break
    if not chunk:
        break
    total += chunk.count(b"d")
line("the bytes of the slave after it", "all there" if total == 6000 else "lost")

_, pw = pipe()
null = fd_of(sc("open", "/dev/null", O_RDONLY, 0))
line("splice of /dev/null into a pipe", rp(sc("splice", null, None, pw, None, 64, SPLICE_F_NONBLOCK)))
mem = fd_of(sc("open", "/proc/self/mem", O_RDONLY, 0))
line("splice of /proc/self/mem into a pipe", rp(sc("splice", mem, None, pw, None, 64, SPLICE_F_NONBLOCK)))
signal.pthread_sigmask(signal.SIG_BLOCK, {signal.SIGUSR1})
os.kill(os.getpid(), signal.SIGUSR1)
usr1 = ctypes.c_uint64(1 << (signal.SIGUSR1 - 1))
sigfd = fd_of(sc("signalfd4", -1, ctypes.byref(usr1), 8, 0))
line("splice of a signalfd into a pipe", rp(sc("splice", sigfd, None, pw, None, 64, SPLICE_F_NONBLOCK)))
line("the signal of the signalfd after it", "pending" if signal.SIGUSR1 in signal.sigpending() else "gone")
signal.sigtimedwait([signal.SIGUSR1], 0)
line("sendfile of /proc/self/mem into a pipe", rp(sc("sendfile", pw, mem, None, 64)))

# ---- The files of /proc as an input: a splice and a sendfile of 16 bytes each into a blocking pipe
_, pw = pipe()
for path in ("/proc/self/status", "/proc/self/net/dev", "/proc/swaps", "/proc/self/mountinfo", "/proc/version",
             "/proc/sys/kernel/hostname"):
    r, e = sc("open", path, O_RDONLY, 0)
    if r < 0:
        line("open %s" % path, ename(e))
        continue
    line("splice of %s into a pipe" % path, rp(sc("splice", r, None, pw, None, 16, SPLICE_F_NONBLOCK)))
    line("sendfile of %s into a pipe" % path, rp(sc("sendfile", pw, r, None, 16)))
    if path == "/proc/self/status":
        line("sendfile of no bytes of /proc/self/status into a pipe", num(sc("sendfile", pw, r, None, 0)))
    os.close(r)

# ---- The files of /proc and the devices as an output
box_r, box_w = pipe(read_blocks=False)
os.write(box_w, b"box")
comm = fd_of(sc("open", "/proc/self/comm", O_WRONLY, 0))
line("splice of a pipe into /proc/self/comm", rp(sc("splice", box_r, None, comm, None, 3, SPLICE_F_NONBLOCK)))
try:
    kept = os.read(box_r, 64) == b"box"
except OSError:
    kept = False
line("the pipe's bytes after it", "kept" if kept else "lost")
fd = os.open(d + "/sendfile-src", os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
os.write(fd, struct.pack("<Q", 1))
os.close(fd)
src = fd_of(sc("open", d + "/sendfile-src", O_RDONLY, 0))
at = ctypes.c_int64(0)
line("sendfile of a regular file into /proc/self/comm", rp(sc("sendfile", comm, src, ctypes.byref(at), 8)))
full = fd_of(sc("open", "/dev/full", O_WRONLY, 0))
at.value = 0
line("sendfile of a regular file into /dev/full", rp(sc("sendfile", full, src, ctypes.byref(at), 8)))
evn = fd_of(sc("eventfd2", 0, O_NONBLOCK))
at.value = 0
line("sendfile of a regular file into an eventfd", rp(sc("sendfile", evn, src, ctypes.byref(at), 8)))
try:
    count = struct.unpack("<Q", os.read(evn, 8))[0]
except BlockingIOError:
    count = 0
line("the eventfd's count after it", count)

# ---- The file size limit, in a child whose lines come back through a pipe
sys.stdout.flush()
back_r, back_w = os.pipe()
pid = os.fork()
if pid == 0:
    try:
        os.close(back_r)
        caught = [False]

        def on_xfsz(signum, frame):
            caught[0] = True

        def verdict(label, res):
            # Entering a Python function runs a pending Python-level handler first.
            return "%s: %s %s\n" % (label, rp(res), "SIGXFSZ" if caught[0] else "no-signal")

        def check(label, name, *args):
            caught[0] = False
            return verdict(label, sc(name, *args))

        signal.signal(signal.SIGXFSZ, on_xfsz)
        resource.setrlimit(resource.RLIMIT_FSIZE, (4096, 4096))
        out = ""
        mf = fd_of(sc("memfd_create", "rlim", 0))
        out += check("memfd write past RLIMIT_FSIZE", "pwrite64", mf, B, 1, 4096)
        out += check("empty write at RLIMIT_FSIZE", "pwrite64", mf, B, 0, 4096)
        lim = fd_of(sc("openat", AT_FDCWD, d + "/lim", O_RDWR | O_CREAT | O_TRUNC, 0o644))
        a, b = ctypes.c_int64(0), ctypes.c_int64(4096)
        out += check("copy_file_range across file systems at RLIMIT_FSIZE", "copy_file_range",
                     mf, ctypes.byref(a), lim, ctypes.byref(b), 1, 0)
        lim2 = fd_of(sc("openat", AT_FDCWD, d + "/lim2", O_RDWR | O_CREAT | O_TRUNC, 0o644))
        a.value, b.value = 1, 4096
        out += check("copy_file_range whose offsets wrap at RLIMIT_FSIZE", "copy_file_range",
                     lim, ctypes.byref(a), lim2, ctypes.byref(b), -1, 0)
        a.value, b.value = 0, 4096
        out += check("copy_file_range within one file system at RLIMIT_FSIZE", "copy_file_range",
                     lim, ctypes.byref(a), lim2, ctypes.byref(b), 1, 0)
        os.write(back_w, out.encode())
    finally:
        os._exit(0)  # never the parent's cleanup
os.close(back_w)
got = b""
while True:
    chunk = os.read(back_r, 4096)
    if not chunk:
        break
    got += chunk
os.waitpid(pid, 0)
sys.stdout.write(got.decode())
sys.stdout.flush()
PY
echo "rc=$?"
