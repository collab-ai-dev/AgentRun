# census: user=root compare=output
# The extended attributes of files that no real file of a disk is behind. A long listing asks every
# file it lists for its attributes and its label, and so do tar --xattrs, rsync -X and cp -a, so one
# wrong answer prints an error line for each file. For each of 19 files of /proc, /dev and /sys,
# following links and not, the probe asks for its list of names and for five names (a label, an
# access list, a user name, a trusted name and a name of no namespace); a file system that keeps no
# attribute answers with an empty list and its own error. Then the same through the links of
# /proc/self/fd of a socket, a pipe, a plain file, a file of /proc and /dev/null, and through those
# descriptors; a set and a remove of a user name on files of /proc, /dev and /sys; the opens and the
# stat of a socket's link, which opens only with O_PATH. Last the listings: ls -la of directories of
# /proc, /dev and /sys, with a socket among its descriptors, and the count of its error lines (an
# entry that vanishes while ls runs, "No such file", is not counted). /sys/fs/cgroup is asked by the
# listing only: natively it is an empty directory of sysfs, in the sentry a cgroup2.
# Answers: an errno name, "names=<n>" for a list, "value of <n> bytes" for a value, "ok".
export LC_ALL=C
set -e
d=$(mktemp -d)
trap 'rm -rf "$d"' EXIT
: > "$d/plain"
python3 - "$d" <<'PY'
import errno
import os
import socket
import subprocess
import sys

work = sys.argv[1]
NAMES = [b"security.selinux", b"system.posix_acl_access", b"user.probe", b"trusted.probe", b"other.probe"]


def answer(f, *a, **k):
    try:
        v = f(*a, **k)
    except OSError as e:
        return errno.errorcode.get(e.errno, "errno %d" % e.errno)
    if isinstance(v, list):
        return "names=%d" % len(v)
    if isinstance(v, bytes):
        return "value of %d bytes" % len(v)
    return "ok"


def ask(what, target):
    for mode, follow in (("follow", True), ("nofollow", False)):
        head = "%-30s %-8s" % (what, mode)
        print("%s list: %s" % (head, answer(os.listxattr, target, follow_symlinks=follow)))
        for name in NAMES:
            print("%s get %s: %s" % (head, name.decode(), answer(os.getxattr, target, name, follow_symlinks=follow)))


sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
rd, wr = os.pipe()
plain = os.open(os.path.join(work, "plain"), os.O_RDONLY)
meminfo = os.open("/proc/meminfo", os.O_RDONLY)
null = os.open("/dev/null", os.O_RDONLY)

for p in ["/proc", "/proc/self", "/proc/self/fd", "/proc/self/status", "/proc/meminfo", "/proc/sys/kernel/ostype",
          "/proc/self/exe", "/proc/self/cwd", "/dev", "/dev/null", "/dev/zero", "/dev/urandom", "/dev/tty",
          "/dev/pts", "/dev/pts/ptmx", "/dev/shm", "/sys", "/sys/devices/system/cpu",
          "/sys/devices/system/cpu/online"]:
    ask(p, p)

links = [("a socket", sock.fileno()), ("a pipe", rd), ("a plain file", plain), ("a file of /proc", meminfo),
         ("/dev/null", null)]
for what, fd in links:
    ask("the link of " + what, "/proc/self/fd/%d" % fd)

for what, fd in [("a socket", sock.fileno()), ("a pipe", rd), ("a file of /proc", meminfo), ("/dev/null", null),
                 ("a plain file", plain)]:
    head = "descriptor of %-16s" % what
    print("%s list: %s" % (head, answer(os.listxattr, fd)))
    for name in NAMES:
        print("%s get %s: %s" % (head, name.decode(), answer(os.getxattr, fd, name)))

for p in ["/proc/self/status", "/dev/null", "/sys"]:
    print("%-30s set user.probe: %s" % (p, answer(os.setxattr, p, b"user.probe", b"1")))
    print("%-30s remove user.probe: %s" % (p, answer(os.removexattr, p, b"user.probe")))

link = "/proc/self/fd/%d" % sock.fileno()
for label, flags in (("O_PATH", os.O_PATH), ("O_PATH and O_NOFOLLOW", os.O_PATH | os.O_NOFOLLOW),
                     ("O_RDONLY", os.O_RDONLY), ("O_RDWR", os.O_RDWR)):
    try:
        os.close(os.open(link, flags))
        got = "ok"
    except OSError as e:
        got = errno.errorcode.get(e.errno, "errno %d" % e.errno)
    print("open of a socket's link, %s: %s" % (label, got))
try:
    print("stat of a socket's link is a socket: ok %s" % oct(os.stat(link).st_mode & 0o170000))
except OSError as e:
    print("stat of a socket's link is a socket: %s" % errno.errorcode.get(e.errno, "errno %d" % e.errno))
sys.stdout.flush()

for p in ["/proc", "/proc/self", "/proc/self/fd", "/proc/sys/kernel", "/dev", "/dev/pts", "/sys", "/sys/fs/cgroup",
          "/sys/devices/system/cpu"]:
    r = subprocess.run(["ls", "-la", p], stdout=subprocess.DEVNULL, stderr=subprocess.PIPE,
                       pass_fds=(sock.fileno(),))
    errs = [l for l in r.stderr.decode(errors="replace").splitlines() if "No such file" not in l]
    print("ls -la %-26s status %d, %d lines of errors" % (p, r.returncode, len(errs)))
    for l in errs[:3]:
        print("    " + l)
PY
echo "xattr-probe done"
