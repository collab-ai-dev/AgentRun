# census: compare=output
# The target of a symbolic link of each length around the sizes a reader keeps for it (1 to 4,095
# bytes, and 4,096 which no link may hold), on the tmpfs and on the root's file system, read by path
# and through a directory's descriptor, into buffers that hold the target, that hold one byte less,
# and of 255, 256 and 1 byte. A reader that takes a short buffer first must give the same bytes as
# one read and leave the rest of the buffer alone. Each line is a count and a checksum of the
# bytes, or an errno name.
t=$(mktemp -d) || exit 1
r=$(mktemp -d "$HOME/longlink.XXXXXX") || exit 1
trap 'rm -rf "$t" "$r"' EXIT
python3 - "$t" "$r" <<'PY'
import ctypes
import errno
import os
import sys
import zlib

libc = ctypes.CDLL(None, use_errno=True)
libc.readlink.argtypes = [ctypes.c_char_p, ctypes.c_void_p, ctypes.c_size_t]
libc.readlink.restype = ctypes.c_ssize_t
libc.readlinkat.argtypes = [ctypes.c_int, ctypes.c_char_p, ctypes.c_void_p, ctypes.c_size_t]
libc.readlinkat.restype = ctypes.c_ssize_t
PATTERN = b"0123456789abcdef" * 257


def one(call, *args, size):
    """One read: a buffer of max(size, 1) + 8 bytes, the first size + 8 of them 0x55."""
    buf = ctypes.create_string_buffer(max(size, 1) + 8)
    ctypes.memset(buf, 0x55, size + 8)
    ctypes.set_errno(0)
    n = call(*args, buf, size)
    if n < 0:
        return errno.errorcode[ctypes.get_errno()]
    raw = buf.raw
    rest = "kept" if all(b == 0x55 for b in raw[n:size + 8]) else "written"
    return f"{n} crc {zlib.crc32(raw[:n]) & 0xffffffff:08x}, the rest {rest}"


for label, top in (("tmpfs", sys.argv[1]), ("root", sys.argv[2])):
    top = os.path.abspath(top).encode()
    dirfd = os.open(top, os.O_RDONLY | os.O_DIRECTORY)
    for n in (1, 100, 254, 255, 256, 257, 511, 1000, 4000, 4094, 4095, 4096):
        name = b"l%d" % n
        try:
            os.symlink(PATTERN[:n], top + b"/" + name)
        except OSError as e:
            print(f"{label}, a target of {n} bytes: {errno.errorcode[e.errno]}", flush=True)
            continue
        for size in sorted({4096, n + 1, n, max(n - 1, 1), 256, 255, 1}):
            by_path = one(libc.readlink, top + b"/" + name, size=size)
            by_dir = one(libc.readlinkat, dirfd, name, size=size)
            same = "the same through the directory" if by_dir == by_path else f"through the directory: {by_dir}"
            print(f"{label}, a target of {n} bytes into {size}: {by_path}; {same}", flush=True)
    os.close(os.open(top + b"/file", os.O_CREAT | os.O_WRONLY, 0o644))
    for what, name in (("a file", b"file"), ("a missing name", b"none"), ("the directory", b".")):
        for size in (255, 256, 4096):
            print(f"{label}, {what} into {size}: {one(libc.readlinkat, dirfd, name, size=size)}", flush=True)
    print(f"{label}, a buffer of no byte: {one(libc.readlinkat, dirfd, b'l256', size=0)}", flush=True)
    os.close(dirfd)
PY
