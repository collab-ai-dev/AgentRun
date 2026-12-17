# census: compare=output
# Which process holds which socket, as lsof -i, ss -p, netstat -p, fuser and psutil find it, and as an
# agent asks what listens on a port. A parent and its child (forked first, so neither inherits the
# other's sockets) each hold a TCP listener over IPv4 (ports 22090, 22094) and IPv6 (22091, 22095),
# a UDP socket of each family (22092, 22093, 22096, 22097), a Unix listener, and a TCP connection to
# the parent's listener. Each socket is looked up the way each tool does: the inode from the link
# (socket:[inode]) and from the stat of /proc/<pid>/fd/<n>, found in /proc/net/tcp, tcp6, udp, udp6 and
# unix (also through /proc/<pid>/net), and ss -p run for real. Each line is a verdict, never a port,
# an inode or a process id.
export LC_ALL=C
d=$(mktemp -d); trap 'rm -rf "$d"' EXIT; cd "$d" || exit 1
python3 - <<'PY'
import json, os, re, socket, stat, subprocess
STATES = {"01": "ESTABLISHED", "0A": "LISTEN", "07": "CLOSE"}
def make(tag, base):
    s = {}
    for label, fam, kind, host, port in (("tcp listener", socket.AF_INET, socket.SOCK_STREAM, "127.0.0.1", base),
                                         ("tcp6 listener", socket.AF_INET6, socket.SOCK_STREAM, "::1", base + 1),
                                         ("udp", socket.AF_INET, socket.SOCK_DGRAM, "127.0.0.1", base + 2),
                                         ("udp6", socket.AF_INET6, socket.SOCK_DGRAM, "::1", base + 3)):
        s[label] = socket.socket(fam, kind)
        s[label].setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        s[label].bind((host, port))
        if kind == socket.SOCK_STREAM:
            s[label].listen(8)
    s["unix listener"] = socket.socket(socket.AF_UNIX)
    s["unix listener"].bind(tag + ".sock")
    s["unix listener"].listen(8)
    s["tcp client"] = socket.create_connection(("127.0.0.1", 22090), timeout=10)
    return s
ident = lambda s: [os.fstat(s.fileno()).st_ino, s.fileno()]
up, down = os.pipe(), os.pipe()
child = os.fork()
if child == 0:
    os.read(down[0], 1)
    mine = make("child", 22094)
    os.write(up[1], json.dumps({k: ident(v) for k, v in mine.items()}).encode() + b"\n")
    os.read(down[0], 1)
    os._exit(0)
mine = make("parent", 22090)
mine["tcp accepted"] = mine["tcp listener"].accept()[0]
os.write(down[1], b"g")
theirs = json.loads(os.fdopen(up[0]).readline())
mine["tcp accepted from the child"] = mine["tcp listener"].accept()[0]
who = {os.getpid(): "parent", child: "child"}
def holders(by_stat):
    held = {}
    for p in filter(str.isdigit, os.listdir("/proc")):
        try:
            fds = os.listdir(f"/proc/{p}/fd")
        except OSError:
            continue
        for fd in fds:
            try:
                st = os.stat(f"/proc/{p}/fd/{fd}")
                n = st.st_ino if by_stat and stat.S_ISSOCK(st.st_mode) else int(re.fullmatch(r"socket:\[(\d+)\]", os.readlink(f"/proc/{p}/fd/{fd}")).group(1))
            except (OSError, AttributeError):
                continue
            held.setdefault(n, set()).add(who.get(int(p), "another"))
    return held
def tables(pid):
    t = {}
    for name in ("tcp", "tcp6", "udp", "udp6", "unix"):
        for line in open(f"/proc/{pid}/net/{name}").read().splitlines()[1:]:
            f = line.split()
            if name == "unix":
                t[int(f[6])] = (name, "LISTEN" if int(f[3], 16) & 0x10000 else "state " + f[5], "")
            else:
                t[int(f[9])] = (name, STATES.get(f[3], f[3]), f[1].rsplit(":", 1)[1])
    return t
by_link, by_stat, net = holders(False), holders(True), tables("self")
try:
    ss = subprocess.run(["ss", "-Hanpe", "-A", "inet,unix"], capture_output=True, text=True, timeout=30).stdout.splitlines()
except OSError:
    ss = []
def ss_holder(n):
    pids = {int(p) for l in ss if re.search(rf"(\s|ino:){n}(\s|$)", l) for p in re.findall(r"pid=(\d+)", l)}
    return "+".join(sorted(who.get(p, "another") for p in pids)) or "none"
name = lambda held, n: "+".join(sorted(held.get(n, ()))) or "none"
for owner, pid, socks in (("parent", os.getpid(), {k: ident(v) for k, v in mine.items()}), ("child", child, theirs)):
    own_net = tables(pid)
    for label, (n, fd) in socks.items():
        st, link = os.stat(f"/proc/{pid}/fd/{fd}"), os.readlink(f"/proc/{pid}/fd/{fd}")
        agree = stat.S_ISSOCK(st.st_mode) and st.st_ino == n and link == f"socket:[{n}]"
        table, state, _ = net.get(n, ("none", "-", ""))
        print(f"{owner} {label}: link and stat agree {agree}, in /proc/net/{table} {state}, lsof/netstat {name(by_link, n)}, "
              f"fuser {name(by_stat, n)}, psutil {own_net.get(n, ('none',))[0]}, ss -p {ss_holder(n)}")
for owner, port, fam in (("parent", 22090, "tcp"), ("parent", 22091, "tcp6"), ("child", 22094, "tcp"), ("child", 22095, "tcp6")):
    found = [n for n, (t, st, p) in net.items() if t == fam and st == "LISTEN" and p == f"{port:04X}"]
    print(f"who listens on the {owner}'s {fam} port: {' '.join(name(by_link, n) for n in found) or 'nobody'}")
os.write(down[1], b"x")
print("child exit:", os.waitstatus_to_exitcode(os.waitpid(child, 0)[1]))
PY
echo "rc=$?"
