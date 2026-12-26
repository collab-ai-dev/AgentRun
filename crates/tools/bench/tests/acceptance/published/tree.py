"""Run in a guest as root. `first` to `fourth` change its root as a tenant may; `list` writes one line
to /tmp/listing for each path of the root, with everything a reader of the path can see of it."""

import fcntl
import hashlib
import json
import os
import shutil
import socket
import stat
import struct
import sys

LIB = "/usr/lib/python3.14"
DATA = "/data"
# What the platform mounts or writes at each start.
OURS = {"/dev", "/proc", "/sys", "/run", "/tmp"} | {
    f"/etc/{name}" for name in ("hosts", "hostname", "machine-id", "resolv.conf")
}


def acl(*entries):
    """An ACL as the kernel's calls take it."""
    return struct.pack("<I", 2) + b"".join(struct.pack("<HHI", *entry) for entry in entries)


NONE = 0xFFFFFFFF
# What the mode 0640 says, and that the user 1000 reads.
ONE_READER = acl((1, 6, NONE), (2, 4, 1000), (4, 4, NONE), (0x10, 4, NONE), (0x20, 0, NONE))


def write(path, data, mode=0o644):
    with open(path, "wb") as out:
        out.write(data)
    os.chmod(path, mode)


def first():
    os.makedirs(f"{DATA}/acl")
    write(f"{DATA}/acl/file", b"an access ACL\n", 0o640)
    os.setxattr(f"{DATA}/acl/file", "system.posix_acl_access", ONE_READER)
    default = acl((1, 7, NONE), (4, 5, NONE), (8, 7, 1000), (0x10, 7, NONE), (0x20, 5, NONE))
    os.setxattr(f"{DATA}/acl", "system.posix_acl_default", default)
    write(f"{DATA}/acl/inherits", b"made under a default ACL\n")

    write(f"{DATA}/capable", b"#!/bin/true\n", 0o755)
    os.setxattr(f"{DATA}/capable", "security.capability", struct.pack("<IIIII", 0x02000001, 1 << 10, 0, 0, 0))
    os.setxattr(f"{DATA}/capable", "user.note", bytes(range(256)))

    os.mkdir(f"{DATA}/links")
    write(f"{DATA}/links/a", b"one file of three names\n")
    os.link(f"{DATA}/links/a", f"{DATA}/links/b")
    os.link(f"{DATA}/links/a", f"{DATA}/c")
    os.symlink("links/a", f"{DATA}/to-a")
    os.link(f"{DATA}/to-a", f"{DATA}/to-a-too", follow_symlinks=False)
    os.mkdir(f"{DATA}/pairs")
    for name in ("p", "q"):
        write(f"{DATA}/pairs/{name}", name.encode())
    os.link(f"{DATA}/pairs/p", f"{DATA}/pairs/p-too")
    os.link(f"{DATA}/pairs/q", f"{DATA}/q-outside")
    os.symlink("x" * 900, f"{DATA}/long-target")

    # Metadata copies, a redirected directory, an opaque one and whiteouts.
    os.chmod(f"{LIB}/os.py", 0o600)
    os.chown(f"{LIB}/string/__init__.py", 1234, 70000)
    os.rename(f"{LIB}/xmlrpc", f"{DATA}/moved")
    write(f"{DATA}/moved/added", b"in a directory that moved\n")
    # Changes under a directory that moved, at each depth: what did not change is still there.
    os.rename(f"{LIB}/email", f"{DATA}/mail")
    with open(f"{DATA}/mail/mime/text.py", "ab") as out:
        out.write(b"# written after the move\n")
    os.chmod(f"{DATA}/mail/mime/base.py", 0o600)
    os.unlink(f"{DATA}/mail/mime/audio.py")
    os.rename(f"{DATA}/mail/mime", f"{DATA}/mail/kinds")
    os.rename(f"{DATA}/mail/header.py", f"{DATA}/mail/head.py")
    os.rename(f"{DATA}/mail/kinds/image.py", f"{DATA}/image.py")
    assert os.path.exists(f"{DATA}/mail/kinds/message.py")
    shutil.rmtree(f"{LIB}/wsgiref")
    os.mkdir(f"{LIB}/wsgiref", 0o711)
    write(f"{LIB}/wsgiref/only", b"in a directory made again\n")
    shutil.rmtree(f"{LIB}/curses")

    # Holes, and blocks far apart on the disk.
    with open(f"{DATA}/sparse", "wb") as out:
        out.write(b"start")
        out.seek(150 << 20)
        out.write(b"middle")
        out.truncate(200 << 20)
    with open(f"{DATA}/even", "wb") as even, open(f"{DATA}/odd", "wb") as odd:
        for i in range(200):
            for out in (even, odd):
                out.seek(i * 8192)
                out.write(bytes([i]) * 4096)
                out.flush()
                os.fsync(out.fileno())

    names = os.fsencode(f"{DATA}/names")
    os.mkdir(names)
    for name in (b"\xff\xfe", b"two\nlines", b"n" * 255, " é字".encode(), b"-"):
        write(names + b"/" + name, name)
    os.mkdir(f"{DATA}/flat")
    for i in range(3000):
        write(f"{DATA}/flat/{i:05}", str(i).encode())

    os.mkfifo(f"{DATA}/fifo", 0o622)
    os.mknod(f"{DATA}/null", stat.S_IFCHR | 0o666, os.makedev(1, 3))
    os.mkdir(f"{DATA}/sticky")
    os.chmod(f"{DATA}/sticky", 0o3777)
    socket.socket(socket.AF_UNIX).bind(f"{DATA}/socket")
    os.utime(f"{DATA}/capable", ns=(0, 1_000_000_007_123_456_789))

    os.makedirs(f"{DATA}/deep")
    os.chdir(f"{DATA}/deep")
    for _ in range(1500):
        os.mkdir("d")
        os.chdir("d")
    write("bottom", b"3,000 bytes down\n")
    os.chdir("/")
    indirect()


def indirect():
    """A file mapped by indirect blocks, as `chattr -e` leaves one."""
    path = f"{DATA}/indirect"
    write(path, b"".join(bytes([i]) * 4096 for i in range(12)))
    os.sync()
    get, put, extents = 0x80086601, 0x40086602, 0x80000
    file = os.open(f"/run/agentrun-storage/root/upper{path}", os.O_RDONLY)
    flags = struct.unpack("<q", fcntl.ioctl(file, get, bytes(8)))[0]
    fcntl.ioctl(file, put, struct.pack("<q", flags & ~extents))
    flags = struct.unpack("<q", fcntl.ioctl(file, get, bytes(8)))[0]
    assert not flags & extents
    os.close(file)


def second():
    # The three names are the version's now. The guest writes through one and gives it another name:
    # the two others are still names of the file it wrote.
    with open(f"{DATA}/links/a", "ab") as out:
        out.write(b"written in the second sandbox\n")
    os.rename(f"{DATA}/links/a", f"{DATA}/links/z")
    assert open(f"{DATA}/links/b", "rb").read().endswith(b"second sandbox\n")
    assert os.stat(f"{DATA}/c").st_ino == os.stat(f"{DATA}/links/z").st_ino
    # A directory that moved before moves again, and takes the place of another.
    os.rename(f"{DATA}/moved", f"{LIB}/curses")
    os.rename(f"{DATA}/flat", f"{DATA}/moved")
    for i in range(0, 3000, 3):
        os.chmod(f"{DATA}/moved/{i:05}", 0o600)
    # Files of several names under it: one that nothing changed, and one changed by its name outside.
    os.rename(f"{DATA}/pairs", f"{DATA}/twos")
    with open(f"{DATA}/q-outside", "ab") as out:
        out.write(b" written")
    assert open(f"{DATA}/twos/q", "rb").read() == b"q written"
    # The first change of these is to their ACLs.
    os.removexattr(f"{DATA}/acl/file", "system.posix_acl_access")
    os.setxattr(f"{LIB}/abc.py", "system.posix_acl_access", ONE_READER)
    os.setxattr(f"{LIB}/json", "system.posix_acl_default", ONE_READER)


def third():
    # A file written by a name that then goes shows the change at the others.
    with open(f"{DATA}/c", "ab") as out:
        out.write(b"written in the third sandbox\n")
    os.unlink(f"{DATA}/c")
    assert open(f"{DATA}/links/z", "rb").read().endswith(b"third sandbox\n")
    os.chmod(f"{DATA}/twos/p", 0o604)
    os.unlink(f"{DATA}/twos/p")
    assert os.stat(f"{DATA}/twos/p-too").st_mode & 0o777 == 0o604
    os.rename(f"{DATA}/mail", f"{DATA}/letters")
    write(f"{DATA}/letters/kinds/third", b"three deep in what moved twice\n")


def fourth():
    # The version has as many layers as it may: this change and the last become one.
    shutil.rmtree(f"{DATA}/moved")
    os.mkdir(f"{DATA}/moved")
    write(f"{DATA}/moved/00001", b"anew\n")
    os.rename(f"{DATA}/letters/kinds", f"{DATA}/letters/sorts")
    os.unlink(f"{DATA}/letters/sorts/third")
    with open(f"{DATA}/links/b", "ab") as out:
        out.write(b"written in the fourth sandbox\n")
    os.link(f"{DATA}/links/b", f"{DATA}/links/new")
    os.rename(f"{LIB}/wsgiref", f"{DATA}/anew")
    os.unlink(f"{DATA}/sparse")
    os.chmod(f"{DATA}/even", 0o640)


def seen(path, names):
    found = os.lstat(path)
    kind = stat.S_IFMT(found.st_mode)
    line = {
        "mode": oct(found.st_mode),
        "owner": [found.st_uid, found.st_gid],
        "xattrs": {
            name: os.getxattr(path, name, follow_symlinks=False).hex()
            for name in sorted(os.listxattr(path, follow_symlinks=False))
        },
    }
    if kind != stat.S_IFDIR:
        line["mtime"] = found.st_mtime_ns
        line["names"] = names[found.st_ino]
    if kind == stat.S_IFREG:
        digest = hashlib.sha256()
        with open(path, "rb") as data:
            while piece := data.read(1 << 20):
                digest.update(piece)
        line["data"] = [found.st_size, digest.hexdigest()]
    elif kind == stat.S_IFLNK:
        line["target"] = os.readlink(path).hex()
    elif kind in (stat.S_IFCHR, stat.S_IFBLK):
        line["device"] = found.st_rdev
    return line


def listed():
    paths, names = [], {}
    pending = [b"/"]
    ours = {os.fsencode(path) for path in OURS}
    while pending:
        here = pending.pop()
        for entry in os.scandir(here):
            found = entry.stat(follow_symlinks=False)
            if entry.path in ours or stat.S_ISSOCK(found.st_mode):
                continue
            paths.append(entry.path)
            if stat.S_ISDIR(found.st_mode):
                if not os.path.ismount(entry.path):
                    pending.append(entry.path)
            else:
                names.setdefault(found.st_ino, []).append(entry.path.hex())
    for linked in names.values():
        linked.sort()
    with open("/tmp/listing", "w") as out:
        for path in sorted(paths):
            print(path.hex(), json.dumps(seen(path, names), sort_keys=True), file=out)


verbs = {"first": first, "second": second, "third": third, "fourth": fourth, "list": listed}
verbs[sys.argv[1]]()
