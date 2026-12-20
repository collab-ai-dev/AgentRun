# census: compare=output
# Names that are not UTF-8 (a Latin-1 byte, two lone bytes, a valid name followed by a cut one), the
# valid name of U+10FFFF, the last of the range that a sentry may use to escape such bytes, and a
# plain ASCII name, through every path use: each name a directory holding a file whose name is not
# UTF-8 either (made, renamed, listed), a link through it, a working directory, its /proc link, a
# mapping's path in /proc/self/maps, and a Unix socket. Each check prints its caption as a Python
# bytes literal, then "ok" and its value or the errno name, so every line is ASCII. The directory,
# from mkdtemp under /tmp, is never removed; its name is never printed.
python3 - <<'PY'
import errno
import mmap
import os
import socket
import tempfile

d = os.fsencode(tempfile.mkdtemp())
os.chdir(d)
NAMES = [b"caf\xe9", b"\xff\xfe", b"\xf4\x8f\xbf\xbf", b"\xf4\x8f\xbf\xbf\xf4", b"ok"]


def check(caption, fn):
    try:
        value = fn()
    except OSError as e:
        print(caption, errno.errorcode.get(e.errno, e.errno), flush=True)
        return
    if isinstance(value, (int, bool, bytes, list)):
        print(caption, "ok", value, flush=True)
    else:
        print(caption, "ok", flush=True)


def create(path):
    os.close(os.open(path, os.O_CREAT | os.O_WRONLY, 0o644))
    return 0


for n in NAMES:
    check(b"mkdir " + n, lambda: os.mkdir(n) or 0)
    check(b"stat " + n, lambda: os.stat(n).st_nlink)
    check(b"create " + n + b"/f\x80", lambda: create(n + b"/f\x80"))
    check(b"rename " + n + b"/f\x80", lambda: os.rename(n + b"/f\x80", n + b"/g\xc3") or 0)
    check(b"listdir " + n, lambda: os.listdir(n))

check(b"listdir", lambda: sorted(os.listdir(d)) == sorted(NAMES))

os.symlink(b"caf\xe9/g\xc3", b"l\xe9")
check(b"readlink", lambda: os.readlink(b"l\xe9"))
check(b"open via link", lambda: os.close(os.open(b"l\xe9", os.O_RDONLY)) or 0)
check(b"realpath", lambda: os.path.realpath(b"l\xe9") == d + b"/caf\xe9/g\xc3")

here = d + b"/\xff\xfe"
os.chdir(b"\xff\xfe")
check(b"getcwd", lambda: os.getcwdb() == here)
check(b"proc cwd", lambda: os.readlink(b"/proc/self/cwd") == here)

fd = os.open(b"g\xc3", os.O_RDWR)
os.write(fd, b"x" * 4096)
target = here + b"/g\xc3"
check(b"proc fd", lambda: os.readlink(b"/proc/self/fd/%d" % fd) == target)
mapping = mmap.mmap(fd, 4096)


def in_maps():
    with open("/proc/self/maps", "rb") as f:
        return any(target in line for line in f)


check(b"maps", in_maps)
mapping.close()
os.close(fd)

os.chdir(d)
sock_path = d + b"/s\xe9"
server = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
client = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
check(b"bind", lambda: server.bind(sock_path) or 0)
check(b"name", lambda: os.fsencode(server.getsockname()) == sock_path)
server.listen(1)
check(b"connect", lambda: client.connect(sock_path) or 0)
check(b"peer", lambda: os.fsencode(client.getpeername()) == sock_path)


def in_net_unix():
    with open("/proc/net/unix", "rb") as f:
        return any(sock_path in line for line in f)


check(b"proc net unix", in_net_unix)
client.close()
server.close()

os.chdir(b"/")


def rmtree(n):
    os.unlink(d + b"/" + n + b"/g\xc3")
    os.rmdir(d + b"/" + n)
    return 0


for n in NAMES:
    check(b"rmtree " + n, lambda: rmtree(n))
PY
