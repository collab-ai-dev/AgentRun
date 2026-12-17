# census: compare=output
# Network namespaces as user 1000, as util-linux, bubblewrap and Codex make them: with unshare -U -r -n
# (loopback down, then brought up), bubblewrap's --unshare-net, Codex's own arguments, and a namespace
# made inside bubblewrap's. In each, one Python program prints what it sees: the interfaces and their
# state, loopback TCP and UDP, routes to the outside (refused), the abstract and path Unix sockets of a
# listener outside (the abstract name is per namespace, the path is not), ping sockets and their
# sysctl. Each line is a verdict or an errno name.
export LC_ALL=C
d=$(mktemp -d); pid=; trap '[ -n "$pid" ] && kill "$pid" 2>/dev/null; rm -rf "$d"' EXIT; cd "$d" || exit 1
B=$(find "$(npm root -g)" -path '*/codex-linux-x64/vendor/x86_64-unknown-linux-musl/codex-resources/bwrap' -type f 2>/dev/null | head -1)
[ -x "$B" ] || { echo "no bubblewrap below the global npm modules"; exit 1; }
cat > outside.py <<'PY'
import os, select, socket, sys
a = socket.socket(socket.AF_UNIX); a.bind("\0census-netns-probe-%d" % os.getuid()); a.listen(64)
p = socket.socket(socket.AF_UNIX); p.bind("s.sock"); p.listen(64)
sys.stdout.write("ready\n"); sys.stdout.flush()
while True:
    for s in select.select([a, p], [], [])[0]: s.accept()[0].close()
PY
cat > inside.py <<'PY'
import errno, fcntl, os, socket, struct
def e(f):
    try:
        r = f()
        return "ok" if r is None else r
    except TimeoutError:
        return "timeout"
    except OSError as x:
        return errno.errorcode.get(x.errno, str(x.errno))
names = [l.split(":")[0].strip() for l in open("/proc/net/dev").read().splitlines()[2:]]
print("interfaces:", " ".join(sorted(names)))
def flags(n):
    s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    f = struct.unpack("16sH", fcntl.ioctl(s, 0x8913, struct.pack("16sH", n.encode(), 0)))[1]
    return ("UP" if f & 1 else "DOWN") + (" RUNNING" if f & 0x40 else "")
print("lo:", e(lambda: flags("lo")))
def tcp(fam, host):
    l = socket.socket(fam); l.bind((host, 0)); l.listen(1)
    c = socket.create_connection(l.getsockname()[:2], timeout=5); s = l.accept()[0]; c.sendall(b"ping")
    return s.recv(4).decode()
print("tcp 127.0.0.1:", e(lambda: tcp(socket.AF_INET, "127.0.0.1")))
print("tcp ::1:", e(lambda: tcp(socket.AF_INET6, "::1")))
def udp():
    a = socket.socket(socket.AF_INET, socket.SOCK_DGRAM); a.bind(("127.0.0.1", 0))
    b = socket.socket(socket.AF_INET, socket.SOCK_DGRAM); b.sendto(b"u", a.getsockname()); a.settimeout(5)
    return a.recv(1).decode()
print("udp 127.0.0.1:", e(udp))
print("tcp to 10.0.2.2:", e(lambda: socket.create_connection(("10.0.2.2", 9), timeout=5) and None))
print("udp to 192.0.2.1:", e(lambda: socket.socket(socket.AF_INET, socket.SOCK_DGRAM).sendto(b"x", ("192.0.2.1", 9)) and None))
print("tcp to the guest's sshd at 127.0.0.1:22:", e(lambda: socket.create_connection(("127.0.0.1", 22), timeout=5) and None))
print("abstract unix of the outside:", e(lambda: socket.socket(socket.AF_UNIX).connect("\0census-netns-probe-%d" % os.getuid())))
print("path unix of the outside:", e(lambda: socket.socket(socket.AF_UNIX).connect("s.sock")))
print("ping_group_range:", e(lambda: " ".join(open("/proc/sys/net/ipv4/ping_group_range").read().split())))
print("ping socket:", e(lambda: socket.socket(socket.AF_INET, socket.SOCK_DGRAM, socket.IPPROTO_ICMP) and None))
gid = os.getgid()
print("widen ping_group_range:", e(lambda: open("/proc/sys/net/ipv4/ping_group_range", "w").write(f"{gid} {gid}") and None))
def ping():
    s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM, socket.IPPROTO_ICMP); s.settimeout(5)
    s.sendto(struct.pack("!BBHHH", 8, 0, 0, 0, 1) + b"census", ("127.0.0.1", 0))
    r = s.recv(64)
    return "reply %d %s" % (r[0], r[8:].decode())
print("ping 127.0.0.1:", e(ping))
print("net sysctl ip_forward:", e(lambda: open("/proc/sys/net/ipv4/ip_forward").read().strip()))
PY
python3 outside.py > ready & pid=$!
for _ in $(seq 100); do [ -s ready ] && break; sleep 0.1; done
run() { echo "== $1"; shift; "$@" 2>&1 </dev/null; echo "rc=$?"; }
run 'unshare -U -r -n' unshare -U -r -n python3 inside.py
run 'unshare -U -r -n, loopback up' unshare -U -r -n sh -c 'ip link set lo up && ip -o addr show lo | awk "{print \$3, \$4}" && exec python3 inside.py'
run 'unshare -U -r -n: ip link' unshare -U -r -n ip -o link show
run 'bwrap --unshare-net' "$B" --unshare-user --unshare-net --ro-bind / / --bind "$d" "$d" --dev /dev --proc /proc python3 inside.py
run 'bwrap as Codex runs it' "$B" --new-session --die-with-parent --ro-bind / / --bind "$d" "$d" --dev /dev --proc /proc \
  --unshare-user --unshare-pid --unshare-net -- python3 inside.py
run 'unshare -n inside bwrap' "$B" --unshare-user --uid 0 --gid 0 --unshare-net --ro-bind / / --bind "$d" "$d" --dev /dev \
  --proc /proc unshare -U -r -n python3 inside.py
run 'outside, still served' python3 -c 'import os, socket; socket.socket(socket.AF_UNIX).connect("\0census-netns-probe-%d" % os.getuid()); print("ok")'
