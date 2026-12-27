# census: compare=output
# Sockets as servers and clients use them, on the loopback, in one Python program: TCP data both ways,
# half-close, resets, refused and non-blocking connects, accept4's flags, address reuse, SO_REUSEPORT
# across processes, server options; UDP sizes, truncation and the errors of a connected socket; IPv6 and
# the dual stack; Unix stream, datagram and sequenced-packet sockets, path and abstract names, a file, a
# pipe and a socket passed to a child, credentials; epoll's edge trigger, one-shot and hang-ups; uneven
# buffers, short sends, splice and sendfile with every byte compared; 1,000 connections and a long mixed
# load under asyncio; TLS; HTTP; then ss, ip and getent. Every listener takes an ephemeral port, the data
# come from os.urandom or a generator seeded 7, and no line shows a time, a port or a process id.
export LC_ALL=C
set -e
d=$(mktemp -d)
trap 'rm -rf "$d"' EXIT
cd "$d"
openssl req -x509 -newkey rsa:2048 -nodes -days 2 -subj /CN=localhost -keyout key.pem -out cert.pem > /dev/null 2>&1
python3 -u - <<'PY'
import asyncio
import concurrent.futures
import ctypes
import errno
import hashlib
import http.server
import os
import random
import resource
import select
import socket
import ssl
import stat
import struct
import threading
import time
import urllib.request
import warnings

# A warning names a pid or a time: none reaches the output.
warnings.simplefilter("ignore")
L, U, SOL, TCP = "127.0.0.1", socket.AF_UNIX, socket.SOL_SOCKET, socket.IPPROTO_TCP
IP_PKTINFO, SO_TIMESTAMP = getattr(socket, "IP_PKTINFO", 8), 29
rng = random.Random(7)
libc = ctypes.CDLL(None, use_errno=True)


def e(fn):
    """ok for no error or a result of 0, the result's text for another, else the errno's name."""
    try:
        r = fn()
    except OSError as x:
        return errno.errorcode.get(x.errno, str(x.errno)) if x.errno else str(x)
    return "ok" if r is None or r == 0 else str(r)


def listener(fam=socket.AF_INET, host=L, backlog=128, v6only=None):
    s = socket.socket(fam, socket.SOCK_STREAM)
    if v6only is not None:
        s.setsockopt(socket.IPPROTO_IPV6, socket.IPV6_V6ONLY, v6only)
    s.bind((host, 0))
    s.listen(backlog)
    return s


def pair(ls):
    """A connection to the listener and its accepted end."""
    c = socket.create_connection(ls.getsockname()[:2])
    return c, ls.accept()[0]


def tcp_pair():
    ls = listener()
    c, s = pair(ls)
    ls.close()
    return c, s


def recvn(s, n):
    buf = bytearray()
    while len(buf) < n:
        k = s.recv(min(1 << 20, n - len(buf)))
        if not k:
            break
        buf += k
    return bytes(buf)


def run(*fns):
    ts = [threading.Thread(target=f) for f in fns]
    for t in ts:
        t.start()
    for t in ts:
        t.join()


def fork(child):
    pid = os.fork()
    if pid == 0:
        try:
            child()
        finally:
            os._exit(0)
    return pid


def sha(b):
    return hashlib.sha256(b).digest()


print("== TCP")
ls = listener()
c, s = pair(ls)
blob, got = os.urandom(8 << 20), {}
run(lambda: c.sendall(blob), lambda: s.sendall(blob),
    lambda: got.update(c=sha(recvn(c, len(blob)))), lambda: got.update(s=sha(recvn(s, len(blob)))))
print("8 MiB both ways at once:", got.get("c") == sha(blob) and got.get("s") == sha(blob))
c.shutdown(socket.SHUT_WR)
eof = s.recv(16) == b""
print(f"half-close: the peer reads EOF {eof} and can still send {e(lambda: s.sendall(b'after'))} {c.recv(16)}")
c.close()
s.close()

l3 = listener()
c, s = pair(l3)
c.setsockopt(SOL, socket.SO_LINGER, struct.pack("ii", 1, 0))
c.close()
print("a close with SO_LINGER 0: the peer reads", e(lambda: s.recv(10)))
s.close()
gone = l3.getsockname()
l3.close()
x = socket.socket()
print("a connect to a closed port:", e(lambda: x.connect(gone)))
x.close()

x = socket.socket()
x.setblocking(False)
r = e(lambda: x.connect(ls.getsockname()))
select.select([], [x], [], 5)
print(f"a non-blocking connect: {r} then SO_ERROR {x.getsockopt(SOL, socket.SO_ERROR)}")
ls.accept()[0].close()
x.close()
x = socket.create_connection(ls.getsockname())
fd = libc.accept4(ls.fileno(), None, None, socket.SOCK_NONBLOCK | socket.SOCK_CLOEXEC)
if fd < 0:
    print("accept4 SOCK_NONBLOCK|SOCK_CLOEXEC:", errno.errorcode.get(ctypes.get_errno()))
else:
    print("accept4 SOCK_NONBLOCK|SOCK_CLOEXEC:", "blocking" if os.get_blocking(fd) else "O_NONBLOCK",
          "inheritable" if os.get_inheritable(fd) else "close-on-exec")
    os.close(fd)
x.close()

c, s = pair(ls)
c.sendall(b"peekdata")
print("MSG_PEEK then read:", s.recv(4, socket.MSG_PEEK), s.recv(8))
print("MSG_DONTWAIT on an empty socket:", e(lambda: s.recv(1, socket.MSG_DONTWAIT)))
c.sendall(b"hello")
t = threading.Thread(target=lambda: (time.sleep(0.1), c.sendall(b"world")))
t.start()
print("MSG_WAITALL across two sends:", s.recv(10, socket.MSG_WAITALL))
t.join()
for name, how in (("a reset", struct.pack("ii", 1, 0)), ("the peer's end", struct.pack("ii", 0, 0))):
    k, w = pair(ls)
    k.sendall(b"0123456789")
    k.setsockopt(SOL, socket.SO_LINGER, how)
    t = threading.Timer(0.1, k.close)
    t.start()
    part = w.recv(100, socket.MSG_WAITALL)
    t.join()
    print(f"MSG_WAITALL, then {name}: {part} then {e(lambda: len(w.recv(100)))} then {e(lambda: len(w.recv(100)))}",
          "SO_ERROR", w.getsockopt(SOL, socket.SO_ERROR))
    w.close()
c.sendall(b"oob-normal")
c.send(b"!", socket.MSG_OOB)
time.sleep(0.05)
print("urgent data:", s.recv(10), s.recv(1, socket.MSG_OOB))
c.setsockopt(TCP, socket.TCP_NODELAY, 1)
c.setsockopt(SOL, socket.SO_KEEPALIVE, 1)
c.setsockopt(TCP, socket.TCP_KEEPIDLE, 30)
c.setsockopt(SOL, socket.SO_RCVBUF, 65536)
print("options: TCP_NODELAY", bool(c.getsockopt(TCP, socket.TCP_NODELAY)),
      "SO_KEEPALIVE", c.getsockopt(SOL, socket.SO_KEEPALIVE),
      "TCP_KEEPIDLE", c.getsockopt(TCP, socket.TCP_KEEPIDLE),
      "SO_RCVBUF doubled", c.getsockopt(SOL, socket.SO_RCVBUF) == 131072,
      "SO_TYPE", c.getsockopt(SOL, socket.SO_TYPE) == socket.SOCK_STREAM,
      "SO_ACCEPTCONN", ls.getsockopt(SOL, socket.SO_ACCEPTCONN))
print("TCP_INFO state established:", c.getsockopt(TCP, socket.TCP_INFO, 104)[0] == 1)
print("names agree:", c.getsockname() == s.getpeername() and c.getpeername() == s.getsockname())
with open("/etc/passwd", "rb") as f:
    head = f.read(100)
fd = os.open("/etc/passwd", os.O_RDONLY)
os.sendfile(c.fileno(), fd, 0, 100)
os.close(fd)
print("sendfile to a socket:", recvn(s, 100) == head)
c.close()
s.close()
ls.close()

# The accepted side closes first, so the listener's own port holds the TIME_WAIT that the rebind meets.
l15 = listener()
c, s = pair(l15)
s.close()
c.recv(1)
c.close()
port15 = l15.getsockname()
l15.close()
r = socket.socket()
r.setsockopt(SOL, socket.SO_REUSEADDR, 1)
print("rebind with SO_REUSEADDR right after a close:", e(lambda: r.bind(port15)))
r.close()
b1, b2 = socket.socket(), socket.socket()
b1.bind((L, 0))
print("a second bind of one port:", e(lambda: b2.bind(b1.getsockname())))
b1.close()
b2.close()
x = socket.socket()
print("bind below 1024 as a user:", e(lambda: x.bind((L, 81))))
x.close()

# Four processes listen on one port; each answers a connection with the byte it read, counts what it
# answered until the parent closes the control pipe, and sends its count back through a pipe.
probe = socket.socket()
probe.setsockopt(SOL, socket.SO_REUSEPORT, 1)
probe.bind((L, 0))
rp = probe.getsockname()
probe.close()
(ctl_r, ctl_w), (res_r, res_w), (rdy_r, rdy_w) = os.pipe(), os.pipe(), os.pipe()


def reuseport_child():
    os.close(ctl_w)
    k = socket.socket()
    k.setsockopt(SOL, socket.SO_REUSEPORT, 1)
    k.bind(rp)
    k.listen(128)
    os.write(rdy_w, b"r")
    n = 0
    while k in select.select([k, ctl_r], [], [])[0]:
        conn = k.accept()[0]
        conn.sendall(conn.recv(1))
        conn.close()
        n += 1
    os.write(res_w, struct.pack("i", n))


kids = [fork(reuseport_child) for _ in range(4)]
os.close(ctl_r)
ready = b""
while len(ready) < 4:
    ready += os.read(rdy_r, 4 - len(ready))
answered = counted = 0
for _ in range(400):
    with socket.create_connection(rp) as k:
        k.sendall(b"x")
        answered += k.recv(1) == b"x"
os.close(ctl_w)
for _ in range(4):
    counted += struct.unpack("i", os.read(res_r, 4))[0]
for k in kids:
    os.waitpid(k, 0)
print(f"SO_REUSEPORT, 4 processes: 400 connections answered {answered} counted by the listeners {counted}")

print("== UDP")
u1, u2 = socket.socket(socket.AF_INET, socket.SOCK_DGRAM), socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
u1.bind((L, 0))
a1 = u1.getsockname()
big = os.urandom(65507)
u2.sendto(big, a1)
print("a datagram of 65507 bytes arrives whole:", u1.recv(70000) == big)
print("65508 bytes:", e(lambda: u2.sendto(big + b"x", a1)))
u2.sendto(b"0123456789", a1)
print("MSG_TRUNC gives the whole length:", u1.recv_into(bytearray(4), 4, socket.MSG_TRUNC))
u2.sendto(b"abc", a1)
data, anc, flags, _ = u1.recvmsg(2)
print("a short buffer sets MSG_TRUNC:", bool(flags & socket.MSG_TRUNC), data)
for name, level, opt, types in (("IP_PKTINFO", socket.IPPROTO_IP, IP_PKTINFO, (IP_PKTINFO,)),
                                ("SO_TIMESTAMP", SOL, SO_TIMESTAMP, (SO_TIMESTAMP, 63))):
    u1.setsockopt(level, opt, 1)
    u2.sendto(b"m", a1)
    anc = u1.recvmsg(100, 1024)[1]
    print(f"{name}: a message", any(lv == level and t in types for lv, t, _ in anc))
    u1.setsockopt(level, opt, 0)
u1.close()
u3 = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
u3.connect(a1)
u3.send(b"nobody")
time.sleep(0.05)
u3.settimeout(5)
print("a connected UDP socket to a closed port:", e(lambda: u3.recv(100)))
u3.close()
# The report of the closed port stays in the error queue, which nobody reads: a receive sleeps beside it.
u5 = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
u5.bind((L, 0))
u5.setsockopt(socket.IPPROTO_IP, 11, 1)
u5.setsockopt(SOL, socket.SO_RCVTIMEO, struct.pack("ll", 0, 300000))
u5.sendto(b"nobody", a1)
time.sleep(0.05)
first, t0, cpu = e(lambda: u5.recv(100)), time.monotonic(), time.thread_time()
second = e(lambda: u5.recv(100))
print(f"beside an unread error: the error {first}, then the timeout {second} after its time",
      0.25 < time.monotonic() - t0 < 5, "asleep", time.thread_time() - cpu < 0.1)
t = threading.Timer(0.1, lambda: u2.sendto(b"late", u5.getsockname()))
t.start()
print("beside it a datagram ends the wait:", u5.recv(100))
t.join()
print("the error is still the program's to read:", u5.recvmsg(100, 512, socket.MSG_ERRQUEUE)[0])
u5.close()
u4 = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
print("a broadcast without SO_BROADCAST:", e(lambda: u4.sendto(b"b", ("127.255.255.255", 9))))
u4.setsockopt(SOL, socket.SO_BROADCAST, 1)
print("with it:", e(lambda: u4.sendto(b"b", ("127.255.255.255", 9))))
u4.close()
r = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
r.bind((L, 0))
for i in range(100):
    u2.sendto(str(i).encode(), r.getsockname())
r.setblocking(False)
got = []
while True:
    try:
        got.append(int(r.recv(100)))
    except BlockingIOError:
        break
print("100 datagrams in a row: received", len(got), "in order", got == list(range(100)))
r.close()
u2.close()

print("== IPv6 and the dual stack")
l6 = listener(socket.AF_INET6, "::1")
c, s = pair(l6)
c.sendall(b"v6")
print("::1:", recvn(s, 2), "peer", s.getpeername()[0])
c.close()
s.close()
l6.close()
l6 = listener(socket.AF_INET6, "::", v6only=0)
c = socket.create_connection((L, l6.getsockname()[1]))
s, addr = l6.accept()
print("dual stack: an IPv4 peer reads as", addr[0])
c.close()
s.close()
l6.close()
l6 = listener(socket.AF_INET6, "::", v6only=1)
x = socket.socket()
x.settimeout(2)
print("IPV6_V6ONLY: an IPv4 connect", e(lambda: x.connect((L, l6.getsockname()[1]))))
x.close()
l6.close()
v1, v2 = socket.socket(socket.AF_INET6, socket.SOCK_DGRAM), socket.socket(socket.AF_INET6, socket.SOCK_DGRAM)
v1.bind(("::1", 0))
v2.sendto(b"u6", v1.getsockname())
print("UDP over ::1:", v1.recv(100))
v1.close()
v2.close()
print("getaddrinfo localhost:", sorted({a[0].name for a in socket.getaddrinfo("localhost", 80, type=socket.SOCK_STREAM)}))

print("== Unix sockets")
u = socket.socket(U)
u.bind("s.sock")
u.listen(8)
print("a path socket's mode is a socket:", oct(stat.S_IFMT(os.stat("s.sock").st_mode) >> 12))
print("a second bind of the path:", e(lambda: socket.socket(U).bind("s.sock")))
cl = socket.socket(U)
cl.connect("s.sock")
sv = u.accept()[0]
pid, uid, _ = struct.unpack("3i", sv.getsockopt(SOL, socket.SO_PEERCRED, 12))
print("SO_PEERCRED: own pid", pid == os.getpid(), "own uid", uid == os.getuid())
blob, got = os.urandom(1 << 20), {}
run(lambda: cl.sendall(blob), lambda: got.update(r=recvn(sv, len(blob))))
print("1 MiB over a stream:", got.get("r") == blob)
cl.close()
sv.close()
u.close()
os.chmod("s.sock", 0)
print("a connect to a socket of mode 0:", e(lambda: socket.socket(U).connect("s.sock")))
os.unlink("s.sock")
print("a connect to no socket:", e(lambda: socket.socket(U).connect("s.sock")))
here = os.getcwd()
print("a path of 107 bytes:", e(lambda: socket.socket(U).bind(here + "/" + "p" * (106 - len(here)))))
name = b"\0net-probe-%d" % os.getpid()
ab = socket.socket(U)
ab.bind(name)
ab.listen(1)
ac = socket.socket(U)
ac.connect(name)
aa = ab.accept()[0]
ac.sendall(b"abs")
print("an abstract name:", recvn(aa, 3))
for x in (ab, ac, aa):
    x.close()
au = socket.socket(U, socket.SOCK_DGRAM)
au.bind("")
print("autobind: an abstract name of", len(au.getsockname()), "bytes")
au.close()
name = b"\0net-probe-sp-%d" % os.getpid()
sp = socket.socket(U, socket.SOCK_SEQPACKET)
sp.bind(name)
sp.listen(1)
spc = socket.socket(U, socket.SOCK_SEQPACKET)
spc.connect(name)
sps = sp.accept()[0]
spc.send(b"one")
spc.send(b"twotwo")
print("SOCK_SEQPACKET keeps records:", sps.recv(100), sps.recv(100))
spc.close()
print("then EOF:", sps.recv(100))
sps.close()
sp.close()
a, b = socket.socketpair(U, socket.SOCK_DGRAM)
blob = os.urandom(100)
a.send(blob)
a.send(b"b")
print("a datagram pair keeps messages:", b.recv(1000) == blob, b.recv(1000))
a.close()
b.close()

# SCM_RIGHTS: a regular file, a pipe's read end and a socket, in one message to a child, which reads the
# first two and writes to the third.
with open("passed.txt", "wb") as f:
    f.write(b"content of a passed file")
ffd = os.open("passed.txt", os.O_RDONLY)
pr, pw = os.pipe()
os.write(pw, b"through a passed pipe")
os.close(pw)
a, b = socket.socketpair(U)
s1, s2 = socket.socketpair(U)


def rights_child():
    for x in (a, s1, s2):
        x.close()
    os.close(ffd)
    os.close(pr)
    _, fds, _, _ = socket.recv_fds(b, 100, 3)
    via_file = os.pread(fds[0], 100, 0)
    via_pipe = b""
    while k := os.read(fds[1], 100):
        via_pipe += k
    with socket.socket(fileno=fds[2]) as k:
        k.sendall(b"from the child through a passed socket")
    b.sendall(via_file + b"|" + via_pipe)


kid = fork(rights_child)
b.close()
socket.send_fds(a, [b"fds"], [ffd, pr, s2.fileno()])
os.close(ffd)
os.close(pr)
s2.close()
via_socket = b""
while k := s1.recv(100):
    via_socket += k
answer = b""
while k := a.recv(100):
    answer += k
os.waitpid(kid, 0)
print("SCM_RIGHTS to a child:", answer.split(b"|"), via_socket)
a.close()
s1.close()

a, b = socket.socketpair(U)
b.setsockopt(SOL, socket.SO_PASSCRED, 1)
a.sendmsg([b"c"], [(SOL, socket.SCM_CREDENTIALS, struct.pack("3i", os.getpid(), os.getuid(), os.getgid()))])
anc = b.recvmsg(100, socket.CMSG_SPACE(12))[1]
cp, cu, _ = next((struct.unpack("3i", v[:12]) for lv, t, v in anc if lv == SOL and t == socket.SCM_CREDENTIALS),
                 (0, -1, -1))
print("SCM_CREDENTIALS: own pid", cp == os.getpid(), "own uid", cu == os.getuid())
kid = fork(lambda: time.sleep(30))
other = struct.pack("3i", kid, os.getuid(), os.getgid())
print("SCM_CREDENTIALS naming another process as a user:",
      e(lambda: a.sendmsg([b"x"], [(SOL, socket.SCM_CREDENTIALS, other)]) and None))
os.kill(kid, 9)
os.waitpid(kid, 0)
a.close()
b.close()

print("== epoll")
c, s = tcp_pair()
s.setblocking(False)


def drain(x):
    try:
        while x.recv(65536):
            pass
    except BlockingIOError:
        pass


ep = select.epoll()
ep.register(s, select.EPOLLIN | select.EPOLLET | select.EPOLLRDHUP)
c.send(b"1")
n1 = len(ep.poll(5))
c.send(b"2")
n2 = len(ep.poll(5))
print("edge trigger: an event per arrival", n1, n2, "none while unread", len(ep.poll(0.1)))
drain(s)
ep.modify(s, select.EPOLLIN | select.EPOLLONESHOT)
c.send(b"3")
first = len(ep.poll(5))
c.send(b"4")
disarmed = len(ep.poll(0.1))
ep.modify(s, select.EPOLLIN | select.EPOLLONESHOT)
print("one-shot: first", first, "disarmed", disarmed, "rearmed", len(ep.poll(5)))
drain(s)
ep.modify(s, select.EPOLLIN | select.EPOLLRDHUP)
c.shutdown(socket.SHUT_WR)
print("a peer's half-close: EPOLLRDHUP", any(m & select.EPOLLRDHUP for _, m in ep.poll(5)))
c.close()
# A TCP socket that may still send sees no EPOLLHUP at the peer's close: EPOLLRDHUP counts too.
print("its close: EPOLLHUP", any(m & (select.EPOLLHUP | select.EPOLLRDHUP) for _, m in ep.poll(5)))
ep.close()
s.close()
pr, pw = os.pipe()
os.close(pw)
p = select.poll()
p.register(pr, select.POLLIN)
print("poll of a pipe without a writer: POLLHUP", any(m & select.POLLHUP for _, m in p.poll(5000)))
os.close(pr)

print("== content")
SIZES = (1, 7, 100, 999, 4096, 65536, 3)


def cut(data, pieces):
    marks = sorted(rng.randint(0, len(data)) for _ in range(pieces - 1))
    return [data[i:j] for i, j in zip([0] + marks, marks + [len(data)])]


def send_vectored(call, pieces):
    """At most 64 pieces a call; a short count leaves the rest for the next vectored call."""
    left = [memoryview(x) for x in pieces]
    i = 0
    while i < len(left):
        n = call(left[i:i + 64])
        while i < len(left) and n >= len(left[i]):
            n -= len(left[i])
            i += 1
        if n:
            left[i] = left[i][n:]


def recv_vectored(call, total):
    bufs, out = [bytearray(z) for z in SIZES], bytearray()
    while len(out) < total:
        n = call(bufs)
        if not n:
            break
        for bb in bufs:
            take = min(n, len(bb))
            out += bb[:take]
            n -= take
            if not n:
                break
    return bytes(out)


for label, (a, b) in (("TCP", tcp_pair()), ("a Unix stream", socket.socketpair(U))):
    data, data2, got = os.urandom(3 << 20), os.urandom(3 << 20), {}
    run(lambda: send_vectored(a.sendmsg, cut(data, 300)),
        lambda: got.update(m=recv_vectored(lambda bufs: b.recvmsg_into(bufs)[0], len(data))))
    run(lambda: send_vectored(lambda v: os.writev(a.fileno(), v), cut(data2, 200)),
        lambda: got.update(v=recv_vectored(lambda bufs: os.readv(b.fileno(), bufs), len(data2))))
    print(f"3 MiB in 300 uneven pieces over {label}: sendmsg and recvmsg_into {got.get('m') == data}, "
          f"writev and readv {got.get('v') == data2}")
    a.close()
    b.close()
a, b = socket.socketpair(U, socket.SOCK_SEQPACKET)
record = os.urandom(5000)
a.sendmsg(cut(record, 3))
print("a record sent in 3 pieces arrives whole:", b.recv(65536) == record)
a.close()
b.close()
r, w = socket.socket(socket.AF_INET, socket.SOCK_DGRAM), socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
r.bind((L, 0))
r.settimeout(5)
w.connect(r.getsockname())
wrong = 0
for _ in range(300):
    dg = os.urandom(rng.randint(1, 1472))
    w.sendmsg(cut(dg, 3))
    try:
        wrong += r.recv(2048) != dg
    except OSError:
        wrong += 1
print("300 UDP datagrams of random sizes, each sent in 3 pieces: wrong", wrong)
r.close()
w.close()
for label, (a, b) in (("TCP", tcp_pair()), ("a Unix stream", socket.socketpair(U))):
    data, got = os.urandom(16 << 20), bytearray()

    def slow_reader():
        while len(got) < len(data):
            k = b.recv(7919)
            if not k:
                break
            got.extend(k)

    def nonblocking_sender():
        a.setblocking(False)
        mv, off = memoryview(data), 0
        while off < len(data):
            try:
                off += a.send(mv[off:off + (1 << 20)])
            except BlockingIOError:
                select.select([], [a], [])

    run(nonblocking_sender, slow_reader)
    print(f"16 MiB from a non-blocking socket to a slow reader over {label}: {bytes(got) == data}")
    a.close()
    b.close()
ls = listener()
conns = [pair(ls) for _ in range(8)]
ls.close()
right = [False] * 8


def both_ways(i):
    c, s = conns[i]
    data = os.urandom(4 << 20)
    back, got = data[::-1], {}
    run(lambda: c.sendall(data), lambda: s.sendall(back),
        lambda: got.update(s=recvn(s, len(data))), lambda: got.update(c=recvn(c, len(back))))
    right[i] = got.get("s") == data and got.get("c") == back


run(*[lambda i=i: both_ways(i) for i in range(8)])
print("8 threads, each 4 MiB both ways over its own connection:", sum(right), "right")
for c, s in conns:
    c.close()
    s.close()
c, s = tcp_pair()
data = os.urandom(4 << 20)
fo, (pr, pw) = os.open("spliced.bin", os.O_RDWR | os.O_CREAT | os.O_TRUNC, 0o644), os.pipe()


def splice_in():
    moved = 0
    while moved < len(data):
        n = os.splice(s.fileno(), pw, min(65536, len(data) - moved))
        if not n:
            break
        left = n
        while left:
            left -= os.splice(pr, fo, left)
        moved += n


run(lambda: c.sendall(data), splice_in)
print("splice from a socket through a pipe into a file:", os.pread(fo, len(data) + 1, 0) == data)
for x in (fo, pr, pw):
    os.close(x)
c.close()
s.close()
data = os.urandom(4 << 20)
with open("sf.bin", "wb") as f:
    f.write(data)
c, s = tcp_pair()
fd, got = os.open("sf.bin", os.O_RDONLY), {}


def sendfile_offsets():
    off = 0
    while off < len(data):
        n = os.sendfile(c.fileno(), fd, off, len(data) - off)
        if not n:
            break
        off += n


run(sendfile_offsets, lambda: got.update(r=recvn(s, len(data))))
print("sendfile of 4 MiB from a file to a socket:", got.get("r") == data)
os.close(fd)
c.close()
s.close()
# A null offset: the file's own position moves by what the socket took, a short send included.
c, s = tcp_pair()
fd, got, agree = os.open("sf.bin", os.O_RDONLY), {}, []


def sendfile_position():
    c.setblocking(False)
    count = 0
    while count < len(data):
        try:
            n = os.sendfile(c.fileno(), fd, None, len(data) - count)
        except BlockingIOError:
            select.select([], [c], [])
            continue
        if not n:
            break
        count += n
        agree.append(os.lseek(fd, 0, os.SEEK_CUR) == count)


run(sendfile_position, lambda: got.update(r=recvn(s, len(data))))
print("sendfile with no offset into a non-blocking socket keeps the input after what it sent:",
      bool(agree) and all(agree), got.get("r") == data)
os.close(fd)
c.close()
s.close()

print("== 1000 connections at once")
soft, hard = resource.getrlimit(resource.RLIMIT_NOFILE)
want = 8192 if hard == resource.RLIM_INFINITY else min(hard, 8192)
if soft < want:
    resource.setrlimit(resource.RLIMIT_NOFILE, (want, hard))


async def digest_server(reader, writer):
    writer.write(sha(await reader.readexactly(4096)))
    await writer.drain()
    writer.close()
    await writer.wait_closed()


async def digest_client(port, i):
    reader, writer = await asyncio.open_connection(L, port)
    payload = bytes([i % 256]) * 4096
    writer.write(payload)
    await writer.drain()
    ok = await reader.readexactly(32) == sha(payload)
    writer.close()
    await writer.wait_closed()
    return ok


async def thousand():
    server = await asyncio.start_server(digest_server, L, 0, backlog=2048)
    port = server.sockets[0].getsockname()[1]
    ok = await asyncio.gather(*(digest_client(port, i) for i in range(1000)))
    server.close()
    await server.wait_closed()
    return sum(ok)


print("echo of 4 KiB over 1000 connections:", asyncio.run(thousand()), "right")
XOR = bytes(i ^ 0x5A for i in range(256))


def answer_of(body):
    return body[::-1].translate(XOR)


async def load_server(reader, writer):
    try:
        while True:
            head = await reader.readexactly(4)
            body = await reader.readexactly(int.from_bytes(head, "big"))
            writer.write(head + answer_of(body))
            await writer.drain()
    except asyncio.IncompleteReadError:
        pass
    writer.close()
    await writer.wait_closed()


async def load_client(port, sizes):
    reader, writer = await asyncio.open_connection(L, port)
    pending, right, sent = [], 0, 0

    def send_next():
        nonlocal sent
        body = os.urandom(sizes[sent])
        writer.write(len(body).to_bytes(4, "big") + body)
        pending.append(body)
        sent += 1

    while sent < min(10, len(sizes)):
        send_next()
    await writer.drain()
    for _ in range(len(sizes)):
        head = await reader.readexactly(4)
        body = await reader.readexactly(int.from_bytes(head, "big"))
        want = pending.pop(0)
        right += len(body) == len(want) and body == answer_of(want)
        if sent < len(sizes):
            send_next()
            await writer.drain()
    writer.close()
    await writer.wait_closed()
    return right


async def long_life():
    server = await asyncio.start_server(load_server, L, 0, backlog=2048)
    port = server.sockets[0].getsockname()[1]
    plans = [[rng.randint(1, 16383) for _ in range(300)] for _ in range(64)]
    right = await asyncio.gather(*(load_client(port, sizes) for sizes in plans))
    server.close()
    await server.wait_closed()
    return sum(right)


print("64 connections, 300 requests each, 10 ahead of their answers:", asyncio.run(long_life()), "of 19200 right")

print("== TLS")
sctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
sctx.load_cert_chain("cert.pem", "key.pem")
cctx = ssl.create_default_context(cafile="cert.pem")
cctx.verify_flags &= ~ssl.VERIFY_X509_STRICT
ls = listener()


def tls_server():
    for _ in range(3):
        with sctx.wrap_socket(ls.accept()[0], server_side=True) as t:
            t.sendall(sha(recvn(t, 1 << 20)))


th, right, versions = threading.Thread(target=tls_server), 0, set()
th.start()
for i in range(3):
    payload = bytes([i]) * (1 << 20)
    with cctx.wrap_socket(socket.create_connection(ls.getsockname()), server_hostname="localhost") as t:
        t.sendall(payload)
        right += recvn(t, 32) == sha(payload)
        versions.add(t.version())
th.join()
ls.close()
print(f"TLS: 3 connections of 1 MiB {right} right, {sorted(versions)}")

print("== HTTP")


class Pages(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        body = (self.path * 1000).encode()
        self.send_response(200)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *args):
        pass


srv = http.server.ThreadingHTTPServer((L, 0), Pages)
th = threading.Thread(target=srv.serve_forever)
th.start()
port = srv.server_address[1]


def fetch(i):
    with urllib.request.urlopen(f"http://{L}:{port}/p{i}", timeout=20) as resp:
        return resp.status == 200 and resp.read() == f"/p{i}".encode() * 1000


with concurrent.futures.ThreadPoolExecutor(16) as pool:
    right = sum(pool.map(fetch, range(200)))
srv.shutdown()
srv.server_close()
th.join()
print("HTTP: 200 requests from 16 threads:", right, "right")
PY
echo "== the tools"
if ss -tln > /dev/null; then echo "ss -tln: ok"; else echo "ss -tln: status $?"; fi
ip -o addr show lo | awk '{ print $2, $3, $4 }'
getent hosts localhost | awk '{ print $1 }' | sort | head -n 2
