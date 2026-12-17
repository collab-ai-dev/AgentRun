# census: compare=output
# HotSpot's attach, played by two Python processes as a JVM and jcmd play it on Linux: the attacher
# makes the file .attach_pid<pid> in the target's working directory through /proc/<pid>/cwd and
# sends SIGQUIT; the target binds its socket with mode 0600 and renames it into place; the attacher
# checks the socket's kind, mode and owner through /proc/<pid>/root, connects through that path,
# and finds the target's id in its namespace on the NSpid line of /proc/<pid>/status. No line
# holds a pid or a path.
d=$(mktemp -d) || exit 1
trap 'rm -rf "$d"' EXIT
mkdir "$d/cwd" "$d/tmp"
python3 - "$d" <<'PY'
import os, signal, socket, stat, sys, time

d = sys.argv[1]
ready_r, ready_w = os.pipe()
signal.pthread_sigmask(signal.SIG_BLOCK, {signal.SIGQUIT})
pid = os.fork()
if pid == 0:
    os.chdir(d + "/cwd")
    os.write(ready_w, b"r")
    signal.sigwait({signal.SIGQUIT})
    me = os.getpid()
    if not os.path.exists(f".attach_pid{me}"):
        os._exit(3)
    path = f"{d}/tmp/.java_pid{me}"
    s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    s.bind(path + ".tmp")
    os.chmod(path + ".tmp", 0o600)
    os.rename(path + ".tmp", path)
    s.listen(1)
    c, _ = s.accept()
    request = c.recv(256)
    c.sendall(b"0\n" + (b"ok" if request.startswith(b"1\0jcmd\0") else b"bad"))
    c.close()
    os._exit(0)

os.read(ready_r, 1)
proc = f"/proc/{pid}"
print("the target's cwd through /proc/<pid>/cwd is its own:", os.readlink(proc + "/cwd") == d + "/cwd")
print("the target's root through /proc/<pid>/root:", os.readlink(proc + "/root") == "/")
with open(proc + "/status") as f:
    nspid = [line.split()[1:] for line in f if line.startswith("NSpid:")]
print("NSpid of the target: one id, its pid:", nspid == [[str(pid)]])
with open("/proc/self/status") as f:
    own = [line.split()[1:] for line in f if line.startswith("NSpid:")]
print("NSpid of the caller: one id, its pid:", own == [[str(os.getpid())]])
try:
    os.close(os.open(f"{proc}/cwd/.attach_pid{pid}", os.O_CREAT | os.O_WRONLY, 0o600))
    print("the attach file through /proc/<pid>/cwd: made, in the target's directory:",
          os.path.exists(f"{d}/cwd/.attach_pid{pid}"))
except OSError as e:
    print("the attach file through /proc/<pid>/cwd:", e.__class__.__name__, e.errno)
os.kill(pid, signal.SIGQUIT)
talked = False
sock = f"{proc}/root{d}/tmp/.java_pid{pid}"
for _ in range(1000):
    if os.path.exists(sock):
        break
    time.sleep(0.01)
try:
    st = os.stat(sock)
    print("the socket through /proc/<pid>/root: a socket", stat.S_ISSOCK(st.st_mode),
          "mode", oct(stat.S_IMODE(st.st_mode)), "the caller's own", st.st_uid == os.geteuid())
    c = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    c.connect(sock)
    c.sendall(b"1\0jcmd\0VM.version\0\0\0")
    reply = b""
    while chunk := c.recv(256):
        reply += chunk
    print("a connect through /proc/<pid>/root and a request: the reply", reply)
    talked = True
except OSError as e:
    print("the socket through /proc/<pid>/root:", e.__class__.__name__, e.errno)
if os.path.exists(f"{d}/cwd/.attach_pid{pid}"):
    os.unlink(f"{d}/cwd/.attach_pid{pid}")
if not talked:
    os.kill(pid, signal.SIGKILL)
print("the target's status:", os.waitstatus_to_exitcode(os.waitpid(pid, 0)[1]))
PY
