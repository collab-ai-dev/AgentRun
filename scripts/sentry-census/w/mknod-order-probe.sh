# census: compare=output
# mknod answers in the kernel's order: the kind of the node before the path, then the name, a
# trailing slash and the rights on the directory, and last EPERM for a device that a caller with no
# CAP_MKNOD asks for. A trailing slash makes nothing, and a removed working directory comes before
# the missing capability. The raw call mknodat, so a call may pass no path at all; the directory of
# /tmp it makes stays behind. Each line is an errno name or a verdict.
echo "== mknod's order of checks"
python3 - <<'PY'
import ctypes
import errno
import os
import stat
import tempfile

libc = ctypes.CDLL(None, use_errno=True)
libc.syscall.restype = ctypes.c_long
MKNODAT, AT_FDCWD = 259, -100


def rp(path, mode, dev=259):
    arg = ctypes.c_char_p(path.encode()) if path is not None else ctypes.c_void_p(0)
    ctypes.set_errno(0)
    r = libc.syscall(ctypes.c_long(MKNODAT), ctypes.c_long(AT_FDCWD), arg, ctypes.c_long(mode), ctypes.c_long(dev))
    return "ok" if r == 0 else errno.errorcode[ctypes.get_errno()]


base = tempfile.mkdtemp(prefix="mknod-", dir="/tmp")
os.close(os.open(base + "/file", os.O_CREAT | os.O_WRONLY, 0o644))
os.mkdir(base + "/ro", 0o555)
chr_, blk, reg, fifo = stat.S_IFCHR | 0o600, stat.S_IFBLK | 0o600, stat.S_IFREG | 0o644, stat.S_IFIFO | 0o644
print(f"a kind that no file has, no path: {rp(None, 0o030000 | 0o644)}")
print(f"a link's kind, no path: {rp(None, stat.S_IFLNK | 0o644)}")
print(f"a directory's kind, no path: {rp(None, stat.S_IFDIR | 0o755)}")
print(f"a device, no path: {rp(None, chr_)}")
print(f"a device: {rp(base + '/dev', chr_)}")
print(f"a block device: {rp(base + '/blk', blk)}")
print(f"a device at a name that exists: {rp(base + '/file', chr_)}")
print(f"a device in a missing directory: {rp(base + '/none/dev', chr_)}")
print(f"a device in a directory with no write: {rp(base + '/ro/dev', chr_)}")
print(f"a device with a trailing slash: {rp(base + '/dev2/', chr_)}")
print(f"a file with a trailing slash: {rp(base + '/new/', reg)}")
print(f"a file that exists, with a trailing slash: {rp(base + '/file/', reg)}")
print(f"a fifo: {rp(base + '/fifo', fifo)}")
print(f"names left: {sorted(os.listdir(base))}")
os.mkdir(base + "/gone")
os.chdir(base + "/gone")
os.rmdir(base + "/gone")
print(f"a device in a removed directory: {rp('dev', chr_)}")
print(f"a fifo in a removed directory: {rp('fifo', fifo, 0)}")
PY
echo "rc=$?"
