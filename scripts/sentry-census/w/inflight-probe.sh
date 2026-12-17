# census: user=root compare=output
# Files in flight that no process can receive: a Unix socket sent into its own queue together with
# the file of a network namespace, after which the child that held both ends. The kernel's
# collection of such cycles frees each namespace, so a namespace can still be made after more
# rounds (80) than a sandbox may hold namespaces at once. Each line is a verdict.
echo "== a socket and a namespace in the socket's own queue, 80 rounds"
python3 - <<'PY'
import array
import os
import socket

ROUNDS = 80
made = 0
for n in range(1, ROUNDS + 1):
    pid = os.fork()
    if pid == 0:
        try:
            os.unshare(os.CLONE_NEWNET)
            ns = os.open("/proc/self/ns/net", os.O_RDONLY)
            a, b = socket.socketpair(socket.AF_UNIX, socket.SOCK_STREAM)
            rights = array.array("i", [a.fileno(), ns])
            b.sendmsg([b"x"], [(socket.SOL_SOCKET, socket.SCM_RIGHTS, rights)])
        except BaseException:
            os._exit(1)
        os._exit(0)
    _, status = os.waitpid(pid, 0)
    if status != 0:
        print(f"round {n}: the child ended with status {os.waitstatus_to_exitcode(status)}")
        break
    made += 1
if made == ROUNDS:
    print(f"{ROUNDS} rounds: each made its namespace")
try:
    os.unshare(os.CLONE_NEWNET)
    print("a namespace after the rounds: made")
except OSError as e:
    print(f"a namespace after the rounds: {type(e).__name__} {e.errno}")
PY
echo "rc=$?"
