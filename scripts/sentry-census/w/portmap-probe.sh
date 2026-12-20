# census: compare=output
# Which process holds which socket, as lsof -i, ss -p, netstat -p, fuser and psutil find it, and as an
# agent asks what listens on a port. A holder, a job of the shell, holds a TCP listener over IPv4 and one
# over IPv6, a connection to the first and its accepted end, a UDP socket and a Unix listener. A finder,
# another process, reads the holder's sockets the way each tool does: the inode from the stat and from
# the link (socket:[inode]) of /proc/<pid>/fd/<n>, looked up in /proc/net/tcp, tcp6, udp and unix. Then
# ss -p is asked for each, the finder runs again from a shell of its own, and the holder's /proc entry
# goes with its end. Each line is a verdict, never a port, an inode or a process id.
export LC_ALL=C
d=$(mktemp -d)
trap 'kill $(jobs -p) 2>/dev/null; rm -rf "$d"' EXIT
cat > "$d/hold.py" <<'PY'
import os
import socket
import sys
import time

d = sys.argv[1]
t4 = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
t4.bind(("127.0.0.1", 0))
t4.listen(8)
t6 = socket.socket(socket.AF_INET6, socket.SOCK_STREAM)
t6.bind(("::1", 0))
t6.listen(8)
client = socket.create_connection(t4.getsockname())
accepted, _ = t4.accept()
u = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
u.bind(("127.0.0.1", 0))
x = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
x.bind(os.path.join(d, "unix.sock"))
x.listen(1)
with open(os.path.join(d, "ports"), "w") as f:
    f.write("%d %d %d\n" % (t4.getsockname()[1], t6.getsockname()[1], u.getsockname()[1]))
os.rename(os.path.join(d, "ports"), os.path.join(d, "ready"))
time.sleep(60)
PY
cat > "$d/find.py" <<'PY'
import os
import stat
import sys

pid, d = sys.argv[1], sys.argv[2]
ports = {int(p) for p in open(os.path.join(d, "ready")).read().split()}
STATES = {"0A": "LISTEN", "01": "ESTABLISHED"}
inodes, agree = set(), True
for fd in os.listdir(f"/proc/{pid}/fd"):
    path = f"/proc/{pid}/fd/{fd}"
    try:
        st, link = os.stat(path), os.readlink(path)
    except OSError:
        continue
    if stat.S_ISSOCK(st.st_mode):
        inodes.add(st.st_ino)
        agree = agree and link == f"socket:[{st.st_ino}]"
print(f"sockets by stat: {len(inodes)} links agree: {agree}")
found = []
for table in ("tcp", "tcp6", "udp"):
    for row in open(f"/proc/net/{table}").read().splitlines()[1:]:
        f = row.split()
        if int(f[9]) in inodes and int(f[1].rsplit(":", 1)[1], 16) in ports:
            found.append(table if table == "udp" else f"{table} {STATES.get(f[3], f[3])}")
print("found in /proc/net:", "; ".join(sorted(found)))
unix = False
for row in open("/proc/net/unix").read().splitlines()[1:]:
    f = row.split()
    if int(f[6]) in inodes and len(f) > 7 and f[7].endswith("/unix.sock"):
        unix = True
print("unix listener found:", unix)
PY
python3 "$d/hold.py" "$d" &
h=$!
for _ in $(seq 100); do [ -e "$d/ready" ] && break; sleep 0.1; done
read -r p4 p6 pu < "$d/ready"

echo "== the holder's own sockets"
python3 "$d/find.py" "$h" "$d"

echo "== ss -p"
users="users:((\"python3\",pid=$h,"
names() { if grep -F "$1" | grep -qF "$users"; then echo yes; else echo no; fi; }
echo "ss -tlnp names the IPv4 listener's process: $(ss -tlnp 2>/dev/null | names ":$p4 ")"
echo "ss -tlnp names the IPv6 listener's process: $(ss -tlnp 2>/dev/null | names "[::1]:$p6 ")"
echo "ss -tnp names the connection's process: $(ss -tnp state established 2>/dev/null | names "$users")"
echo "ss -ulnp names the UDP socket's process: $(ss -ulnp 2>/dev/null | names ":$pu ")"

echo "== a child of the holder sees the same table"
sh -c 'python3 "$1/find.py" "$2" "$1"' sh "$d" "$h"

echo "== after the end"
kill "$h"
wait "$h"
if [ -e "/proc/$h" ]; then echo "the holder's directory: still there"; else echo "the holder's directory: gone"; fi
