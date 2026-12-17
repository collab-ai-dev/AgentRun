# census: user=root compare=output
# The extended attributes of files that no real file of a disk is behind. A long listing asks every
# file it lists for its attributes and its label, and so do tar --xattrs and cp -a, so one wrong
# answer prints an error line for each file. For each file of /proc, /dev and /sys the probe asks
# for its list of names, for an unset user name, for the labels that a listing asks for, and for a
# trusted name; a file system that keeps no attribute of that kind answers with an empty list and
# the error of that file system, which differs between the nodes of a devpts instance and the rest
# of /dev. Then the same through a descriptor's link in /proc/<pid>/fd, which a call that follows it
# asks of the file and a call that does not asks of the link itself, and through the descriptors of
# a file, a socket, a pipe, an eventfd and an O_PATH open; a socket's link opens only with O_PATH.
# Last the error lines and statuses of ls -la, tar --xattrs and cp -a over those trees: only the
# error lines, and with any path of the probe's own directory replaced, so every line is fixed.
export LC_ALL=C
d=$(mktemp -d)
trap 'rm -rf "$d"' EXIT
python3 - "$d" <<'PY'
import errno, os, re, socket, sys

work = sys.argv[1]


def R(f, *a, **k):
    try:
        v = f(*a, **k)
    except OSError as e:
        return errno.errorcode.get(e.errno, "errno %d" % e.errno)
    if isinstance(v, list):
        return "%d names%s" % (len(v), (": " + " ".join(sorted(v))) if v else "")
    if isinstance(v, bytes):
        return "%d bytes" % len(v)
    return "ok"


def opened(path, flags):
    try:
        fd = os.open(path, flags)
    except OSError as e:
        return errno.errorcode.get(e.errno, "errno %d" % e.errno)
    out = R(os.listxattr, fd) if flags & os.O_PATH else "ok"
    os.close(fd)
    return out


def shown(path):
    try:
        t = os.readlink(path)
    except OSError as e:
        return errno.errorcode.get(e.errno, "errno %d" % e.errno)
    return re.sub(r"\[\d+\]", "[]", t.replace(work, "WORK"))


def ask(what, target, follow=True):
    print("%s: list %s, user.none %s, security.selinux %s, system.posix_acl_access %s, trusted.t %s"
          % (what, R(os.listxattr, target, follow_symlinks=follow),
             R(os.getxattr, target, b"user.none", follow_symlinks=follow),
             R(os.getxattr, target, b"security.selinux", follow_symlinks=follow),
             R(os.getxattr, target, b"system.posix_acl_access", follow_symlinks=follow),
             R(os.getxattr, target, b"trusted.t", follow_symlinks=follow)))


master, slave = os.openpty()
paths = ["/proc", "/proc/self", "/proc/self/status", "/proc/self/cmdline", "/proc/self/fd",
         "/proc/self/maps", "/proc/sys/kernel/hostname", "/proc/uptime", "/dev", "/dev/null",
         "/dev/zero", "/dev/full", "/dev/ptmx", "/dev/pts", "/dev/pts/ptmx", "/dev/shm", "/sys",
         "/sys/kernel", "/sys/fs", "/sys/fs/cgroup", "/sys/devices/system/cpu/online", "/sys/class"]
for p in paths:
    ask(p, p)
ask("a pty slave", os.ttyname(slave))
ask("a pty slave, no follow", os.ttyname(slave), follow=False)
print("a pty master by descriptor: list %s, user.none %s" %
      (R(os.listxattr, master), R(os.getxattr, master, b"user.none")))
print("a pty slave by descriptor: list %s, user.none %s" %
      (R(os.listxattr, slave), R(os.getxattr, slave, b"user.none")))

reg = os.open(os.path.join(work, "file"), os.O_RDWR | os.O_CREAT, 0o600)
kset = R(os.setxattr, reg, b"user.k", b"1")
sk = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
rd, wr = os.pipe()
ev = os.eventfd(0)
po = os.open(os.path.join(work, "file"), os.O_PATH)
kinds = [("a file", reg), ("a socket", sk.fileno()), ("a pipe", rd), ("an eventfd", ev),
         ("an O_PATH open", po)]
for what, fd in kinds:
    link = "/proc/self/fd/%d" % fd
    ask("the link of " + what, link)
    ask("the link of " + what + ", no follow", link, follow=False)
    print("%s by descriptor: list %s, user.none %s, security.selinux %s, trusted.t %s" %
          (what, R(os.listxattr, fd), R(os.getxattr, fd, b"user.none"),
           R(os.getxattr, fd, b"security.selinux"), R(os.getxattr, fd, b"trusted.t")))
    print("%s: an open of its link %s, with O_PATH: list %s; its link reads %s, lstat says a link: %s"
          % (what, opened(link, os.O_RDONLY), opened(link, os.O_PATH), shown(link),
             os.path.islink(link)))
print("a set of user.k on a file %s and its read back: %s, through its own link: %s" %
      (kset, R(os.getxattr, reg, b"user.k"), R(os.getxattr, "/proc/self/fd/%d" % reg, b"user.k")))
print("a set through a file's link: %s; of a socket's link: %s" %
      (R(os.setxattr, "/proc/self/fd/%d" % reg, b"user.m", b"2"),
       R(os.setxattr, "/proc/self/fd/%d" % sk.fileno(), b"user.m", b"2")))
print("a remove of a name no file holds: %s" % R(os.removexattr, reg, b"user.gone"))
PY
errlines() {
  [ -n "$err" ] && printf '%s\n' "$err" | sed -e "s|$d|WORK|g" -e "s/^/  $1: /"
  return 0
}
for p in /proc /proc/self /proc/self/fd /proc/sys /dev /dev/pts /dev/shm /sys /sys/fs /sys/fs/cgroup /sys/kernel /sys/class/net; do
  err=$(ls -la "$p" 2>&1 >/dev/null)
  echo "ls -la $p: status $?, error lines $(printf '%s' "$err" | grep -c . )"
  errlines ls
done
cd / || exit 1
err=$(tar --xattrs --warning=no-file-ignored -cf /dev/null dev/null dev/zero dev/ptmx dev/pts/ptmx proc/self/status proc/uptime sys/kernel/vmcoreinfo sys/devices/system/cpu/online 2>&1 >/dev/null)
echo "tar --xattrs of nodes of /dev, /proc and /sys: status $?, error lines $(printf '%s' "$err" | grep -c . )"
errlines tar
err=$(cp -a /dev/null /dev/zero /dev/ptmx /proc/self/status /proc/uptime /sys/kernel/vmcoreinfo /sys/devices/system/cpu/online "$d/" 2>&1 >/dev/null)
echo "cp -a of nodes of /dev, /proc and /sys: status $?, error lines $(printf '%s' "$err" | grep -c . )"
errlines cp
