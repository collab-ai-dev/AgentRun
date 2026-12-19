# census: compare=output
# Path edges that the test suites of PHP and Node.js met: a trailing slash on a file and on a link
# to one, through the calls that take a path; a rename of a directory to a name with a slash; a
# mkdir through `..`; Unix socket paths of 108 and 109 bytes, which Python refuses itself, and one of
# 107 bytes (the length PHP cuts to) bound, named, connected and bound again, for stream and
# datagram sockets, leaving no file of a sentry's long-path handling in /tmp; and a working
# directory that was removed. Each check prints "<name> ok", with the value when it is a number or a
# verdict, or "<name> <ERRNO>" (None when Python refuses an address before any call). The
# directory, from mkdtemp under /tmp, is never removed; its name is never printed.
export LC_ALL=C
python3 - <<'PY'
import ctypes
import errno
import os
import socket
import tempfile

libc = ctypes.CDLL(None, use_errno=True)
libc.access.argtypes = [ctypes.c_char_p, ctypes.c_int]

d = tempfile.mkdtemp()
os.chdir(d)
open("f", "w").close()
os.symlink("f", "l")
os.mkdir("dir")


def check(name, fn):
    try:
        value = fn()
    except OSError as e:
        print(name, errno.errorcode.get(e.errno, e.errno), flush=True)
        return
    if isinstance(value, (int, bool)):
        print(name, "ok", value, flush=True)
    else:
        print(name, "ok", flush=True)


def access(path):
    ctypes.set_errno(0)
    if libc.access(path.encode(), os.F_OK) != 0:
        e = ctypes.get_errno()
        raise OSError(e, os.strerror(e))
    return 0


def unlink_quietly(path):
    try:
        os.unlink(path)
    except OSError:
        pass


check("readlink l/", lambda: os.readlink("l/"))
check("readlink l", lambda: len(os.readlink("l")))
check("stat f/", lambda: os.stat("f/"))
check("rename f/ g", lambda: os.rename("f/", "g") or 0)
check("rename f g/", lambda: os.rename("f", "g/") or 0)
check("rename dir dir2/", lambda: os.rename("dir", "dir2/") or 0)
check("open f/", lambda: os.close(os.open("f/", os.O_RDONLY)) or 0)
check("access f/", lambda: access("f/"))
check("access l/", lambda: access("l/"))
check("access dir/", lambda: access("dir/"))
check("chmod f/", lambda: os.chmod("f/", 0o644) or 0)
check("utime f/", lambda: os.utime("f/") or 0)
check("chown f/", lambda: os.chown("f/", -1, -1) or 0)
check("link f/ h", lambda: os.link("f/", "h") or 0)
check("truncate f/", lambda: os.truncate("f/", 0) or 0)
check("statvfs f/", lambda: os.statvfs("f/"))
check("unlink f/", lambda: os.unlink("f/") or 0)

check("mkdir x/../y (x missing)", lambda: os.mkdir("x/../y") or 0)
check("mkdir dir/..", lambda: os.mkdir("dir/..") or 0)
os.mkdir("x")
check("mkdir x/../y", lambda: os.mkdir("x/../y") or 0)
check("mkdir x/../y/z", lambda: os.mkdir("x/../y/z") or 0)

# 108 bytes with the end byte that a path needs: Python refuses it itself, before any call.
path108 = d + "/" + "s" * (107 - len(d))
s1 = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
check("bind 107", lambda: s1.bind(path108) or len(path108))
s1.close()
s2 = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
check("bind 108", lambda: s2.bind((path108 + "t").encode()) or len(path108) + 1)
s2.close()

long_path = "/tmp/" + "a" * 102
unlink_quietly(long_path)
server = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
client = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
third = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
check("bind long 107", lambda: server.bind(long_path) or len(long_path))
check("name long 107", lambda: server.getsockname() == long_path)
server.listen(1)
check("connect long 107", lambda: client.connect(long_path) or 0)
check("peer long 107", lambda: client.getpeername() == long_path)
check("bind again 107", lambda: third.bind(long_path) or len(long_path))
for s in (third, client, server):
    s.close()
unlink_quietly(long_path)
check("listing 107", lambda: not any(n.startswith(".agentrun-sentry") for n in os.listdir("/tmp")))

dgram_path = "/tmp/" + "d" * 102
unlink_quietly(dgram_path)
receiver = socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM)
sender = socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM)
check("dgram bind long", lambda: receiver.bind(dgram_path) or 0)
check("dgram send long", lambda: sender.sendto(b"x", dgram_path))
check("dgram recv long", lambda: len(receiver.recv(4)))
sender.close()
receiver.close()
unlink_quietly(dgram_path)

os.mkdir("gone")
os.chdir("gone")
os.rmdir(d + "/gone")
check("getcwd removed", lambda: len(os.getcwd()))
check("stat . removed", lambda: os.stat(".").st_nlink)
check("open . removed", lambda: os.close(os.open(".", os.O_RDONLY)) or 0)
check("mkdir in removed", lambda: os.mkdir("n") or 0)
os.chdir(d)
PY
