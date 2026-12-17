# census: user=root compare=output
# Each call that makes a name answers in the kernel's order: for a link the old name first, then
# EEXIST for a new name that exists (a trailing slash included), then ENOENT for a trailing slash on
# a call that makes no directory, and only then EROFS for a read-only mount; a bind of a Unix socket
# answers EADDRINUSE for a name that exists. A trailing slash makes nothing. Run in a mount
# namespace of its own, on a read-only bind of a directory of /tmp; the directory stays behind.
# Each line is an errno name or a verdict.
echo "== the order of a create's checks"
python3 - <<'PY'
import ctypes
import errno
import os
import socket
import stat
import tempfile

libc = ctypes.CDLL(None, use_errno=True)
libc.mount.argtypes = [ctypes.c_char_p, ctypes.c_char_p, ctypes.c_char_p, ctypes.c_ulong, ctypes.c_void_p]


def mount(src, dst, flags):
    if libc.mount(src, dst, None, flags, None) != 0:
        e = ctypes.get_errno()
        raise OSError(e, os.strerror(e), dst)


def rp(call, *args):
    try:
        call(*args)
        return "ok"
    except OSError as e:
        return errno.errorcode[e.errno]


def bind(path):
    s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    try:
        s.bind(path)
    finally:
        s.close()


os.unshare(os.CLONE_NEWNS)
mount(None, b"/", 16384 + 262144)
base = tempfile.mkdtemp(prefix="create-", dir="/tmp")
src, ro = base + "/src", base + "/ro"
os.mkdir(src)
os.mkdir(ro)
os.close(os.open(src + "/f", os.O_CREAT | os.O_WRONLY, 0o644))
os.mkdir(src + "/d")
bind(src + "/sock")
mount(src.encode(), ro.encode(), 4096)
mount(None, ro.encode(), 4096 + 32 + 1)

fifo = stat.S_IFIFO | 0o644
for w in ("f", "d", "new"):
    p = f"{ro}/{w}"
    print(f"ro mkdir {w}: {rp(os.mkdir, p, 0o777)}")
    print(f"ro mkdir {w}/: {rp(os.mkdir, p + '/', 0o777)}")
    print(f"ro mknod {w}: {rp(os.mknod, p, fifo, 0)}")
    print(f"ro mknod {w}/: {rp(os.mknod, p + '/', fifo, 0)}")
    print(f"ro symlink {w}: {rp(os.symlink, 't', p)}")
    print(f"ro symlink {w}/: {rp(os.symlink, 't', p + '/')}")
    print(f"ro link into {w}: {rp(os.link, ro + '/f', p)}")
    print(f"ro link into {w}/: {rp(os.link, ro + '/f', p + '/')}")
    print(f"ro link of a missing name into {w}: {rp(os.link, ro + '/none', p)}")

print(f"ro link into a missing directory: {rp(os.link, ro + '/f', ro + '/none/x')}")
print(f"ro link of a missing name into a missing directory: {rp(os.link, ro + '/none', ro + '/none/x')}")
print(f"ro mkdir in a missing directory: {rp(os.mkdir, ro + '/none/x', 0o777)}")
for w in ("sock", "f", "new"):
    print(f"ro bind {w}: {rp(bind, ro + '/' + w)}")

print(f"symlink new/: {rp(os.symlink, 't', src + '/new/')}")
print(f"link into new/: {rp(os.link, src + '/f', src + '/new2/')}")
print(f"link into f/: {rp(os.link, src + '/d', src + '/f/')}")
print(f"link of a missing name into f/x: {rp(os.link, src + '/none', src + '/f/x')}")
print(f"names left: {sorted(os.listdir(src))}")
PY
echo "rc=$?"
