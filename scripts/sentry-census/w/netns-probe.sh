# census: compare=output
# Network namespaces as bubblewrap and Codex make them, as user 1000, with Codex's own bubblewrap: what
# a process sees inside one (its interfaces and addresses, loopback TCP and UDP, no route out), an
# abstract Unix name outside that a user namespace alone still reaches and a network namespace does not,
# an abstract name and an autobind of its own inside, the namespace's identity, and three real runs of
# Codex's command sandbox. Each line is a verdict, a name, an errno or a status.
B=/usr/local/lib/node_modules/@openai/codex/node_modules/@openai/codex-linux-x64/vendor/x86_64-unknown-linux-musl/codex-resources/bwrap
NET=(timeout 30 "$B" --unshare-user --unshare-net --die-with-parent --ro-bind / / --proc /proc --dev /dev)
connect='
import socket
s = socket.socket()
s.settimeout(3)
try:
    s.connect(("10.0.2.2", 22))
    print("connected")
except OSError as e:
    print(type(e).__name__, e.errno)
'

echo "== bwrap --unshare-net: the interfaces and addresses"
"${NET[@]}" sh -c 'ip -o link | cut -d" " -f2,3; ip -o addr | awk "{ print \$2, \$3, \$4 }"'
echo "rc=$?"

echo "== loopback TCP and UDP inside"
"${NET[@]}" python3 -c '
import socket
l = socket.socket()
l.bind(("127.0.0.1", 0))
l.listen(1)
c = socket.socket()
c.connect(l.getsockname())
c.sendall(b"ping")
a, _ = l.accept()
print(a.recv(4).decode())
u = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
u.bind(("127.0.0.1", 0))
u.sendto(b"udp", u.getsockname())
print(u.recv(3).decode())
v6 = socket.socket(socket.AF_INET6)
v6.bind(("::1", 0))
v6.listen(1)
print("v6-ok")
'
echo "rc=$?"

echo "== no route out"
"${NET[@]}" python3 -c "$connect"
echo "rc=$?"

echo "== an abstract socket outside the namespace is out of reach"
python3 -c '
import socket, time
s = socket.socket(socket.AF_UNIX)
s.bind("\0netns-probe")
s.listen(4)
time.sleep(6)
' &
sleep 1
for flag in "" --unshare-net; do
    # shellcheck disable=SC2086  # an empty flag is no argument
    timeout 30 "$B" --unshare-user $flag --die-with-parent --ro-bind / / --proc /proc --dev /dev python3 -c '
import socket
s = socket.socket(socket.AF_UNIX)
try:
    s.connect("\0netns-probe")
    print("reached")
except OSError as e:
    print(type(e).__name__, e.errno)
'
    echo "flag=[$flag] rc=$?"
done
wait

echo "== an abstract name inside is its own"
"${NET[@]}" python3 -c '
import socket
s = socket.socket(socket.AF_UNIX)
s.bind("\0netns-probe")
s.listen(1)
print(repr(s.getsockname()))
c = socket.socket(socket.AF_UNIX)
c.connect("\0netns-probe")
a, _ = s.accept()
print("inner-ok")
d = socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM)
d.bind("")
n = d.getsockname()
print(len(n), n[:1] == b"\0")
e = socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM)
e.sendto(b"x", n)
print(d.recv(1))
'
echo "rc=$?"

echo "== the namespace of a process"
outside=$(readlink /proc/self/ns/net)
"${NET[@]}" sh -c 'i=$(readlink /proc/self/ns/net); [ "$i" != "$1" ] && echo differs; echo "${i%%:*}"' sh "$outside"
echo "rc=$?"

cd /tmp || exit 1
echo "== Codex: the command sandbox as it comes"
timeout 60 codex sandbox linux -- sh -c 'echo codex-ok; id -u; ip -o link | cut -d" " -f2' 2>&1 | tail -n 5
echo "rc=$?"

echo "== Codex: no network in its sandbox"
timeout 60 codex sandbox linux -- python3 -c "$connect" 2>&1 | tail -n 3
echo "rc=$?"

echo "== Codex: a write in its workspace, and none outside"
mkdir -p /tmp/ws
cd /tmp/ws || exit 1
timeout 60 codex sandbox linux --full-auto -- sh -c 'echo hi > f && cat f; touch /home/user/outside 2>&1 | tail -n 1' 2>&1 |
    tail -n 3
echo "rc=$?"
