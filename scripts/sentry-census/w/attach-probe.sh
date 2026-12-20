# census: compare=output
# HotSpot's attach path, played by one Python process as a JVM and jcmd play it on Linux: the
# socket .java_pid is bound under a temporary name, made mode 0600 and renamed into place; its mode
# is read by its plain path and through /proc/self/root and /proc/<pid>/root; the attach file is
# made through /proc/<pid>/cwd; a client connects through /proc/<pid>/root; NSpid names the
# process's own id alone. Each check prints "<name> ok <value>" or "<name> <ERRNO>"; no line holds
# a pid or a path. The directory is named after the pid, which the first process of every sentry
# shares, so a directory that an earlier round left is removed first; it is never removed after.
python3 - <<'PY'
import errno
import os
import shutil
import socket
import stat

pid = os.getpid()
d = "/tmp/attach-probe-%d" % pid
shutil.rmtree(d, ignore_errors=True)
os.mkdir(d)
path = d + "/.java_pid"
server = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
server.bind(path + ".tmp")
server.listen(5)
os.chmod(path + ".tmp", 0o600)
os.rename(path + ".tmp", path)
proc_root = "/proc/%d/root" % pid


def check(name, fn):
    try:
        value = fn()
    except OSError as e:
        print(name, errno.errorcode.get(e.errno, e.errno), flush=True)
        return
    print(name, "ok", value, flush=True)


def create_via_cwd():
    os.chdir(d)
    fd = os.open("/proc/%d/cwd/.attach_pid" % pid, os.O_CREAT | os.O_WRONLY, 0o600)
    os.close(fd)
    return 0


def connect_via_root():
    client = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    try:
        client.connect(proc_root + path)
    finally:
        client.close()
    return 0


def nspid():
    with open("/proc/self/status") as f:
        return [line.split()[1:] == [str(pid)] for line in f if line.startswith("NSpid:")]


check("stat", lambda: oct(os.stat(path).st_mode))
check("lstat", lambda: oct(os.lstat(path).st_mode))
check("stat self root", lambda: oct(os.stat("/proc/self/root" + path).st_mode))
check("stat pid root", lambda: oct(os.stat(proc_root + path).st_mode))
check("is sock pid root", lambda: stat.S_ISSOCK(os.stat(proc_root + path).st_mode))
check("writable pid root tmp", lambda: os.access(proc_root + "/tmp", os.W_OK))
check("create via pid cwd", create_via_cwd)
check("stat attach file", lambda: os.path.exists(d + "/.attach_pid"))
check("connect pid root", connect_via_root)
check("nspid", nspid)
PY
